//! Cherry Studio chat-history import (`POST /api/v1/import/cherry-studio`).
//!
//! Thin HTTP adapter: decodes the request, delegates the import orchestration
//! to [`tt_application::services::cherry_import`], and publishes sync events.

use std::collections::HashSet;
use std::sync::Arc;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use axum::http::HeaderMap;
use tt_application::services::cherry_import::{BuiltinAssistantSpec, execute_cherry_import};

pub use tt_application::services::cherry_import::{CherryImportRequest, CherryImportResponse};
#[cfg(test)]
pub use tt_application::services::cherry_import::CherryImportItem;

use super::assistant::{
    ASSISTANT_AVATAR, ASSISTANT_DESCRIPTION, ASSISTANT_FILE_STEM, ASSISTANT_NAME,
    DEFAULT_ASSISTANT_SYSTEM_PROMPT,
};
use super::regex::body_error;
use super::sync_events;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

#[cfg(test)]
mod tests;

/// `POST /api/v1/import/cherry-studio`
pub async fn import(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    payload: Result<Json<CherryImportRequest>, JsonRejection>,
) -> Result<Json<CherryImportResponse>, ApiError> {
    log_api("cherry_studio_import");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let builtin_assistant = BuiltinAssistantSpec {
        name: ASSISTANT_NAME,
        avatar: ASSISTANT_AVATAR,
        file_stem: ASSISTANT_FILE_STEM,
        description: ASSISTANT_DESCRIPTION,
        system_prompt: DEFAULT_ASSISTANT_SYSTEM_PROMPT,
    };
    let outcome = execute_cherry_import(
        &state.services.character_service,
        &state.services.chat_service,
        &state.services.chat_payload_commit_service,
        &state.services.settings_service,
        request,
        &builtin_assistant,
    )
    .await
    .map_err(ApiError::from)?;

    if !outcome.response.dry_run {
        let mut notified_characters: HashSet<&str> = HashSet::new();
        for item in &outcome.response.items {
            if item.action == "skipped" {
                continue;
            }
            if notified_characters.insert(item.character_name.as_str()) {
                sync_events::publish_resource_changed(
                    &state,
                    &headers,
                    "character",
                    "updated",
                    Some(&item.character_name),
                );
            }
            let target = format!("{}/{}", item.character_name, item.chat_file);
            let change = if item.action == "updated" {
                "updated"
            } else {
                "created"
            };
            sync_events::publish_resource_changed(
                &state,
                &headers,
                "chat",
                change,
                Some(&target),
            );
        }
    }

    Ok(Json(outcome.response))
}
