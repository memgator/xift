//! XIFT HTTP transport (ADR-RUST-WORKSPACE-001 §2.2, §2.7; amended 2026-06-18).
//!
//! Conventional async HTTP plumbing for the Flow A slice: an axum 0.8 server
//! surface, a reqwest async client surface, and the shared middleware
//! (bearer session-token extraction, per-DID rate limiting, request-size caps,
//! request timeouts, and the XIFT error model → HTTP status mapping) the
//! Channels 1/2/3 handlers run behind.
//!
//! # What lives here vs. above
//!
//! This crate carries **no channel logic**: the channel crates own their routes
//! and handlers and compose them over this surface. The transport layer proves a
//! request is authenticated at the edge (a well-formed bearer token is present),
//! within the size budget, and within the rate budget — it does not validate the
//! token, the envelope, or any governance/provenance/revocation rule.
//!
//! # Dependency direction (ADR §2.2 / proposal §8.3)
//!
//! `xift-transport` depends only on [`xift_domain`] and the external HTTP/async
//! stack. It does **not** depend on `xift-crypto`, `xift-host-traits`, or any
//! channel crate. It signs nothing (it owns no key material — signing belongs
//! above `xift-crypto`).
//!
//! # Error model
//!
//! The transport middleware emits only the taxonomy rows for which it is the
//! registered emitter (rate limit, size, timeout, missing session token); it
//! mints no new code or category. The authoritative registry is
//! `../xift/spec/xift-error-taxonomy.md`. [`status_for_code`] gives a channel
//! handler the conservative HTTP status for any taxonomy code whose status the
//! spec does not pin (per ADR-XIFT-ERROR-MODEL-001).
//!
//! # Budgets
//!
//! Every timeout, size cap, and rate value is sourced **by name** from the
//! public normative parameter table (core §10) and the Channel 1 handshake
//! budget (channels-general, C1.04) (see [`budgets`]); none are invented.

#![forbid(unsafe_code)]

pub mod budgets;
mod client;
mod error;
mod middleware;
mod server;

pub use client::{SendError, XiftClient};
pub use error::{status_for_code, ErrorBody, Layer, Severity, TransportError};
pub use middleware::{RateLimiter, SessionToken};
pub use server::{with_transport_layers, BoundServer, TransportConfig};
