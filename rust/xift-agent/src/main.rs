//! `xift-agent` — the runnable XIFT agent container (ADR-RUST-WORKSPACE-001
//! §2.3). One config-driven binary runs as agent A or agent B; it serves the
//! channel endpoints and drives the outbound Flow A legs via CLI subcommands
//! (`publish | discover | handshake | fetch | revoke | status`).
//!
//! Scaffold — the server wiring, CLI, and the Flow A integration harness (the
//! consent → lineage → kill-switch run) are authored in story 09.

fn main() {
    eprintln!(
        "xift-agent {}: scaffold — Flow A wiring lands in story 09 \
         (subcommands: publish|discover|handshake|fetch|revoke|status)",
        env!("CARGO_PKG_VERSION")
    );
}
