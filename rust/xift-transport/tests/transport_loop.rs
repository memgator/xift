//! In-process transport loop: a real axum server on an ephemeral loopback port,
//! exercised by the `XiftClient` and the bearer/size/error middleware
//! (ADR-RUST-WORKSPACE-001 §2.8 harness topology). No channel logic — this proves
//! the transport surface end-to-end, not a Flow A leg.

use std::time::Duration;

use axum::extract::DefaultBodyLimit;
use axum::response::IntoResponse;
use axum::routing::post;
use axum::Router;
use xift_transport::{
    with_transport_layers, BoundServer, SessionToken, TransportConfig, TransportError, XiftClient,
};

/// A handler that requires a bearer session token and echoes a fixed JSON body.
async fn echo(token: SessionToken) -> impl IntoResponse {
    axum::Json(serde_json::json!({ "authenticated_as_token_len": token.0.len() }))
}

fn test_router(config: TransportConfig) -> Router {
    let router = Router::new().route("/xift/v1/echo", post(echo));
    with_transport_layers(router, config)
}

#[tokio::test]
async fn authenticated_request_round_trips() {
    let server = BoundServer::bind_ephemeral().await.expect("bind");
    let addr = server.addr();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        server
            .serve_with_shutdown(test_router(TransportConfig::default()), async {
                let _ = rx.await;
            })
            .await
            .expect("serve");
    });

    let client = XiftClient::new().expect("client");
    let url = format!("http://{addr}/xift/v1/echo");
    let resp = client
        .post_json(
            &url,
            "session-token-abc",
            &serde_json::json!({ "ping": true }),
        )
        .await
        .expect("send");
    assert!(resp.status().is_success());
    let body: serde_json::Value = resp.json().await.expect("json");
    assert_eq!(
        body["authenticated_as_token_len"],
        "session-token-abc".len()
    );

    let _ = tx.send(());
    handle.await.expect("join");
}

#[tokio::test]
async fn missing_bearer_is_rejected_401() {
    let server = BoundServer::bind_ephemeral().await.expect("bind");
    let addr = server.addr();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        server
            .serve_with_shutdown(test_router(TransportConfig::default()), async {
                let _ = rx.await;
            })
            .await
            .expect("serve");
    });

    // Bypass `XiftClient` (it always attaches a token) to send a token-less POST.
    let raw = reqwest::Client::new();
    let url = format!("http://{addr}/xift/v1/echo");
    let resp = raw
        .post(&url)
        .json(&serde_json::json!({ "ping": true }))
        .send()
        .await
        .expect("send");
    assert_eq!(resp.status().as_u16(), 401);
    let body: serde_json::Value = resp.json().await.expect("json");
    // The flat XIFT error object (core §12.2) is on the wire.
    assert_eq!(body["code"], 101);
    assert_eq!(body["category"], "protocol:identity:missing_session_token");
    assert_eq!(body["retryable"], false);

    let _ = tx.send(());
    handle.await.expect("join");
}

#[tokio::test]
async fn oversize_body_is_rejected_413() {
    // A tiny body cap so the test payload trips it; `DefaultBodyLimit::disable`
    // lets the explicit cap layer be the only gate.
    let config = TransportConfig {
        max_body_bytes: 64,
        request_timeout: Duration::from_secs(2),
    };
    let router = Router::new()
        .route("/xift/v1/echo", post(echo))
        .layer(DefaultBodyLimit::disable());
    let router = with_transport_layers(router, config);

    let server = BoundServer::bind_ephemeral().await.expect("bind");
    let addr = server.addr();
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let handle = tokio::spawn(async move {
        server
            .serve_with_shutdown(router, async {
                let _ = rx.await;
            })
            .await
            .expect("serve");
    });

    let client = XiftClient::new().expect("client");
    let url = format!("http://{addr}/xift/v1/echo");
    let big = "x".repeat(4096);
    let resp = client
        .post_json(
            &url,
            "session-token-abc",
            &serde_json::json!({ "blob": big }),
        )
        .await
        .expect("send");
    assert_eq!(resp.status().as_u16(), 413);

    let _ = tx.send(());
    handle.await.expect("join");
}

#[test]
fn transport_error_is_a_std_error() {
    // The typed transport errors satisfy std::error::Error so a channel crate can
    // box/source them without depending on this crate's internals.
    fn assert_error<E: std::error::Error>(_: &E) {}
    assert_error(&TransportError::MissingSessionToken);
}
