//! Channel 3 — Status Verification (BSL Pull) (ADR-RUST-WORKSPACE-001 §2.2,
//! added by the 2026-06-18 re-scope).
//!
//! Holder serves a signed, minimal in-memory Bitstring Status List and can flip
//! an index (revoke); the consumer pulls with fail-closed semantics and a
//! short-TTL cache, binding the envelope's `revocation` extension
//! (`status_list_url` / `status_list_index` / `status_list_hash`) before any
//! reuse. Scaffold — authored in story 11 (security-bearing: REV.01).

#![forbid(unsafe_code)]
