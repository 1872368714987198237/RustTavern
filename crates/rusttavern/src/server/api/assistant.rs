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
mod tests;
