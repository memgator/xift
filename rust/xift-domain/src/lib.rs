//! Pure XIFT domain types for the Flow A vertical slice.
//!
//! These mirror the frozen wire contracts in `../contracts/schemas`
//! (`memory-object.json`, `capability-advertisement.schema.json`, and the
//! `governance` / `provenance` / `revocation` extension schemas) and the
//! normative core spec §3 (`KnowledgeObject`, predecessor `MemoryObject`).
//!
//! Scope (ADR-RUST-WORKSPACE-001 §2.2, amended 2026-06-18): types only — no IO,
//! no crypto, no validation beyond what the type system expresses. Consistency
//! rules (e.g. the `extensions` array matching the populated blocks, the
//! revocation-requires-governance combination rule, the `payload_inline` xor
//! `content_ref` choice) are enforced at the protocol layer, not here. The
//! `encryption`, `quality`, and `ontology` extensions are out of Flow-A scope
//! and intentionally untyped; unknown top-level fields are tolerated on the
//! envelope so a peer carrying them still deserializes.
//!
//! Wire field names are frozen and appear verbatim: `memory_scope`,
//! `payload_inline`, `payload_hash`, `content_ref`, `content_type`,
//! `envelope_id`.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Newtypes — light type safety over the frozen string formats.
// ---------------------------------------------------------------------------

/// A DID string, e.g. `did:web:example.com:agent-a` (core §8.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentDid(pub String);

/// A Crockford ULID (26 chars) identifying an envelope (core §3.3.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EnvelopeId(pub String);

/// Prefixed lowercase-hex SHA-256 digest: `sha256:<64 hex>` (core §3.3.3).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Sha256Hash(pub String);

/// RFC 3339 / ISO 8601 UTC timestamp, millisecond precision (core §3.3.1).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Timestamp(pub String);

// ---------------------------------------------------------------------------
// Enumerations — closed value sets from the schemas.
// ---------------------------------------------------------------------------

/// Opt-in extension names (envelope `extensions` array; core §3.3.1, §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtensionName {
    Governance,
    Provenance,
    Encryption,
    Revocation,
    Quality,
    Ontology,
}

/// Operational status of the artifact (core §3.3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Proposed,
    Shipped,
    Blocked,
    Failed,
}

/// Non-binding processing hint for the receiver (core §3.3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NextAction {
    Store,
    Promote,
    Distill,
    Discard,
}

/// CoALA stratum the knowledge targets (core §3.3.2). Frozen wire values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MemoryScope {
    Working,
    Episodic,
    Semantic,
    Procedural,
}

/// Sensitivity classification, ordered ordinal `public` < … < `restricted`
/// (governance extension §3; capability `accepts_classifications`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Classification {
    Public,
    Internal,
    Confidential,
    Sensitive,
    Restricted,
}

/// PII classification (governance extension §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PiiClassification {
    PersonalIdentifiable,
    Pseudonymized,
    Anonymized,
    NonPersonal,
}

/// Purpose of use (governance extension §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PurposeOfUse {
    ServiceDelivery,
    Operations,
    Research,
    Audit,
    Training,
    Debugging,
    Marketing,
}

/// Lineage-handling policy (governance extension §3.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LineagePolicy {
    Lax,
    Strict,
}

/// How a derived artifact was produced (provenance extension §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DerivationType {
    Redaction,
    Transformation,
    Distillation,
    Augmentation,
    Synthesis,
    Extraction,
}

// ---------------------------------------------------------------------------
// Core-extension blocks (Flow A): governance, provenance, revocation.
// ---------------------------------------------------------------------------

/// `governance` extension — consent, classification, purpose-of-use
/// (extension-governance §2–§3). Required fields per the schema; the richer
/// `native_labels` / `policy_tags` surface is omitted from the slice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GovernanceExt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_did: Option<AgentDid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_role: Option<String>,
    pub classification: Classification,
    pub pii_classification: PiiClassification,
    pub purpose_of_use: PurposeOfUse,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent_vc_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent_vc_hash: Option<Sha256Hash>,
    /// Consent expiry; an envelope reused past this instant fails the gate.
    pub consent_until: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage_policy: Option<LineagePolicy>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub policy_tags: Vec<String>,
}

/// `provenance` extension — derivation lineage (extension-provenance §2–§3).
/// `anonymization_evidence` is conditionally required only on a redaction that
/// transitions PII to `anonymized`; out of Flow-A scope, so omitted here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProvenanceExt {
    /// Parent envelope IDs; empty = leaf artifact. Bounded by lineage_chain_max
    /// (10, core §10) at the protocol layer.
    pub parent_ids: Vec<EnvelopeId>,
    pub derivation_type: DerivationType,
    pub stratum_in: MemoryScope,
    pub stratum_out: MemoryScope,
    pub derivation_agent_did: AgentDid,
    pub derivation_timestamp: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derivation_method_hash: Option<Sha256Hash>,
}

/// `revocation` extension — W3C Bitstring Status List binding
/// (extension-revocation §2–§3). Requires `governance` to be present
/// (combination rule, enforced at the protocol layer).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevocationExt {
    pub status_list_url: String,
    pub status_list_index: u64,
    pub status_list_hash: Sha256Hash,
    /// Per-artifact staleness cap; may only tighten the 300 s default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_staleness_seconds: Option<u32>,
}

// ---------------------------------------------------------------------------
// The canonical envelope.
// ---------------------------------------------------------------------------

/// The canonical XIFT envelope (`KnowledgeObject`; predecessor `MemoryObject`).
///
/// Flat JSON, canonicalized per RFC 8785 (JCS) and signed with Ed25519 over the
/// object minus `canonical_signature`. Mandatory Identity / Operational /
/// Content / Security blocks are top-level fields; each populated extension is a
/// top-level object keyed by its name. Wire field names are frozen.
///
/// Unknown top-level fields are tolerated (no `deny_unknown_fields`) so an
/// envelope carrying out-of-scope extensions (`encryption` / `quality` /
/// `ontology`) still deserializes; the protocol layer checks `extensions`
/// consistency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnowledgeObject {
    // -- Identity block (core §3.3.1) --
    pub envelope_id: EnvelopeId,
    /// XIFT version; always `"1.0"` in v1.
    pub protocol_version: String,
    pub extensions: Vec<ExtensionName>,
    pub agent_did: AgentDid,
    pub recipient_did: AgentDid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<EnvelopeId>,
    pub created_at: Timestamp,

    // -- Operational block (core §3.3.2) --
    pub status: Status,
    pub next_action: NextAction,
    pub memory_scope: MemoryScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,

    // -- Content block (core §3.3.3) — payload_inline xor content_ref --
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_inline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_hash: Option<Sha256Hash>,
    pub content_type: String,

    // -- Security block (core §3.3.4) --
    pub signing_key_id: String,
    /// Base64url Ed25519 signature over JCS(envelope minus this field).
    pub canonical_signature: String,

    // -- Core-extension blocks (present iff named in `extensions`) --
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governance: Option<GovernanceExt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<ProvenanceExt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revocation: Option<RevocationExt>,
}

// ---------------------------------------------------------------------------
// Capability advertisement (Channel 1) — baseline + Flow-A fields.
// ---------------------------------------------------------------------------

/// Per-channel endpoint URLs (capability §3). Flow A uses discovery, handoff,
/// and status; the Channel 4/5/6/7 endpoints are out of scope and omitted.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Endpoints {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xift_discovery_v1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xift_handoff_v1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xift_status_v1: Option<String>,
}

/// Receiver-side baseline constraints exposed at discovery (capability §4.4).
/// Hints, not contracts; the receiver policy engine remains authoritative.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GovernanceConstraints {
    /// XIFT trust score in `[0, 1000]`, baseline 500 (core §10).
    pub min_trust_score_accepted: u16,
    pub accepts_classifications: Vec<Classification>,
    pub accepts_pii_classifications: Vec<PiiClassification>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub accepts_memory_scopes: Vec<MemoryScope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_signed_consent_vc: Option<bool>,
}

/// Handshake entry point (capability §3, §7).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdentityHandshake {
    /// Supported handshake method ids, e.g. `mock-handshake-v1` (ADR §2.4).
    pub supported_methods: Vec<String>,
    pub endpoint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_token_ttl_seconds: Option<u32>,
}

/// Signed capability advertisement served on Channel 1 (capability §3–§4).
/// Baseline fields plus the Flow-A subset; the optional Channel 5–7 capability
/// blocks, capability vectors, and billing hints are out of slice scope.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityAdvertisement {
    pub did: AgentDid,
    pub name: String,
    /// Monotonic advertisement version; increments on republication.
    pub version: u64,
    pub protocol_version: String,
    pub endpoints: Endpoints,
    pub supported_extensions: Vec<ExtensionName>,
    pub supported_did_methods: Vec<String>,
    pub governance_constraints: GovernanceConstraints,
    pub identity_handshake: IdentityHandshake,
    pub advertised_at: Timestamp,
    pub expires_at: Timestamp,
    /// Base64url Ed25519 signature over JCS(advertisement minus this field).
    pub capability_signature: String,
    pub signing_key_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_envelope() -> KnowledgeObject {
        KnowledgeObject {
            envelope_id: EnvelopeId("01HZX0000000000000000000AB".into()),
            protocol_version: "1.0".into(),
            extensions: vec![
                ExtensionName::Governance,
                ExtensionName::Provenance,
                ExtensionName::Revocation,
            ],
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
            canonical_signature: "c2lnbmF0dXJl".into(),
            governance: Some(GovernanceExt {
                owner_did: Some(AgentDid("did:web:holder.example".into())),
                agent_role: None,
                classification: Classification::Restricted,
                pii_classification: PiiClassification::Pseudonymized,
                purpose_of_use: PurposeOfUse::ServiceDelivery,
                consent_vc_ref: None,
                consent_vc_hash: None,
                consent_until: Timestamp("2026-06-19T12:00:00.000Z".into()),
                lineage_policy: Some(LineagePolicy::Strict),
                policy_tags: vec![],
            }),
            provenance: Some(ProvenanceExt {
                parent_ids: vec![],
                derivation_type: DerivationType::Distillation,
                stratum_in: MemoryScope::Episodic,
                stratum_out: MemoryScope::Semantic,
                derivation_agent_did: AgentDid("did:web:holder.example".into()),
                derivation_timestamp: Timestamp("2026-06-18T11:00:00.000Z".into()),
                derivation_method_hash: None,
            }),
            revocation: Some(RevocationExt {
                status_list_url: "https://holder.example/xift/v1/status/1".into(),
                status_list_index: 42,
                status_list_hash: Sha256Hash(format!("sha256:{}", "0".repeat(64))),
                max_staleness_seconds: Some(60),
            }),
        }
    }

    #[test]
    fn envelope_round_trips_through_json() {
        let env = sample_envelope();
        let json = serde_json::to_string(&env).expect("serialize");
        let back: KnowledgeObject = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(env, back);
    }

    #[test]
    fn extension_names_serialize_as_lowercase_wire_tokens() {
        let json = serde_json::to_string(&ExtensionName::Governance).unwrap();
        assert_eq!(json, "\"governance\"");
    }

    #[test]
    fn pii_classification_uses_kebab_case_wire_tokens() {
        let json = serde_json::to_string(&PiiClassification::PersonalIdentifiable).unwrap();
        assert_eq!(json, "\"personal-identifiable\"");
    }

    #[test]
    fn frozen_wire_field_names_are_present_verbatim() {
        let json = serde_json::to_value(sample_envelope()).unwrap();
        for key in [
            "envelope_id",
            "memory_scope",
            "payload_inline",
            "content_type",
            "canonical_signature",
        ] {
            assert!(json.get(key).is_some(), "missing frozen field {key}");
        }
    }

    #[test]
    fn classification_orders_public_below_restricted() {
        assert!(Classification::Public < Classification::Restricted);
        assert!(Classification::Confidential < Classification::Sensitive);
    }

    #[test]
    fn unknown_extension_block_is_tolerated_on_envelope() {
        // An envelope carrying an out-of-scope `quality` block must still parse.
        let mut json = serde_json::to_value(sample_envelope()).unwrap();
        json["quality"] = serde_json::json!({ "confidence": 0.9 });
        let parsed: Result<KnowledgeObject, _> = serde_json::from_value(json);
        assert!(parsed.is_ok(), "unknown extension block should be ignored");
    }
}
