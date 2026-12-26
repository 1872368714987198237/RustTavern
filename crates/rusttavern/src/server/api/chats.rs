//! `/api/v1/chats` — chat lists, stored chat files and their writes.
//!
//! A chat is addressed by its character and its file name. The file name is
//! the rest of the path (`{*file_name}`), so names that contain `/` (chat
//! folders) still arrive in one piece. Saves go through the streamed
//! `ChatPayloadCommitService`, which is the same atomic publish path the
//! legacy frontend uses.

use std::collections::HashMap;
use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State, rejection::JsonRejection};
use axum::http::{HeaderMap, StatusCode};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_application::dto::chat_dto::{ChatDto, ChatSearchResultDto, MessageExtraDto};
use tt_application::dto::chat_history_dto::{ChatHistoryLocator, CurrentCommitReason};
use tt_application::errors::ApplicationError;
use tt_domain::models::chat::{
    Chat, ChatMessage, ChatMetadata, MessageExtra, humanized_date, normalize_chat_file_name,
    strip_jsonl_extension,
};

use super::regex::body_error;
use super::sync_events;
use crate::app::AppState;
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct ListChatsQuery {
    /// Restrict the list to one character; omitted lists every chat.
    pub character: Option<String>,
    /// Include each chat's metadata block in the summaries.
    #[serde(default)]
    pub metadata: Option<bool>,
}

/// One chat message on the wire. Every field has a default so a new message
/// can omit timestamps/extra; `extra` is converted to the domain type.
#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct ChatMessageInput {
    #[serde(default)]
    #[ts(optional = nullable)]
    pub name: String,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub is_user: bool,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub is_system: bool,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub send_date: String,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub mes: String,
    #[serde(default)]
    pub extra: Option<MessageExtraDto>,
    #[serde(flatten)]
    pub additional: HashMap<String, Value>,
}

impl From<ChatMessageInput> for ChatMessage {
    fn from(input: ChatMessageInput) -> Self {
        Self {
            name: input.name,
            is_user: input.is_user,
            is_system: input.is_system,
            send_date: input.send_date,
            mes: input.mes,
            extra: input.extra.map(MessageExtra::from).unwrap_or_default(),
            additional: input.additional,
        }
    }
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct CreateChatRequest {
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub user_name: Option<String>,
    #[serde(default)]
    pub greeting: Option<String>,
    #[serde(default)]
    pub messages: Option<Vec<ChatMessageInput>>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct SaveChatRequest {
    #[serde(default)]
    pub user_name: Option<String>,
    #[serde(default)]
    pub create_date: Option<String>,
    #[serde(default)]
    pub chat_metadata: Option<Value>,
    #[serde(default)]
    pub messages: Option<Vec<ChatMessageInput>>,
    #[serde(default)]
    pub chat_id: Option<u64>,
}

#[derive(Debug, Serialize, TS)]
pub struct CreateChatResponse {
    pub file_name: String,
    pub chat: ChatDto,
}

#[derive(Debug, Serialize, TS)]
pub struct SavedChatResponse {
    pub saved: bool,
    pub file_name: String,
}

#[derive(Debug, Serialize, TS)]
pub struct DeletedChatResponse {
    pub deleted: bool,
}

#[derive(Serialize)]
struct ChatHeader<'a> {
    user_name: &'a str,
    character_name: &'a str,
    create_date: &'a str,
    chat_metadata: &'a ChatMetadata,
}

/// `GET /api/v1/chats?character=&metadata=0|1`
pub async fn list(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<ListChatsQuery>,
) -> Result<Json<Vec<ChatSearchResultDto>>, ApiError> {
    log_api("list_chats");
    let state = app_state(&server).await?;
    state
        .services
        .chat_service
        .list_chat_summaries(
            query.character.as_deref(),
            query.metadata.unwrap_or(false),
        )
        .await
        .map(Json)
        .map_err(|error| ApiError::from(error).with_context("Failed to list chats"))
}

/// `GET /api/v1/chats/{character}/{file_name}`
pub async fn get(
    State(server): State<Arc<ServerState>>,
    Path((character, file_name)): Path<(String, String)>,
) -> Result<Json<ChatDto>, ApiError> {
    log_api("get_chat");
    if file_name.is_empty() {
        return Err(ApiError::not_found("Chat file name is empty"));
    }
    let state = app_state(&server).await?;
    state
        .services
        .chat_service
        .get_chat(&character, &file_name)
        .await
        .map(Json)
        .map_err(|error| {
            ApiError::from(error).with_context(&format!(
                "Failed to get chat {character}/{file_name}"
            ))
        })
}

/// `POST /api/v1/chats/{character}` — create a chat. Omitting `messages`
/// seeds the character's `first_mes` (or the supplied `greeting`) as the first
/// assistant message.
pub async fn create(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path(character): Path<String>,
    body: Bytes,
) -> Result<Json<CreateChatResponse>, ApiError> {
    log_api("create_chat");
    let request: CreateChatRequest = parse_optional_json(&body)?;
    let state = app_state(&server).await?;
    let card = state
        .services
        .character_service
        .get_character(&character)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to load character {character}"))
        })?;

    let CreateChatRequest {
        file_name: requested_file_name,
        user_name: requested_user_name,
        greeting,
        messages,
    } = request;
    let user_name = match non_empty(requested_user_name) {
        Some(name) => name,
        None => default_user_name(&state).await?,
    };
    let mut chat = Chat::new(&user_name, &character);

    let file_name = match non_empty(requested_file_name) {
        Some(requested) => {
            let normalized = normalize_file_name(&requested)?;
            if chat_exists(&state, &character, &normalized).await? {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "conflict",
                    format!("Chat {character}/{normalized} already exists"),
                ));
            }
            normalized
        }
        None => {
            let base = chat.file_name.clone().ok_or_else(|| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "A new chat has no file name",
                )
            })?;
            unique_default_file_name(&state, &character, &base).await?
        }
    };
    chat.file_name = Some(file_name.clone());

    chat.messages = match messages {
        Some(messages) => messages.into_iter().map(ChatMessage::from).collect(),
        None => {
            let greeting = greeting.or_else(|| {
                (!card.first_mes.is_empty()).then_some(card.first_mes)
            });
            match greeting {
                Some(text) if !text.is_empty() => {
                    vec![ChatMessage::character(&character, &text)]
                }
                _ => Vec::new(),
            }
        }
    };

    commit_chat(
        &state,
        &character,
        &file_name,
        &chat,
        CurrentCommitReason::Maintenance,
    )
    .await?;
    let saved = state
        .services
        .chat_service
        .get_chat(&character, &file_name)
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to load the created chat"))?;
    let target = format!("{character}/{file_name}");
    sync_events::publish_resource_changed(&state, &headers, "chat", "created", Some(&target));
    Ok(Json(CreateChatResponse {
        file_name,
        chat: saved,
    }))
}

/// `PUT /api/v1/chats/{character}/{*file_name}` — save a full chat (accepts a
/// `ChatDto` or `{ "messages": ..., "chat_metadata": ... }`). Creates the chat
/// file when it does not exist yet.
pub async fn save(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path((character, file_name)): Path<(String, String)>,
    payload: Result<Json<SaveChatRequest>, JsonRejection>,
) -> Result<Json<SavedChatResponse>, ApiError> {
    log_api("save_chat");
    let Json(request) = payload.map_err(body_error)?;
    if file_name.trim().is_empty() {
        return Err(ApiError::bad_request("Chat file name is empty"));
    }
    let state = app_state(&server).await?;
    let normalized = normalize_file_name(&file_name)?;
    state
        .services
        .character_service
        .get_character(&character)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to load character {character}"))
        })?;

    let existing = if chat_exists(&state, &character, &normalized).await? {
        Some(
            state
                .services
                .chat_service
                .get_chat(&character, &normalized)
                .await
                .map_err(|error| {
                    ApiError::from(error).with_context(&format!(
                        "Failed to load chat {character}/{normalized}"
                    ))
                })?,
        )
    } else {
        None
    };
    let existing_metadata = match existing.as_ref() {
        Some(dto) => Some(serde_json::from_value::<ChatMetadata>(dto.chat_metadata.clone()).map_err(
            |error| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    format!("Stored chat metadata is invalid: {error}"),
                )
            },
        )?),
        None => None,
    };

    let SaveChatRequest {
        user_name: requested_user_name,
        create_date: requested_create_date,
        chat_metadata: requested_metadata,
        messages: requested_messages,
        chat_id: requested_chat_id,
    } = request;
    let user_name = match non_empty(requested_user_name)
        .or_else(|| existing.as_ref().and_then(|dto| non_empty(Some(dto.user_name.clone()))))
    {
        Some(name) => name,
        None => default_user_name(&state).await?,
    };
    let create_date = non_empty(requested_create_date)
        .or_else(|| {
            existing
                .as_ref()
                .and_then(|dto| non_empty(Some(dto.create_date.clone())))
        })
        .unwrap_or_else(|| humanized_date(Utc::now()));

    let mut metadata = match requested_metadata {
        Some(value) => {
            let mut metadata = serde_json::from_value::<ChatMetadata>(value)
                .map_err(|error| ApiError::bad_request(format!("Invalid chat_metadata: {error}")))?;
            if metadata.integrity.is_none() {
                metadata.integrity = existing_metadata
                    .as_ref()
                    .and_then(|existing| existing.integrity.clone());
            }
            metadata
        }
        None => existing_metadata.clone().unwrap_or_default(),
    };
    if metadata.chat_id_hash == 0 {
        metadata.chat_id_hash = existing_metadata
            .as_ref()
            .map(|existing| existing.chat_id_hash)
            .filter(|hash| *hash != 0)
            .or(requested_chat_id.filter(|hash| *hash != 0))
            .unwrap_or_else(|| Chat::new(&user_name, &character).chat_metadata.chat_id_hash);
    }

    let messages: Vec<ChatMessage> = match requested_messages {
        Some(messages) => messages.into_iter().map(ChatMessage::from).collect(),
        None => existing
            .as_ref()
            .map(|dto| {
                dto.messages
                    .iter()
                    .cloned()
                    .map(ChatMessage::from)
                    .collect()
            })
            .unwrap_or_default(),
    };
    let chat = Chat {
        user_name,
        character_name: character.clone(),
        create_date,
        chat_metadata: metadata,
        messages,
        file_name: Some(normalized.clone()),
    };
    commit_chat(
        &state,
        &character,
        &normalized,
        &chat,
        CurrentCommitReason::Mutation,
    )
    .await?;
    state
        .services
        .chat_history_coordinator
        .note_current_committed(
            ChatHistoryLocator::Character {
                character_id: character.clone(),
                file_name: normalized.clone(),
            },
            CurrentCommitReason::Mutation,
        )
        .await;
    let target = format!("{character}/{normalized}");
    sync_events::publish_resource_changed(&state, &headers, "chat", "updated", Some(&target));
    Ok(Json(SavedChatResponse {
        saved: true,
        file_name: normalized,
    }))
}

/// `DELETE /api/v1/chats/{character}/{*file_name}`
pub async fn delete(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path((character, file_name)): Path<(String, String)>,
) -> Result<Json<DeletedChatResponse>, ApiError> {
    log_api("delete_chat");
    if file_name.trim().is_empty() {
        return Err(ApiError::bad_request("Chat file name is empty"));
    }
    let state = app_state(&server).await?;
    let normalized = normalize_file_name(&file_name)?;
    state
        .services
        .chat_service
        .delete_chat(&character, &normalized)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!(
                "Failed to delete chat {character}/{normalized}"
            ))
        })?;
    let target = format!("{character}/{normalized}");
    sync_events::publish_resource_changed(&state, &headers, "chat", "deleted", Some(&target));
    Ok(Json(DeletedChatResponse { deleted: true }))
}

fn parse_optional_json<T>(body: &[u8]) -> Result<T, ApiError>
where
    T: serde::de::DeserializeOwned + Default,
{
    if body.iter().all(|byte| byte.is_ascii_whitespace()) {
        return Ok(T::default());
    }
    serde_json::from_slice(body)
        .map_err(|error| ApiError::bad_request(format!("Invalid request body: {error}")))
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub(crate) fn normalize_file_name(file_name: &str) -> Result<String, ApiError> {
    if file_name.trim().is_empty() {
        return Err(ApiError::bad_request(
            "Chat file name cannot be empty or invalid",
        ));
    }
    normalize_chat_file_name(file_name)
        .ok_or_else(|| ApiError::bad_request("Chat file name cannot be empty or invalid"))
}

pub(crate) async fn default_user_name(state: &AppState) -> Result<String, ApiError> {
    let document = state
        .services
        .settings_service
        .sillytavern_document()
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;
    Ok(document
        .get("name1")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("User")
        .to_string())
}

async fn chat_exists(state: &AppState, character: &str, file_name: &str) -> Result<bool, ApiError> {
    match state
        .services
        .chat_service
        .get_chat_payload_path(character, file_name)
        .await
    {
        Ok(_) => Ok(true),
        Err(ApplicationError::NotFound(_)) => Ok(false),
        Err(error) => Err(ApiError::from(error).with_context(&format!(
            "Failed to inspect chat {character}/{file_name}"
        ))),
    }
}

pub(crate) async fn unique_default_file_name(
    state: &AppState,
    character: &str,
    base: &str,
) -> Result<String, ApiError> {
    let base_stem = strip_jsonl_extension(base);
    let normalized = normalize_file_name(base_stem)?;
    if !chat_exists(state, character, &normalized).await? {
        return Ok(normalized);
    }
    for suffix in 2..=1000u32 {
        let candidate = normalize_file_name(&format!("{base_stem} {suffix}"))?;
        if !chat_exists(state, character, &candidate).await? {
            return Ok(candidate);
        }
    }
    Err(ApiError::new(
        StatusCode::CONFLICT,
        "conflict",
        format!("Unable to allocate a chat file name for {character}"),
    ))
}

fn encode_chat_payload(chat: &Chat) -> Result<Vec<u8>, ApiError> {
    let header = serde_json::to_string(&ChatHeader {
        user_name: &chat.user_name,
        character_name: &chat.character_name,
        create_date: &chat.create_date,
        chat_metadata: &chat.chat_metadata,
    })
    .map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("Failed to serialize chat header: {error}"),
        )
    })?;
    let mut payload = String::with_capacity(header.len() + chat.messages.len() * 128);
    payload.push_str(&header);
    payload.push('\n');
    for message in &chat.messages {
        let line = serde_json::to_string(message).map_err(|error| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("Failed to serialize chat message: {error}"),
            )
        })?;
        payload.push_str(&line);
        payload.push('\n');
    }
    Ok(payload.into_bytes())
}

pub(crate) async fn commit_chat(
    state: &AppState,
    character: &str,
    file_name: &str,
    chat: &Chat,
    reason: CurrentCommitReason,
) -> Result<(), ApiError> {
    let payload = encode_chat_payload(chat)?;
    let commit = &state.services.chat_payload_commit_service;
    let locator = ChatHistoryLocator::Character {
        character_id: character.to_string(),
        file_name: file_name.to_string(),
    };
    let session = commit
        .begin(locator, false, None)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!(
                "Failed to begin saving chat {character}/{file_name}"
            ))
        })?;
    if let Err(error) = commit.append(&session.session_id, 0, &payload).await {
        let _ = commit.abort(&session.session_id).await;
        return Err(ApiError::from(error).with_context(&format!(
            "Failed to save chat {character}/{file_name}"
        )));
    }
    commit
        .finish(&session.session_id, payload.len() as u64, reason)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!(
                "Failed to commit chat {character}/{file_name}"
            ))
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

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
}
