use serde_json::json;

use super::*;

use tt_application::services::chat_state_service::{self, ChatInteractiveState};
use tt_application::services::generation::ToolCall;
use tt_application::services::pi_tools;

#[tokio::test]
async fn invalid_or_non_normal_attachments_are_rejected_before_any_chat_write() {
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode};
    use tower::ServiceExt;

    let (server, _state, root) = crate::server::api::slash::tests::test_state("generation-attachments").await;
    let router = crate::server::api::routes().with_state(server);

    let send = |body: Value| {
        let router = router.clone();
        async move {
            let response = router
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/api/v1/generation/start")
                        .header("content-type", "application/json")
                        .body(Body::from(body.to_string()))
                        .expect("request"),
                )
                .await
                .expect("response");
            let status = response.status();
            let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
            (status, serde_json::from_slice::<Value>(&bytes).expect("json"))
        }
    };

    let (status, json) = send(json!({
        "character": "Alice",
        "chat": "Story.jsonl",
        "attachments": [{
            "id": "img-1",
            "kind": "image",
            "name": "bad.png",
            "mime_type": "image/png",
            "data_url": "https://example.com/bad.png"
        }]
    }))
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
    assert_eq!(json["error"]["code"], "bad_request");
    assert!(json["error"]["message"].as_str().unwrap_or_default().contains("data:image"));

    let (status, json) = send(json!({
        "character": "Alice",
        "chat": "Story.jsonl",
        "operation": "swipe",
        "attachments": [{
            "id": "img-1",
            "kind": "image",
            "name": "ok.png",
            "mime_type": "image/png",
            "data_url": "data:image/png;base64,AAAA"
        }]
    }))
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
    assert_eq!(json["error"]["code"], "bad_request");
    assert!(json["error"]["message"].as_str().unwrap_or_default().contains("Attachments"));

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn generation_started_event_carries_the_stream_id_for_cross_device_follow() {
    use crate::server::api::sync_events;

    let (_server, state, root) =
        crate::server::api::slash::tests::test_state("generation-started-event").await;
    let mut events = state.resource_events.subscribe();
    sync_events::publish_resource_changed_with_generation(
        &state,
        "chat",
        "generation_started",
        Some("Alice/story.jsonl"),
        Some("desktop".to_string()),
        Some("gen-follow".to_string()),
    );
    let event = events.try_recv().expect("broadcast");
    assert_eq!(event.resource, "chat");
    assert_eq!(event.action, "generation_started");
    assert_eq!(event.target.as_deref(), Some("Alice/story.jsonl"));
    assert_eq!(event.origin_client_id.as_deref(), Some("desktop"));
    assert_eq!(event.generation_id.as_deref(), Some("gen-follow"));
    assert_eq!(event.revision, 1);

    let replayed = sync_events::replay_since(&state, 0).expect("ring covers revision 0");
    assert_eq!(replayed, vec![event]);
    let json = serde_json::to_string(&replayed[0]).expect("json");
    assert!(json.contains("\"generation_id\":\"gen-follow\""), "{json}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn attachments_alone_make_an_empty_text_user_message_eligible_to_append() {
    use tt_application::services::prompt_assembly::{AttachmentKind, ChatAttachment};

    let image = ChatAttachment {
        id: "img-1".to_string(),
        kind: AttachmentKind::Image,
        name: "screen.png".to_string(),
        mime_type: "image/png".to_string(),
        data_url: Some("data:image/png;base64,AAAA".to_string()),
        text_content: None,
    };
    assert_eq!(user_message_content(Some("hello"), &[]), Some("hello".to_string()));
    assert_eq!(user_message_content(None, std::slice::from_ref(&image)), Some(String::new()));
    assert_eq!(user_message_content(Some("   "), &[image]), Some(String::new()));
    assert_eq!(user_message_content(Some("   "), &[]), None);
    assert_eq!(user_message_content(None, &[]), None);
}

#[test]
fn attachments_default_to_empty_and_deserialize_into_the_start_request() {
    let minimal: GenerationStartRequest = serde_json::from_value(json!({})).expect("minimal");
    assert!(minimal.attachments.is_empty());

    let request: GenerationStartRequest = serde_json::from_value(json!({
        "character": "Alice",
        "chat": "Story.jsonl",
        "attachments": [{
            "id": "img-1",
            "kind": "image",
            "name": "screen.png",
            "mime_type": "image/png",
            "data_url": "data:image/png;base64,AAAA"
        }, {
            "id": "txt-1",
            "kind": "text",
            "name": "notes.md",
            "mime_type": "text/markdown",
            "text_content": "hello"
        }]
    }))
    .expect("request");
    assert_eq!(request.attachments.len(), 2);
    assert_eq!(
        request.attachments[0].kind,
        tt_application::services::prompt_assembly::AttachmentKind::Image
    );
    assert_eq!(request.attachments[1].text_content.as_deref(), Some("hello"));
}

#[test]
fn a_start_request_reads_its_scope_defaults_and_explicit_stream_id() {
    let request: GenerationStartRequest = serde_json::from_value(json!({
        "character": "Alice",
        "chat": "Story.jsonl",
        "user_name": "Bob",
        "preset": "Default",
        "operation": "swipe",
        "text": "Hello",
        "quiet_prompt": "be brief",
        "max_context": 4096,
        "max_reply": 512,
        "stream_id": "gen-1"
    }))
    .expect("request");
    assert_eq!(request.scope.character.as_deref(), Some("Alice"));
    assert_eq!(request.scope.chat.as_deref(), Some("Story.jsonl"));
    assert_eq!(request.scope.user_name.as_deref(), Some("Bob"));
    assert_eq!(request.scope.preset.as_deref(), Some("Default"));
    assert_eq!(request.operation, "swipe");
    assert_eq!(request.text.as_deref(), Some("Hello"));
    assert_eq!(request.quiet_prompt.as_deref(), Some("be brief"));
    assert_eq!(request.max_context, Some(4096));
    assert_eq!(request.max_reply, Some(512));
    assert_eq!(request.stream_id.as_deref(), Some("gen-1"));

    let minimal: GenerationStartRequest = serde_json::from_value(json!({})).expect("minimal");
    assert_eq!(minimal.operation, "normal");
    assert!(minimal.text.is_none() && minimal.scope.character.is_none());
    assert!(minimal.delegated_tools.is_empty());
    assert!(minimal.enable_tools.is_none());
    assert!(minimal.enabled_tools.is_none());
    assert!(minimal.max_tool_rounds.is_none());
    assert!(minimal.consume_widget_events.is_none());
}

#[tokio::test]
async fn host_pi_tool_executor_round_trips_state_through_the_chat_metadata() {
    use crate::server::api::assistant::{self, AssistantEnsureRequest};

    let (server, state, root) =
        crate::server::api::slash::tests::test_state("host-pi-tools").await;
    let Json(ensured) = assistant::ensure(
        State(Arc::clone(&server)),
        axum::http::HeaderMap::new(),
        Ok(Json(AssistantEnsureRequest {
            create_chat: true,
            title: Some("Tools".to_string()),
            system_prompt: Some("You are a smoke assistant.".to_string()),
        })),
    )
    .await
    .expect("assistant chat");
    let character = ensured.character.name.clone();
    let chat = ensured.chat.expect("chat file");
    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(&character, &chat)
        .await
        .expect("chat metadata");
    let executor = HostPiToolExecutor {
        interactive: Mutex::new(interactive::interactive_state_from_metadata(&metadata)),
        patch_log: Mutex::new(Vec::new()),
        pending_event_ids: Vec::new(),
        messages: Vec::new(),
        state: Arc::clone(&state),
        events: Arc::clone(&server.events),
        character: character.clone(),
        chat: chat.clone(),
        enabled: vec!["update_state".to_string()],
    };
    assert!(executor.is_local("update_state"));
    assert!(!executor.is_local("roll_dice"));
    assert_eq!(executor.tool_schemas().len(), 1);

    let call = ToolCall {
        index: 0,
        id: Some("call_1".to_string()),
        name: Some("update_state".to_string()),
        arguments: json!({ "patch": { "hp": 7 }, "reason": "tool" }).to_string(),
    };
    let outcome = executor.execute_local(&call).await;
    assert!(outcome.ok, "{}", outcome.content);
    assert_eq!(outcome.card_kind.as_deref(), Some("state"));

    let mut events = server.events.subscribe();
    executor.finish().await.expect("finish persists the state");
    let published = events.try_recv().expect("chat_state_updated event");
    assert_eq!(published.event, "chat_state_updated");

    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(&character, &chat)
        .await
        .expect("chat metadata after finish");
    let persisted = interactive::interactive_state_from_metadata(&metadata);
    assert_eq!(persisted.state["hp"], json!(7));
    assert_eq!(persisted.version, json!(1));
    assert_eq!(
        metadata.pointer("/extensions/rusttavern/assistant_system_prompt"),
        Some(&json!("You are a smoke assistant.")),
        "sibling keys in the rusttavern namespace survive"
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn host_pi_tool_executor_replays_patch_log_onto_latest_state() {
    use crate::server::api::assistant::{self, AssistantEnsureRequest};

    let (server, state, root) =
        crate::server::api::slash::tests::test_state("host-pi-concurrent-patch").await;
    let Json(ensured) = assistant::ensure(
        State(Arc::clone(&server)),
        axum::http::HeaderMap::new(),
        Ok(Json(AssistantEnsureRequest {
            create_chat: true,
            title: Some("Concurrent".to_string()),
            system_prompt: Some("You are a smoke assistant.".to_string()),
        })),
    )
    .await
    .expect("assistant chat");
    let character = ensured.character.name.clone();
    let chat = ensured.chat.expect("chat file");
    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(&character, &chat)
        .await
        .expect("chat metadata");
    let executor = HostPiToolExecutor {
        interactive: Mutex::new(interactive::interactive_state_from_metadata(&metadata)),
        patch_log: Mutex::new(Vec::new()),
        pending_event_ids: Vec::new(),
        messages: Vec::new(),
        state: Arc::clone(&state),
        events: Arc::clone(&server.events),
        character: character.clone(),
        chat: chat.clone(),
        enabled: vec!["update_state".to_string()],
    };

    // Another writer updates the state after the executor loaded its snapshot.
    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(&character, &chat)
        .await
        .expect("chat metadata");
    let mut live = interactive::interactive_state_from_metadata(&metadata);
    chat_state_service::apply_state_patch(
        &mut live,
        &json!({ "chips": 90, "dealer": "stand" }),
        "concurrent".to_string(),
        "test".to_string(),
    );
    interactive::persist_interactive_state(&state, &character, &chat, &live)
        .await
        .expect("concurrent write");

    let call = ToolCall {
        index: 0,
        id: Some("call_state".to_string()),
        name: Some("update_state".to_string()),
        arguments: json!({
            "patch": { "chips": 80, "hit": true },
            "reason": "player hit"
        })
        .to_string(),
    };
    let outcome = executor.execute_local(&call).await;
    assert!(outcome.ok, "{}", outcome.content);

    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(&character, &chat)
        .await
        .expect("chat metadata before finish");
    let before_finish = interactive::interactive_state_from_metadata(&metadata);
    assert_eq!(
        before_finish.state["chips"],
        json!(90),
        "executing the tool does not overwrite persisted state before finish"
    );

    executor.finish().await.expect("finish replays the patch");
    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(&character, &chat)
        .await
        .expect("chat metadata after finish");
    let persisted = interactive::interactive_state_from_metadata(&metadata);
    assert_eq!(persisted.state["chips"], json!(80));
    assert_eq!(persisted.state["hit"], json!(true));
    assert_eq!(persisted.state["dealer"], json!("stand"), "concurrent updates survive");
    assert_eq!(persisted.version, 2);
    assert_eq!(
        metadata.pointer("/extensions/rusttavern/assistant_system_prompt"),
        Some(&json!("You are a smoke assistant.")),
        "sibling keys in the rusttavern namespace survive"
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn host_pi_tool_executor_consumes_only_the_injected_event_ids() {
    use crate::server::api::assistant::{self, AssistantEnsureRequest};

    let (server, state, root) =
        crate::server::api::slash::tests::test_state("host-pi-event-consume").await;
    let Json(ensured) = assistant::ensure(
        State(Arc::clone(&server)),
        axum::http::HeaderMap::new(),
        Ok(Json(AssistantEnsureRequest {
            create_chat: true,
            title: Some("Events".to_string()),
            system_prompt: None,
        })),
    )
    .await
    .expect("assistant chat");
    let character = ensured.character.name.clone();
    let chat = ensured.chat.expect("chat file");
    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(&character, &chat)
        .await
        .expect("chat metadata");
    let mut interactive = interactive::interactive_state_from_metadata(&metadata);
    for id in ["evt-1", "evt-2"] {
        chat_state_service::push_widget_event(
            &mut interactive,
            chat_state_service::WidgetEvent {
                id: id.to_string(),
                source: "widget".to_string(),
                event: "click".to_string(),
                summary: format!("pending-{id}"),
                created_at: "2026-01-01T00:00:00.000Z".to_string(),
                ..Default::default()
            },
        );
    }
    interactive::persist_interactive_state(&state, &character, &chat, &interactive)
        .await
        .expect("persist pending events");

    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(&character, &chat)
        .await
        .expect("chat metadata");
    let executor = HostPiToolExecutor {
        interactive: Mutex::new(interactive::interactive_state_from_metadata(&metadata)),
        patch_log: Mutex::new(Vec::new()),
        pending_event_ids: vec!["evt-1".to_string()],
        messages: Vec::new(),
        state: Arc::clone(&state),
        events: Arc::clone(&server.events),
        character: character.clone(),
        chat: chat.clone(),
        enabled: Vec::new(),
    };

    // A new event arrives after prompt assembly; it must stay pending.
    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(&character, &chat)
        .await
        .expect("chat metadata");
    let mut live = interactive::interactive_state_from_metadata(&metadata);
    chat_state_service::push_widget_event(
        &mut live,
        chat_state_service::WidgetEvent {
            id: "evt-3".to_string(),
            source: "widget".to_string(),
            event: "click".to_string(),
            summary: "late".to_string(),
            created_at: "2026-01-01T00:00:01.000Z".to_string(),
            ..Default::default()
        },
    );
    interactive::persist_interactive_state(&state, &character, &chat, &live)
        .await
        .expect("persist late event");

    let mut events = server.events.subscribe();
    executor.finish().await.expect("finish consumes exact events");
    let published = events.try_recv().expect("chat_state_updated event");
    assert_eq!(published.event, "chat_state_updated");

    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(&character, &chat)
        .await
        .expect("chat metadata after finish");
    let persisted = interactive::interactive_state_from_metadata(&metadata);
    let consumed = |id: &str| {
        persisted
            .widget_events
            .iter()
            .find(|event| event.id == id)
            .map(|event| event.consumed)
    };
    assert_eq!(consumed("evt-1"), Some(true), "the injected event is consumed");
    assert_eq!(consumed("evt-2"), Some(false), "other pending events stay pending");
    assert_eq!(consumed("evt-3"), Some(false), "events added after assembly stay pending");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_failed_generation_leaves_pending_widget_events_unconsumed() {
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode};
    use tower::ServiceExt;

    let (server, state, root) =
        crate::server::api::slash::tests::test_state("generation-pending-events").await;
    let router = crate::server::api::routes().with_state(Arc::clone(&server));
    let call = |method: Method, uri: &'static str, body: Value| {
        let router = router.clone();
        async move {
            let response = router
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(uri)
                        .header("content-type", "application/json")
                        .body(Body::from(body.to_string()))
                        .expect("request"),
                )
                .await
                .expect("response");
            let status = response.status();
            let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
            (status, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
        }
    };

    let (status, ensured) = call(
        Method::POST,
        "/api/v1/assistant/ensure",
        json!({ "create_chat": true, "title": "Pending" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ensured}");
    let character = ensured["character"]["name"].as_str().expect("character name").to_string();
    let chat = ensured["chat"].as_str().expect("chat file").to_string();

    let (status, recorded) = call(
        Method::POST,
        "/api/v1/interactive/events",
        json!({
            "character": character,
            "chat": chat,
            "source": "widget",
            "event": "click",
            "summary": "pending-click"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{recorded}");
    let event_id = recorded["event"]["id"].as_str().expect("event id").to_string();

    let (status, settings) = call(
        Method::PATCH,
        "/api/v1/settings",
        json!({
            "patch": {
                "custom_model": "gpt",
                "custom_url": "http://127.0.0.1:1/v1",
                "custom_api_format": "openai_compat",
                "openai_max_tokens": 16,
                "prompts": [
                    { "identifier": "main", "name": "Main", "content": "Main" },
                    { "identifier": "chatHistory", "marker": true }
                ],
                "prompt_order": [{
                    "character_id": 100001,
                    "order": [
                        { "identifier": "main", "enabled": true },
                        { "identifier": "chatHistory", "enabled": true }
                    ]
                }]
            }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{settings}");

    let (status, started) = call(
        Method::POST,
        "/api/v1/generation/start",
        json!({
            "character": character,
            "chat": chat,
            "operation": "normal",
            "text": "hello"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{started}");
    let generation_id = started["generation_id"].as_str().expect("generation id").to_string();
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        state.services.generation_service.wait(&generation_id),
    )
    .await
    .expect("the generation ends promptly");
    assert!(result.is_err(), "the unreachable endpoint fails the generation: {result:?}");

    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(&character, &chat)
        .await
        .expect("chat metadata");
    let interactive = interactive::interactive_state_from_metadata(&metadata);
    let event = interactive
        .widget_events
        .iter()
        .find(|event| event.id == event_id)
        .expect("the event is still stored");
    assert!(!event.consumed, "a failed generation must not consume pending events");

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn pending_widget_event_ids_reads_only_unconsumed_events() {
    let mut interactive = ChatInteractiveState::default();
    interactive.widget_events.push(chat_state_service::WidgetEvent {
        id: "old".to_string(),
        consumed: true,
        ..Default::default()
    });
    interactive.widget_events.push(chat_state_service::WidgetEvent {
        id: "fresh".to_string(),
        ..Default::default()
    });
    let metadata = json!({ "extensions": { "rusttavern": { "interactive": interactive } } });
    assert_eq!(pending_widget_event_ids(&metadata), vec!["fresh".to_string()]);
}

#[test]
fn resolve_enabled_tools_handles_switches_and_requested_names() {
    let request = |enable_tools: Option<bool>, enabled_tools: Option<Vec<&str>>| {
        let mut request: GenerationStartRequest =
            serde_json::from_value(json!({})).expect("minimal");
        request.enable_tools = enable_tools;
        request.enabled_tools =
            enabled_tools.map(|names| names.into_iter().map(str::to_string).collect());
        resolve_enabled_tools(&request)
    };

    assert_eq!(
        request(Some(true), None),
        pi_tools::BUILTIN_TOOL_NAMES
            .iter()
            .map(|name| (*name).to_string())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        request(None, Some(vec!["roll_dice", "not_a_tool", "calc"])),
        vec!["roll_dice".to_string(), "calc".to_string()]
    );
    assert!(request(Some(false), Some(vec!["roll_dice"])).is_empty());
    assert!(request(None, None).is_empty());
}

#[test]
fn an_omitted_operation_defaults_to_normal_and_a_generated_id_is_a_uuid() {
    let request: GenerationStartRequest = serde_json::from_value(json!({
        "character": "Alice",
        "chat": "Story.jsonl"
    }))
    .expect("request");
    assert_eq!(request.operation, "normal");
    let validated = validate_request(&request).expect("valid");
    assert_eq!(validated.operation, Operation::Normal);
    assert_eq!(validated.character, "Alice");
    assert_eq!(validated.chat.as_deref(), Some("Story.jsonl"));
    assert_eq!(validated.generation_id.len(), 36, "a v4 UUID");
    assert!(uuid::Uuid::parse_str(&validated.generation_id).is_ok());
}

#[test]
fn an_explicit_stream_id_is_the_generation_id() {
    let request: GenerationStartRequest = serde_json::from_value(json!({
        "character": "Alice",
        "chat": "Story.jsonl",
        "stream_id": "  gen-7  "
    }))
    .expect("request");
    let validated = validate_request(&request).expect("valid");
    assert_eq!(validated.generation_id, "gen-7");
}

#[test]
fn unknown_operations_are_rejected_before_anything_else() {
    let request: GenerationStartRequest = serde_json::from_value(json!({
        "character": "Alice",
        "chat": "Story.jsonl",
        "operation": "teleport"
    }))
    .expect("request");
    let error = validate_request(&request).err().expect("error");
    assert_eq!(error.status, axum::http::StatusCode::BAD_REQUEST);
    assert_eq!(error.code, "bad_request");
    assert!(error.message.contains("teleport"));
}

#[test]
fn a_missing_character_or_chat_is_a_bad_request() {
    let request: GenerationStartRequest = serde_json::from_value(json!({
        "chat": "Story.jsonl"
    }))
    .expect("request");
    let error = validate_request(&request).err().expect("error");
    assert_eq!(error.code, "bad_request");
    assert!(error.message.contains("character"));

    let request: GenerationStartRequest = serde_json::from_value(json!({
        "character": "Alice",
        "operation": "normal"
    }))
    .expect("request");
    let error = validate_request(&request).err().expect("error");
    assert_eq!(error.code, "bad_request");
    assert!(error.message.contains("chat"));

    let blank_chat: GenerationStartRequest = serde_json::from_value(json!({
        "character": "Alice",
        "chat": "   "
    }))
    .expect("request");
    assert!(validate_request(&blank_chat).is_err());
}

#[test]
fn impersonate_does_not_require_a_chat() {
    let request: GenerationStartRequest = serde_json::from_value(json!({
        "character": "Alice",
        "operation": "impersonate"
    }))
    .expect("request");
    let validated = validate_request(&request).expect("valid");
    assert_eq!(validated.operation, Operation::Impersonate);
    assert_eq!(validated.chat, None);
}

#[test]
fn tool_result_request_reads_its_fields_and_defaults() {
    let request: ToolResultSubmitRequest = serde_json::from_value(json!({
        "call_id": "call_bet",
        "ok": true,
        "content": "Bet placed.",
        "data": { "chips": 90 },
        "card_kind": "table"
    }))
    .expect("tool result");
    assert_eq!(request.call_id, "call_bet");
    assert!(request.ok);
    assert_eq!(request.content, "Bet placed.");
    assert_eq!(request.data["chips"], json!(90));
    assert_eq!(request.card_kind.as_deref(), Some("table"));

    let minimal: ToolResultSubmitRequest = serde_json::from_value(json!({
        "call_id": "call_1",
        "ok": false,
        "content": "err"
    }))
    .expect("minimal tool result");
    assert_eq!(minimal.data, Value::Null);
    assert_eq!(minimal.card_kind, None);
}

#[test]
fn branch_request_requires_character_and_chat() {
    let request: GenerationBranchRequest = serde_json::from_value(json!({
        "character": "Alice",
        "chat": "Story.jsonl",
        "upto": 2,
        "swipe_id": 1
    }))
    .expect("request");
    assert_eq!(request.character, "Alice");
    assert_eq!(request.chat, "Story.jsonl");
    assert_eq!(request.upto, Some(2));
    assert_eq!(request.swipe_id, Some(1));
    assert!(serde_json::from_value::<GenerationBranchRequest>(json!({ "character": "Alice" })).is_err());
}

#[test]
fn is_first_reply_follows_the_operation_target() {
    assert!(is_first_reply(Operation::Normal, 0));
    assert!(!is_first_reply(Operation::Normal, 1));
    assert!(is_first_reply(Operation::Impersonate, 0));
    assert!(!is_first_reply(Operation::Impersonate, 1));
    assert!(is_first_reply(Operation::Regenerate, 1));
    assert!(!is_first_reply(Operation::Regenerate, 2));
    assert!(is_first_reply(Operation::Swipe, 1));
    assert!(!is_first_reply(Operation::Continue, 2));
}

#[test]
fn the_start_response_serializes_its_status_and_calibration() {
    let response = GenerationStartResponse {
        generation_id: "gen-1".to_string(),
        stream_id: "gen-1".to_string(),
        operation: Operation::Normal,
        status: "starting",
        estimated_prompt_tokens: 42,
        calibration: Calibration::NEUTRAL,
    };
    let value: Value = serde_json::to_value(&response).expect("json");
    assert_eq!(value["generation_id"], json!("gen-1"));
    assert_eq!(value["stream_id"], json!("gen-1"));
    assert_eq!(value["operation"], json!("normal"));
    assert_eq!(value["status"], json!("starting"));
    assert_eq!(value["estimated_prompt_tokens"], json!(42));
    assert_eq!(value["calibration"], json!({ "ratio": 1.0, "samples": 0 }));
}
