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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generation_id: Option<String>,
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
    publish_resource_changed_with_generation(state, resource, action, target, origin_client_id, None);
}

/// Broadcasts a committed change, optionally tagged with the stream id of a
/// generation this event announces.
///
/// The revision is allocated and the event is appended to the replay ring
/// under the same lock, so the ring order always matches revision order and a
/// concurrent [`replay_since`] can never observe a revision the ring does not
/// yet hold. The broadcast happens after the lock is released.
pub fn publish_resource_changed_with_generation(
    state: &AppState,
    resource: &str,
    action: &str,
    target: Option<&str>,
    origin_client_id: Option<String>,
    generation_id: Option<String>,
) {
    let event = {
        let mut history = state
            .resource_history
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let revision = state
            .resource_revision
            .fetch_add(1, Ordering::SeqCst)
            .saturating_add(1);
        let event = ResourceChangeEvent {
            resource: resource.to_string(),
            action: action.to_string(),
            target: target.map(str::to_string),
            origin_client_id,
            generation_id,
            timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            revision,
        };
        while history.len() >= RESOURCE_EVENT_CAPACITY {
            history.pop_front();
        }
        history.push_back(event.clone());
        event
    };
    let _ = state.resource_events.send(event);
}

/// Replays every committed change after `since_revision`.
///
/// Returns `Ok(events)` when the ring still covers `since_revision` (including
/// when the client is already at the current revision), or `Err(current_revision)`
/// when the gap fell off the ring or the client's cursor is ahead of the current
/// revision (for example after a server restart reset the revision counter), and
/// the client must resync from scratch.
pub fn replay_since(state: &AppState, since_revision: u64) -> Result<Vec<ResourceChangeEvent>, u64> {
    let history = state
        .resource_history
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let current_revision = history.back().map(|event| event.revision).unwrap_or(0);
    if since_revision > current_revision {
        return Err(current_revision);
    }
    if since_revision == current_revision {
        return Ok(Vec::new());
    }
    let oldest_revision = history
        .front()
        .map(|event| event.revision)
        .unwrap_or(current_revision);
    if since_revision.saturating_add(1) < oldest_revision {
        return Err(current_revision);
    }
    Ok(history
        .iter()
        .filter(|event| event.revision > since_revision)
        .cloned()
        .collect())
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

    #[tokio::test]
    async fn replay_since_replays_exact_events_and_reports_history_gap() {
        let (_server, state, root) =
            crate::server::api::slash::tests::test_state("sync-replay").await;
        publish_resource_changed_with_generation(
            &state,
            "chat",
            "updated",
            Some("Alice/story.jsonl"),
            Some("phone".to_string()),
            None,
        );
        publish_resource_changed_with_generation(
            &state,
            "chat",
            "generation_started",
            Some("Alice/story.jsonl"),
            Some("desktop".to_string()),
            Some("gen-1".to_string()),
        );

        let all = replay_since(&state, 0).expect("ring covers revision 0");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].revision, 1);
        assert!(all[0].generation_id.is_none());
        assert_eq!(all[1].revision, 2);
        assert_eq!(all[1].action, "generation_started");
        assert_eq!(all[1].generation_id.as_deref(), Some("gen-1"));

        let after_first = replay_since(&state, 1).expect("ring covers revision 1");
        assert_eq!(after_first.len(), 1);
        assert_eq!(after_first[0].action, "generation_started");
        assert_eq!(after_first[0].generation_id.as_deref(), Some("gen-1"));

        assert!(replay_since(&state, 2).expect("caught up").is_empty());
        assert_eq!(replay_since(&state, 99), Err(2));

        for _ in 0..RESOURCE_EVENT_CAPACITY {
            publish_resource_changed(&state, &HeaderMap::new(), "chat", "updated", None);
        }
        let current = 2 + RESOURCE_EVENT_CAPACITY as u64;
        assert_eq!(replay_since(&state, 0), Err(current));
        assert_eq!(replay_since(&state, 1), Err(current));
        let covered = replay_since(&state, 2).expect("ring still covers revision 2");
        assert_eq!(covered.len(), RESOURCE_EVENT_CAPACITY);
        assert_eq!(covered.first().map(|event| event.revision), Some(3));
        assert_eq!(covered.last().map(|event| event.revision), Some(current));

        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn replay_since_requires_resync_when_cursor_is_ahead() {
        let (_server, state, root) =
            crate::server::api::slash::tests::test_state("sync-replay-restart").await;

        // Fresh process: revision counter reset to 0, client still holds cursor 42.
        assert_eq!(replay_since(&state, 42), Err(0));
        assert!(replay_since(&state, 0).expect("empty history at revision 0").is_empty());

        for _ in 0..3 {
            publish_resource_changed(&state, &HeaderMap::new(), "chat", "updated", None);
        }
        assert_eq!(replay_since(&state, 10), Err(3));
        assert!(replay_since(&state, 3).expect("caught up").is_empty());
        assert_eq!(replay_since(&state, 1).expect("covers 2..=3").len(), 2);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn generation_id_is_omitted_from_json_when_absent() {
        let event = ResourceChangeEvent {
            resource: "chat".to_string(),
            action: "updated".to_string(),
            target: None,
            origin_client_id: None,
            generation_id: None,
            timestamp: "2026-01-01T00:00:00.000Z".to_string(),
            revision: 1,
        };
        let json = serde_json::to_string(&event).expect("json");
        assert!(!json.contains("generation_id"), "{json}");
        let event = ResourceChangeEvent {
            generation_id: Some("gen-1".to_string()),
            ..event
        };
        let json = serde_json::to_string(&event).expect("json");
        assert!(json.contains("\"generation_id\":\"gen-1\""), "{json}");
    }
}
