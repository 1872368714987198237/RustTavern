//! `/api/v1/events` and `/api/v1/stream/{id}` — the two server-sent-event
//! feeds of the new frontend, served by the same code as `/__tt/events` and
//! `/__tt/stream/{id}`.
//!
//! - `events` carries every backend event (`event: <name>` + JSON `data`).
//! - `stream/{id}` carries the frames of one streaming operation (generation
//!   deltas, rendered message updates, tool calls, `done`, `error`).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::response::Response;

use crate::server::router::ServerState;

/// `GET /api/v1/events`
pub async fn events(State(state): State<Arc<ServerState>>) -> Response {
    crate::server::events::events_sse(State(state)).await
}

/// `GET /api/v1/stream/{stream_id}`
pub async fn stream(
    State(state): State<Arc<ServerState>>,
    Path(stream_id): Path<String>,
) -> Response {
    crate::server::events::stream_sse(State(state), Path(stream_id)).await
}
