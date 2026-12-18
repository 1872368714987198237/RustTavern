//! `/api/v1/variables` — the variables as stored, for the editor.
//!
//! Global variables live in the settings document
//! (`extension_settings.variables.global`); a chat's own in its
//! `chat_metadata.variables`. Reading is cheap; writing happens where a
//! chat is saved, which the generation step owns.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct VariablesResponse {
    /// `chat_metadata.variables` of the chat; empty without one.
    pub local: BTreeMap<String, JsonValue>,
    /// `extension_settings.variables.global`.
    pub global: BTreeMap<String, JsonValue>,
}

#[derive(Debug, Default, Deserialize)]
pub struct VariablesQuery {
    /// With `chat`: the character the chat belongs to.
    pub character: Option<String>,
    /// A chat file name, when its own variables are wanted too.
    pub chat: Option<String>,
}

/// `GET /api/v1/variables?character=&chat=` — the global variables, and a
/// chat's own when both `character` and `chat` are given.
pub async fn get(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<VariablesQuery>,
) -> Result<Json<VariablesResponse>, ApiError> {
    log_api("get_variables");
    let state = app_state(&server).await?;
    let document = state
        .services
        .settings_service
        .sillytavern_document()
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;

    let mut local = BTreeMap::new();
    if let (Some(character), Some(file)) = (query.character.as_deref(), query.chat.as_deref()) {
        let chat = state
            .services
            .chat_service
            .get_chat(character, file)
            .await
            .map_err(|error| {
                ApiError::from(error).with_context(&format!("Failed to load chat {character}/{file}"))
            })?;
        local = tt_application::services::macro_service::object(chat.chat_metadata.get("variables"));
    }

    Ok(Json(VariablesResponse {
        local,
        global: tt_application::services::macro_service::object(
            document.pointer("/extension_settings/variables/global"),
        ),
    }))
}
