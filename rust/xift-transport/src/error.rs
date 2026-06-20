//! Transport error model: the XIFT error categories the *transport layer itself*
//! emits, and their mapping to HTTP status.
//!
//! This crate does not depend on the error-taxonomy crate (there is none in the
//! slice) — exactly as `xift-crypto` reports cryptographic failures without it.
//! The taxonomy registry (`../xift/spec/xift-error-taxonomy.md`) is the source of
//! truth; this module mints no new code or category, it only restates the rows the
//! transport middleware is the *emitter* for and routes them to a status. Channel
//! handlers own their own taxonomy rows and map them through [`status_for_code`].
//!
//! The wire object is the flat error structure of core §12.2 (a one-level
//! `context` map, scalar fields). Only the fields the transport layer populates
//! are modeled here; channel crates build the richer object (remediation paths,
//! signing per ADR-XIFT-ERROR-SIGNING-001) above the transport surface.

use std::fmt;

use http::StatusCode;
use serde::Serialize;

/// XIFT error layer (core §12.1). The transport middleware only ever emits
/// `protocol`-layer conditions; the other layers exist for completeness of the
/// wire object so a channel handler can reuse [`ErrorBody`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Layer {
    Protocol,
    Policy,
    Model,
    Custom,
}

/// Error severity (core §12.1) — orthogonal to the numeric code. The transport
/// middleware emits `error`-severity rejections only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

/// The transport-emitted XIFT error conditions.
///
/// Each variant is exactly one row of the error taxonomy for which the transport
/// middleware (not a channel handler) is the registered emitter. The variants are
/// explicit and exhaustive: this crate is on the protocol path, so each failure
/// mode is a named case rather than a stringly-typed error (team convention:
/// clarity over cleverness, no panics on the protocol path).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TransportError {
    /// `103 protocol:rate:rate_limit_exceeded` — per-DID per-endpoint window
    /// exceeded `rate_limit_envelopes_per_minute_per_did`
    /// (core §10; emitter `RateLimitLayer`). Carries the `retry_after_seconds`
    /// the sender MUST honor (core §11.1 "Rate Limit Response"). HTTP 429.
    RateLimitExceeded {
        /// Seconds the sender should wait before retrying (also the `Retry-After`
        /// header value). Sourced from the rate-limit window, never invented.
        retry_after_seconds: u32,
    },

    /// `108 protocol:size:envelope_size_exceeded` — the request body exceeds the
    /// configured cap derived from `envelope_total_size_max`
    /// (core §10). HTTP 413. Not retryable as-is.
    BodySizeExceeded {
        /// The cap that was breached, in bytes (for the diagnostic context).
        limit_bytes: u64,
    },

    /// `107 protocol:transport:transport_timeout` — the request did not complete
    /// within the transport budget (`handshake_latency_hard_cap_ms`,
    /// channels-general C1.04). Retryable. HTTP 504.
    TransportTimeout {
        /// Suggested back-off before retry, in seconds.
        retry_after_seconds: u32,
    },

    /// `101 protocol:identity:missing_session_token` — an authenticated endpoint
    /// received no `Authorization: Bearer <session-token>` header, or the header
    /// was malformed (channels-general §1.4). HTTP 401. Not retryable as-is.
    MissingSessionToken,
}

impl TransportError {
    /// The taxonomy `category` string (`layer:domain:sub_category`, core §12.5).
    /// The source of domain truth; the numeric [`code`](Self::code) is only the
    /// routing axis.
    pub fn category(&self) -> &'static str {
        match self {
            TransportError::RateLimitExceeded { .. } => "protocol:rate:rate_limit_exceeded",
            TransportError::BodySizeExceeded { .. } => "protocol:size:envelope_size_exceeded",
            TransportError::TransportTimeout { .. } => "protocol:transport:transport_timeout",
            TransportError::MissingSessionToken => "protocol:identity:missing_session_token",
        }
    }

    /// The canonical numeric routing code (core §12.1). Never carries domain
    /// meaning — the [`category`](Self::category) does.
    pub fn code(&self) -> u16 {
        match self {
            TransportError::RateLimitExceeded { .. } => 103,
            TransportError::BodySizeExceeded { .. } => 108,
            TransportError::TransportTimeout { .. } => 107,
            TransportError::MissingSessionToken => 101,
        }
    }

    /// Whether retrying the same request as-is could succeed (core §12.2).
    pub fn retryable(&self) -> bool {
        match self {
            TransportError::RateLimitExceeded { .. } | TransportError::TransportTimeout { .. } => {
                true
            }
            TransportError::BodySizeExceeded { .. } | TransportError::MissingSessionToken => false,
        }
    }

    /// Suggested back-off, present only when [`retryable`](Self::retryable)
    /// (core §12.2; always set on 429s and on `transport_timeout`,
    /// `xift-error-taxonomy.md` §"retry_after_seconds").
    pub fn retry_after_seconds(&self) -> Option<u32> {
        match self {
            TransportError::RateLimitExceeded {
                retry_after_seconds,
            }
            | TransportError::TransportTimeout {
                retry_after_seconds,
            } => Some(*retry_after_seconds),
            TransportError::BodySizeExceeded { .. } | TransportError::MissingSessionToken => None,
        }
    }

    /// The HTTP status this condition maps to.
    pub fn http_status(&self) -> StatusCode {
        match self {
            // 429 + Retry-After is mandated by core §11.1 for back-pressure.
            TransportError::RateLimitExceeded { .. } => StatusCode::TOO_MANY_REQUESTS,
            TransportError::BodySizeExceeded { .. } => StatusCode::PAYLOAD_TOO_LARGE,
            TransportError::TransportTimeout { .. } => StatusCode::GATEWAY_TIMEOUT,
            TransportError::MissingSessionToken => StatusCode::UNAUTHORIZED,
        }
    }

    /// A short, PII-free machine message (core §12.2 — `machine_message` is always
    /// present and carries no PII).
    fn machine_message(&self) -> String {
        match self {
            TransportError::RateLimitExceeded {
                retry_after_seconds,
            } => format!(
                "rate_limit_envelopes_per_minute_per_did exceeded; retry after {retry_after_seconds}s"
            ),
            TransportError::BodySizeExceeded { limit_bytes } => {
                format!("request body exceeds envelope_total_size_max ({limit_bytes} bytes)")
            }
            TransportError::TransportTimeout {
                retry_after_seconds,
            } => format!("transport request did not complete within budget; retry after {retry_after_seconds}s"),
            TransportError::MissingSessionToken => {
                "missing or malformed Authorization: Bearer session token".to_string()
            }
        }
    }

    /// Render this condition as the flat wire error object (core §12.2 subset).
    pub fn to_body(&self) -> ErrorBody {
        ErrorBody {
            code: self.code(),
            layer: Layer::Protocol,
            severity: Severity::Error,
            category: self.category().to_string(),
            machine_message: self.machine_message(),
            retryable: self.retryable(),
            retry_after_seconds: self.retry_after_seconds(),
        }
    }
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} ({}): {}",
            self.category(),
            self.code(),
            self.machine_message()
        )
    }
}

impl std::error::Error for TransportError {}

/// The flat XIFT error object (core §12.2), restricted to the scalar fields the
/// transport layer populates. One nesting level only; signed in full by the
/// channel layer per ADR-XIFT-ERROR-SIGNING-001 (the transport layer does not
/// sign — it owns no key material; signing belongs above `xift-crypto`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ErrorBody {
    pub code: u16,
    pub layer: Layer,
    pub severity: Severity,
    pub category: String,
    pub machine_message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_seconds: Option<u32>,
}

/// Map a canonical numeric routing code (core §12.1) to the HTTP status a channel
/// handler should respond with.
///
/// The transport layer emits only the four conditions in [`TransportError`]; this
/// table is the conservative default a *channel* handler reuses when it rejects
/// with a taxonomy code whose specific HTTP status the spec does not pin. It
/// derives from the generic operational family of each code, not from any single
/// row, so adding a new category that reuses an existing code needs no change
/// here. Where a spec pins a more specific status for a particular condition
/// (e.g. core §11.1 fixes 429 for `rate_limit_exceeded`), that pinned status
/// wins and is encoded in [`TransportError::http_status`].
pub fn status_for_code(code: u16) -> StatusCode {
    match code {
        // -- protocol layer (100–199, core §12.1) --
        101 => StatusCode::UNAUTHORIZED,          // auth_failed
        102 => StatusCode::BAD_REQUEST,           // invalid_argument
        103 => StatusCode::TOO_MANY_REQUESTS,     // rate_limit_exceeded
        104 => StatusCode::NOT_FOUND,             // not_found
        105 => StatusCode::CONFLICT,              // failed_precondition
        106 => StatusCode::SERVICE_UNAVAILABLE,   // unavailable
        107 => StatusCode::GATEWAY_TIMEOUT,       // deadline_exceeded
        108 => StatusCode::PAYLOAD_TOO_LARGE,     // resource_exhausted
        109 => StatusCode::CONFLICT,              // aborted
        110 => StatusCode::INTERNAL_SERVER_ERROR, // internal
        111 => StatusCode::NOT_IMPLEMENTED,       // unimplemented
        112 => StatusCode::BAD_REQUEST,           // version_unsupported
        // -- policy layer (200–299, core §12.1): a denial, not a server fault --
        201 => StatusCode::FORBIDDEN,        // unauthorized
        202 => StatusCode::PAYMENT_REQUIRED, // limit_exhausted (incl. financial)
        203 => StatusCode::FORBIDDEN,        // precondition_failed
        204 => StatusCode::FORBIDDEN,        // data_protection_violation
        205 => StatusCode::FORBIDDEN,        // scope_not_accepted
        206 => StatusCode::FORBIDDEN,        // trust_below_threshold
        207 => StatusCode::FORBIDDEN,        // consent_invalid
        // model (300–399) / custom (900–999): no transport-routable default;
        // these are resolved above the wire (core §12.3), so a server-side
        // emission is an internal condition.
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limit_is_429_with_retry_after() {
        let e = TransportError::RateLimitExceeded {
            retry_after_seconds: 30,
        };
        assert_eq!(e.http_status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(e.code(), 103);
        assert_eq!(e.category(), "protocol:rate:rate_limit_exceeded");
        assert!(e.retryable());
        assert_eq!(e.retry_after_seconds(), Some(30));
    }

    #[test]
    fn body_size_is_413_not_retryable() {
        let e = TransportError::BodySizeExceeded {
            limit_bytes: 98_304,
        };
        assert_eq!(e.http_status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(e.code(), 108);
        assert!(!e.retryable());
        assert_eq!(e.retry_after_seconds(), None);
    }

    #[test]
    fn missing_token_is_401() {
        let e = TransportError::MissingSessionToken;
        assert_eq!(e.http_status(), StatusCode::UNAUTHORIZED);
        assert_eq!(e.code(), 101);
        assert!(!e.retryable());
    }

    #[test]
    fn timeout_is_504_retryable() {
        let e = TransportError::TransportTimeout {
            retry_after_seconds: 5,
        };
        assert_eq!(e.http_status(), StatusCode::GATEWAY_TIMEOUT);
        assert_eq!(e.code(), 107);
        assert!(e.retryable());
    }

    #[test]
    fn body_omits_retry_after_when_absent() {
        let body = TransportError::MissingSessionToken.to_body();
        let json = serde_json::to_value(&body).unwrap();
        assert!(json.get("retry_after_seconds").is_none());
        assert_eq!(json["code"], 101);
        assert_eq!(json["layer"], "protocol");
        assert_eq!(json["severity"], "error");
    }

    #[test]
    fn body_includes_retry_after_when_present() {
        let body = TransportError::RateLimitExceeded {
            retry_after_seconds: 30,
        }
        .to_body();
        let json = serde_json::to_value(&body).unwrap();
        assert_eq!(json["retry_after_seconds"], 30);
        assert_eq!(json["retryable"], true);
    }

    #[test]
    fn code_table_routes_protocol_and_policy_families() {
        assert_eq!(status_for_code(103), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(status_for_code(104), StatusCode::NOT_FOUND);
        assert_eq!(status_for_code(106), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(status_for_code(108), StatusCode::PAYLOAD_TOO_LARGE);
        // a policy denial is a 4xx client condition, never a 5xx server fault
        assert_eq!(status_for_code(206), StatusCode::FORBIDDEN);
        // model/custom codes have no wire default
        assert_eq!(status_for_code(303), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
