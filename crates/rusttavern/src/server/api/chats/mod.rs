//! `/api/v1/chats` — chat lists, stored chat files and their writes.
//!
//! A chat is addressed by its character and its file name. The file name is
//! the rest of the path (`{*file_name}`), so names that contain `/` (chat
//! folders) still arrive in one piece. Saves go through the streamed
//! `ChatPayloadCommitService`, which is the same atomic publish path the
//! legacy frontend uses. Hashing, pagination, stable message IDs and
//! checkpoint planning live in `tt_application::services::chat_api_helpers`;
//! handler execution lives in `ops`.

use std::collections::HashMap;
use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State, rejection::JsonRejection};
use axum::http::HeaderMap;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_application::dto::chat_dto::{ChatDto, ChatMessageDto, ChatSearchResultDto, MessageExtraDto};
use tt_domain::models::chat::{ChatMessage, MessageExtra};
#[cfg(test)]
use axum::http::{StatusCode, header};
#[cfg(test)]
use tt_domain::models::chat::Chat;

use super::regex::body_error;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

mod ops;

pub(crate) use ops::{commit_chat, default_user_name, normalize_file_name, unique_default_file_name};
#[cfg(test)]
pub(crate) use ops::{encode_chat_payload, parse_optional_json};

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
    let state = app_state(&server).await?;
    ops::get_chat_inner(&state, &character, &file_name, query).await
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
    let state = app_state(&server).await?;
    ops::create_chat_inner(&state, &headers, &character, &body).await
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
    let state = app_state(&server).await?;
    ops::save_chat_inner(&state, &headers, &character, &file_name, request).await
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
    let state = app_state(&server).await?;
    ops::checkpoint_chat_inner(&state, &headers, request).await
}

/// `DELETE /api/v1/chats/{character}/{*file_name}`
pub async fn delete(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path((character, file_name)): Path<(String, String)>,
) -> Result<Json<DeletedChatResponse>, ApiError> {
    log_api("delete_chat");
    let state = app_state(&server).await?;
    ops::delete_chat_inner(&state, &headers, &character, &file_name).await
}

#[cfg(test)]
mod tests;
