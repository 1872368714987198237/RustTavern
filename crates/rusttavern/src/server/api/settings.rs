//! `/api/v1/settings` — both settings documents in one response.
//!
//! `rusttavern` is this backend's own settings; `sillytavern` is the big
//! settings document the legacy frontend owns (connections, presets in use,
//! regex rules, UI state), parsed from its stored text so the client gets an
//! object instead of a string. `revision` changes whenever anything in the
//! document is saved, which is what a client caches on.

use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde::Serialize;
use serde_json::Value;
use tt_application::dto::settings_dto::{RustTavernSettingsDto, UserSettingsRevisionDto};

use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Serialize)]
pub struct SettingsResponse {
    pub rusttavern: RustTavernSettingsDto,
    pub sillytavern: Value,
    pub revision: UserSettingsRevisionDto,
}

/// `GET /api/v1/settings`
pub async fn get(State(server): State<Arc<ServerState>>) -> Result<Json<SettingsResponse>, ApiError> {
    log_api("get_settings");
    let state = app_state(&server).await?;
    let settings_service = &state.services.settings_service;
    let (rusttavern, legacy) = tokio::join!(
        settings_service.get_rusttavern_settings(),
        settings_service.get_sillytavern_settings()
    );
    let rusttavern =
        rusttavern.map_err(|error| ApiError::from(error).with_context("Failed to read RustTavern settings"))?;
    let legacy =
        legacy.map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;
    let sillytavern = serde_json::from_str::<Value>(&legacy.settings)
        .map_err(|error| ApiError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("Stored settings are not valid JSON: {error}"),
        ))?;

    Ok(Json(SettingsResponse {
        rusttavern,
        sillytavern,
        revision: legacy.rusttavern_settings_revision,
    }))
}
