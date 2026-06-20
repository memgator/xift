//! Transport budget defaults, sourced **by name** from the public normative
//! parameter table (core §10 "Normative Parameters") and the Channel 1 handshake
//! budget (channels-general, C1.04). These are the documented defaults an
//! implementation MUST honor when no deviation is recorded; the middleware
//! references them rather than inventing numbers (team rule: cite the budget,
//! never hardcode an unsourced value). A deployment overrides them via
//! [`TransportConfig`](crate::TransportConfig); it does not edit this module.

/// `envelope_total_size_max` (core §10) — derived sum of `transport_header_size_max`
/// (8 KB) + `policy_block_size_max` (16 KB) + `payload_inline_size_max` (64 KB)
/// = 96 KB. The request-body cap the size layer enforces for inline-payload
/// channels. `MAY (documented)`.
pub const ENVELOPE_TOTAL_SIZE_MAX_BYTES: u64 = 96 * 1024;

/// `rate_limit_envelopes_per_minute_per_did` (core §10) — sustained per-DID,
/// per-endpoint window. `MAY (documented)`.
pub const RATE_LIMIT_ENVELOPES_PER_MINUTE_PER_DID: u32 = 60;

/// `rate_limit_burst_per_did` (core §10) — burst allowance above the sustained rate.
/// `MAY (documented)`.
pub const RATE_LIMIT_BURST_PER_DID: u32 = 10;

/// `handshake_latency_hard_cap_ms` (channels-general, C1.04) — the hard cap
/// (`MUST`) the slice uses as the default outbound/inbound request timeout. The
/// 200 ms p99 *target* is an SLO, not a cutoff; the 500 ms hard cap is the value
/// past which a request is a transport timeout.
pub const REQUEST_TIMEOUT_MS: u64 = 500;

/// `retry_after` floor advertised on a 429 rate-limit rejection, in seconds.
/// The window is one minute (`rate_limit_envelopes_per_minute_per_did`), so a
/// full-window back-off is the conservative default; core §11.1's worked example
/// uses 30 s, which we adopt as the suggested wait.
pub const RATE_LIMIT_RETRY_AFTER_SECONDS: u32 = 30;
