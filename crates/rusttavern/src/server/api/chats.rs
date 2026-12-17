//! `/api/v1/chats` — chat lists and stored chat files.
//!
//! A chat is addressed by its character and its file name. The file name is
//! the rest of the path (`{*file_name}`), so names that contain `/` (chat
//! folders) still arrive in one piece.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use tt_application::dto::chat_dto::{ChatDto, ChatSearchResultDto};

use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Deserialize)]
pub struct ListChatsQuery {
    /// Restrict the list to one character; omitted lists every chat.
    pub character: Option<String>,
    /// Include each chat's metadata block in the summaries.
    #[serde(default)]
    pub metadata: Option<bool>,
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
