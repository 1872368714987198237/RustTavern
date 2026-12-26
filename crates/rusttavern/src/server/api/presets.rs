//! `/api/v1/presets` — settings presets and templates.
//!
//! The first path segment selects the kind of preset. The names are the ones
//! the storage layer already uses, plus `chat_completion` as the readable
//! alias of the legacy `openai` id.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State, rejection::JsonRejection};
use axum::http::HeaderMap;
use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;
use tt_domain::models::preset::{Preset, PresetType};

use super::regex::body_error;
use super::sync_events;
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

const EXPECTED_PRESET_TYPES: &str =
    "Unknown preset type; expected one of chat_completion, instruct, context, sysprompt, reasoning";

#[derive(Debug, Serialize, TS)]
pub struct SavedPresetResponse {
    pub saved: bool,
    pub name: String,
}

#[derive(Debug, Serialize, TS)]
pub struct DeletedPresetResponse {
    pub deleted: bool,
}

/// Path segment → preset kind.
fn parse_preset_type(segment: &str) -> Option<PresetType> {
    if segment == "chat_completion" {
        return Some(PresetType::OpenAI);
    }
    PresetType::from_api_id(segment)
}

/// A request body is usually the preset's data object; accept the `Preset`
/// response shape (`{ name, preset_type, data }`) as a convenience too.
fn preset_data_from_body(body: Value) -> Value {
    let is_preset_envelope = body.as_object().is_some_and(|object| {
        object.len() == 3
            && object.get("name").is_some_and(Value::is_string)
            && object.get("preset_type").is_some()
            && object.get("data").is_some_and(Value::is_object)
    });
    if is_preset_envelope {
        body.get("data").cloned().unwrap_or(Value::Null)
    } else {
        body
    }
}

/// `GET /api/v1/presets/{type}` — preset names of one kind.
pub async fn list(
    State(server): State<Arc<ServerState>>,
    Path(preset_type): Path<String>,
) -> Result<Json<Vec<String>>, ApiError> {
    log_api("list_presets");
    let Some(preset_type) = parse_preset_type(&preset_type) else {
        return Err(ApiError::bad_request(EXPECTED_PRESET_TYPES));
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
        return Err(ApiError::bad_request(EXPECTED_PRESET_TYPES));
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

/// `PUT /api/v1/presets/{type}/{name}` — create or replace a preset.
pub async fn put(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path((preset_type, name)): Path<(String, String)>,
    payload: Result<Json<Value>, JsonRejection>,
) -> Result<Json<SavedPresetResponse>, ApiError> {
    log_api("save_preset");
    let Json(body) = payload.map_err(body_error)?;
    let Some(preset_type) = parse_preset_type(&preset_type) else {
        return Err(ApiError::bad_request(EXPECTED_PRESET_TYPES));
    };
    let state = app_state(&server).await?;
    let preset = Preset::new(name.clone(), preset_type, preset_data_from_body(body));
    state
        .services
        .preset_service
        .save_preset(&preset)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to save preset {name}"))
        })?;
    sync_events::publish_resource_changed(&state, &headers, "preset", "updated", Some(&name));
    Ok(Json(SavedPresetResponse { saved: true, name }))
}

/// `DELETE /api/v1/presets/{type}/{name}`
pub async fn delete(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path((preset_type, name)): Path<(String, String)>,
) -> Result<Json<DeletedPresetResponse>, ApiError> {
    log_api("delete_preset");
    let Some(preset_type) = parse_preset_type(&preset_type) else {
        return Err(ApiError::bad_request(EXPECTED_PRESET_TYPES));
    };
    let state = app_state(&server).await?;
    state
        .services
        .preset_service
        .delete_preset(&name, &preset_type)
        .await
        .map_err(|error| {
            ApiError::from(error)
                .with_context(&format!("Failed to delete preset {name}"))
        })?;
    sync_events::publish_resource_changed(&state, &headers, "preset", "deleted", Some(&name));
    Ok(Json(DeletedPresetResponse { deleted: true }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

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

    #[test]
    fn preset_envelope_unwraps_only_the_response_shape() {
        let envelope = json!({
            "name": "Default",
            "preset_type": "OpenAI",
            "data": { "temperature": 0.7 }
        });
        assert_eq!(preset_data_from_body(envelope), json!({ "temperature": 0.7 }));

        let raw = json!({ "temperature": 0.7, "data": { "nested": true } });
        assert_eq!(preset_data_from_body(raw.clone()), raw);
    }
}
