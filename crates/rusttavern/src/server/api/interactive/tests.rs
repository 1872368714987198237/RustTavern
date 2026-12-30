use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};
use tower::ServiceExt;
use tt_application::services::chat_state_service::ReactionMode;

use super::*;

#[test]
fn dice_roll_request_reads_its_optional_fields() {
    let request: DiceRollRequest = serde_json::from_value(json!({
        "formula": "2d20kh1+5",
        "label": "感知检定",
        "dc": 15,
        "record_event": true
    }))
    .expect("dice request");
    assert_eq!(request.formula, "2d20kh1+5");
    assert_eq!(request.label.as_deref(), Some("感知检定"));
    assert_eq!(request.dc, Some(15));
    assert_eq!(request.target_under, None);
    assert_eq!(request.secret, None);
    assert_eq!(request.record_event, Some(true));

    let minimal: DiceRollRequest =
        serde_json::from_value(json!({ "formula": "1d6" })).expect("minimal");
    assert_eq!(minimal.record_event, None);
    assert_eq!(minimal.character, None);
}

#[test]
fn interactive_state_reads_from_chat_metadata_and_ignores_foreign_shapes() {
    let metadata = json!({
        "extensions": {
            "rusttavern": {
                "topic_title": "Blackjack",
                "interactive": {
                    "state": { "chips": 100 },
                    "version": 3,
                    "reaction_mode": "auto"
                }
            }
        }
    });
    let interactive = interactive_state_from_metadata(&metadata);
    assert_eq!(interactive.version, 3);
    assert_eq!(interactive.state["chips"], json!(100));
    assert_eq!(interactive.reaction_mode, ReactionMode::Auto);
    assert!(interactive_state_from_metadata(&json!({})).state.is_empty());
    assert!(interactive_state_from_metadata(&json!({ "extensions": [] })).state.is_empty());
}

#[test]
fn query_locator_requires_both_character_and_chat() {
    assert_eq!(
        query_locator(Some(" Alice "), Some(" chat.jsonl ")).expect("locator"),
        ("Alice".to_string(), "chat.jsonl".to_string())
    );
    assert_eq!(
        query_locator(Some("   "), Some("chat.jsonl"))
            .expect_err("blank character")
            .message,
        "character is required"
    );
    assert_eq!(
        query_locator(Some("Alice"), None)
            .expect_err("missing chat")
            .message,
        "chat is required"
    );
}

async fn call(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(match body {
            Some(body) => Body::from(body.to_string()),
            None => Body::empty(),
        })
        .expect("request");
    let response = router
        .clone()
        .oneshot(request)
        .await
        .expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    let json = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
    (status, json)
}

#[tokio::test]
async fn interactive_routes_round_trip_state_events_prompt_and_recall() {
    let (server, _state, root) =
        crate::server::api::slash::tests::test_state("interactive-routes").await;
    let router = crate::server::api::routes().with_state(server);
    let encode = |value: &str| utf8_percent_encode(value, NON_ALPHANUMERIC).to_string();

    let (status, ensured) = call(
        &router,
        Method::POST,
        "/api/v1/assistant/ensure",
        Some(json!({
            "create_chat": true,
            "title": "Smoke",
            "system_prompt": "You are a smoke assistant."
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ensured}");
    let character = ensured["character"]["name"].as_str().expect("character name").to_string();
    let chat = ensured["chat"].as_str().expect("chat file").to_string();

    let (status, patched) = call(
        &router,
        Method::PATCH,
        "/api/v1/interactive/state",
        Some(json!({
            "character": character,
            "chat": chat,
            "patch": { "hp": 12, "location": "黑森林" },
            "reason": "init",
            "source": "test"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert_eq!(patched["version"], json!(1));
    assert_eq!(patched["state"]["hp"], json!(12));

    // The topic system prompt lives beside `interactive` in the same namespace.
    let (status, saved_chat) = call(
        &router,
        Method::GET,
        &format!("/api/v1/chats/{}/{}", encode(&character), encode(&chat)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved_chat}");
    assert_eq!(
        saved_chat["chat_metadata"]["extensions"]["rusttavern"]["assistant_system_prompt"],
        json!("You are a smoke assistant.")
    );

    let (status, dice) = call(
        &router,
        Method::POST,
        "/api/v1/dice/roll",
        Some(json!({
            "formula": "2d20kh1+5",
            "dc": 15,
            "character": character,
            "chat": chat,
            "record_event": true
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{dice}");
    assert_eq!(dice["result"]["dc"], json!(15));
    assert_eq!(dice["widget_event"]["event"], json!("dice_rolled"));
    assert_eq!(dice["widget_event"]["source"], json!("dice"));

    let (status, recorded) = call(
        &router,
        Method::POST,
        "/api/v1/interactive/events",
        Some(json!({
            "character": character,
            "chat": chat,
            "source": "widget",
            "event": "click",
            "summary": "clicked",
            "state_patch": { "clicks": 1 }
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{recorded}");
    assert_eq!(recorded["effective_reaction"], json!("queue"));
    assert_eq!(recorded["state"]["version"], json!(2));
    assert_eq!(recorded["state"]["state"]["clicks"], json!(1));

    let oversized = || json!({ "blob": "x".repeat(chat_state_service::MAX_STATE_PATCH_BYTES) });
    let (status, rejected) = call(
        &router,
        Method::PATCH,
        "/api/v1/interactive/state",
        Some(json!({
            "character": character,
            "chat": chat,
            "patch": oversized()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{rejected}");
    assert!(
        rejected["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("maximum"),
        "{rejected}"
    );

    let (status, rejected) = call(
        &router,
        Method::POST,
        "/api/v1/interactive/events",
        Some(json!({
            "character": character,
            "chat": chat,
            "source": "widget",
            "event": "oversized",
            "state_patch": oversized()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{rejected}");
    assert!(
        rejected["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .contains("maximum"),
        "{rejected}"
    );

    // The test profile starts without a preset; give the assembler a
    // minimal prompt order with a chat history so the injection is visible.
    let (status, settings) = call(
        &router,
        Method::PATCH,
        "/api/v1/settings",
        Some(json!({
            "patch": {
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
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{settings}");

    let (status, assembled) = call(
        &router,
        Method::POST,
        "/api/v1/prompt/assemble",
        Some(json!({
            "character": character,
            "chat": chat,
            "messages": [{ "role": "user", "content": "hello" }],
            "max_context": 8000
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{assembled}");
    let messages = assembled["messages"].as_array().expect("messages");
    assert!(
        messages.iter().any(|message| {
            message["content"]
                .as_str()
                .is_some_and(|content| content.contains("[实时状态与互动事件]") && content.contains("clicks"))
        }),
        "live state is injected into the prompt: {assembled}"
    );

    let query = format!("character={}&chat={}", encode(&character), encode(&chat));
    let (status, listed) = call(
        &router,
        Method::GET,
        &format!("/api/v1/interactive/events?{query}&pending_only=true"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let events = listed["events"].as_array().expect("events");
    assert_eq!(events.len(), 2);
    assert!(events.iter().all(|event| event["consumed"] == json!(false)));

    let (status, consumed) = call(
        &router,
        Method::POST,
        "/api/v1/interactive/events/consume",
        Some(json!({ "character": character, "chat": chat })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{consumed}");
    assert_eq!(consumed["consumed"].as_array().map(Vec::len), Some(2));
    assert_eq!(consumed["remaining_pending"], json!(0));

    let (status, rolled_back) = call(
        &router,
        Method::POST,
        "/api/v1/interactive/state/rollback",
        Some(json!({ "character": character, "chat": chat, "target_version": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{rolled_back}");
    assert_eq!(rolled_back["version"], json!(1));
    assert_eq!(rolled_back["state"]["hp"], json!(12));
    assert!(rolled_back["state"].get("clicks").is_none());

    let (status, recall) = call(
        &router,
        Method::POST,
        "/api/v1/interactive/recall",
        Some(json!({ "character": character, "chat": chat, "query": "hello" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{recall}");
    assert!(recall["hits"].is_array());

    let (status, tools) = call(&router, Method::GET, "/api/v1/tools", None).await;
    assert_eq!(status, StatusCode::OK, "{tools}");
    assert!(
        tools["tools"]
            .as_array()
            .is_some_and(|tools| tools.iter().any(|tool| tool["name"] == json!("roll_dice"))),
        "{tools}"
    );

    let (status, missing) = call(
        &router,
        Method::POST,
        "/api/v1/generation/__no_such_generation__/tool-result",
        Some(json!({ "call_id": "call_1", "ok": true, "content": "ok" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    assert_eq!(missing["error"]["code"], json!("not_found"));

    let _ = std::fs::remove_dir_all(root);
}
