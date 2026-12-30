use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request};
use serde_json::json;
use tower::ServiceExt;

use super::*;
use crate::server::api::routes;
use crate::server::api::slash::tests::test_state;

#[test]
fn optional_create_body_defaults_to_empty_request() {
    let request: CreateChatRequest = parse_optional_json(b"  \n").expect("empty body");
    assert!(request.file_name.is_none());
    assert!(request.messages.is_none());

    let request: CreateChatRequest =
        serde_json::from_value(json!({ "greeting": "hi" })).expect("minimal body");
    assert_eq!(request.greeting.as_deref(), Some("hi"));
}

#[test]
fn message_input_fills_defaults_for_minimal_messages() {
    let input: ChatMessageInput = serde_json::from_value(json!({
        "mes": "hello",
        "is_user": true
    }))
    .expect("minimal message");
    let message = ChatMessage::from(input);
    assert_eq!(message.mes, "hello");
    assert!(message.is_user);
    assert!(!message.is_system);
    assert!(message.extra.swipes.is_none());
}

#[test]
fn chat_payload_is_header_then_jsonl_messages() {
    let mut chat = Chat::new("Bob", "Alice");
    chat.add_message(ChatMessage::character("Alice", "Welcome"));
    let payload = encode_chat_payload(&chat).expect("payload");
    let text = String::from_utf8(payload).expect("utf8");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2);
    let header: Value = serde_json::from_str(lines[0]).expect("header json");
    assert_eq!(header["user_name"], "Bob");
    assert_eq!(header["character_name"], "Alice");
    assert!(header["chat_metadata"].is_object());
    let message: Value = serde_json::from_str(lines[1]).expect("message json");
    assert_eq!(message["mes"], "Welcome");
    assert_eq!(message["name"], "Alice");
}

#[test]
fn file_name_normalization_adds_the_jsonl_extension() {
    assert_eq!(
        normalize_file_name("2024-01-01@0000-user").expect("valid name"),
        "2024-01-01@0000-user.jsonl"
    );
    assert_eq!(normalize_file_name("  ").unwrap_err().code, "bad_request");
}

async fn request_with_headers(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
    extra_headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    for (name, value) in extra_headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .clone()
        .oneshot(builder.body(body).expect("request"))
        .await
        .expect("response");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, headers, json)
}

async fn request(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let (status, _, json) = request_with_headers(router, method, uri, body, &[]).await;
    (status, json)
}

async fn seed_character_and_chat(
    router: &Router,
    character: &str,
    chat_file: &str,
    messages: Vec<Value>,
) -> String {
    let (status, created) = request(
        router,
        Method::POST,
        "/api/v1/characters",
        Some(json!({ "name": character })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let (status, saved) = request(
        router,
        Method::PUT,
        &format!("/api/v1/chats/{character}/{chat_file}"),
        Some(json!({ "user_name": "Tester", "messages": messages })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    saved["chat_hash"]
        .as_str()
        .expect("chat_hash")
        .to_string()
}

#[tokio::test]
async fn save_enforces_base_hash_and_if_match() {
    let (server, _state, _root) = test_state("chats-lock").await;
    let router = routes().with_state(server);
    let messages = vec![
        json!({ "name": "Tester", "is_user": true, "mes": "hello" }),
        json!({ "name": "Alice", "is_user": false, "mes": "hi" }),
    ];
    let initial_hash = seed_character_and_chat(&router, "Alice", "story.jsonl", messages).await;

    let (status, headers, fetched) = request_with_headers(
        &router,
        Method::GET,
        "/api/v1/chats/Alice/story.jsonl",
        None,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{fetched}");
    assert_eq!(fetched["chat_hash"].as_str(), Some(initial_hash.as_str()));
    let expected_etag = format!("\"{initial_hash}\"");
    assert_eq!(
        headers.get(header::ETAG).and_then(|value| value.to_str().ok()),
        Some(expected_etag.as_str())
    );
    let first_id = fetched["messages"][0]["message_id"]
        .as_str()
        .expect("message_id")
        .to_string();
    assert_eq!(
        fetched["messages"][0]["extra"]["message_id"].as_str(),
        Some(first_id.as_str())
    );

    let (status, saved) = request(
        &router,
        Method::PUT,
        "/api/v1/chats/Alice/story.jsonl",
        Some(json!({
            "base_hash": initial_hash,
            "messages": [
                { "name": "Tester", "is_user": true, "mes": "edited", "message_id": first_id },
                { "name": "Alice", "is_user": false, "mes": "hi" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let updated_hash = saved["chat_hash"]
        .as_str()
        .expect("updated chat_hash")
        .to_string();
    assert_ne!(updated_hash, initial_hash);

    let (status, conflict) = request(
        &router,
        Method::PUT,
        "/api/v1/chats/Alice/story.jsonl",
        Some(json!({
            "base_hash": initial_hash,
            "messages": [{ "name": "Tester", "is_user": true, "mes": "stale write" }]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    assert_eq!(conflict["error"]["code"], "conflict");
    assert_eq!(conflict["error"]["details"]["current_hash"], updated_hash);
    assert!(conflict["error"]["details"]["latest_metadata"].is_object());
    assert_eq!(
        conflict["error"]["details"]["latest_messages"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(
        conflict["error"]["details"]["latest_messages"][0]["mes"],
        "edited"
    );

    let matching_if_match = format!("\"{updated_hash}\"");
    let (status, _, saved) = request_with_headers(
        &router,
        Method::PUT,
        "/api/v1/chats/Alice/story.jsonl",
        Some(json!({
            "messages": [
                { "name": "Tester", "is_user": true, "mes": "edited", "message_id": first_id },
                { "name": "Alice", "is_user": false, "mes": "hi" }
            ]
        })),
        &[("if-match", matching_if_match.as_str())],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    let (status, _, conflict) = request_with_headers(
        &router,
        Method::PUT,
        "/api/v1/chats/Alice/story.jsonl",
        Some(json!({
            "messages": [{ "name": "Tester", "is_user": true, "mes": "stale if-match" }]
        })),
        &[("if-match", "\"stale-hash\"")],
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
    assert_eq!(conflict["error"]["code"], "conflict");
}

#[tokio::test]
async fn get_supports_tail_and_before_pagination_with_same_chat_hash() {
    let (server, _state, _root) = test_state("chats-pagination").await;
    let router = routes().with_state(server);
    let messages: Vec<Value> = (0..5usize)
        .map(|index| {
            let is_user = index.is_multiple_of(2);
            json!({
                "name": if is_user { "Tester" } else { "Alice" },
                "is_user": is_user,
                "mes": format!("message {index}"),
            })
        })
        .collect();
    let saved_hash = seed_character_and_chat(&router, "Alice", "story.jsonl", messages).await;

    let (status, full) = request(
        &router,
        Method::GET,
        "/api/v1/chats/Alice/story.jsonl",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{full}");
    assert_eq!(full["chat_hash"], saved_hash);
    assert_eq!(full["total_messages"], 5);
    assert_eq!(full["offset"], 0);
    assert_eq!(full["has_more"], false);
    assert_eq!(full["messages"].as_array().map(Vec::len), Some(5));

    let (status, tail) = request(
        &router,
        Method::GET,
        "/api/v1/chats/Alice/story.jsonl?tail=2",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{tail}");
    assert_eq!(tail["chat_hash"], saved_hash);
    assert_eq!(tail["total_messages"], 5);
    assert_eq!(tail["offset"], 3);
    assert_eq!(tail["has_more"], true);
    assert_eq!(tail["messages"].as_array().map(Vec::len), Some(2));
    assert_eq!(
        tail["messages"][0]["message_id"],
        full["messages"][3]["message_id"]
    );
    assert_eq!(
        tail["messages"][1]["message_id"],
        full["messages"][4]["message_id"]
    );

    let (status, window) = request(
        &router,
        Method::GET,
        "/api/v1/chats/Alice/story.jsonl?tail=2&before=4",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{window}");
    assert_eq!(window["chat_hash"], saved_hash);
    assert_eq!(window["total_messages"], 5);
    assert_eq!(window["offset"], 2);
    assert_eq!(window["has_more"], true);
    assert_eq!(window["messages"][0]["mes"], "message 2");
    assert_eq!(window["messages"][1]["mes"], "message 3");
    assert_eq!(
        window["messages"][0]["message_id"],
        full["messages"][2]["message_id"]
    );
}

#[tokio::test]
async fn checkpoint_rolls_back_and_saves_sibling_branch() {
    let (server, _state, _root) = test_state("chats-checkpoint").await;
    let router = routes().with_state(server.clone());
    let messages: Vec<Value> = (0..4usize)
        .map(|index| {
            let is_user = index.is_multiple_of(2);
            json!({
                "name": if is_user { "Tester" } else { "Alice" },
                "is_user": is_user,
                "mes": format!("message {index}"),
            })
        })
        .collect();
    seed_character_and_chat(&router, "Alice", "story.jsonl", messages).await;

    let response = checkpoint(
        State(server.clone()),
        HeaderMap::new(),
        Ok(Json(CheckpointRequest {
            character: "Alice".to_string(),
            chat_file: "story.jsonl".to_string(),
            keep_until_index: 1,
            save_branch: true,
            branch_label: Some("before edit".to_string()),
        })),
    )
    .await
    .expect("checkpoint")
    .0;
    assert!(response.restored);
    assert_eq!(response.character, "Alice");
    assert_eq!(response.chat_file, "story.jsonl");
    assert_eq!(response.remaining_messages, 2);
    let branch_file = response.branch_file.clone().expect("branch_file");
    assert!(branch_file.starts_with("story#branch-"), "{branch_file}");
    assert!(branch_file.ends_with(".jsonl"), "{branch_file}");
    assert!(branch_file.contains("before-edit"), "{branch_file}");

    let (status, restored) = request(
        &router,
        Method::GET,
        "/api/v1/chats/Alice/story.jsonl",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(restored["total_messages"], 2);
    assert_eq!(restored["chat_hash"], response.chat_hash);
    assert_eq!(restored["messages"][0]["mes"], "message 0");
    assert_eq!(restored["messages"][1]["mes"], "message 1");

    let branch_path = branch_file.replace('#', "%23");
    let (status, branch) = request(
        &router,
        Method::GET,
        &format!("/api/v1/chats/Alice/{branch_path}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{branch}");
    assert_eq!(branch["total_messages"], 4);
    assert_eq!(branch["messages"][3]["mes"], "message 3");

    let no_op = checkpoint(
        State(server.clone()),
        HeaderMap::new(),
        Ok(Json(CheckpointRequest {
            character: "Alice".to_string(),
            chat_file: "story.jsonl".to_string(),
            keep_until_index: 1,
            save_branch: true,
            branch_label: None,
        })),
    )
    .await
    .expect("no-op checkpoint")
    .0;
    assert_eq!(no_op.remaining_messages, 2);
    assert!(no_op.branch_file.is_none());

    let no_branch = checkpoint(
        State(server),
        HeaderMap::new(),
        Ok(Json(CheckpointRequest {
            character: "Alice".to_string(),
            chat_file: "story.jsonl".to_string(),
            keep_until_index: 0,
            save_branch: false,
            branch_label: None,
        })),
    )
    .await
    .expect("checkpoint without branch")
    .0;
    assert_eq!(no_branch.remaining_messages, 1);
    assert!(no_branch.branch_file.is_none());
}
