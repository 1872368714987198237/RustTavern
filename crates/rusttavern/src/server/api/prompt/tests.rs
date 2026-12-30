use std::sync::Arc;
use std::sync::atomic::Ordering;

use async_trait::async_trait;
use serde_json::{Value, json};
use tt_application::services::prompt_assembly::{OutgoingMessage, TokenCounter};
use tt_application::services::tokenization_service::TokenizationService;
use tt_application::services::world_info_activation::estimate_tokens;
use tt_domain::errors::DomainError;
use tt_domain::models::world_info_entry::EntryRole;
use tt_ports::repositories::tokenizer_repository::TokenizerRepository;

use super::{
    Calibration, ChatCompletionSettings, ModelTokenCounter, PromptTokenBreakdown, TokenBucket,
    assistant_system_prompt_override, author_note, calibration, effective_prompt_overrides,
    fold_attachments, role_code, token_bucket,
};

/// Counts every message as a fixed number, or cannot load at all.
struct FakeTokenizer {
    count: Option<usize>,
}

#[async_trait]
impl TokenizerRepository for FakeTokenizer {
    async fn ensure_model_ready(&self, _model: &str) -> Result<(), DomainError> {
        match self.count {
            Some(_) => Ok(()),
            None => Err(DomainError::InternalError("no tokenizer in tests".to_string())),
        }
    }

    fn encode(&self, _model: &str, _text: &str) -> Result<Vec<u32>, DomainError> {
        Ok(Vec::new())
    }

    fn decode(&self, _model: &str, _token_ids: &[u32]) -> Result<String, DomainError> {
        Ok(String::new())
    }

    fn count_messages(&self, _model: &str, _messages: &[Value]) -> Result<usize, DomainError> {
        self.count.ok_or_else(|| DomainError::InternalError("no tokenizer in tests".to_string()))
    }
}

fn counter(count: Option<usize>, calibration: Calibration) -> ModelTokenCounter {
    ModelTokenCounter {
        tokenization: Arc::new(TokenizationService::new(Arc::new(FakeTokenizer { count }))),
        model: "claude".to_string(),
        multiplier: calibration.multiplier(),
        estimated: Default::default(),
        raw: Default::default(),
    }
}

fn message(content: &str) -> OutgoingMessage {
    OutgoingMessage {
        role: "user".to_string(),
        content: content.to_string(),
        name: None,
        attachments: Vec::new(),
        source: "test".to_string(),
    }
}

fn calibrated() -> Calibration {
    Calibration { ratio: 1.5, samples: 2 }
}

#[tokio::test]
async fn model_token_counter_scales_the_tokenizer_count_by_the_calibration_multiplier() {
    let outgoing = message("hello");
    let neutral = counter(Some(100), Calibration::NEUTRAL);
    assert_eq!(neutral.multiplier, 1.0);
    assert_eq!(neutral.count(&outgoing).await, calibration::scale(100, 1.0));

    let adjusted = counter(Some(100), calibrated());
    assert_eq!(adjusted.multiplier, 1.5);
    assert_eq!(adjusted.count(&outgoing).await, calibration::scale(100, 1.5));
    assert_eq!(adjusted.count(&outgoing).await, 150);
    assert!(!adjusted.estimated.load(Ordering::Relaxed), "the tokenizer counted");
}

#[tokio::test]
async fn model_token_counter_scales_the_fallback_estimate_too() {
    let outgoing = message("hello");
    let raw = estimate_tokens("hello") as usize + 4;
    let neutral = counter(None, Calibration::NEUTRAL);
    assert_eq!(neutral.count(&outgoing).await, raw);
    assert!(neutral.estimated.load(Ordering::Relaxed), "the estimate stood in");

    let adjusted = counter(None, calibrated());
    assert_eq!(adjusted.count(&outgoing).await, calibration::scale(raw, 1.5));
    assert!(adjusted.estimated.load(Ordering::Relaxed));
}

#[tokio::test]
async fn model_token_counter_counts_an_empty_message_as_zero_without_scaling() {
    let outgoing = message("");
    let adjusted = counter(Some(100), calibrated());
    assert_eq!(adjusted.count(&outgoing).await, 0);
    assert!(!adjusted.estimated.load(Ordering::Relaxed));
}

#[tokio::test]
async fn raw_prompt_tokens_sums_only_the_unscaled_final_messages() {
    let kept = message("kept");
    let dropped = message("dropped");
    let adjusted = counter(Some(100), calibrated());
    assert_eq!(adjusted.count(&kept).await, 150);
    assert_eq!(adjusted.count(&dropped).await, 150);
    assert_eq!(adjusted.raw_prompt_tokens(&[kept]), 100, "the kept message is unscaled; the dropped one is not summed");
}

#[tokio::test]
async fn prompt_inspector_reports_entries_world_info_macros_regex_and_safe_wire_preview() {
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode};
    use tower::ServiceExt;

    let (server, _state, root) = crate::server::api::slash::tests::test_state("prompt-inspector").await;
    let router = crate::server::api::routes().with_state(server);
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

    let (status, saved) = call(
        Method::PUT,
        "/api/v1/worldinfo/TestBook",
        json!({
            "entries": {
                "0": {
                    "key": ["dragon"],
                    "comment": "dragon lore",
                    "constant": true,
                    "content": "Dragons are here",
                    "position": 0,
                    "order": 100
                }
            }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    let secret = "sk-super-secret-1234567890";
    let (status, patched) = call(
        Method::PATCH,
        "/api/v1/settings",
        json!({
            "patch": {
                "name1": "Bob",
                "world_info": ["TestBook"],
                "custom_model": "",
                "custom_url": "",
                "custom_api_format": "claude_messages",
                "secret_id": "sec-1234",
                "api_key_custom": secret,
                "custom_include_headers": format!("{{\"Authorization\":\"Bearer {secret}\"}}"),
                "openai_max_tokens": 128,
                "prompts": [
                    { "identifier": "main", "name": "Main", "content": "Hello {{user}}" },
                    { "identifier": "chatHistory", "marker": true },
                    { "identifier": "offEntry", "name": "Off", "content": "do not send" }
                ],
                "prompt_order": [{
                    "character_id": 100001,
                    "order": [
                        { "identifier": "main", "enabled": true },
                        { "identifier": "offEntry", "enabled": false },
                        { "identifier": "chatHistory", "enabled": true }
                    ]
                }],
                "extension_settings": {
                    "regex": [{
                        "scriptName": "DragonFix",
                        "findRegex": "/dragon/gi",
                        "replaceString": "wyvern",
                        "placement": "1,2",
                        "markdownOnly": false,
                        "promptOnly": true,
                        "disabled": false
                    }]
                }
            }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{patched}");

    let (status, response) = call(
        Method::POST,
        "/api/v1/prompt/assemble",
        json!({
            "user_name": "Bob",
            "generation_type": "normal",
            "messages": [
                { "role": "assistant", "content": "dragon appears" },
                { "role": "user", "content": "hello there" }
            ]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");

    let preset_entries = response["preset_entries"].as_array().expect("preset_entries");
    let main = preset_entries.iter().find(|entry| entry["identifier"] == "main").expect("main entry");
    assert_eq!(main["activated"], true);
    assert!(main["skip_reason"].is_null());
    assert_eq!(main["name"], "Main");
    assert_eq!(main["role"], "system");
    assert_eq!(main["enabled"], true);
    assert!(main["content_preview"].as_str().unwrap_or_default().contains("Hello Bob"), "{main}");
    assert!(main["token_count"].as_u64().unwrap_or_default() > 0);

    let off = preset_entries.iter().find(|entry| entry["identifier"] == "offEntry").expect("off entry");
    assert_eq!(off["enabled"], false);
    assert_eq!(off["activated"], false);
    assert!(off["skip_reason"].as_str().is_some_and(|reason| reason.contains("disabled")));

    let history = preset_entries.iter().find(|entry| entry["identifier"] == "chatHistory").expect("chatHistory entry");
    assert_eq!(history["activated"], true);

    let world_entries = response["world_info_entries"].as_array().expect("world_info_entries");
    let dragon = world_entries.iter().find(|entry| entry["uid"] == 0).expect("dragon entry");
    assert_eq!(dragon["comment"], "dragon lore");
    assert_eq!(dragon["keys"], json!(["dragon"]));
    assert_eq!(dragon["activated"], true);
    assert!(dragon["skip_reason"].is_null());
    assert_eq!(dragon["position"], "before");
    assert!(dragon["token_count"].as_u64().unwrap_or_default() > 0);
    assert_eq!(dragon["content_preview"], "Dragons are here");

    let macro_effects = response["macro_effects"].as_array().expect("macro_effects");
    assert!(
        macro_effects.iter().any(|effect| {
            effect["macro_name"] == "user"
                && effect["changed"] == true
                && effect["raw"].as_str().unwrap_or_default().contains("{{user}}")
                && effect["resolved"].as_str().unwrap_or_default().contains("Bob")
        }),
        "{macro_effects:?}"
    );

    let regex_effects = response["regex_effects"].as_array().expect("regex_effects");
    let dragon_fix = regex_effects
        .iter()
        .find(|effect| effect["script_name"] == "DragonFix")
        .expect("DragonFix effect");
    assert_eq!(dragon_fix["matched"], true);
    assert_eq!(dragon_fix["placement"], "ai_output");
    assert!(dragon_fix["before_preview"].as_str().unwrap_or_default().contains("dragon"));
    assert!(dragon_fix["after_preview"].as_str().unwrap_or_default().contains("wyvern"));

    let wire = &response["wire_payload_preview"];
    assert!(wire.is_object(), "{wire}");
    assert_eq!(wire["model"], "<unconfigured-model>");
    assert!(wire["messages"].as_array().is_some_and(|messages| messages.len() >= 2), "{wire}");
    let wire_text = wire.to_string();
    assert!(!wire_text.contains(secret), "the preview leaks the API key: {wire_text}");
    assert!(!wire_text.contains("sec-1234"), "the preview leaks secret_id: {wire_text}");
    assert!(!wire_text.contains("sk-"), "the preview leaks a credential-looking value: {wire_text}");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn fresh_install_without_preset_keeps_character_description_and_chat_history() {
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode};
    use tower::ServiceExt;

    let (server, _state, root) = crate::server::api::slash::tests::test_state("prompt-default-order").await;
    let router = crate::server::api::routes().with_state(server);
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

    let (status, created) = call(
        Method::POST,
        "/api/v1/characters",
        json!({ "name": "Alice", "description": "A dragon doctor" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");

    let (status, response) = call(
        Method::POST,
        "/api/v1/prompt/assemble",
        json!({
            "character": "Alice",
            "user_name": "Bob",
            "generation_type": "normal",
            "messages": [
                { "role": "user", "content": "hello doctor" },
                { "role": "assistant", "content": "how can I help" }
            ]
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");

    let parts: Vec<&str> = response["parts"]
        .as_array()
        .expect("parts")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(parts.contains(&"charDescription"), "character description slot missing: {response}");
    assert!(parts.contains(&"chatHistory"), "chat history slot missing: {response}");
    let messages = response["messages"].as_array().expect("messages");
    assert!(
        messages.iter().any(|message| {
            message["role"] == json!("system")
                && message["content"].as_str().is_some_and(|content| content.contains("A dragon doctor"))
        }),
        "character description missing: {response}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message["role"] == json!("user") && message["content"] == json!("hello doctor")),
        "chat history missing: {response}"
    );
    assert!(
        messages
            .iter()
            .any(|message| message["role"] == json!("assistant") && message["content"] == json!("how can I help")),
        "chat history missing: {response}"
    );

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn role_code_maps_entry_roles_to_legacy_codes() {
    assert_eq!(role_code(&EntryRole::System), 0);
    assert_eq!(role_code(&EntryRole::User), 1);
    assert_eq!(role_code(&EntryRole::Assistant), 2);
}

#[test]
fn assistant_system_prompt_override_reads_only_the_non_empty_topic_prompt() {
    let chat: tt_application::dto::chat_dto::ChatDto = serde_json::from_value(json!({
        "character_name": "助手",
        "user_name": "User",
        "file_name": "topic.jsonl",
        "create_date": "2026-01-01",
        "chat_metadata": {
            "extensions": { "rusttavern": { "assistant_system_prompt": "  You are a tutor.  " } }
        },
        "messages": [],
        "message_count": 0,
        "chat_id": 1
    }))
    .expect("chat dto");
    assert_eq!(
        assistant_system_prompt_override(Some(&chat)).as_deref(),
        Some("You are a tutor.")
    );

    let mut blank = chat;
    blank.chat_metadata["extensions"]["rusttavern"]["assistant_system_prompt"] = json!("   ");
    assert!(assistant_system_prompt_override(Some(&blank)).is_none());
    assert!(assistant_system_prompt_override(None).is_none());
}

#[test]
fn attachments_fold_text_into_content_and_keep_images() {
    use tt_application::services::prompt_assembly::{AttachmentKind, ChatAttachment};

    let text = ChatAttachment {
        id: "t".to_string(),
        kind: AttachmentKind::Text,
        name: "notes.md".to_string(),
        mime_type: "text/markdown".to_string(),
        data_url: None,
        text_content: Some("line one".to_string()),
    };
    let image = ChatAttachment {
        id: "i".to_string(),
        kind: AttachmentKind::Image,
        name: "screen.png".to_string(),
        mime_type: "image/png".to_string(),
        data_url: Some("data:image/png;base64,AAAA".to_string()),
        text_content: None,
    };
    let mut content = "hi".to_string();
    let images = fold_attachments(&mut content, vec![text, image]);
    assert_eq!(content, "hi\n\n[附件: notes.md]\n```\nline one\n```");
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].id, "i");
}

#[tokio::test]
async fn model_token_counter_books_image_attachments_in_counts_and_raw_totals() {
    use tt_application::services::prompt_assembly::{AttachmentKind, ChatAttachment};

    let image = ChatAttachment {
        id: "i".to_string(),
        kind: AttachmentKind::Image,
        name: "screen.png".to_string(),
        mime_type: "image/png".to_string(),
        data_url: Some("data:image/png;base64,AAAA".to_string()),
        text_content: None,
    };
    let mut with_text = message("hello");
    with_text.attachments = vec![image.clone()];
    let adjusted = counter(Some(100), calibrated());
    assert_eq!(adjusted.count(&with_text).await, calibration::scale(100, 1.5) + 512);
    assert_eq!(adjusted.raw_prompt_tokens(&[with_text]), 100 + 512);

    let mut image_only = message("");
    image_only.attachments = vec![image];
    let neutral = counter(Some(100), Calibration::NEUTRAL);
    assert_eq!(neutral.count(&image_only).await, 512);
    assert_eq!(neutral.raw_prompt_tokens(&[image_only]), 512);
}

#[tokio::test]
async fn token_breakdown_groups_sources_and_sums_to_the_total() {
    let mut system = message("sys");
    system.role = "system".to_string();
    system.source = "main".to_string();
    let mut character = message("char");
    character.role = "system".to_string();
    character.source = "charDescription".to_string();
    let mut world = message("world");
    world.role = "system".to_string();
    world.source = "worldInfoBefore".to_string();
    let mut history = message("hist");
    history.source = "chatHistory-1".to_string();
    let mut other = message("bias");
    other.role = "assistant".to_string();
    other.source = "bias".to_string();

    let messages = vec![system, character, world, history, other];
    let neutral = counter(Some(100), Calibration::NEUTRAL);
    for message in &messages {
        assert_eq!(neutral.count(message).await, 100);
    }
    let breakdown: PromptTokenBreakdown = neutral.breakdown(&messages, 8000, 500);
    assert_eq!(
        (breakdown.system, breakdown.character, breakdown.world_info, breakdown.history, breakdown.other),
        (100, 100, 100, 100, 100)
    );
    assert_eq!(breakdown.total, 500);
    assert_eq!(breakdown.max_context, 8000);
    assert_eq!(
        breakdown.system + breakdown.character + breakdown.world_info + breakdown.history + breakdown.other,
        breakdown.total
    );
}

#[test]
fn token_buckets_classify_control_and_history_sources() {
    assert!(matches!(token_bucket("charPersonality", "system"), TokenBucket::Character));
    assert!(matches!(token_bucket("customDepthWI_4_0", "system"), TokenBucket::WorldInfo));
    assert!(matches!(token_bucket("worldInfoAfter", "system"), TokenBucket::WorldInfo));
    assert!(matches!(token_bucket("chatHistory-3", "user"), TokenBucket::History));
    assert!(matches!(token_bucket("newMainChat", "system"), TokenBucket::History));
    assert!(matches!(token_bucket("authorsNote", "system"), TokenBucket::System));
    assert!(matches!(token_bucket("dialogueExamples 0-1", "system"), TokenBucket::System));
    assert!(matches!(token_bucket("bias", "assistant"), TokenBucket::Other));
}

#[test]
fn chat_level_author_note_overrides_the_legacy_note() {
    let metadata = json!({
        "note_interval": 4,
        "note_prompt": "legacy note",
        "extensions": {
            "rusttavern": {
                "author_note": { "prompt": "  chat note  ", "depth": 2, "interval": 2 }
            }
        }
    });
    let due = author_note(Some(&metadata), 2).expect("a note");
    assert_eq!(due.value, "chat note");
    assert_eq!(due.position, 1);
    assert_eq!(due.depth, Some(2));
    assert_eq!(due.role, 0);

    let off = author_note(Some(&metadata), 3).expect("a note");
    assert_eq!(off.value, "", "not due between intervals");

    let always = json!({
        "extensions": { "rusttavern": { "author_note": { "prompt": "always here" } } }
    });
    let note = author_note(Some(&always), 0).expect("a note");
    assert_eq!(note.value, "always here");
    assert_eq!(note.depth, Some(4), "default in-chat depth");

    let blank = json!({
        "note_interval": 1,
        "note_prompt": "legacy note",
        "extensions": { "rusttavern": { "author_note": { "prompt": "  " } } }
    });
    assert_eq!(author_note(Some(&blank), 1).expect("legacy").value, "legacy note");
}

#[test]
fn author_note_is_due_every_interval_and_carries_its_placement() {
    let metadata = json!({
        "note_interval": 2,
        "note_prompt": "remember this",
        "note_position": 1,
        "note_depth": 3,
        "note_role": 2,
    });
    let due = author_note(Some(&metadata), 2).expect("a note");
    assert_eq!(due.value, "remember this");
    assert_eq!(due.position, 1);
    assert_eq!(due.depth, Some(3));
    assert_eq!(due.role, 2);

    let off = author_note(Some(&metadata), 3).expect("a note");
    assert_eq!(off.value, "", "not due on an odd user count");

    let every_message = json!({ "note_interval": 1, "note_prompt": "always" });
    assert_eq!(author_note(Some(&every_message), 5).expect("a note").value, "always");

    let disabled = author_note(Some(&json!({ "note_interval": 0, "note_prompt": "never" })), 4).expect("a note");
    assert_eq!(disabled.value, "");

    assert!(author_note(None, 4).is_none(), "no chat metadata, no note");
}

#[test]
fn prompt_overrides_apply_character_then_chat_without_mutating_the_preset() {
    let preset = json!({
        "prompts": [
            { "identifier": "main", "name": "Main", "content": "Main prompt" },
            { "identifier": "jailbreak", "name": "Jailbreak", "content": "Jailbreak prompt" },
            { "identifier": "extra", "name": "Extra", "content": "Extra prompt" },
        ],
        "prompt_order": [{
            "character_id": 100001,
            "order": [
                { "identifier": "main", "enabled": true },
                { "identifier": "jailbreak", "enabled": true },
            ]
        }]
    });
    let saved = preset.clone();
    let card_extensions = json!({
        "rusttavern": {
            "prompt_overrides": [
                { "identifier": "main", "enabled": false },
                { "identifier": "jailbreak", "enabled": false },
                { "identifier": "extra", "enabled": true },
            ]
        }
    });
    let chat_metadata = json!({
        "extensions": {
            "rusttavern": {
                "prompt_overrides": [
                    { "identifier": "main", "enabled": true },
                    { "identifier": "extra", "enabled": false },
                ]
            }
        }
    });

    let overrides = effective_prompt_overrides(Some(&card_extensions), Some(&chat_metadata));
    let mut settings = ChatCompletionSettings::from_documents(Some(&preset), &json!({}));
    settings.apply_prompt_overrides(&overrides);

    assert!(!settings.is_disabled("main"), "chat override re-enables main");
    assert!(settings.is_disabled("jailbreak"), "character override disables jailbreak");
    assert!(settings.is_disabled("extra"), "chat override disables the appended extra prompt");
    assert_eq!(preset, saved, "the saved preset is untouched");
}
