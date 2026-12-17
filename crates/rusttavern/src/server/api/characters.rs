//! `/api/v1/characters` — the character library.
//!
//! List entries are shallow by default (no description / greeting text, which
//! is what a grid of cards needs); `?full=1` returns whole cards.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use tt_application::dto::character_dto::CharacterDto;
use tt_application::dto::chat_dto::ChatSearchResultDto;

use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Deserialize)]
pub struct ListCharactersQuery {
    /// Whole cards instead of list entries.
    #[serde(default)]
    pub full: Option<bool>,
}

/// `GET /api/v1/characters?full=0|1`
pub async fn list(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<ListCharactersQuery>,
) -> Result<Json<Vec<CharacterDto>>, ApiError> {
    log_api("list_characters");
    let state = app_state(&server).await?;
    let shallow = !query.full.unwrap_or(false);
    state
        .services
        .character_service
        .get_all_characters(shallow)
        .await
        .map(Json)
        .map_err(|error| ApiError::from(error).with_context("Failed to list characters"))
}

/// `GET /api/v1/characters/{name}`
pub async fn get(
    State(server): State<Arc<ServerState>>,
    Path(name): Path<String>,
) -> Result<Json<CharacterDto>, ApiError> {
    log_api("get_character");
    let state = app_state(&server).await?;
    state
        .services
        .character_service
        .get_character(&name)
        .await
        .map(Json)
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to get character {name}"))
        })
}

/// `GET /api/v1/characters/{name}/chats` — chat list of one character.
pub async fn chats(
    State(server): State<Arc<ServerState>>,
    Path(name): Path<String>,
) -> Result<Json<Vec<ChatSearchResultDto>>, ApiError> {
    log_api("list_character_chats");
    let state = app_state(&server).await?;
    state
        .services
        .chat_service
        .list_chat_summaries(Some(&name), false)
        .await
        .map(Json)
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to list chats of {name}"))
        })
}
