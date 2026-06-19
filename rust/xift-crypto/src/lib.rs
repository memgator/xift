//! XIFT cryptography: JCS (RFC 8785) canonicalization + Ed25519 flat
//! full-object signing/verification + SHA-256 (ADR-RUST-WORKSPACE-001 §2.2,
//! §2.7–§2.8; ADR-XIFT-ERROR-SIGNING-001; core spec §8.3, §15).
//!
//! # Signing model (flat, full-object)
//!
//! Per ADR-XIFT-ERROR-SIGNING-001 the *entire* object is signed in flat form:
//! the signature is Ed25519 over `JCS(object minus its signature field)`,
//! base64url-encoded. Extension blocks (`governance`, `provenance`,
//! `revocation`) are part of the signed object — there is **no** separate
//! signing path for them. This applies to both signature-bearing wire objects in
//! the Flow A slice: the `KnowledgeObject` envelope (`canonical_signature`) and
//! the `CapabilityAdvertisement` (`capability_signature`).
//!
//! # Trait surface (Ed25519)
//!
//! Ed25519 is exposed only through the abstract `signature`/`ed25519` trait
//! surface (`Signer`, `Verifier`, `Signature`). The concrete backend
//! (`ed25519-dalek` v2) is an implementation detail confined to this crate
//! (ADR §2.7); a backend swap stays behind these traits.
//!
//! # Canonicalizer gate
//!
//! JCS runs over `serde_json_canonicalizer`, which is never trusted bare: the
//! committed golden vectors at `tests/vectors/jcs-ed25519/` (ECMA-262 float
//! boundaries, UTF-16 supplementary-plane key ordering, an extension-bearing
//! envelope) gate every build (ADR §2.8). Duplicate JSON keys are rejected
//! **before** canonicalization (RFC 8785 assumes an I-JSON input with unique
//! keys; a duplicate is a malformed, potentially adversarial input).

#![forbid(unsafe_code)]

mod canonical;
mod error;
mod hash;
mod keys;
mod sign;

pub use canonical::{canonicalize_value, jcs_canonicalize};
pub use error::CryptoError;
pub use hash::sha256_prefixed;
pub use keys::{SigningKeypair, VerifyingKey};
pub use sign::{
    sign_advertisement, sign_envelope, verify_advertisement, verify_envelope,
    ADVERTISEMENT_SIGNATURE_FIELD, ENVELOPE_SIGNATURE_FIELD,
};
