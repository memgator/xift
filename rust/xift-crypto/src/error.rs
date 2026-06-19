//! Crypto error type. Explicit and exhaustive — this crate is security-bearing,
//! so every failure mode is a named variant rather than a stringly-typed error
//! (story 04: "favor clarity and explicit error handling over cleverness").
//!
//! These map onto the core spec §12 crypto error codes at the protocol layer
//! (e.g. a signature mismatch surfaces as
//! `protocol:crypto:signature_verification_failed`, code 101; see core §8.3).
//! `xift-crypto` deliberately does not depend on the error-taxonomy crate: it
//! reports *what went wrong* cryptographically and leaves wire-code emission to
//! the channel layer.

use std::fmt;

/// A failure in canonicalization, hashing, signing, or verification.
#[derive(Debug)]
#[non_exhaustive]
pub enum CryptoError {
    /// The input JSON text contained a duplicate object key. RFC 8785 assumes
    /// unique keys (I-JSON); a duplicate is rejected before canonicalization so
    /// no "last value wins" ambiguity can reach the signed form.
    DuplicateKey {
        /// The offending key, for diagnostics.
        key: String,
    },

    /// The input was not well-formed JSON, or did not deserialize into the
    /// expected typed object.
    Json(serde_json::Error),

    /// `serde_json_canonicalizer` failed to produce a canonical form.
    Canonicalization(serde_json::Error),

    /// A signature byte string was not the 64 bytes Ed25519 requires, or a key
    /// was not 32 bytes.
    MalformedKeyOrSignature(String),

    /// The base64url-encoded signature field could not be decoded.
    SignatureDecode(base64::DecodeError),

    /// Ed25519 verification rejected the signature over the canonical form.
    /// Maps to `protocol:crypto:signature_verification_failed` (core §8.3).
    VerificationFailed,
}

impl fmt::Display for CryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CryptoError::DuplicateKey { key } => {
                write!(
                    f,
                    "duplicate JSON object key before canonicalization: {key:?}"
                )
            }
            CryptoError::Json(e) => write!(f, "malformed or unexpected JSON: {e}"),
            CryptoError::Canonicalization(e) => write!(f, "JCS canonicalization failed: {e}"),
            CryptoError::MalformedKeyOrSignature(why) => {
                write!(f, "malformed key or signature: {why}")
            }
            CryptoError::SignatureDecode(e) => {
                write!(f, "signature field is not valid base64url: {e}")
            }
            CryptoError::VerificationFailed => {
                write!(
                    f,
                    "Ed25519 signature verification failed over the canonical form"
                )
            }
        }
    }
}

impl std::error::Error for CryptoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            CryptoError::Json(e) | CryptoError::Canonicalization(e) => Some(e),
            CryptoError::SignatureDecode(e) => Some(e),
            _ => None,
        }
    }
}

impl From<base64::DecodeError> for CryptoError {
    fn from(e: base64::DecodeError) -> Self {
        CryptoError::SignatureDecode(e)
    }
}
