//! Host integration boundary for XIFT (ADR-RUST-WORKSPACE-001 §2.2).
//!
//! Defines the traits a host implements so the protocol stays independent of
//! any identity stack, key manager, or clock. Scaffold — the trait surfaces
//! (`IdentityProvider`, `DIDResolver`, `HandshakeMethod`, `KeyProvider`,
//! `TrustScoreProvider`, `Clock`, …) are authored in story 03.

#![forbid(unsafe_code)]
