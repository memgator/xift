//! Ed25519 key material, exposed only through the abstract `signature`/`ed25519`
//! trait surface. The concrete backend (`ed25519-dalek` v2) is private to this
//! module (ADR §2.7: "No other crate may see the backend"); a backend swap
//! (e.g. to `rust-ed25519-compact`, Review Trigger 6) stays behind these types.
//!
//! The public surface here is intentionally small: construct a key from raw
//! bytes (test vectors carry fixed keys), expose `sign`/`verify` via the
//! `signature` traits, and produce/consume the 64-byte signature. No key
//! generation, rotation, or management lives here (story 04 scope_out).

use ed25519::signature::{Signer, Verifier};
use ed25519::Signature;
use ed25519_dalek::{SigningKey as DalekSigningKey, VerifyingKey as DalekVerifyingKey};

use crate::error::CryptoError;

/// Length of an Ed25519 secret seed / public key, in bytes (RFC 8032).
pub const KEY_LEN: usize = 32;

/// An Ed25519 signing keypair. Wraps the backend signing key; the only way to
/// produce a signature is [`Signer::sign`] over the canonical bytes.
#[derive(Clone)]
pub struct SigningKeypair {
    inner: DalekSigningKey,
}

impl SigningKeypair {
    /// Build a keypair from a 32-byte RFC 8032 secret seed. Test vectors pin
    /// these seeds (base64url-decoded); they never rotate without regenerating
    /// the vectors (ADR §2.8).
    pub fn from_seed(seed: &[u8]) -> Result<Self, CryptoError> {
        let seed: [u8; KEY_LEN] = seed.try_into().map_err(|_| {
            CryptoError::MalformedKeyOrSignature(format!(
                "Ed25519 seed must be {KEY_LEN} bytes, got {}",
                seed.len()
            ))
        })?;
        Ok(Self {
            inner: DalekSigningKey::from_bytes(&seed),
        })
    }

    /// The matching public verifying key.
    pub fn verifying_key(&self) -> VerifyingKey {
        VerifyingKey {
            inner: self.inner.verifying_key(),
        }
    }
}

/// We deliberately implement `Signer` from the abstract `signature` crate so
/// callers depend on the trait, not the backend. `sign` is infallible for
/// Ed25519 over an in-memory message, so the fallible `try_sign` defers to it.
impl Signer<Signature> for SigningKeypair {
    fn try_sign(&self, msg: &[u8]) -> Result<Signature, ed25519::signature::Error> {
        // dalek's SigningKey already implements Signer<Signature>; route through
        // it so the trait, not the concrete type, is the contract.
        self.inner.try_sign(msg)
    }
}

/// An Ed25519 public key. Verification flows through [`Verifier::verify`].
#[derive(Clone, Copy)]
pub struct VerifyingKey {
    inner: DalekVerifyingKey,
}

impl VerifyingKey {
    /// Build a verifying key from 32 raw public-key bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CryptoError> {
        let bytes: [u8; KEY_LEN] = bytes.try_into().map_err(|_| {
            CryptoError::MalformedKeyOrSignature(format!(
                "Ed25519 public key must be {KEY_LEN} bytes, got {}",
                bytes.len()
            ))
        })?;
        let inner = DalekVerifyingKey::from_bytes(&bytes)
            .map_err(|e| CryptoError::MalformedKeyOrSignature(e.to_string()))?;
        Ok(Self { inner })
    }

    /// Raw 32-byte public key.
    pub fn to_bytes(&self) -> [u8; KEY_LEN] {
        self.inner.to_bytes()
    }
}

impl Verifier<Signature> for VerifyingKey {
    fn verify(&self, msg: &[u8], signature: &Signature) -> Result<(), ed25519::signature::Error> {
        self.inner.verify(msg, signature)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // RFC 8032 test-vector 1 seed → known public key.
    const SEED: [u8; 32] = [
        0x9d, 0x61, 0xb1, 0x9d, 0xef, 0xfd, 0x5a, 0x60, 0xba, 0x84, 0x4a, 0xf4, 0x92, 0xec, 0x2c,
        0xc4, 0x44, 0x49, 0xc5, 0x69, 0x7b, 0x32, 0x69, 0x19, 0x70, 0x3b, 0xac, 0x03, 0x1c, 0xae,
        0x7f, 0x60,
    ];

    #[test]
    fn seed_derives_rfc8032_public_key() {
        let kp = SigningKeypair::from_seed(&SEED).unwrap();
        let pk = kp.verifying_key().to_bytes();
        let expected = "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a";
        let got: String = pk.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(got, expected);
    }

    #[test]
    fn sign_then_verify_through_trait_surface() {
        let kp = SigningKeypair::from_seed(&SEED).unwrap();
        let vk = kp.verifying_key();
        let sig: Signature = kp.sign(b"hello");
        assert!(vk.verify(b"hello", &sig).is_ok());
        assert!(vk.verify(b"hello!", &sig).is_err());
    }

    #[test]
    fn rejects_wrong_length_seed() {
        assert!(SigningKeypair::from_seed(&[0u8; 31]).is_err());
        assert!(SigningKeypair::from_seed(&[0u8; 33]).is_err());
    }

    #[test]
    fn rejects_wrong_length_public_key() {
        assert!(VerifyingKey::from_bytes(&[0u8; 31]).is_err());
    }
}
