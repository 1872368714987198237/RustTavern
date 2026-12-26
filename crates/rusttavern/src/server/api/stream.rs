//! `/api/v1/events` and `/api/v1/stream/{id}` — the two server-sent-event
//! feeds of the new frontend, served by the same code as `/__tt/events` and
//! `/__tt/stream/{id}`.
//!
//! - `events` carries every backend event (`event: <name>` + JSON `data`).
//! - `stream/{id}` carries the frames of one streaming operation (generation
//!   deltas, rendered message updates, tool calls, `done`, `error`). When the
//!   id belongs to a generation in [`GenerationService`], the frames replay
//!   from its history before continuing live; a stream that already ended
//!   replays and closes. Otherwise the legacy stream registry serves it.
//!
//! [`GenerationService`]: tt_application::services::generation::GenerationService

use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tokio::sync::{broadcast, watch};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use tt_application::services::generation::GenerationEvent;

use crate::app::AppState;
use crate::server::router::ServerState;

/// Query parameters of `GET /api/v1/events`.
#[derive(Debug, Default, Deserialize)]
pub struct EventsQuery {
    /// Last resource revision the client has already applied.
    #[serde(default)]
    pub since_revision: Option<u64>,
}

/// Same idle wake-up rate as the legacy feeds (see `server::events`).
const SSE_KEEPALIVE_INTERVAL: Duration = Duration::from_secs(60);
/// How long the backend-ready check waits before falling back to the legacy
/// stream registry. A ready slot answers at once; a starting or failed one
/// must not delay a pre-start subscription.
const BACKEND_PEEK_TIMEOUT: Duration = Duration::from_millis(1);

/// `GET /api/v1/events` — global feed plus committed resource changes.
pub async fn events(
    State(state): State<Arc<ServerState>>,
    headers: HeaderMap,
    Query(query): Query<EventsQuery>,
) -> Response {
    let Some(app_state) = peek_app_state(&state).await else {
        let mut response = crate::server::api::ApiError::backend_unavailable(
            "Backend is still starting; retry the event stream",
        )
        .into_response();
        response
            .headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
        return response;
    };
    let last_event_id = headers
        .get("last-event-id")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    let since = query.since_revision.or(last_event_id);
    resource_events_sse(state, app_state, since)
}

fn resync_frame(skipped: u64) -> String {
    format!("event: resync\ndata: {{\"reason\":\"lagged\",\"skipped\":{skipped}}}\n\n")
}

fn history_gap_frame(current_revision: u64) -> String {
    format!(
        "event: resync\ndata: {{\"reason\":\"history_gap\",\"current_revision\":{current_revision}}}\n\n"
    )
}

fn resource_event_frame(
    event: &crate::server::api::sync_events::ResourceChangeEvent,
) -> Option<String> {
    serde_json::to_string(event).ok().map(|json| {
        format!(
            "id: {}\nevent: resource_changed\ndata: {json}\n\n",
            event.revision
        )
    })
}

/// Frames replayed before the live feed plus the last replayed revision (if
/// any) so a live broadcast already included in the replay is not sent twice.
fn sync_prelude(app_state: &AppState, since: Option<u64>) -> (Vec<String>, Option<u64>) {
    let Some(since_revision) = since else {
        return (Vec::new(), None);
    };
    match crate::server::api::sync_events::replay_since(app_state, since_revision) {
        Ok(missed) => {
            let mut frames = Vec::with_capacity(missed.len());
            let mut last_replayed = None;
            for event in &missed {
                if let Some(frame) = resource_event_frame(event) {
                    frames.push(frame);
                }
                last_replayed = Some(event.revision);
            }
            (frames, last_replayed)
        }
        Err(current_revision) => (vec![history_gap_frame(current_revision)], None),
    }
}

fn resource_events_sse(server: Arc<ServerState>, app_state: Arc<AppState>, since: Option<u64>) -> Response {
    // Subscribe before replaying so a commit racing with the replay is either
    // in the ring or queued on the broadcast; the dedup below handles both.
    let live_resources = app_state.resource_events.subscribe();
    let (prelude, last_replayed) = sync_prelude(&app_state, since);
    let bus = BroadcastStream::new(server.events.subscribe()).filter_map(|result| match result {
        Ok(message) => {
            let payload = message.payload.replace('\n', "\\n");
            Some(Ok::<String, Infallible>(format!(
                "event: {}\ndata: {}\n\n",
                message.event, payload
            )))
        }
        Err(BroadcastStreamRecvError::Lagged(skipped)) => {
            Some(Ok::<String, Infallible>(resync_frame(skipped)))
        }
    });
    let resources = BroadcastStream::new(live_resources).filter_map(move |result| match result {
        Ok(event) => {
            if last_replayed.is_some_and(|replayed| event.revision <= replayed) {
                return None;
            }
            resource_event_frame(&event).map(Ok::<String, Infallible>)
        }
        Err(BroadcastStreamRecvError::Lagged(skipped)) => {
            Some(Ok::<String, Infallible>(resync_frame(skipped)))
        }
    });
    let keepalive = tokio_stream::wrappers::IntervalStream::new(tokio::time::interval(Duration::from_secs(25)))
        .map(|_| Ok::<String, Infallible>(": ping\n\n".to_string()));
    let merged = tokio_stream::StreamExt::merge(tokio_stream::StreamExt::merge(bus, resources), keepalive);
    let stream = futures_util::StreamExt::chain(
        futures_util::stream::iter(prelude.into_iter().map(Ok::<String, Infallible>)),
        merged,
    );
    let shutdown = server.shutdown.subscribe();
    let body = Body::from_stream(futures_util::StreamExt::take_until(stream, async move {
        let mut shutdown = shutdown;
        let _ = shutdown.changed().await;
    }));
    sse_response(body)
}

/// `GET /api/v1/stream/{stream_id}`
pub async fn stream(
    State(server): State<Arc<ServerState>>,
    Path(stream_id): Path<String>,
) -> Response {
    if let Some(state) = peek_app_state(&server).await
        && let Some((history, live)) = state
            .services
            .generation_service
            .subscribe(&stream_id)
    {
        return generation_response(server.shutdown.subscribe(), history, live);
    }
    // Pre-start subscriptions and legacy command streams wait in the
    // registry; the generation path opens its stream before registering the
    // run, so a subscriber already waiting gets the first frame.
    crate::server::events::stream_sse(State(server), Path(stream_id)).await
}

/// Reads the application state without waiting for backend startup. The
/// slot resolves immediately when ready; a timeout means "not ready yet" and
/// the caller falls back to the legacy registry.
async fn peek_app_state(server: &ServerState) -> Option<Arc<AppState>> {
    match tokio::time::timeout(BACKEND_PEEK_TIMEOUT, server.app_state.get()).await {
        Ok(Ok(state)) => Some(state),
        _ => None,
    }
}

fn is_terminal(event: &GenerationEvent) -> bool {
    matches!(
        event,
        GenerationEvent::Done { .. } | GenerationEvent::Error { .. }
    )
}

fn encode_event(event: &GenerationEvent) -> String {
    match serde_json::to_string(event) {
        Ok(json) => format!("data: {json}\n\n"),
        Err(error) => {
            tracing::error!("Failed to serialize generation event: {error}");
            "data: {\"type\":\"error\",\"message\":\"Failed to serialize generation event\"}\n\n"
                .to_string()
        }
    }
}

fn truncated_frame() -> String {
    "data: {\"type\":\"error\",\"message\":\"Stream interrupted: consumer fell behind\"}\n\n"
        .to_string()
}

/// The SSE response of one generation: the frames emitted so far, then the
/// live ones. A generation that already reached `done`/`error` replays its
/// history and closes immediately instead of waiting on an idle keepalive.
fn generation_response(
    shutdown: watch::Receiver<bool>,
    history: Vec<GenerationEvent>,
    live: broadcast::Receiver<GenerationEvent>,
) -> Response {
    if history.iter().any(is_terminal) {
        let mut frames = Vec::with_capacity(history.len());
        for event in &history {
            frames.push(Ok::<_, Infallible>(encode_event(event)));
            if is_terminal(event) {
                break;
            }
        }
        return sse_response(Body::from_stream(tokio_stream::iter(frames)));
    }
    sse_response(Body::from_stream(generation_event_stream(
        history, live, shutdown,
    )))
}

type GenerationState = (
    VecDeque<GenerationEvent>,
    BroadcastStream<GenerationEvent>,
    tokio::time::Interval,
    watch::Receiver<bool>,
    bool,
    bool,
);

/// History frames, then live broadcast frames, ending after the first
/// terminal frame (`done` / `error`), on a lagged consumer, on shutdown, or
/// when the broadcast sender goes away. Idle minutes produce `: ping`.
fn generation_event_stream(
    history: Vec<GenerationEvent>,
    live: broadcast::Receiver<GenerationEvent>,
    shutdown: watch::Receiver<bool>,
) -> impl tokio_stream::Stream<Item = Result<String, Infallible>> {
    let state: GenerationState = (
        history.into(),
        BroadcastStream::new(live),
        tokio::time::interval(SSE_KEEPALIVE_INTERVAL),
        shutdown,
        false,
        false,
    );
    futures_util::stream::unfold(
        state,
        |(mut queue, mut live, mut interval, mut shutdown, mut activity, ended)| async move {
            if ended {
                return None;
            }
            if let Some(event) = queue.pop_front() {
                let terminal = is_terminal(&event);
                let frame = encode_event(&event);
                return Some((
                    Ok(frame),
                    (queue, live, interval, shutdown, true, terminal),
                ));
            }
            loop {
                tokio::select! {
                    _ = shutdown.changed() => return None,
                    next = futures_util::StreamExt::next(&mut live) => match next {
                        Some(Ok(event)) => {
                            let terminal = is_terminal(&event);
                            let frame = encode_event(&event);
                            return Some((Ok(frame), (queue, live, interval, shutdown, true, terminal)));
                        }
                        Some(Err(BroadcastStreamRecvError::Lagged(_))) => {
                            return Some((
                                Ok(truncated_frame()),
                                (queue, live, interval, shutdown, activity, true),
                            ));
                        }
                        None => return None,
                    },
                    _ = interval.tick() => {
                        if activity {
                            activity = false;
                        } else {
                            return Some((
                                Ok(": ping\n\n".to_string()),
                                (queue, live, interval, shutdown, false, false),
                            ));
                        }
                    }
                }
            }
        },
    )
}

fn sse_response(body: Body) -> Response {
    Response::builder()
        .status(axum::http::StatusCode::OK)
        .header("Content-Type", "text/event-stream")
        .header("Cache-Control", "no-cache")
        .header("X-Accel-Buffering", "no")
        .body(body)
        .unwrap_or_else(|error| {
            tracing::error!("Failed to build SSE response: {error}");
            Response::builder()
                .status(axum::http::StatusCode::INTERNAL_SERVER_ERROR)
                .body(Body::empty())
                .expect("static error response")
        })
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use axum::body::to_bytes;
    use tt_application::services::generation::{Operation, Phase};

    use super::*;

    async fn body_text(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        String::from_utf8(bytes.to_vec()).expect("utf8")
    }

    fn started() -> GenerationEvent {
        GenerationEvent::Started {
            generation_id: "gen-1".to_string(),
            operation: Operation::Normal,
        }
    }

    fn delta(text: &str) -> GenerationEvent {
        GenerationEvent::Delta {
            text: text.to_string(),
            reasoning: String::new(),
        }
    }

    fn done() -> GenerationEvent {
        GenerationEvent::Done {
            generation_id: "gen-1".to_string(),
            status: Phase::Finished,
            operation: Operation::Normal,
            text: "Hello".to_string(),
            reasoning: String::new(),
            tool_calls: Vec::new(),
            usage: None,
            message_index: Some(1),
            swipe_id: Some(0),
            persisted: true,
            message_text: Some("Hello".to_string()),
            calibration: None,
        }
    }

    #[test]
    fn resource_change_frames_carry_the_revision_and_lag_emits_resync() {
        let event = crate::server::api::sync_events::ResourceChangeEvent {
            resource: "chat".to_string(),
            action: "updated".to_string(),
            target: Some("Alice/story.jsonl".to_string()),
            origin_client_id: None,
            generation_id: None,
            timestamp: "2026-01-01T00:00:00.000Z".to_string(),
            revision: 42,
        };
        let frame = resource_event_frame(&event).expect("frame");
        assert!(frame.starts_with("id: 42\nevent: resource_changed\ndata: "), "{frame}");
        assert!(frame.ends_with("\n\n"), "{frame}");
        assert_eq!(
            resync_frame(7),
            "event: resync\ndata: {\"reason\":\"lagged\",\"skipped\":7}\n\n"
        );
    }

    #[tokio::test]
    async fn events_returns_503_with_retry_after_while_the_backend_is_starting() {
        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let (server, _state, root) = crate::server::api::slash::tests::test_state("stream-events-starting").await;
        let mut server = Arc::try_unwrap(server).unwrap_or_else(|_| panic!("unique server state"));
        server.app_state = crate::server::router::AppStateSlot::new();
        let router = crate::server::api::routes().with_state(Arc::new(server));
        let response = router
            .oneshot(
                Request::builder()
                    .uri("/api/v1/events")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            response.headers().get(header::RETRY_AFTER).and_then(|value| value.to_str().ok()),
            Some("1")
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn replaying_a_finished_generation_emits_history_and_ends() {
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        // Keep the live sender alive: the replay must end on its own.
        let (_live_tx, live_rx) = broadcast::channel(8);
        let history = vec![started(), delta("Hello"), done()];
        let response = generation_response(shutdown_rx, history, live_rx);
        let body = tokio::time::timeout(Duration::from_secs(2), body_text(response))
            .await
            .expect("a finished generation replay must close after the terminal frame");
        assert!(body.contains("\"type\":\"started\""), "{body}");
        assert!(body.contains("\"type\":\"delta\""), "{body}");
        assert!(body.contains("\"type\":\"done\""), "{body}");
        assert!(!body.contains(": ping"), "finished replays do not keep alive");
    }

    #[tokio::test]
    async fn a_live_generation_stream_ends_after_its_terminal_frame() {
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let (live_tx, live_rx) = broadcast::channel(8);
        let history = vec![started()];
        let response = generation_response(shutdown_rx, history, live_rx);
        let sender = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let _ = live_tx.send(delta("Hel"));
            let _ = live_tx.send(done());
            let _ = live_tx.send(delta("after"));
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        let body = tokio::time::timeout(Duration::from_secs(2), body_text(response))
            .await
            .expect("the live stream must close after the terminal frame");
        assert!(body.contains("\"type\":\"started\""), "{body}");
        assert!(body.contains("\"type\":\"done\""), "{body}");
        assert!(!body.contains("\"text\":\"after\""), "frames after done are dropped: {body}");
        sender.abort();
    }

    #[tokio::test]
    async fn shutdown_closes_a_live_generation_stream() {
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let (_live_tx, live_rx) = broadcast::channel(8);
        let response = generation_response(shutdown_rx, vec![started()], live_rx);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let _ = shutdown_tx.send(true);
        });
        let body = tokio::time::timeout(Duration::from_secs(2), body_text(response))
            .await
            .expect("shutdown must close the connection");
        assert!(body.contains("\"type\":\"started\""), "{body}");
    }

    #[tokio::test]
    async fn a_lagged_live_subscriber_gets_the_truncation_frame_and_closes() {
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let (live_tx, live_rx) = broadcast::channel(1);
        let history = vec![started()];
        let response = generation_response(shutdown_rx, history, live_rx);
        let sender = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            // Overrun the capacity of one before the subscriber polls.
            let _ = live_tx.send(delta("a"));
            let _ = live_tx.send(delta("b"));
            let _ = live_tx.send(delta("c"));
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        let body = tokio::time::timeout(Duration::from_secs(2), body_text(response))
            .await
            .expect("a lagged generation stream must close");
        assert!(body.contains("Stream interrupted"), "{body}");
        sender.abort();
    }

    #[tokio::test]
    async fn events_replays_from_last_event_id_and_emits_history_gap_resync() {
        use axum::extract::Query;
        use http_body_util::BodyExt as _;

        let (server, state, root) =
            crate::server::api::slash::tests::test_state("stream-events-replay").await;
        crate::server::api::sync_events::publish_resource_changed(
            &state,
            &HeaderMap::new(),
            "chat",
            "updated",
            Some("Alice/story.jsonl"),
        );
        crate::server::api::sync_events::publish_resource_changed_with_generation(
            &state,
            "chat",
            "generation_started",
            Some("Alice/story.jsonl"),
            None,
            Some("gen-1".to_string()),
        );

        let mut headers = HeaderMap::new();
        headers.insert("last-event-id", HeaderValue::from_static("0"));
        let response = events(
            State(Arc::clone(&server)),
            headers,
            Query(EventsQuery {
                since_revision: None,
            }),
        )
        .await;
        assert_eq!(response.status(), axum::http::StatusCode::OK);
        let mut body = response.into_body();
        let mut frames = String::new();
        for _ in 0..2 {
            let frame = tokio::time::timeout(Duration::from_secs(1), body.frame())
                .await
                .expect("frame timeout")
                .expect("frame")
                .expect("frame body");
            if let Ok(data) = frame.into_data() {
                frames.push_str(&String::from_utf8_lossy(&data));
            }
        }
        assert!(
            frames.contains("id: 1\nevent: resource_changed"),
            "{frames}"
        );
        assert!(
            frames.contains("id: 2\nevent: resource_changed"),
            "{frames}"
        );
        assert!(frames.contains("\"generation_id\":\"gen-1\""), "{frames}");

        let response = events(
            State(Arc::clone(&server)),
            HeaderMap::new(),
            Query(EventsQuery {
                since_revision: Some(1),
            }),
        )
        .await;
        let mut body = response.into_body();
        let frame = tokio::time::timeout(Duration::from_secs(1), body.frame())
            .await
            .expect("frame timeout")
            .expect("frame")
            .expect("frame body");
        let data = match frame.into_data() {
            Ok(data) => data,
            Err(_) => panic!("expected a data frame"),
        };
        let text = String::from_utf8_lossy(&data);
        assert!(text.contains("id: 2\nevent: resource_changed"), "{text}");
        assert!(!text.contains("id: 1\n"), "{text}");

        for _ in 0..crate::server::api::sync_events::RESOURCE_EVENT_CAPACITY {
            crate::server::api::sync_events::publish_resource_changed(
                &state,
                &HeaderMap::new(),
                "chat",
                "updated",
                None,
            );
        }
        let current = 2 + crate::server::api::sync_events::RESOURCE_EVENT_CAPACITY as u64;
        let response = events(
            State(Arc::clone(&server)),
            HeaderMap::new(),
            Query(EventsQuery {
                since_revision: Some(0),
            }),
        )
        .await;
        let mut body = response.into_body();
        let frame = tokio::time::timeout(Duration::from_secs(1), body.frame())
            .await
            .expect("frame timeout")
            .expect("frame")
            .expect("frame body");
        let data = match frame.into_data() {
            Ok(data) => data,
            Err(_) => panic!("expected a data frame"),
        };
        let text = String::from_utf8_lossy(&data);
        assert_eq!(
            text,
            format!(
                "event: resync\ndata: {{\"reason\":\"history_gap\",\"current_revision\":{current}}}\n\n"
            )
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn a_second_subscriber_replays_history_and_follows_live_frames_through_done() {
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);
        let (live_tx, first_rx) = broadcast::channel(16);
        let history = std::sync::Mutex::new(Vec::new());
        let started_event = started();
        let early = delta("Hel");
        history
            .lock()
            .expect("history lock")
            .extend([started_event.clone(), early.clone()]);
        // First device was subscribed from the start and consumed these live.
        let _ = live_tx.send(started_event);
        let _ = live_tx.send(early);
        drop(first_rx);

        // Second device joins while the generation is in progress: it receives
        // the history snapshot plus the remaining live frames.
        let snapshot = history.lock().expect("history lock").clone();
        let second_rx = live_tx.subscribe();
        let response = generation_response(shutdown_rx, snapshot, second_rx);
        let sender = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            let _ = live_tx.send(delta("lo"));
            let _ = live_tx.send(done());
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        let body = tokio::time::timeout(Duration::from_secs(2), body_text(response))
            .await
            .expect("the second subscriber must close after done");
        assert!(body.contains("\"type\":\"started\""), "{body}");
        assert!(body.contains("\"text\":\"Hel\""), "{body}");
        assert!(body.contains("\"text\":\"lo\""), "{body}");
        assert!(body.contains("\"type\":\"done\""), "{body}");
        sender.abort();
    }
}
