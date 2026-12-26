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
        .list_chat_summaries(
            query.character.as_deref(),
            query.metadata.unwrap_or(false),
        )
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
    let mut chat = chat_from_dto(&dto, &normalized)?;
    let total_messages = chat.messages.len();
    let (keep_count, truncated) = checkpoint_plan(
        total_messages,
        request.keep_until_index,
    );
    let mut branch_file = None;
    if request.save_branch && truncated {
        let timestamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
        let branch_name = unique_branch_file_name(
            &state,
            &character,
            &normalized,
            &timestamp,
            request.branch_label.as_deref(),
        )
        .await?;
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
    if truncated {
        chat.messages.truncate(keep_count);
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

const FNV1A_128_OFFSET_BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
const FNV1A_128_PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

/// Deterministic 128-bit FNV-1a hash rendered as 32 lowercase hex characters.
fn fnv1a_128_hex(bytes: &[u8]) -> String {
    let mut hash = FNV1A_128_OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(FNV1A_128_PRIME);
    }
    format!("{hash:032x}")
}

fn write_canonical_json(value: &Value, out: &mut String) {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            if let Ok(encoded) = serde_json::to_string(value) {
                out.push_str(&encoded);
            }
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical_json(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                if let Ok(encoded) = serde_json::to_string(key) {
                    out.push_str(&encoded);
                }
                out.push(':');
                if let Some(item) = map.get(key) {
                    write_canonical_json(item, out);
                }
            }
            out.push('}');
        }
    }
}

/// Stable content hash of a chat's messages, independent of map key order.
pub fn compute_chat_hash(messages: &[ChatMessage]) -> String {
    let value = serde_json::to_value(messages).unwrap_or(Value::Null);
    let mut canonical = String::new();
    write_canonical_json(&value, &mut canonical);
    fnv1a_128_hex(canonical.as_bytes())
}

fn non_empty_str(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// Deterministic id for legacy messages that do not carry one on disk.
fn stable_message_id(file_name: &str, index: usize, message: &ChatMessageDto) -> String {
    if let Some(id) = non_empty_str(message.extra.additional.get("message_id"))
        .or_else(|| non_empty_str(message.additional.get("message_id")))
    {
        return id.to_string();
    }
    let prefix: String = message.mes.chars().take(64).collect();
    fnv1a_128_hex(
        format!(
            "{file_name}|{index}|{}|{}|{prefix}",
            message.send_date, message.is_user
        )
        .as_bytes(),
    )
}

/// Exposes a stable `message_id` on every message in a read response without
/// changing the stored file.
fn ensure_message_ids(file_name: &str, messages: &mut [ChatMessageDto]) {
    for (index, message) in messages.iter_mut().enumerate() {
        let id = stable_message_id(file_name, index, message);
        message
            .extra
            .additional
            .insert("message_id".to_string(), Value::String(id.clone()));
        message
            .additional
            .insert("message_id".to_string(), Value::String(id));
    }
}

/// Keeps an incoming `message_id` in `extra.additional`; assigns a UUID when
/// the client did not supply one.
fn normalize_saved_message_id(message: &mut ChatMessage) {
    let nested = non_empty_str(message.extra.additional.get("message_id")).map(str::to_string);
    let top_level = message
        .additional
        .remove("message_id")
        .and_then(|value| non_empty_str(Some(&value)).map(str::to_string));
    let id = nested
        .or(top_level)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    message
        .extra
        .additional
        .insert("message_id".to_string(), Value::String(id));
}

fn parse_if_match(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::IF_MATCH)?.to_str().ok()?.trim();
    let raw = raw.strip_prefix("W/").unwrap_or(raw).trim();
    let value = raw.trim_matches('"').trim();
    (!value.is_empty() && value != "*").then(|| value.to_string())
}

fn paginate_messages(
    messages: Vec<ChatMessageDto>,
    tail: Option<usize>,
    before: Option<usize>,
) -> (usize, Vec<ChatMessageDto>, bool) {
    let total = messages.len();
    let end = before.unwrap_or(total).min(total);
    let start = tail.map(|count| end.saturating_sub(count)).unwrap_or(0);
    let has_more = start > 0;
    if start == 0 && end == total {
        return (0, messages, false);
    }
    let page = messages
        .into_iter()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect();
    (start, page, has_more)
}

#[allow(dead_code)]
fn checkpoint_plan(total_messages: usize, keep_until_index: usize) -> (usize, bool) {
    let keep_count = keep_until_index.saturating_add(1).min(total_messages);
    (keep_count, keep_count < total_messages)
}

#[allow(dead_code)]
fn sanitize_branch_label(label: &str) -> String {
    let mut sanitized = String::new();
    for ch in label.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            sanitized.push(ch);
        } else if !sanitized.ends_with('-') {
            sanitized.push('-');
        }
    }
    sanitized
        .trim_matches('-')
        .chars()
        .take(48)
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

#[allow(dead_code)]
fn branch_file_base_name(
    source_file_name: &str,
    timestamp: &str,
    branch_label: Option<&str>,
) -> String {
    let stem = strip_jsonl_extension(source_file_name);
    match branch_label
        .map(sanitize_branch_label)
        .filter(|label| !label.is_empty())
    {
        Some(label) => format!("{stem}#branch-{timestamp}-{label}"),
        None => format!("{stem}#branch-{timestamp}"),
    }
}

#[allow(dead_code)]
async fn unique_branch_file_name(
    state: &AppState,
    character: &str,
    source_file_name: &str,
    timestamp: &str,
    branch_label: Option<&str>,
) -> Result<String, ApiError> {
    let base_stem = branch_file_base_name(source_file_name, timestamp, branch_label);
    let candidate = normalize_file_name(&base_stem)?;
    if !chat_exists(state, character, &candidate).await? {
        return Ok(candidate);
    }
    for suffix in 2..=1000u32 {
        let candidate = normalize_file_name(&format!("{base_stem}-{suffix}"))?;
        if !chat_exists(state, character, &candidate).await? {
            return Ok(candidate);
        }
    }
    Err(ApiError::new(
        StatusCode::CONFLICT,
        "conflict",
        format!("Unable to allocate a branch chat file name for {character}"),
    ))
}

#[allow(dead_code)]
fn chat_metadata_from_value(value: Value) -> Result<ChatMetadata, ApiError> {
    serde_json::from_value::<ChatMetadata>(value).map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("Stored chat metadata is invalid: {error}"),
        )
    })
}

fn existing_messages(dto: Option<&ChatDto>) -> Vec<ChatMessage> {
    dto.map(|dto| {
        dto.messages
            .iter()
            .cloned()
            .map(ChatMessage::from)
            .collect()
    })
    .unwrap_or_default()
}

#[allow(dead_code)]
fn chat_from_dto(dto: &ChatDto, file_name: &str) -> Result<Chat, ApiError> {
    Ok(Chat {
        user_name: dto.user_name.clone(),
        character_name: dto.character_name.clone(),
        create_date: dto.create_date.clone(),
        chat_metadata: chat_metadata_from_value(dto.chat_metadata.clone())?,
        messages: existing_messages(Some(dto)),
        file_name: Some(file_name.to_string()),
    })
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

    fn sample_message(index: usize) -> ChatMessageDto {
        let is_user = !index.is_multiple_of(2);
        ChatMessageDto {
            name: if is_user { "Bob" } else { "Alice" }.to_string(),
            is_user,
            is_system: false,
            send_date: format!("2026-01-0{} 10:00am", index + 1),
            mes: format!("message {index}"),
            extra: MessageExtraDto::from(MessageExtra::default()),
            additional: HashMap::new(),
        }
    }

    #[test]
    fn fnv1a_128_hex_matches_the_offset_basis_and_is_deterministic() {
        assert_eq!(fnv1a_128_hex(b""), "6c62272e07bb014262b821756295c58d");
        assert_eq!(fnv1a_128_hex(b"hello"), fnv1a_128_hex(b"hello"));
        assert_ne!(fnv1a_128_hex(b"hello"), fnv1a_128_hex(b"hello!"));
        assert_eq!(fnv1a_128_hex(b"hello").len(), 32);
    }

    #[test]
    fn chat_hash_is_stable_across_extra_key_insertion_order() {
        let mut first = ChatMessage::user("Bob", "hi");
        first.extra.additional.insert("a".to_string(), json!(1));
        first.extra.additional.insert("b".to_string(), json!({"y": 2, "x": 1}));
        let mut second = ChatMessage::user("Bob", "hi");
        second.extra.additional.insert("b".to_string(), json!({"x": 1, "y": 2}));
        second.extra.additional.insert("a".to_string(), json!(1));
        assert_eq!(
            compute_chat_hash(&[first.clone()]),
            compute_chat_hash(&[second])
        );

        let mut edited = first;
        edited.mes = "edited".to_string();
        assert_ne!(compute_chat_hash(&[edited]), compute_chat_hash(&[ChatMessage::user("Bob", "hi")]));
    }

    #[test]
    fn parse_if_match_accepts_quoted_weak_and_bare_hashes() {
        let mut headers = HeaderMap::new();
        assert_eq!(parse_if_match(&headers), None);
        headers.insert(header::IF_MATCH, HeaderValue::from_static("\"abc123\""));
        assert_eq!(parse_if_match(&headers).as_deref(), Some("abc123"));
        headers.insert(header::IF_MATCH, HeaderValue::from_static("W/\"abc123\""));
        assert_eq!(parse_if_match(&headers).as_deref(), Some("abc123"));
        headers.insert(header::IF_MATCH, HeaderValue::from_static("abc123"));
        assert_eq!(parse_if_match(&headers).as_deref(), Some("abc123"));
        headers.insert(header::IF_MATCH, HeaderValue::from_static("*"));
        assert_eq!(parse_if_match(&headers), None);
    }

    #[test]
    fn stable_message_ids_are_deterministic_and_preserved() {
        let mut messages = vec![sample_message(0), sample_message(1)];
        ensure_message_ids("story.jsonl", &mut messages);
        let first_ids: Vec<String> = messages
            .iter()
            .map(|message| {
                message
                    .extra
                    .additional
                    .get("message_id")
                    .and_then(Value::as_str)
                    .expect("message_id")
                    .to_string()
            })
            .collect();
        assert_eq!(first_ids.len(), 2);
        assert_ne!(first_ids[0], first_ids[1]);
        assert_eq!(
            messages[0].additional.get("message_id").and_then(Value::as_str),
            Some(first_ids[0].as_str())
        );

        let mut again = vec![sample_message(0), sample_message(1)];
        ensure_message_ids("story.jsonl", &mut again);
        let second_ids: Vec<String> = again
            .iter()
            .map(|message| {
                message
                    .extra
                    .additional
                    .get("message_id")
                    .and_then(Value::as_str)
                    .expect("message_id")
                    .to_string()
            })
            .collect();
        assert_eq!(first_ids, second_ids);

        let mut existing = sample_message(0);
        existing
            .extra
            .additional
            .insert("message_id".to_string(), json!("fixed-id"));
        ensure_message_ids("story.jsonl", &mut [existing.clone()]);
        assert_eq!(
            stable_message_id("story.jsonl", 0, &existing),
            "fixed-id"
        );

        let mut saved = ChatMessage::user("Bob", "hello");
        saved
            .additional
            .insert("message_id".to_string(), json!("incoming-id"));
        normalize_saved_message_id(&mut saved);
        assert_eq!(
            saved.extra.additional.get("message_id").and_then(Value::as_str),
            Some("incoming-id")
        );
        assert!(!saved.additional.contains_key("message_id"));

        let mut fresh = ChatMessage::user("Bob", "no id");
        normalize_saved_message_id(&mut fresh);
        let generated = fresh
            .extra
            .additional
            .get("message_id")
            .and_then(Value::as_str)
            .expect("generated id");
        assert!(!generated.is_empty());
    }

    #[test]
    fn pagination_windows_keep_the_full_chat_hash() {
        let raw: Vec<ChatMessage> = (0..5)
            .map(|index| ChatMessage::from(sample_message(index)))
            .collect();
        let full_hash = compute_chat_hash(&raw);
        let messages: Vec<ChatMessageDto> = (0..5).map(sample_message).collect();

        let (offset, page, has_more) = paginate_messages(messages.clone(), None, None);
        assert_eq!((offset, page.len(), has_more), (0, 5, false));

        let (offset, page, has_more) = paginate_messages(messages.clone(), Some(2), None);
        assert_eq!((offset, page.len(), has_more), (3, 2, true));
        assert_eq!(page[0].mes, "message 3");
        assert_eq!(page[1].mes, "message 4");

        let (offset, page, has_more) = paginate_messages(messages.clone(), Some(2), Some(4));
        assert_eq!((offset, page.len(), has_more), (2, 2, true));
        assert_eq!(page[0].mes, "message 2");
        assert_eq!(page[1].mes, "message 3");

        let (offset, page, has_more) = paginate_messages(messages.clone(), Some(10), Some(99));
        assert_eq!((offset, page.len(), has_more), (0, 5, false));

        let (offset, page, has_more) = paginate_messages(messages, Some(2), Some(0));
        assert_eq!((offset, page.len(), has_more), (0, 0, false));

        let page_raw: Vec<ChatMessage> = (0..5)
            .map(|index| ChatMessage::from(sample_message(index)))
            .collect();
        assert_eq!(compute_chat_hash(&page_raw), full_hash);
    }

    #[test]
    fn checkpoint_plan_and_branch_naming() {
        assert_eq!(checkpoint_plan(5, 1), (2, true));
        assert_eq!(checkpoint_plan(5, 4), (5, false));
        assert_eq!(checkpoint_plan(5, usize::MAX), (5, false));
        assert_eq!(checkpoint_plan(0, 0), (0, false));

        assert_eq!(
            branch_file_base_name("story.jsonl", "20261226-120000", None),
            "story#branch-20261226-120000"
        );
        assert_eq!(
            normalize_file_name(&branch_file_base_name(
                "story.jsonl",
                "20261226-120000",
                Some("before edit")
            ))
            .expect("branch file name"),
            "story#branch-20261226-120000-before-edit.jsonl"
        );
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
        let initial_hash =
            seed_character_and_chat(&router, "Alice", "story.jsonl", messages).await;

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
        let saved_hash =
            seed_character_and_chat(&router, "Alice", "story.jsonl", messages).await;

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
}
