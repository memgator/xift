//! Mock identity host-trait implementations for the Flow A slice
//! (ADR-RUST-WORKSPACE-001 §2.4). The handshake method id is `mock-handshake-v1`
//! (the `xift`→`mock` substitution makes every mock self-announcing on the
//! wire). Scaffold — implementations are authored in story 03; the AGT/IATP
//! adapter is deferred to a post-mission probe.

#![forbid(unsafe_code)]
