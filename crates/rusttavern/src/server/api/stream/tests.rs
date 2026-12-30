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
