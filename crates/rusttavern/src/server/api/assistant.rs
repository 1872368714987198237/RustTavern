//! Quick Assistant / Topic Mode — a built-in assistant card and per-topic
//! system prompts stored in each chat's `chat_metadata.extensions.rusttavern`.
//!
//! The built-in card lives at `__assistant__.png`; once created it is only
//! read, so user edits to the card survive every later `ensure`.

use std::sync::Arc;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;
use tt_application::dto::character_dto::{CharacterDto, CreateCharacterDto};
use tt_application::dto::chat_dto::CreateChatDto;
use tt_application::errors::ApplicationError;
use tt_application::services::character_service::CharacterService;
use tt_domain::models::chat::normalize_chat_file_name;

use super::chats::default_user_name;
use super::regex::body_error;
use crate::app::AppState;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

/// Stored avatar/file name of the built-in assistant card.
pub const ASSISTANT_AVATAR: &str = "__assistant__.png";
/// File stem the character repository stores it under.
pub const ASSISTANT_FILE_STEM: &str = "__assistant__";
/// Display name of the built-in assistant card.
pub const ASSISTANT_NAME: &str = "助手";
/// Generic description of the built-in assistant card.
pub const ASSISTANT_DESCRIPTION: &str = "通用 AI 对话助手";
/// Default system prompt of the built-in assistant card.
pub const DEFAULT_ASSISTANT_SYSTEM_PROMPT: &str =
    "你是一个简洁、乐于助人的 AI 助手。请围绕当前话题，直接、准确地回答用户的问题。";

/// Namespace inside `chat_metadata.extensions` that stores topic settings.
const EXTENSION_NAMESPACE: &str = "rusttavern";
/// Key holding the topic label.
const TOPIC_TITLE_KEY: &str = "topic_title";
/// Key holding the topic's custom system prompt.
const SYSTEM_PROMPT_KEY: &str = "assistant_system_prompt";

/// The subset of the assistant character card the topic UI needs.
#[derive(Debug, Clone, Serialize, TS)]
pub struct CharacterSummaryDto {
    pub name: String,
    pub avatar: String,
    pub description: String,
    pub system_prompt: String,
    pub tags: Vec<String>,
}

impl From<&CharacterDto> for CharacterSummaryDto {
    fn from(character: &CharacterDto) -> Self {
        Self {
            name: character.name.clone(),
            avatar: character.avatar.clone(),
            description: character.description.clone(),
            system_prompt: character.system_prompt.clone(),
            tags: character.tags.clone(),
        }
    }
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct AssistantEnsureRequest {
    #[serde(default)]
    #[ts(optional = nullable)]
    pub create_chat: bool,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct AssistantEnsureResponse {
    pub character: CharacterSummaryDto,
    pub chat: Option<String>,
    pub system_prompt: String,
}

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct AssistantTopicPatchRequest {
    pub character: String,
    pub chat: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct AssistantTopicPatchResponse {
    pub character: String,
    pub chat: String,
    pub title: String,
    pub system_prompt: String,
}

/// `POST /api/v1/assistant/ensure`
pub async fn ensure(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    payload: Result<Json<AssistantEnsureRequest>, JsonRejection>,
) -> Result<Json<AssistantEnsureResponse>, ApiError> {
    log_api("assistant_ensure");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let response = ensure_in(&state, request).await?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "character",
        "updated",
        Some(response.character.name.as_str()),
    );
    if let Some(chat) = response.chat.as_deref() {
        let target = format!("{}/{}", response.character.name, chat);
        super::sync_events::publish_resource_changed(
            &state,
            &headers,
            "chat",
            "created",
            Some(&target),
        );
    }
    Ok(Json(response))
}

/// `PATCH /api/v1/assistant/topic`
pub async fn patch_topic(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    payload: Result<Json<AssistantTopicPatchRequest>, JsonRejection>,
) -> Result<Json<AssistantTopicPatchResponse>, ApiError> {
    log_api("assistant_topic_patch");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let response = patch_topic_in(&state, request).await?;
    let target = format!("{}/{}", response.character, response.chat);
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "chat",
        "updated",
        Some(&target),
    );
    Ok(Json(response))
}

async fn ensure_in(
    state: &AppState,
    request: AssistantEnsureRequest,
) -> Result<AssistantEnsureResponse, ApiError> {
    let character = ensure_assistant_character(&state.services.character_service).await?;
    let mut response_prompt = if character.system_prompt.trim().is_empty() {
        DEFAULT_ASSISTANT_SYSTEM_PROMPT.to_string()
    } else {
        character.system_prompt.clone()
    };
    let requested_title = non_empty(request.title);
    let requested_prompt = non_empty(request.system_prompt);
    let mut chat = None;

    if request.create_chat {
        let user_name = default_user_name(state).await?;
        let created = state
            .services
            .chat_service
            .create_chat(CreateChatDto {
                character_name: character.name.clone(),
                user_name,
                first_message: None,
            })
            .await
            .map_err(|error| {
                ApiError::from(error).with_context("Failed to create the assistant topic chat")
            })?;
        let file_name = normalize_chat_file_name(&created.file_name).ok_or_else(|| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("Created assistant chat has an invalid file name: {}", created.file_name),
            )
        })?;
        let mut extension = Map::new();
        if let Some(title) = requested_title {
            extension.insert(TOPIC_TITLE_KEY.to_string(), Value::String(title));
        }
        if let Some(prompt) = requested_prompt {
            extension.insert(SYSTEM_PROMPT_KEY.to_string(), Value::String(prompt.clone()));
            response_prompt = prompt;
        }
        if !extension.is_empty() {
            state
                .services
                .chat_service
                .set_character_chat_metadata_extension(
                    &character.name,
                    &file_name,
                    EXTENSION_NAMESPACE,
                    Value::Object(extension),
                )
                .await
                .map_err(|error| {
                    ApiError::from(error)
                        .with_context("Failed to store the assistant topic settings")
                })?;
        }
        chat = Some(file_name);
    }

    Ok(AssistantEnsureResponse {
        character: CharacterSummaryDto::from(&character),
        chat,
        system_prompt: response_prompt,
    })
}

pub(crate) async fn ensure_assistant_character(
    character_service: &CharacterService,
) -> Result<CharacterDto, ApiError> {
    match character_service.get_character(ASSISTANT_AVATAR).await {
        Ok(character) => Ok(character),
        Err(ApplicationError::NotFound(_)) => character_service
            .create_character(CreateCharacterDto {
                file_name: Some(ASSISTANT_FILE_STEM.to_string()),
                json_data: None,
                primary_lorebook: None,
                name: ASSISTANT_NAME.to_string(),
                description: ASSISTANT_DESCRIPTION.to_string(),
                personality: String::new(),
                scenario: String::new(),
                first_mes: String::new(),
                mes_example: String::new(),
                creator: None,
                creator_notes: None,
                character_version: None,
                tags: Some(vec!["assistant".to_string(), "topic".to_string()]),
                talkativeness: None,
                fav: None,
                alternate_greetings: None,
                system_prompt: Some(DEFAULT_ASSISTANT_SYSTEM_PROMPT.to_string()),
                post_history_instructions: None,
                extensions: None,
            })
            .await
            .map_err(|error| {
                ApiError::from(error)
                    .with_context("Failed to create the built-in assistant character")
            }),
        Err(error) => Err(ApiError::from(error)
            .with_context("Failed to load the built-in assistant character")),
    }
}

async fn patch_topic_in(
    state: &AppState,
    request: AssistantTopicPatchRequest,
) -> Result<AssistantTopicPatchResponse, ApiError> {
    if request.character.trim().is_empty() {
        return Err(ApiError::bad_request("character is required"));
    }
    if request.chat.trim().is_empty() {
        return Err(ApiError::bad_request("chat is required"));
    }

    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(&request.character, &request.chat)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!(
                "Failed to load chat metadata {}/{}",
                request.character, request.chat
            ))
        })?;
    let mut extension = existing_rusttavern_extension(&metadata)?;
    if let Some(title) = request.title {
        extension.insert(TOPIC_TITLE_KEY.to_string(), Value::String(title));
    }
    if let Some(system_prompt) = request.system_prompt {
        extension.insert(SYSTEM_PROMPT_KEY.to_string(), Value::String(system_prompt));
    }

    state
        .services
        .chat_service
        .set_character_chat_metadata_extension(
            &request.character,
            &request.chat,
            EXTENSION_NAMESPACE,
            Value::Object(extension.clone()),
        )
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!(
                "Failed to update the topic settings for {}/{}",
                request.character, request.chat
            ))
        })?;

    Ok(AssistantTopicPatchResponse {
        character: request.character,
        chat: request.chat,
        title: extension
            .get(TOPIC_TITLE_KEY)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        system_prompt: extension
            .get(SYSTEM_PROMPT_KEY)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    })
}

fn existing_rusttavern_extension(metadata: &Value) -> Result<Map<String, Value>, ApiError> {
    let extensions = match metadata.get("extensions") {
        None | Some(Value::Null) => return Ok(Map::new()),
        Some(Value::Object(extensions)) => extensions,
        Some(_) => {
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Stored chat_metadata.extensions is not an object",
            ));
        }
    };
    match extensions.get(EXTENSION_NAMESPACE) {
        None | Some(Value::Null) => Ok(Map::new()),
        Some(Value::Object(extension)) => Ok(extension.clone()),
        Some(_) => Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "Stored chat_metadata.extensions.rusttavern is not an object",
        )),
    }
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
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
}
