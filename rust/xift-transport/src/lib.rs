//! XIFT HTTP transport (ADR-RUST-WORKSPACE-001 §2.2, §2.7).
//!
//! axum (server) + reqwest async (client) and the middleware stack, reduced to
//! the Channels 1/2/3 surface of the Flow A slice. Scaffold — authored in
//! story 05.

#![forbid(unsafe_code)]
