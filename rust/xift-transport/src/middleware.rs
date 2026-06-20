//! Server-side middleware: bearer session-token extraction, the
//! [`TransportError`] → HTTP-response mapping, and a per-DID rate limiter
//! (channels-general §1.4, §1.6; core §11). Request-size caps and request
//! timeouts are applied as `tower-http` layers wired in [`crate::server`].
//!
//! Keep handlers thin: these primitives reject at the edge so a channel handler
//! only runs once the request is authenticated, within budget, and within rate.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use axum::Json;
use http::{header, HeaderValue};

use crate::budgets;
use crate::error::TransportError;

/// Render a [`TransportError`] as an axum response: its mapped HTTP status, the
/// flat JSON error body (core §12.2), and — on a retryable back-pressure
/// condition — the `Retry-After` header core §11.1 mandates.
impl IntoResponse for TransportError {
    fn into_response(self) -> Response {
        let status = self.http_status();
        let retry_after = self.retry_after_seconds();
        let mut response = (status, Json(self.to_body())).into_response();
        if let Some(seconds) = retry_after {
            // `Retry-After` MUST accompany a 429 (core §11.1) and SHOULD accompany
            // a `transport_timeout` (xift-error-taxonomy.md). A small integer
            // always renders to a valid header value.
            if let Ok(value) = HeaderValue::from_str(&seconds.to_string()) {
                response.headers_mut().insert(header::RETRY_AFTER, value);
            }
        }
        response
    }
}

/// An extracted, non-empty session token from the `Authorization: Bearer <token>`
/// header (channels-general §1.4). The transport layer only proves the header is
/// present and well-formed; validating the token (signature, TTL, DID binding) is
/// the channel/identity layer's job above this surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionToken(pub String);

impl<S> FromRequestParts<S> for SessionToken
where
    S: Send + Sync,
{
    type Rejection = TransportError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .and_then(|h| h.strip_prefix("Bearer "))
            .map(str::trim)
            .filter(|t| !t.is_empty());

        match token {
            Some(t) => Ok(SessionToken(t.to_string())),
            None => Err(TransportError::MissingSessionToken),
        }
    }
}

/// A fixed-window per-key rate limiter (core §11; channels-general §1.6).
///
/// Keyed by a caller-chosen identity string (the sender DID per the budget
/// `rate_limit_envelopes_per_minute_per_did`). The window and burst come from
/// [`budgets`]; the limiter never invents a number. In-memory and process-local —
/// sufficient for the slice's single-process agents and the in-process harness;
/// a distributed limiter is out of scope (no Custodian in Flow A).
///
/// Fixed-window with a burst allowance: up to `sustained + burst` requests are
/// admitted per window, after which [`check`](Self::check) returns the
/// [`TransportError::RateLimitExceeded`] carrying `retry_after_seconds`.
#[derive(Debug)]
pub struct RateLimiter {
    window: Duration,
    max_per_window: u32,
    retry_after_seconds: u32,
    state: Mutex<HashMap<String, Bucket>>,
}

#[derive(Debug)]
struct Bucket {
    window_start: Instant,
    count: u32,
}

impl RateLimiter {
    /// A limiter using the slice defaults: `rate_limit_envelopes_per_minute_per_did`
    /// sustained plus `rate_limit_burst_per_did`, over a one-minute window.
    pub fn with_budget_defaults() -> Self {
        Self {
            window: Duration::from_secs(60),
            max_per_window: budgets::RATE_LIMIT_ENVELOPES_PER_MINUTE_PER_DID
                + budgets::RATE_LIMIT_BURST_PER_DID,
            retry_after_seconds: budgets::RATE_LIMIT_RETRY_AFTER_SECONDS,
            state: Mutex::new(HashMap::new()),
        }
    }

    /// Admit or reject one request for `key`, evaluated at instant `now`.
    ///
    /// Taking `now` explicitly keeps the decision a pure function of its inputs so
    /// it is deterministically testable; [`check`](Self::check) supplies
    /// `Instant::now()`.
    ///
    /// # Errors
    /// [`TransportError::RateLimitExceeded`] when the window count would exceed the
    /// admitted maximum.
    pub fn check_at(&self, key: &str, now: Instant) -> Result<(), TransportError> {
        // The critical section is synchronous and holds no `.await`: a std `Mutex`
        // is correct and cheaper than a tokio one here.
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);

        let bucket = state.entry(key.to_string()).or_insert(Bucket {
            window_start: now,
            count: 0,
        });

        if now.duration_since(bucket.window_start) >= self.window {
            bucket.window_start = now;
            bucket.count = 0;
        }

        if bucket.count >= self.max_per_window {
            return Err(TransportError::RateLimitExceeded {
                retry_after_seconds: self.retry_after_seconds,
            });
        }

        bucket.count += 1;
        Ok(())
    }

    /// Admit or reject one request for `key` now.
    ///
    /// # Errors
    /// See [`check_at`](Self::check_at).
    pub fn check(&self, key: &str) -> Result<(), TransportError> {
        self.check_at(key, Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::StatusCode;

    #[test]
    fn admits_up_to_sustained_plus_burst_then_rejects() {
        let rl = RateLimiter::with_budget_defaults();
        let now = Instant::now();
        let admitted =
            budgets::RATE_LIMIT_ENVELOPES_PER_MINUTE_PER_DID + budgets::RATE_LIMIT_BURST_PER_DID;
        for _ in 0..admitted {
            assert!(rl.check_at("did:web:a", now).is_ok());
        }
        let err = rl.check_at("did:web:a", now).unwrap_err();
        assert_eq!(err.code(), 103);
        assert_eq!(err.http_status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(err.retry_after_seconds().is_some());
    }

    #[test]
    fn window_resets_after_elapse() {
        let rl = RateLimiter::with_budget_defaults();
        let t0 = Instant::now();
        let admitted =
            budgets::RATE_LIMIT_ENVELOPES_PER_MINUTE_PER_DID + budgets::RATE_LIMIT_BURST_PER_DID;
        for _ in 0..admitted {
            rl.check_at("did:web:a", t0).unwrap();
        }
        assert!(rl.check_at("did:web:a", t0).is_err());
        // A full window later, the bucket resets.
        let t1 = t0 + Duration::from_secs(61);
        assert!(rl.check_at("did:web:a", t1).is_ok());
    }

    #[test]
    fn limits_are_per_key() {
        let rl = RateLimiter::with_budget_defaults();
        let now = Instant::now();
        let admitted =
            budgets::RATE_LIMIT_ENVELOPES_PER_MINUTE_PER_DID + budgets::RATE_LIMIT_BURST_PER_DID;
        for _ in 0..admitted {
            rl.check_at("did:web:a", now).unwrap();
        }
        assert!(rl.check_at("did:web:a", now).is_err());
        // A different DID has its own budget.
        assert!(rl.check_at("did:web:b", now).is_ok());
    }
}
