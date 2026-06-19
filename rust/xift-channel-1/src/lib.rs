//! Channel 1 — Discovery & Handshake (ADR-RUST-WORKSPACE-001 §2.2).
//!
//! Capability advertisement (served + verified) and the identity handshake.
//! State transitions stay in pure, transport-free functions; the handshake uses
//! the typestate encoding `Connection<Unauthenticated>` →
//! `Connection<Authenticated>` (ADR §2.8). Scaffold — authored in story 06.

#![forbid(unsafe_code)]
