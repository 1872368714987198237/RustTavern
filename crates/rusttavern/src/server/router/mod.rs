//! HTTP router assembly.
//!
//! Route layout:
//! - `/api/v1/*` — REST & SSE façade (`server::api`)
//! - `/api/{*path}` — JSON 404 for unknown API paths
//! - Host resource routes → `HostResourceService`
//! - Everything else → static files from the React web root (`web/dist`)

mod compression;
mod static_files;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, header};
use axum::response::{IntoResponse, Response};

use crate::app::AppState;
use crate::app::events::EventBus;
use crate::server::api::ApiError;
use crate::server::security::SecurityState;
use crate::server::stream::StreamRegistry;
use tt_application::services::host_resource_service::HostResourceService;

/// Shared router state.
pub struct ServerState {
    pub events: Arc<EventBus>,
    pub app_state: Arc<AppStateSlot>,
    pub host_resources: Arc<HostResourceService>,
    pub streams: Arc<StreamRegistry>,
    /// Set when a graceful shutdown is announced; SSE handlers watch this to
    /// terminate their connections so `axum::serve` can finish draining.
    pub shutdown: tokio::sync::watch::Sender<bool>,
    pub web_root: PathBuf,
}

/// Holds the AppState once backend initialization completes. Requests arriving
/// before that point wait for initialization; a failed initialization resolves
/// pending requests with `503 backend_unavailable`.
pub struct AppStateSlot {
    inner: tokio::sync::watch::Sender<Option<Result<Arc<AppState>, String>>>,
}

/// How long an API request waits for backend initialization before failing fast.
const INIT_WAIT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

impl AppStateSlot {
    pub fn new() -> Arc<Self> {
        let (inner, _) = tokio::sync::watch::channel(None);
        Arc::new(Self { inner })
    }

    pub fn set(&self, value: Result<Arc<AppState>, String>) {
        self.inner.send_replace(Some(value));
    }

    pub async fn get(&self) -> Result<Arc<AppState>, ApiError> {
        let mut receiver = self.inner.subscribe();
        let wait = tokio::time::timeout(INIT_WAIT_TIMEOUT, async {
            loop {
                match receiver.borrow_and_update().clone() {
                    Some(Ok(state)) => return Ok(state),
                    Some(Err(message)) => {
                        return Err(ApiError::backend_unavailable(format!(
                            "Backend initialization failed: {message}"
                        )));
                    }
                    None => {}
                }
                if receiver.changed().await.is_err() {
                    return Err(ApiError::backend_unavailable(
                        "Backend initialization channel closed",
                    ));
                }
            }
        })
        .await;
        match wait {
            Ok(result) => result,
            Err(_) => Err(ApiError::backend_unavailable(
                "Backend initialization timed out",
            )),
        }
    }
}

/// Build the HTTP router serving `/api/v1/*`, host resources, and the static
/// React frontend bundle.
pub fn build_router(state: Arc<ServerState>, security: Arc<SecurityState>) -> Router {
    let host_resource_routes = Router::new()
        .route("/thumbnail", axum::routing::get(serve_host_resource_any))
        .route("/characters/{*path}", axum::routing::get(serve_host_resource_any))
        .route(
            "/User Avatars/{*path}",
            axum::routing::get(serve_host_resource_any),
        )
        .route(
            "/User%20Avatars/{*path}",
            axum::routing::get(serve_host_resource_any),
        )
        .route(
            "/backgrounds/{*path}",
            axum::routing::get(serve_host_resource_any),
        )
        .route("/assets/{*path}", axum::routing::get(serve_host_resource_any))
        .route(
            "/user/images/{*path}",
            axum::routing::get(serve_host_resource_any),
        )
        .route("/user/files/{*path}", axum::routing::get(serve_host_resource_any))
        .route("/css/user.css", axum::routing::get(serve_host_resource_any))
        .with_state(state.host_resources.clone());

    Router::new()
        // The façade is merged before the `/api/{*path}` catch-all so its
        // literal routes win over the wildcard.
        .merge(
            crate::server::api::routes()
                .layer(axum::middleware::from_fn(compression::api_gzip_middleware)),
        )
        .route("/api/{*path}", axum::routing::any(api_route_not_found))
        .merge(host_resource_routes)
        .fallback(static_files::static_files)
        // Security chain: IP whitelist -> CSRF header -> Basic auth + session
        // cookie. Applied to every route including the static fallback.
        .layer(axum::middleware::from_fn_with_state(
            security,
            crate::server::security::auth_middleware,
        ))
        .with_state(state)
}

async fn serve_host_resource_any(
    State(host_resources): State<Arc<HostResourceService>>,
    request: Request<Body>,
) -> Response {
    crate::server::host_resources::serve_host_resource(State(host_resources), request).await
}

/// Extracts a header value as an owned string (None when absent or not
/// valid UTF-8). Used to avoid borrowing the request across `.await`.
fn request_header(request: &axum::extract::Request, name: header::HeaderName) -> Option<String> {
    request
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

/// Answer unknown `/api/*` requests with a structured JSON 404 rather than
/// falling through to the SPA `index.html` fallback.
async fn api_route_not_found(request: Request<Body>) -> Response {
    let path = request.uri().path().to_string();
    tracing::warn!("Unhandled {} {path}: no matching /api/v1 route", request.method());
    ApiError::not_found(format!("No API route: {} {path}", request.method())).into_response()
}
