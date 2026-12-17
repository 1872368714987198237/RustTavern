//! `/api/v1/presets` — settings presets and templates.
//!
//! The first path segment selects the kind of preset. The names are the ones
//! the storage layer already uses, plus `chat_completion` as the readable
//! alias of the legacy `openai` id.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use tt_domain::models::preset::{Preset, PresetType};

use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

/// Path segment → preset kind.
fn parse_preset_type(segment: &str) -> Option<PresetType> {
    if segment == "chat_completion" {
        return Some(PresetType::OpenAI);
    }
    PresetType::from_api_id(segment)
}

/// `GET /api/v1/presets/{type}` — preset names of one kind.
pub async fn list(
    State(server): State<Arc<ServerState>>,
    Path(preset_type): Path<String>,
) -> Result<Json<Vec<String>>, ApiError> {
    log_api("list_presets");
    let Some(preset_type) = parse_preset_type(&preset_type) else {
        return Err(ApiError::bad_request(
            "Unknown preset type; expected one of chat_completion, instruct, context, sysprompt, reasoning",
        ));
    };
    let state = app_state(&server).await?;
    state
        .services
        .preset_service
        .list_presets(&preset_type)
        .await
        .map(Json)
        .map_err(|error| ApiError::from(error).with_context("Failed to list presets"))
}

/// `GET /api/v1/presets/{type}/{name}`
pub async fn get(
    State(server): State<Arc<ServerState>>,
    Path((preset_type, name)): Path<(String, String)>,
) -> Result<Json<Preset>, ApiError> {
    log_api("get_preset");
    let Some(preset_type) = parse_preset_type(&preset_type) else {
        return Err(ApiError::bad_request(
            "Unknown preset type; expected one of chat_completion, instruct, context, sysprompt, reasoning",
        ));
    };
    let state = app_state(&server).await?;
    state
        .services
        .preset_service
        .get_preset(&name, &preset_type)
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to get preset"))?
        .map(Json)
        .ok_or_else(|| ApiError::not_found(format!("Preset {name}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_completion_aliases_the_legacy_openai_id() {
        assert_eq!(parse_preset_type("chat_completion"), Some(PresetType::OpenAI));
        assert_eq!(parse_preset_type("openai"), Some(PresetType::OpenAI));
        assert_eq!(parse_preset_type("instruct"), Some(PresetType::Instruct));
        assert_eq!(parse_preset_type("context"), Some(PresetType::Context));
    }

    #[test]
    fn unknown_kind_is_rejected() {
        assert_eq!(parse_preset_type("claude"), None);
        assert_eq!(parse_preset_type(""), None);
    }
}
