//! `/api/v1/chats` — chat lists, stored chat files and their writes.
//!
//! A chat is addressed by its character and its file name. The file name is
//! the rest of the path (`{*file_name}`), so names that contain `/` (chat
//! folders) still arrive in one piece. Saves go through the streamed
//! `ChatPayloadCommitService`, which is the same atomic publish path the
//! legacy frontend uses. Hashing, pagination, stable message IDs and
//! checkpoint planning live in `tt_application::services::chat_api_helpers`.

use std::collections::HashMap;
use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State, rejection::JsonRejection};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_application::dto::chat_dto::{
    ChatDto, ChatMessageDto, ChatSearchResultDto, MessageExtraDto,
};
use tt_application::dto::chat_history_dto::{ChatHistoryLocator, CurrentCommitReason};
use tt_application::errors::ApplicationError;
use tt_application::services::chat_api_helpers::{
    chat_from_dto, chat_metadata_from_value, checkpoint_plan, compute_chat_hash,
    ensure_message_ids, existing_messages, normalize_saved_message_id, paginate_messages,
    parse_if_match, unique_branch_file_name,
};
use tt_domain::models::chat::{
    Chat, ChatMessage, ChatMetadata, MessageExtra, humanized_date, normalize_chat_file_name,
    strip_jsonl_extension,
};

use super::regex::body_error;
use super::sync_events;
use crate::app::AppState;
use crate::server::api::{ApiError, app_state, log_api};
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

/// Optional pagination for `GET /api/v1/chats/{character}/{file_name}`.
#[derive(Debug, Deserialize, Default)]
pub struct GetChatQuery {
    /// Keep only the last `tail` messages of the selected window.
    pub tail: Option<usize>,
    /// Exclusive upper bound (message index) of the selected window.
    pub before: Option<usize>,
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
    /// Optimistic lock: hash returned by the last read. A mismatch yields 409.
    #[serde(default)]
    pub base_hash: Option<String>,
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
    pub chat_hash: String,
}

/// Full chat response with a content hash and optional pagination window.
#[derive(Debug, Serialize, TS)]
pub struct ChatResponse {
    pub character_name: String,
    pub user_name: String,
    pub file_name: String,
    pub create_date: String,
    pub chat_metadata: Value,
    pub messages: Vec<ChatMessageDto>,
    pub message_count: usize,
    pub chat_id: u64,
    pub chat_hash: String,
    pub total_messages: usize,
    pub offset: usize,
    pub has_more: bool,
}

/// Request for rolling a chat back to a message checkpoint.
#[allow(dead_code)]
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct CheckpointRequest {
    pub character: String,
    pub chat_file: String,
    pub keep_until_index: usize,
    #[serde(default = "default_true")]
    pub save_branch: bool,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub branch_label: Option<String>,
}

/// Result of a checkpoint rollback.
#[allow(dead_code)]
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct CheckpointResponse {
    pub restored: bool,
    pub character: String,
    pub chat_file: String,
    pub remaining_messages: usize,
    pub chat_hash: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub branch_file: Option<String>,
}

#[allow(dead_code)]
fn default_true() -> bool {
    true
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
        .list_chat_summaries(query.character.as_deref(), query.metadata.unwrap_or(false))
        .await
        .map(Json)
        .map_err(|error| ApiError::from(error).with_context("Failed to list chats"))
}

/// `GET /api/v1/chats/{character}/{file_name}?tail=&before=`
///
/// The `ETag` header and `chat_hash` body field are always computed over the
/// full, unpaginated chat so a client can use them as an optimistic lock even
/// while loading a tail window.
pub async fn get(
    State(server): State<Arc<ServerState>>,
    Path((character, file_name)): Path<(String, String)>,
    Query(query): Query<GetChatQuery>,
) -> Result<Response, ApiError> {
    log_api("get_chat");
    if file_name.is_empty() {
        return Err(ApiError::not_found("Chat file name is empty"));
    }
    let state = app_state(&server).await?;
    let mut dto = state
        .services
        .chat_service
        .get_chat(&character, &file_name)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!(
                "Failed to get chat {character}/{file_name}"
            ))
        })?;

    let chat_hash = compute_chat_hash(&existing_messages(Some(&dto)));
    let total_messages = dto.messages.len();
    let id_file_name = normalize_file_name(&file_name).unwrap_or_else(|_| file_name.clone());
    ensure_message_ids(&id_file_name, &mut dto.messages);
    let (offset, messages, has_more) = paginate_messages(dto.messages, query.tail, query.before);
    let response = ChatResponse {
        character_name: dto.character_name,
        user_name: dto.user_name,
        file_name: dto.file_name,
        create_date: dto.create_date,
        chat_metadata: dto.chat_metadata,
        messages,
        message_count: dto.message_count,
        chat_id: dto.chat_id,
        chat_hash: chat_hash.clone(),
        total_messages,
        offset,
        has_more,
    };
    let mut response = Json(response).into_response();
    if let Ok(etag) = HeaderValue::from_str(&format!("\"{chat_hash}\"")) {
        response.headers_mut().insert(header::ETAG, etag);
    }
    Ok(response)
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
            let greeting = greeting.or_else(|| (!card.first_mes.is_empty()).then_some(card.first_mes));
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
) -> Result<Response, ApiError> {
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
        Some(dto) => Some(chat_metadata_from_value(dto.chat_metadata.clone()).map_err(ApiError::from)?),
        None => None,
    };

    let SaveChatRequest {
        user_name: requested_user_name,
        create_date: requested_create_date,
        chat_metadata: requested_metadata,
        messages: requested_messages,
        chat_id: requested_chat_id,
        base_hash: requested_base_hash,
    } = request;
    let current_hash = compute_chat_hash(&existing_messages(existing.as_ref()));
    let expected_hash = requested_base_hash
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| parse_if_match(&headers));
    if let Some(expected) = expected_hash
        && expected != current_hash
    {
        let latest_metadata = existing
            .as_ref()
            .map(|dto| dto.chat_metadata.clone())
            .unwrap_or(Value::Null);
        let mut latest_messages = existing
            .as_ref()
            .map(|dto| dto.messages.clone())
            .unwrap_or_default();
        ensure_message_ids(&normalized, &mut latest_messages);
        return Ok((
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": {
                    "code": "conflict",
                    "message": "Chat was modified on another device",
                    "details": {
                        "current_hash": current_hash,
                        "latest_metadata": latest_metadata,
                        "latest_messages": latest_messages,
                    }
                }
            })),
        )
            .into_response());
    }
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
        Some(messages) => messages
            .into_iter()
            .map(|input| {
                let mut message = ChatMessage::from(input);
                normalize_saved_message_id(&mut message);
                message
            })
            .collect(),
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
    let saved_hash = compute_chat_hash(&chat.messages);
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
        chat_hash: saved_hash,
    })
    .into_response())
}

/// `POST /api/v1/chats/checkpoint` — roll a chat back to and including
/// `keep_until_index`. When `save_branch` is enabled and messages would be
/// dropped, the full pre-rollback chat is first committed to a unique sibling
/// `<stem>#branch-<YYYYMMDD-HHMMSS>.jsonl` file.
#[allow(dead_code)]
pub async fn checkpoint(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    payload: Result<Json<CheckpointRequest>, JsonRejection>,
) -> Result<Json<CheckpointResponse>, ApiError> {
    log_api("checkpoint_chat");
    let Json(request) = payload.map_err(body_error)?;
    if request.chat_file.trim().is_empty() {
        return Err(ApiError::bad_request("Chat file name is empty"));
    }
    let state = app_state(&server).await?;
    let character = request.character;
    let normalized = normalize_file_name(&request.chat_file)?;
    let dto = state
        .services
        .chat_service
        .get_chat(&character, &normalized)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!(
                "Failed to load chat {character}/{normalized}"
            ))
        })?;
    let mut chat = chat_from_dto(&dto, &normalized).map_err(ApiError::from)?;
    let total_messages = chat.messages.len();
    let plan = checkpoint_plan(total_messages, request.keep_until_index);
    let mut branch_file = None;
    if request.save_branch && plan.truncated {
        let timestamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
        let branch_name = unique_branch_file_name(
            &state.services.chat_service,
            &character,
            &normalized,
            &timestamp,
            request.branch_label.as_deref(),
        )
        .await
        .map_err(ApiError::from)?;
        commit_chat(
            &state,
            &character,
            &branch_name,
            &chat,
            CurrentCommitReason::Maintenance,
        )
        .await?;
        branch_file = Some(branch_name);
    }
    if plan.truncated {
        chat.messages.truncate(plan.keep_count);
    }
    let remaining_messages = chat.messages.len();
    let chat_hash = compute_chat_hash(&chat.messages);
    commit_chat(
        &state,
        &character,
        &normalized,
        &chat,
        CurrentCommitReason::Maintenance,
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
            CurrentCommitReason::Maintenance,
        )
        .await;
    let target = format!("{character}/{normalized}");
    sync_events::publish_resource_changed(&state, &headers, "chat", "updated", Some(&target));
    Ok(Json(CheckpointResponse {
        restored: true,
        character,
        chat_file: normalized,
        remaining_messages,
        chat_hash,
        branch_file,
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
mod tests;
