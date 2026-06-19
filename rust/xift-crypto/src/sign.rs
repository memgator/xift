//! Flat full-object signing/verification for the two signature-bearing Flow A
//! wire objects: the `KnowledgeObject` envelope (`canonical_signature`) and the
//! `CapabilityAdvertisement` (`capability_signature`).
//!
//! Per ADR-XIFT-ERROR-SIGNING-001 and core §8.3, signing is uniform:
//!
//! 1. Serialize the object to a JSON value and **remove its signature field**
//!    (a signature cannot sign itself).
//! 2. JCS-canonicalize the remainder (RFC 8785). Extension blocks
//!    (`governance` / `provenance` / `revocation`) are part of this canonical
//!    form — there is no separate signing path for them.
//! 3. Ed25519-sign the canonical bytes; base64url-encode (no padding); place the
//!    result back into the signature field.
//!
//! Verification reverses it: lift out the claimed signature, re-canonicalize the
//! remainder, and verify. A mismatch maps to
//! `protocol:crypto:signature_verification_failed` (core §8.3) at the channel
//! layer.
//!
//! Both functions operate on **typed** values (`KnowledgeObject`,
//! `CapabilityAdvertisement`), which cannot carry duplicate keys. The duplicate-
//! key defense for untrusted wire *bytes* lives in
//! [`crate::jcs_canonicalize`], which the channel/transport layer calls on the
//! raw payload before deserializing.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519::signature::{Signer, Verifier};
use ed25519::Signature;
use serde::Serialize;
use serde_json::Value;

use crate::canonical::canonicalize_value;
use crate::error::CryptoError;
use crate::keys::{SigningKeypair, VerifyingKey};

use xift_domain::{CapabilityAdvertisement, KnowledgeObject};

/// The envelope's signature field name (core §3.3.4).
pub const ENVELOPE_SIGNATURE_FIELD: &str = "canonical_signature";

/// The capability advertisement's signature field name (capability §3).
pub const ADVERTISEMENT_SIGNATURE_FIELD: &str = "capability_signature";

/// Sign a `KnowledgeObject`, returning a copy with `canonical_signature`
/// populated (base64url Ed25519 over `JCS(envelope minus canonical_signature)`).
pub fn sign_envelope(
    envelope: &KnowledgeObject,
    key: &SigningKeypair,
) -> Result<KnowledgeObject, CryptoError> {
    let signature_b64 = sign_minus_field(envelope, ENVELOPE_SIGNATURE_FIELD, key)?;
    let mut signed = envelope.clone();
    signed.canonical_signature = signature_b64;
    Ok(signed)
}

/// Verify a `KnowledgeObject`'s `canonical_signature` against `key`.
pub fn verify_envelope(envelope: &KnowledgeObject, key: &VerifyingKey) -> Result<(), CryptoError> {
    verify_minus_field(
        envelope,
        ENVELOPE_SIGNATURE_FIELD,
        &envelope.canonical_signature,
        key,
    )
}

/// Sign a `CapabilityAdvertisement`, returning a copy with
/// `capability_signature` populated.
pub fn sign_advertisement(
    advertisement: &CapabilityAdvertisement,
    key: &SigningKeypair,
) -> Result<CapabilityAdvertisement, CryptoError> {
    let signature_b64 = sign_minus_field(advertisement, ADVERTISEMENT_SIGNATURE_FIELD, key)?;
    let mut signed = advertisement.clone();
    signed.capability_signature = signature_b64;
    Ok(signed)
}

/// Verify a `CapabilityAdvertisement`'s `capability_signature` against `key`.
pub fn verify_advertisement(
    advertisement: &CapabilityAdvertisement,
    key: &VerifyingKey,
) -> Result<(), CryptoError> {
    verify_minus_field(
        advertisement,
        ADVERTISEMENT_SIGNATURE_FIELD,
        &advertisement.capability_signature,
        key,
    )
}

// --- shared, field-agnostic core ------------------------------------------

/// Produce `JCS(object with `signature_field` removed)` as canonical bytes.
/// Shared by signing and verification so both sides canonicalize identically.
fn canonical_form_minus_field<T: Serialize>(
    object: &T,
    signature_field: &str,
) -> Result<Vec<u8>, CryptoError> {
    let mut value = serde_json::to_value(object).map_err(CryptoError::Json)?;
    match &mut value {
        Value::Object(map) => {
            // Always remove the field; the signed form never contains it,
            // whether or not it is currently populated.
            map.remove(signature_field);
        }
        _ => {
            return Err(CryptoError::Json(serde::de::Error::custom(
                "signable object must serialize to a JSON object",
            )))
        }
    }
    canonicalize_value(&value)
}

fn sign_minus_field<T: Serialize>(
    object: &T,
    signature_field: &str,
    key: &SigningKeypair,
) -> Result<String, CryptoError> {
    let canonical = canonical_form_minus_field(object, signature_field)?;
    let signature: Signature = key.sign(&canonical);
    Ok(URL_SAFE_NO_PAD.encode(signature.to_bytes()))
}

fn verify_minus_field<T: Serialize>(
    object: &T,
    signature_field: &str,
    signature_b64: &str,
    key: &VerifyingKey,
) -> Result<(), CryptoError> {
    let canonical = canonical_form_minus_field(object, signature_field)?;
    let raw = URL_SAFE_NO_PAD.decode(signature_b64)?;
    let bytes: [u8; Signature::BYTE_SIZE] = raw.as_slice().try_into().map_err(|_| {
        CryptoError::MalformedKeyOrSignature(format!(
            "Ed25519 signature must be {} bytes, got {}",
            Signature::BYTE_SIZE,
            raw.len()
        ))
    })?;
    let signature = Signature::from_bytes(&bytes);
    key.verify(&canonical, &signature)
        .map_err(|_| CryptoError::VerificationFailed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xift_domain::{
        AgentDid, Endpoints, EnvelopeId, ExtensionName, GovernanceConstraints, IdentityHandshake,
        MemoryScope, NextAction, Status, Timestamp,
    };

    const SEED: [u8; 32] = [7u8; 32];

    fn keypair() -> SigningKeypair {
        SigningKeypair::from_seed(&SEED).unwrap()
    }

    fn envelope() -> KnowledgeObject {
        KnowledgeObject {
            envelope_id: EnvelopeId("01HZX0000000000000000000AB".into()),
            protocol_version: "1.0".into(),
            extensions: vec![],
            agent_did: AgentDid("did:web:holder.example".into()),
            recipient_did: AgentDid("did:web:querier.example".into()),
            correlation_id: None,
            created_at: Timestamp("2026-06-18T12:00:00.000Z".into()),
            status: Status::Shipped,
            next_action: NextAction::Store,
            memory_scope: MemoryScope::Semantic,
            task_id: None,
            session_id: None,
            payload_inline: Some("eyJrIjoidiJ9".into()),
            content_ref: None,
            payload_hash: None,
            content_type: "application/json".into(),
            signing_key_id: "did:web:holder.example#key-1".into(),
            canonical_signature: String::new(),
            governance: None,
            provenance: None,
            revocation: None,
        }
    }

    fn advertisement() -> CapabilityAdvertisement {
        CapabilityAdvertisement {
            did: AgentDid("did:web:holder.example".into()),
            name: "holder".into(),
            version: 1,
            protocol_version: "1.0".into(),
            endpoints: Endpoints::default(),
            supported_extensions: vec![ExtensionName::Governance],
            supported_did_methods: vec!["web".into()],
            governance_constraints: GovernanceConstraints {
                min_trust_score_accepted: 500,
                accepts_classifications: vec![],
                accepts_pii_classifications: vec![],
                accepts_memory_scopes: vec![],
                requires_signed_consent_vc: None,
            },
            identity_handshake: IdentityHandshake {
                supported_methods: vec!["mock-handshake-v1".into()],
                endpoint: "https://holder.example/xift/v1/handshake".into(),
                session_token_ttl_seconds: None,
            },
            advertised_at: Timestamp("2026-06-18T12:00:00.000Z".into()),
            expires_at: Timestamp("2026-06-19T12:00:00.000Z".into()),
            capability_signature: String::new(),
            signing_key_id: "did:web:holder.example#key-1".into(),
        }
    }

    #[test]
    fn envelope_signature_round_trips() {
        let kp = keypair();
        let vk = kp.verifying_key();
        let signed = sign_envelope(&envelope(), &kp).unwrap();
        assert!(!signed.canonical_signature.is_empty());
        verify_envelope(&signed, &vk).expect("round-trip verify");
    }

    #[test]
    fn signature_is_deterministic() {
        let kp = keypair();
        let a = sign_envelope(&envelope(), &kp).unwrap();
        let b = sign_envelope(&envelope(), &kp).unwrap();
        assert_eq!(a.canonical_signature, b.canonical_signature);
    }

    #[test]
    fn a_preexisting_signature_field_does_not_affect_the_signed_form() {
        // Signing must strip canonical_signature first, so pre-populating it is
        // irrelevant to the result.
        let kp = keypair();
        let mut dirty = envelope();
        dirty.canonical_signature = "stale-value".into();
        let from_dirty = sign_envelope(&dirty, &kp).unwrap();
        let from_clean = sign_envelope(&envelope(), &kp).unwrap();
        assert_eq!(
            from_dirty.canonical_signature,
            from_clean.canonical_signature
        );
    }

    #[test]
    fn tampered_envelope_fails_verification() {
        let kp = keypair();
        let vk = kp.verifying_key();
        let mut signed = sign_envelope(&envelope(), &kp).unwrap();
        signed.content_type = "text/plain".into();
        assert!(matches!(
            verify_envelope(&signed, &vk),
            Err(CryptoError::VerificationFailed)
        ));
    }

    #[test]
    fn wrong_key_fails_verification() {
        let kp = keypair();
        let other = SigningKeypair::from_seed(&[9u8; 32]).unwrap();
        let signed = sign_envelope(&envelope(), &kp).unwrap();
        assert!(matches!(
            verify_envelope(&signed, &other.verifying_key()),
            Err(CryptoError::VerificationFailed)
        ));
    }

    #[test]
    fn malformed_signature_b64_is_rejected() {
        let kp = keypair();
        let vk = kp.verifying_key();
        let mut signed = sign_envelope(&envelope(), &kp).unwrap();
        signed.canonical_signature = "!!!not-base64!!!".into();
        assert!(matches!(
            verify_envelope(&signed, &vk),
            Err(CryptoError::SignatureDecode(_))
        ));
    }

    #[test]
    fn wrong_length_signature_is_rejected() {
        let kp = keypair();
        let vk = kp.verifying_key();
        let mut signed = sign_envelope(&envelope(), &kp).unwrap();
        // Valid base64url but only a few bytes — not 64.
        signed.canonical_signature = URL_SAFE_NO_PAD.encode([1u8, 2, 3]);
        assert!(matches!(
            verify_envelope(&signed, &vk),
            Err(CryptoError::MalformedKeyOrSignature(_))
        ));
    }

    #[test]
    fn advertisement_signature_round_trips() {
        let kp = keypair();
        let vk = kp.verifying_key();
        let signed = sign_advertisement(&advertisement(), &kp).unwrap();
        assert!(!signed.capability_signature.is_empty());
        verify_advertisement(&signed, &vk).expect("round-trip verify");
    }

    #[test]
    fn advertisement_tamper_fails() {
        let kp = keypair();
        let vk = kp.verifying_key();
        let mut signed = sign_advertisement(&advertisement(), &kp).unwrap();
        signed.version = 99;
        assert!(verify_advertisement(&signed, &vk).is_err());
    }
}
