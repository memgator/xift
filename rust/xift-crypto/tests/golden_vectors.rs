//! Golden-vector gate (ADR-RUST-WORKSPACE-001 §2.8). The committed vectors at
//! `tests/vectors/jcs-ed25519/` (repo root) are the cross-implementation
//! interoperability baseline; this test BLOCKS on any mismatch. The vectors are
//! generated with fixed test keys and never change without regenerating them.
//!
//! Coverage axes the vector set must exercise (asserted present below):
//!   * ECMA-262 float-serialization boundaries (`floats-ecma262`)
//!   * UTF-16 supplementary-plane key ordering (`utf16-ordering`)
//!   * a KnowledgeObject carrying governance + provenance + revocation
//!     (`envelope-extensions`)

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde_json::Value;

use xift_crypto::{jcs_canonicalize, sign_envelope, verify_envelope, SigningKeypair, VerifyingKey};
use xift_domain::KnowledgeObject;

/// `<repo>/tests/vectors/jcs-ed25519`, two levels up from this crate.
fn vectors_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/vectors/jcs-ed25519")
        .canonicalize()
        .expect("golden-vector directory must exist (ADR §2.8)")
}

fn load(name: &str) -> Value {
    let path = vectors_dir().join(format!("{name}.json"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {path:?}: {e}"))
}

/// Every `*.json` in the vectors directory must be covered by exactly one of the
/// dispatch arms below; a new vector with no test arm fails this gate.
#[test]
fn every_committed_vector_is_exercised() {
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(vectors_dir()).expect("read vectors dir") {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            found.insert(path.file_stem().unwrap().to_string_lossy().into_owned());
        }
    }
    let expected: BTreeSet<String> = [
        "floats-ecma262",
        "utf16-ordering",
        "envelope-plain",
        "envelope-extensions",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(
        found, expected,
        "vector set drift: a committed vector has no test arm, or a named vector is missing"
    );
}

/// Canonicalization vectors: re-canonicalize the `input` and require byte-for-byte
/// equality with the committed `canonical` string.
fn check_canonicalization_vector(name: &str) {
    let v = load(name);
    assert_eq!(v["kind"], "canonicalization", "{name}: wrong kind");
    let input = &v["input"];
    let expected = v["canonical"].as_str().expect("canonical string");

    // Canonicalize the typed value.
    let from_value = String::from_utf8(xift_crypto::canonicalize_value(input).unwrap()).unwrap();
    assert_eq!(from_value, expected, "{name}: canonicalize_value mismatch");

    // And via the untrusted-text path (re-serialize input compactly first).
    let text = serde_json::to_string(input).unwrap();
    let from_text = String::from_utf8(jcs_canonicalize(&text).unwrap()).unwrap();
    assert_eq!(from_text, expected, "{name}: jcs_canonicalize mismatch");
}

#[test]
fn float_boundaries_canonicalize_to_committed_form() {
    check_canonicalization_vector("floats-ecma262");
}

#[test]
fn utf16_key_ordering_canonicalizes_to_committed_form() {
    check_canonicalization_vector("utf16-ordering");
}

/// Signing vectors: re-sign with the committed seed and require the signature to
/// reproduce exactly (Ed25519 is deterministic, RFC 8032); then verify with the
/// committed public key; and confirm the unsigned canonical form matches.
fn check_signing_vector(name: &str) {
    let v = load(name);
    assert_eq!(v["kind"], "signing", "{name}: wrong kind");

    let seed = URL_SAFE_NO_PAD
        .decode(v["seed_b64url"].as_str().unwrap())
        .unwrap();
    let pubkey = URL_SAFE_NO_PAD
        .decode(v["public_key_b64url"].as_str().unwrap())
        .unwrap();
    let expected_sig = v["canonical_signature"].as_str().unwrap();
    let expected_canonical = v["unsigned_canonical"].as_str().unwrap();

    let envelope: KnowledgeObject = serde_json::from_value(v["envelope"].clone()).unwrap();

    // Re-derive the unsigned canonical form (strip the signature field).
    let mut unsigned = serde_json::to_value(&envelope).unwrap();
    unsigned
        .as_object_mut()
        .unwrap()
        .remove("canonical_signature");
    let canonical = String::from_utf8(xift_crypto::canonicalize_value(&unsigned).unwrap()).unwrap();
    assert_eq!(
        canonical, expected_canonical,
        "{name}: canonical form drift"
    );

    // Re-sign and require an exact, deterministic match.
    let kp = SigningKeypair::from_seed(&seed).unwrap();
    let resigned = sign_envelope(&envelope, &kp).unwrap();
    assert_eq!(
        resigned.canonical_signature, expected_sig,
        "{name}: deterministic signature drift"
    );

    // The committed signature verifies against the committed public key.
    let vk = VerifyingKey::from_bytes(&pubkey).unwrap();
    verify_envelope(&envelope, &vk)
        .unwrap_or_else(|e| panic!("{name}: committed signature failed verification: {e}"));

    // The derived public key matches the committed one (seed→key consistency).
    assert_eq!(
        kp.verifying_key().to_bytes().as_slice(),
        pubkey.as_slice(),
        "{name}: seed-derived public key mismatch"
    );
}

#[test]
fn plain_envelope_signature_matches_committed_vector() {
    check_signing_vector("envelope-plain");
}

#[test]
fn extension_envelope_signature_matches_committed_vector() {
    check_signing_vector("envelope-extensions");
}

/// Tamper detection (CORE.01): flipping any signed byte invalidates the
/// signature. We mutate the envelope payload and require verification to fail.
#[test]
fn tampering_with_a_signed_field_fails_verification() {
    let v = load("envelope-extensions");
    let pubkey = URL_SAFE_NO_PAD
        .decode(v["public_key_b64url"].as_str().unwrap())
        .unwrap();
    let vk = VerifyingKey::from_bytes(&pubkey).unwrap();

    let mut envelope: KnowledgeObject = serde_json::from_value(v["envelope"].clone()).unwrap();
    // Authentic envelope verifies.
    verify_envelope(&envelope, &vk).expect("authentic envelope must verify");

    // Tamper with a signed field (the governance classification path via payload).
    envelope.payload_inline = Some("dGFtcGVyZWQ".into());
    assert!(
        verify_envelope(&envelope, &vk).is_err(),
        "a mutated signed field must fail verification (CORE.01 tamper detection)"
    );
}
