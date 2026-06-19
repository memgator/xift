//! SHA-256 in the prefixed `sha256:<64-hex>` wire form (core §3.3.3).
//!
//! Every hash-valued field across XIFT (`payload_hash`, `consent_vc_hash`,
//! `status_list_hash`, …) carries the algorithm prefix and lowercase hex; the
//! JSON-schema pattern is `^sha256:[a-f0-9]{64}$`.

use sha2::{Digest, Sha256};
use xift_domain::Sha256Hash;

/// Compute the SHA-256 of `bytes` and return it as a [`Sha256Hash`] in the
/// `sha256:<64 lowercase hex>` form.
pub fn sha256_prefixed(bytes: &[u8]) -> Sha256Hash {
    let digest = Sha256::digest(bytes);
    let mut s = String::with_capacity(7 + 64);
    s.push_str("sha256:");
    for byte in digest {
        // Lowercase hex, two chars per byte; matches `^sha256:[a-f0-9]{64}$`.
        s.push(char::from_digit((byte >> 4) as u32, 16).unwrap());
        s.push(char::from_digit((byte & 0x0f) as u32, 16).unwrap());
    }
    Sha256Hash(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_matches_known_sha256() {
        // The SHA-256 of the empty string is a fixed, well-known digest.
        assert_eq!(
            sha256_prefixed(b"").0,
            "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn known_input_matches_known_sha256() {
        assert_eq!(
            sha256_prefixed(b"abc").0,
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn output_matches_wire_pattern() {
        // JSON-schema pattern `^sha256:[a-f0-9]{64}$` (core §3.3.3).
        let h = sha256_prefixed(b"anything").0;
        let hex = h.strip_prefix("sha256:").expect("prefix");
        assert_eq!(hex.len(), 64);
        assert!(hex
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
        assert!(hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
    }
}
