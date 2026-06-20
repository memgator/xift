//! Server-side surface: the transport configuration, the shared middleware
//! decorator applied to a channel router, and ephemeral-port binding + serving
//! with graceful shutdown.
//!
//! Channel crates build their own `axum::Router` of handlers (Channels 1/2/3) and
//! pass it through [`with_transport_layers`] to inherit the request-size cap and
//! request timeout; the per-DID rate limiter and bearer extraction are applied by
//! the handlers via the primitives in [`crate::middleware`]. This crate wires no
//! channel routes itself (`scope_out`: channel crates own their handlers).

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use http::StatusCode;
use tokio::net::TcpListener;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::timeout::TimeoutLayer;

use crate::budgets;

/// Transport configuration. Defaults come from the public normative parameters
/// (core §10; Channel 1 handshake budget, channels-general C1.04) via
/// [`crate::budgets`]; a deployment overrides them here rather than editing the
/// budget constants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransportConfig {
    /// Maximum inbound request body, in bytes (`envelope_total_size_max`, core §10).
    pub max_body_bytes: u64,
    /// Per-request timeout (`handshake_latency_hard_cap_ms`, channels-general C1.04).
    pub request_timeout: Duration,
}

impl Default for TransportConfig {
    fn default() -> Self {
        Self {
            max_body_bytes: budgets::ENVELOPE_TOTAL_SIZE_MAX_BYTES,
            request_timeout: Duration::from_millis(budgets::REQUEST_TIMEOUT_MS),
        }
    }
}

/// Decorate a channel router with the shared transport middleware: the
/// request-body size cap (rejects oversize bodies before they reach a handler)
/// and the request timeout. Applied as `tower-http` layers so they wrap every
/// route uniformly.
///
/// `tower-http`'s `RequestBodyLimitLayer` returns a bare `413 Payload Too Large`;
/// the [`TransportError::BodySizeExceeded`](crate::error::TransportError) variant
/// is the same condition expressed in the XIFT error model for a handler that
/// checks a size budget explicitly (e.g. a channel-specific inline-payload cap).
pub fn with_transport_layers(router: Router, config: TransportConfig) -> Router {
    let limit = usize::try_from(config.max_body_bytes).unwrap_or(usize::MAX);
    router
        // A timeout maps to HTTP 408 (deadline_exceeded family, status_for_code
        // 107; xift-error-taxonomy.md `protocol:transport:transport_timeout`).
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            config.request_timeout,
        ))
        .layer(RequestBodyLimitLayer::new(limit))
}

/// A bound TCP listener plus the address it bound to.
///
/// Binding to `127.0.0.1:0` yields an OS-assigned ephemeral port; the resolved
/// [`addr`](Self::addr) is read back so a test (or `xift-agent`) can dial the
/// server without a hardcoded port (ADR §2.8 harness topology).
#[derive(Debug)]
pub struct BoundServer {
    listener: TcpListener,
    addr: SocketAddr,
}

impl BoundServer {
    /// Bind a TCP listener on `addr`. Pass `127.0.0.1:0` for an ephemeral port.
    ///
    /// # Errors
    /// The `std::io::Error` from `bind`/`local_addr` if the socket cannot be
    /// bound (e.g. the port is in use).
    pub async fn bind(addr: SocketAddr) -> std::io::Result<Self> {
        let listener = TcpListener::bind(addr).await?;
        let addr = listener.local_addr()?;
        Ok(Self { listener, addr })
    }

    /// Bind an ephemeral loopback port (`127.0.0.1:0`).
    ///
    /// # Errors
    /// See [`bind`](Self::bind).
    pub async fn bind_ephemeral() -> std::io::Result<Self> {
        Self::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await
    }

    /// The resolved bind address (with the concrete port).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Serve `router` on the bound listener until the process is signalled
    /// (Ctrl-C). Use [`serve_with_shutdown`](Self::serve_with_shutdown) to supply
    /// a custom shutdown future (e.g. in tests).
    ///
    /// # Errors
    /// The `std::io::Error` from the underlying `axum::serve`.
    pub async fn serve(self, router: Router) -> std::io::Result<()> {
        self.serve_with_shutdown(router, shutdown_signal()).await
    }

    /// Serve `router`, shutting down gracefully when `shutdown` resolves.
    ///
    /// # Errors
    /// The `std::io::Error` from the underlying `axum::serve`.
    pub async fn serve_with_shutdown<F>(self, router: Router, shutdown: F) -> std::io::Result<()>
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        axum::serve(self.listener, router)
            .with_graceful_shutdown(shutdown)
            .await
    }
}

/// Resolve when the process receives Ctrl-C — the default graceful-shutdown
/// trigger for a long-running `xift-agent` server.
async fn shutdown_signal() {
    // A failure to install the handler leaves the future pending, which keeps the
    // server running rather than panicking on the protocol path.
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_uses_budget_values() {
        let c = TransportConfig::default();
        assert_eq!(c.max_body_bytes, budgets::ENVELOPE_TOTAL_SIZE_MAX_BYTES);
        assert_eq!(
            c.request_timeout,
            Duration::from_millis(budgets::REQUEST_TIMEOUT_MS)
        );
    }

    #[tokio::test]
    async fn ephemeral_bind_yields_a_concrete_port() {
        let server = BoundServer::bind_ephemeral().await.expect("bind");
        assert_ne!(server.addr().port(), 0, "ephemeral port must resolve");
        assert!(server.addr().ip().is_loopback());
    }
}
