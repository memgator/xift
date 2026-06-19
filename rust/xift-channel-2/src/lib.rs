//! Channel 2 — Envelope Handoff, inline payloads only for this slice
//! (ADR-RUST-WORKSPACE-001 §2.2, amended 2026-06-18).
//!
//! Receive pipeline: session-token check → signature + payload_hash
//! verification (via `xift-crypto`) → core-extension recognition (governance
//! classification/consent gate; provenance lineage recorded on accept) →
//! accept/reject with a signed receipt. Scaffold — authored in story 08
//! (security-bearing: GOV.01, PRO.01).

#![forbid(unsafe_code)]
