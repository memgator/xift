//! JCS (RFC 8785) canonicalization with duplicate-key rejection.
//!
//! Two entry points:
//!
//! * [`canonicalize_value`] takes an already-typed/serializable Rust value. By
//!   construction it cannot carry duplicate keys (a Rust struct/map has unique
//!   fields), so it canonicalizes directly. This is the **signing** path.
//! * [`jcs_canonicalize`] takes raw JSON *text* from an untrusted peer. It
//!   rejects duplicate object keys at any nesting depth **before**
//!   canonicalization, then canonicalizes. This is the **verification** path —
//!   the bytes a remote agent put on the wire.
//!
//! RFC 8785 assumes I-JSON input (RFC 7493), which forbids duplicate keys. A
//! canonicalizer fed `{"a":1,"a":2}` would silently keep one binding ("last
//! value wins" in serde_json), so an attacker could present one value to a
//! human/validator and a different value to the signer. We close that by
//! refusing the input outright (ADR §2.7: "rejects duplicate keys before
//! canonicalization").

use std::collections::HashSet;
use std::fmt;

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};

use crate::error::CryptoError;

/// Canonicalize a serializable value to its RFC 8785 (JCS) byte form.
///
/// Used on the signing path: the input is a typed Rust value, so duplicate keys
/// are impossible. Use [`jcs_canonicalize`] for untrusted JSON text.
pub fn canonicalize_value<T: Serialize>(value: &T) -> Result<Vec<u8>, CryptoError> {
    serde_json_canonicalizer::to_vec(value).map_err(CryptoError::Canonicalization)
}

/// Canonicalize untrusted JSON *text* to its RFC 8785 (JCS) byte form, after
/// rejecting any duplicate object key at any nesting level.
pub fn jcs_canonicalize(json_text: &str) -> Result<Vec<u8>, CryptoError> {
    // Pass 1: reject duplicate keys on the raw input. We deserialize into a
    // duplicate-checking AST rather than `serde_json::Value`, because the latter
    // silently collapses duplicates.
    let checked: CheckedJson = {
        let mut de = serde_json::Deserializer::from_str(json_text);
        let v = CheckedJson::deserialize(&mut de).map_err(map_de_error)?;
        de.end().map_err(CryptoError::Json)?;
        v
    };

    // Pass 2: canonicalize. `checked` round-trips to a serde_json::Value with no
    // duplicates, which the canonicalizer then orders/serializes per RFC 8785.
    canonicalize_value(&checked)
}

/// Translate a serde_json error raised by the duplicate-checking visitor back
/// into the typed [`CryptoError::DuplicateKey`] where possible.
fn map_de_error(e: serde_json::Error) -> CryptoError {
    let msg = e.to_string();
    // The visitor raises `de::Error::custom` with this exact prefix.
    if let Some(rest) = msg.strip_prefix(DUP_KEY_PREFIX) {
        // Strip a trailing " at line/column" suffix serde_json appends.
        let key = rest.split(" at line ").next().unwrap_or(rest).to_string();
        return CryptoError::DuplicateKey { key };
    }
    CryptoError::Json(e)
}

const DUP_KEY_PREFIX: &str = "duplicate JSON object key: ";

/// A JSON AST that rejects duplicate object keys while deserializing. It mirrors
/// `serde_json::Value` and re-serializes identically, but a repeated key inside
/// any object aborts deserialization with [`CryptoError::DuplicateKey`].
///
/// Objects are stored as an ordered `Vec` of pairs (not `serde_json::Map`, whose
/// value type is fixed to `Value`); the RFC 8785 canonicalizer re-sorts keys
/// regardless, so insertion order here is irrelevant to the output.
#[derive(Debug)]
enum CheckedJson {
    Null,
    Bool(bool),
    Number(serde_json::Number),
    String(String),
    Array(Vec<CheckedJson>),
    Object(Vec<(String, CheckedJson)>),
}

impl Serialize for CheckedJson {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            CheckedJson::Null => serializer.serialize_unit(),
            CheckedJson::Bool(b) => serializer.serialize_bool(*b),
            CheckedJson::Number(n) => n.serialize(serializer),
            CheckedJson::String(s) => serializer.serialize_str(s),
            CheckedJson::Array(a) => a.serialize(serializer),
            CheckedJson::Object(pairs) => {
                let mut map = serializer.serialize_map(Some(pairs.len()))?;
                for (k, v) in pairs {
                    map.serialize_entry(k, v)?;
                }
                map.end()
            }
        }
    }
}

impl<'de> Deserialize<'de> for CheckedJson {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(CheckedJsonVisitor)
    }
}

struct CheckedJsonVisitor;

impl<'de> Visitor<'de> for CheckedJsonVisitor {
    type Value = CheckedJson;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("any valid JSON value with unique object keys")
    }

    fn visit_bool<E>(self, v: bool) -> Result<Self::Value, E> {
        Ok(CheckedJson::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
        Ok(CheckedJson::Number(v.into()))
    }

    fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
        Ok(CheckedJson::Number(v.into()))
    }

    fn visit_f64<E>(self, v: f64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        serde_json::Number::from_f64(v)
            .map(CheckedJson::Number)
            .ok_or_else(|| de::Error::custom("non-finite float is not valid JSON"))
    }

    fn visit_str<E>(self, v: &str) -> Result<Self::Value, E> {
        Ok(CheckedJson::String(v.to_owned()))
    }

    fn visit_string<E>(self, v: String) -> Result<Self::Value, E> {
        Ok(CheckedJson::String(v))
    }

    fn visit_none<E>(self) -> Result<Self::Value, E> {
        Ok(CheckedJson::Null)
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(CheckedJson::Null)
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut out = Vec::new();
        while let Some(elem) = seq.next_element()? {
            out.push(elem);
        }
        Ok(CheckedJson::Array(out))
    }

    fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut pairs: Vec<(String, CheckedJson)> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        while let Some((k, v)) = map.next_entry::<String, CheckedJson>()? {
            if !seen.insert(k.clone()) {
                return Err(de::Error::custom(format!("{DUP_KEY_PREFIX}{k}")));
            }
            pairs.push((k, v));
        }
        Ok(CheckedJson::Object(pairs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_duplicate_key_at_top_level() {
        let err = jcs_canonicalize(r#"{"a":1,"a":2}"#).unwrap_err();
        match err {
            CryptoError::DuplicateKey { key } => assert_eq!(key, "a"),
            other => panic!("expected DuplicateKey, got {other:?}"),
        }
    }

    #[test]
    fn rejects_duplicate_key_when_nested() {
        let err = jcs_canonicalize(r#"{"outer":{"k":1,"k":2}}"#).unwrap_err();
        assert!(matches!(err, CryptoError::DuplicateKey { .. }));
    }

    #[test]
    fn rejects_duplicate_key_inside_array() {
        let err = jcs_canonicalize(r#"[{"x":1},{"y":1,"y":2}]"#).unwrap_err();
        assert!(matches!(err, CryptoError::DuplicateKey { .. }));
    }

    #[test]
    fn accepts_unique_keys_and_sorts_them() {
        // RFC 8785 sorts keys; duplicate-free input passes and is reordered.
        let out = String::from_utf8(jcs_canonicalize(r#"{"b":1,"a":2}"#).unwrap()).unwrap();
        assert_eq!(out, r#"{"a":2,"b":1}"#);
    }

    #[test]
    fn rejects_malformed_json() {
        assert!(matches!(
            jcs_canonicalize("{not json").unwrap_err(),
            CryptoError::Json(_)
        ));
    }

    #[test]
    fn rejects_trailing_garbage_after_value() {
        // de.end() guards against a second value smuggled after the first.
        assert!(jcs_canonicalize(r#"{"a":1} trailing"#).is_err());
    }
}
