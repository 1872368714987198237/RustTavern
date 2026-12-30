use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use tt_application::dto::character_dto::UpdateCharacterDto;

use super::*;
use crate::server::api::routes;
use crate::server::api::slash::tests::test_state;

async fn request(router: &Router, method: Method, uri: &str, body: Value) -> (StatusCode, Value) {
    let response = router
        .clone()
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
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

fn settings_document() -> Value {
    json!({
        "name1": "Tester",
        "custom_model": "claude",
        "openai_max_context": 4096,
        "openai_max_tokens": 300,
        "prompts": [
            { "identifier": "main", "name": "Main", "system_prompt": true, "role": "system", "content": "PRESET MAIN" },
            { "identifier": "charDescription", "name": "Char Description", "system_prompt": true, "role": "system", "marker": true },
            { "identifier": "chatHistory", "name": "Chat History", "system_prompt": true, "role": "system", "marker": true }
        ],
        "prompt_order": [{ "character_id": 100001, "order": [
            { "identifier": "main", "enabled": true },
            { "identifier": "charDescription", "enabled": true },
            { "identifier": "chatHistory", "enabled": true }
        ] }]
    })
}

#[tokio::test]
async fn assistant_ensure_is_idempotent_creates_topics_and_prompt_assembly_honors_the_topic_prompt() {
    let (server, state, root) = test_state("assistant").await;
    std::fs::write(
        root.join("data/default-user/settings.json"),
        serde_json::to_vec(&settings_document()).expect("settings json"),
    )
    .expect("write settings");
    let router = routes().with_state(server);

    let (status, ensured) = request(
        &router,
        Method::POST,
        "/api/v1/assistant/ensure",
        json!({
            "create_chat": true,
            "title": "Topic One",
            "system_prompt": "You are a math tutor."
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ensured}");
    assert_eq!(ensured["character"]["name"], json!("助手"));
    assert_eq!(ensured["character"]["avatar"], json!("__assistant__.png"));
    assert_eq!(ensured["character"]["description"], json!("通用 AI 对话助手"));
    assert_eq!(ensured["character"]["tags"], json!(["assistant", "topic"]));
    assert_eq!(ensured["system_prompt"], json!("You are a math tutor."));
    let chat = ensured["chat"].as_str().expect("created chat").to_string();
    assert!(chat.ends_with(".jsonl"), "{chat}");

    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata("助手", &chat)
        .await
        .expect("metadata");
    assert_eq!(
        metadata.pointer("/extensions/rusttavern/topic_title"),
        Some(&json!("Topic One"))
    );
    assert_eq!(
        metadata.pointer("/extensions/rusttavern/assistant_system_prompt"),
        Some(&json!("You are a math tutor."))
    );

    let (status, again) = request(&router, Method::POST, "/api/v1/assistant/ensure", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["character"]["name"], json!("助手"));
    assert!(again["chat"].is_null(), "no second chat is created without create_chat");
    assert_eq!(again["system_prompt"], json!(DEFAULT_ASSISTANT_SYSTEM_PROMPT));

    let characters = state
        .services
        .character_service
        .get_all_characters(false)
        .await
        .expect("characters");
    assert_eq!(characters.len(), 1, "ensure does not duplicate the built-in card");

    let update: UpdateCharacterDto = serde_json::from_value(json!({
        "description": "User-edited description",
        "system_prompt": "User-edited default prompt"
    }))
    .expect("update dto");
    state
        .services
        .character_service
        .update_character("助手", update)
        .await
        .expect("update assistant card");
    let (status, edited) = request(&router, Method::POST, "/api/v1/assistant/ensure", json!({})).await;
    assert_eq!(status, StatusCode::OK, "{edited}");
    assert_eq!(edited["character"]["description"], json!("User-edited description"));
    assert_eq!(edited["system_prompt"], json!("User-edited default prompt"));

    let (status, prompt) = request(
        &router,
        Method::POST,
        "/api/v1/prompt/assemble",
        json!({ "character": "助手", "chat": chat }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{prompt}");
    let contents: Vec<&str> = prompt["messages"]
        .as_array()
        .expect("assembled messages")
        .iter()
        .filter_map(|message| message["content"].as_str())
        .collect();
    assert!(
        contents.iter().any(|content| content.contains("You are a math tutor.")),
        "the topic prompt overrides the system prompt: {contents:?}"
    );
    assert!(
        !contents
            .iter()
            .any(|content| content.contains("User-edited description") || content.contains("User-edited default prompt")),
        "the topic prompt replaces the card prompt/description: {contents:?}"
    );

    // A user turn with attachments and empty text persists through the
    // normal add-message path and reaches prompt assembly as multimodal.
    state
        .services
        .chat_service
        .add_message(tt_application::dto::chat_dto::AddMessageDto {
            character_name: "助手".to_string(),
            file_name: chat.clone(),
            is_user: true,
            content: String::new(),
            extra: None,
            attachments: vec![
                tt_application::services::prompt_assembly::ChatAttachment {
                    id: "img-1".to_string(),
                    kind: tt_application::services::prompt_assembly::AttachmentKind::Image,
                    name: "screen.png".to_string(),
                    mime_type: "image/png".to_string(),
                    data_url: Some("data:image/png;base64,AAAA".to_string()),
                    text_content: None,
                },
                tt_application::services::prompt_assembly::ChatAttachment {
                    id: "txt-1".to_string(),
                    kind: tt_application::services::prompt_assembly::AttachmentKind::Text,
                    name: "notes.md".to_string(),
                    mime_type: "text/markdown".to_string(),
                    data_url: None,
                    text_content: Some("attached notes".to_string()),
                },
            ],
        })
        .await
        .expect("append attachment message");
    let stored = state
        .services
        .chat_service
        .get_chat("助手", &chat)
        .await
        .expect("load chat");
    let last = stored.messages.last().expect("stored user message");
    assert_eq!(last.mes, "");
    assert_eq!(
        last.extra.additional["attachments"][0]["kind"],
        json!("image")
    );

    let (status, prompt_with_attachment) = request(
        &router,
        Method::POST,
        "/api/v1/prompt/assemble",
        json!({ "character": "助手", "chat": chat }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{prompt_with_attachment}");
    let attachment_message = prompt_with_attachment["messages"]
        .as_array()
        .expect("assembled messages")
        .iter()
        .find(|message| {
            message["content"]
                .as_str()
                .is_some_and(|content| content.contains("[附件: notes.md]"))
        })
        .expect("text attachment folded into message content");
    assert_eq!(
        attachment_message["attachments"][0]["data_url"],
        json!("data:image/png;base64,AAAA")
    );

    let (status, patched) = request(
        &router,
        Method::PATCH,
        "/api/v1/assistant/topic",
        json!({ "character": "助手", "chat": chat, "title": "Renamed Topic" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{patched}");
    assert_eq!(patched["character"], json!("助手"));
    assert_eq!(patched["chat"], json!(chat));
    assert_eq!(patched["title"], json!("Renamed Topic"));
    assert_eq!(patched["system_prompt"], json!("You are a math tutor."));

    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata("助手", &chat)
        .await
        .expect("metadata");
    assert_eq!(
        metadata.pointer("/extensions/rusttavern/topic_title"),
        Some(&json!("Renamed Topic"))
    );
    assert_eq!(
        metadata.pointer("/extensions/rusttavern/assistant_system_prompt"),
        Some(&json!("You are a math tutor."))
    );

    let _ = std::fs::remove_dir_all(root);
}
