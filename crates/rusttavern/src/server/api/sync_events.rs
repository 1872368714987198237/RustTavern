//! Resource-change notifications for multi-client sync.
//!
//! Mutating `/api/v1` routes publish a [`ResourceChangeEvent`] on the
//! application broadcast channel after the commit succeeds. Connected clients
//! read them from `GET /api/v1/events` (event `resource_changed`) and refresh
//! only the affected resource; the optional `X-RT-Client-Id` header lets a
//! client ignore its own origin echo.

use std::sync::atomic::Ordering;

use axum::http::HeaderMap;
use serde::Serialize;
use ts_rs::TS;

use crate::app::AppState;

/// Header a client sends to identify its own mutations.
pub const CLIENT_ID_HEADER: &str = "x-rt-client-id";
/// Capacity of the broadcast channel; slow subscribers drop old changes and
/// reconnect state from the durable repositories.
pub const RESOURCE_EVENT_CAPACITY: usize = 256;

/// One committed resource change, broadcast to every connected client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct ResourceChangeEvent {
    pub resource: String,
    pub action: String,
    pub target: Option<String>,
    pub origin_client_id: Option<String>,
    pub timestamp: String,
    pub revision: u64,
}

/// Reads `X-RT-Client-Id`; empty or missing means an anonymous client.
pub fn client_id(headers: &HeaderMap) -> Option<String> {
    headers
        .get(CLIENT_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// Broadcasts a committed change with the caller's `X-RT-Client-Id`.
pub fn publish_resource_changed(
    state: &AppState,
    headers: &HeaderMap,
    resource: &str,
    action: &str,
    target: Option<&str>,
) {
    publish_resource_changed_with_client(state, resource, action, target, client_id(headers));
}

/// Broadcasts a committed change with an already-resolved client id.
pub fn publish_resource_changed_with_client(
    state: &AppState,
    resource: &str,
    action: &str,
    target: Option<&str>,
    origin_client_id: Option<String>,
) {
    let revision = state
        .resource_revision
        .fetch_add(1, Ordering::SeqCst)
        .saturating_add(1);
    let event = ResourceChangeEvent {
        resource: resource.to_string(),
        action: action.to_string(),
        target: target.map(str::to_string),
        origin_client_id,
        timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        revision,
    };
    let _ = state.resource_events.send(event);
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    #[test]
    fn client_id_reads_only_non_empty_values() {
        let mut headers = HeaderMap::new();
        assert_eq!(client_id(&headers), None);
        headers.insert(CLIENT_ID_HEADER, HeaderValue::from_static("   "));
        assert_eq!(client_id(&headers), None);
        headers.insert(CLIENT_ID_HEADER, HeaderValue::from_static(" phone-1 "));
        assert_eq!(client_id(&headers).as_deref(), Some("phone-1"));
    }
}
