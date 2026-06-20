//! Outbound HTTP client surface for the channel crates' client-side legs.
//!
//! A thin wrapper over an async `reqwest::Client` (async API only —
//! `reqwest::blocking` is a hard stop inside the Tokio runtime). It attaches the
//! session-token bearer header (channels-general §1.4), bounds every request by
//! the transport timeout budget, and maps the transport
//! failure modes onto [`TransportError`]. Channel-specific request/response
//! shaping (the envelope, the handshake message) lives in the channel crates that
//! sit above this surface — this crate carries no channel logic.

use std::time::Duration;

use crate::budgets;
use crate::error::TransportError;

/// A reusable async HTTP client for a XIFT agent's outbound channel legs.
///
/// Cheap to clone (the inner `reqwest::Client` is an `Arc`); construct once per
/// agent and share. TLS is rustls (core §14.1/§14.2); the underlying client is
/// async-only.
#[derive(Clone, Debug)]
pub struct XiftClient {
    inner: reqwest::Client,
    request_timeout: Duration,
}

impl XiftClient {
    /// Build a client with the slice's default request timeout
    /// ([`budgets::REQUEST_TIMEOUT_MS`]).
    ///
    /// # Errors
    /// Returns the underlying `reqwest` build error if the TLS backend cannot be
    /// initialized.
    pub fn new() -> Result<Self, reqwest::Error> {
        Self::with_timeout(Duration::from_millis(budgets::REQUEST_TIMEOUT_MS))
    }

    /// Build a client with an explicit per-request timeout (sourced from a channel
    /// budget by the caller — not an arbitrary number).
    ///
    /// # Errors
    /// Returns the underlying `reqwest` build error if the client cannot be built.
    pub fn with_timeout(request_timeout: Duration) -> Result<Self, reqwest::Error> {
        let inner = reqwest::Client::builder()
            .timeout(request_timeout)
            // HTTP/2 is RECOMMENDED (core §14.1); reqwest negotiates it via ALPN
            // over rustls by default. No `reqwest::blocking` anywhere.
            .build()?;
        Ok(Self {
            inner,
            request_timeout,
        })
    }

    /// The per-request timeout this client applies.
    pub fn request_timeout(&self) -> Duration {
        self.request_timeout
    }

    /// Borrow the inner client to compose a request the caller will shape and
    /// send via [`send`](Self::send) (so timeout/error mapping stay centralized).
    pub fn request(&self, method: reqwest::Method, url: &str) -> reqwest::RequestBuilder {
        self.inner.request(method, url)
    }

    /// POST a JSON body to `url` with the bearer session token attached, mapping
    /// transport failures onto [`TransportError`].
    ///
    /// # Errors
    /// - [`TransportError::TransportTimeout`] if the request exceeds the client
    ///   timeout (retryable).
    /// - The raw `reqwest::Error` is surfaced through [`SendError`] for connection
    ///   and protocol faults the channel layer classifies; a timeout is mapped to
    ///   the typed transport error here because back-pressure handling
    ///   (`Retry-After`) is a transport concern.
    pub async fn post_json<B: serde::Serialize>(
        &self,
        url: &str,
        session_token: &str,
        body: &B,
    ) -> Result<reqwest::Response, SendError> {
        let req = self.inner.post(url).bearer_auth(session_token).json(body);
        self.send(req).await
    }

    /// Send a pre-built request, mapping a timeout to the typed transport error.
    ///
    /// # Errors
    /// See [`post_json`](Self::post_json).
    pub async fn send(&self, req: reqwest::RequestBuilder) -> Result<reqwest::Response, SendError> {
        match req.send().await {
            Ok(resp) => Ok(resp),
            Err(e) if e.is_timeout() => {
                Err(SendError::Transport(TransportError::TransportTimeout {
                    retry_after_seconds: budgets::RATE_LIMIT_RETRY_AFTER_SECONDS,
                }))
            }
            Err(e) => Err(SendError::Reqwest(e)),
        }
    }
}

/// Failure of an outbound request.
///
/// A timeout becomes a typed [`TransportError`] (back-pressure is a transport
/// concern); other faults (connect, TLS, decode) surface the raw `reqwest` error
/// for the channel layer to classify against its own taxonomy rows.
#[derive(Debug)]
#[non_exhaustive]
pub enum SendError {
    /// A transport-layer condition with a XIFT taxonomy mapping.
    Transport(TransportError),
    /// A lower-level client error (connect/TLS/decode) the channel layer maps.
    Reqwest(reqwest::Error),
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SendError::Transport(e) => write!(f, "{e}"),
            SendError::Reqwest(e) => write!(f, "client request failed: {e}"),
        }
    }
}

impl std::error::Error for SendError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SendError::Transport(e) => Some(e),
            SendError::Reqwest(e) => Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_client_uses_budget_timeout() {
        let c = XiftClient::new().expect("build client");
        assert_eq!(
            c.request_timeout(),
            Duration::from_millis(budgets::REQUEST_TIMEOUT_MS)
        );
    }

    #[test]
    fn explicit_timeout_is_honored() {
        let c = XiftClient::with_timeout(Duration::from_millis(250)).expect("build client");
        assert_eq!(c.request_timeout(), Duration::from_millis(250));
    }
}
