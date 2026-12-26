//! `/api/v1/variables` — the variables as stored, for the editor.
//!
//! Global variables live in the settings document
//! (`extension_settings.variables.global`); a chat's own in its
//! `chat_metadata.variables`. `PUT` replaces either side wholesale; omitted
//! sides stay untouched.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State, rejection::JsonRejection};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};
use ts_rs::TS;
use tt_application::dto::settings_dto::{UserSettingsPatchDto, UserSettingsPatchOpDto};

use super::regex::body_error;
use crate::app::AppState;
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Clone, Serialize, PartialEq, TS)]
pub struct VariablesResponse {
    /// `chat_metadata.variables` of the chat; empty without one.
    pub local: BTreeMap<String, JsonValue>,
    /// `extension_settings.variables.global`.
    pub global: BTreeMap<String, JsonValue>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct VariablesQuery {
    /// With `chat`: the character the chat belongs to.
    pub character: Option<String>,
    /// A chat file name, when its own variables are wanted too.
    pub chat: Option<String>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct PutVariablesRequest {
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub chat: Option<String>,
    #[serde(default)]
    pub local: Option<BTreeMap<String, JsonValue>>,
    #[serde(default)]
    pub global: Option<BTreeMap<String, JsonValue>>,
}

/// `GET /api/v1/variables?character=&chat=` — the global variables, and a
/// chat's own when both `character` and `chat` are given.
pub async fn get(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<VariablesQuery>,
) -> Result<Json<VariablesResponse>, ApiError> {
    log_api("get_variables");
    let state = app_state(&server).await?;
    read_variables(
        &state,
        query.character.as_deref(),
        query.chat.as_deref(),
    )
    .await
    .map(Json)
}

/// `PUT /api/v1/variables` — replace local and/or global variables.
pub async fn put(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    payload: Result<Json<PutVariablesRequest>, JsonRejection>,
) -> Result<Json<VariablesResponse>, ApiError> {
    log_api("put_variables");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let PutVariablesRequest {
        character,
        chat,
        local,
        global,
    } = request;
    if local.is_none() && global.is_none() {
        return Err(ApiError::bad_request(
            "At least one of local or global variables is required",
        ));
    }

    let local_locator = match &local {
        Some(_) => match (character.as_deref(), chat.as_deref()) {
            (Some(character), Some(chat)) if !character.is_empty() && !chat.is_empty() => {
                Some((character, chat))
            }
            _ => {
                return Err(ApiError::bad_request(
                    "Writing local variables requires character and chat",
                ));
            }
        },
        None => None,
    };

    if let Some((character, chat)) = local_locator {
        state
            .services
            .chat_service
            .get_chat(character, chat)
            .await
            .map_err(|error| {
                ApiError::from(error).with_context(&format!(
                    "Failed to load chat {character}/{chat}"
                ))
            })?;
    }

    let global_patch = match global {
        Some(global) => Some(build_global_variables_patch(&state, global).await?),
        None => None,
    };

    if let (Some((character, chat)), Some(local)) = (local_locator, local) {
        let variables = JsonValue::Object(local.into_iter().collect::<Map<String, JsonValue>>());
        state
            .services
            .chat_service
            .set_character_chat_metadata_variables(character, chat, variables)
            .await
            .map_err(|error| {
                ApiError::from(error).with_context(&format!(
                    "Failed to write variables of chat {character}/{chat}"
                ))
            })?;
    }

    if let Some(patch) = global_patch {
        state
            .services
            .settings_service
            .save_user_settings_patch(patch)
            .await
            .map_err(|error| {
                ApiError::from(error).with_context("Failed to write global variables")
            })?;
    }

    let target = local_locator.map(|(character, chat)| format!("{character}/{chat}"));
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "variables",
        "updated",
        target.as_deref(),
    );

    read_variables(&state, character.as_deref(), chat.as_deref())
        .await
        .map(Json)
}

async fn read_variables(
    state: &AppState,
    character: Option<&str>,
    chat: Option<&str>,
) -> Result<VariablesResponse, ApiError> {
    let document = state
        .services
        .settings_service
        .sillytavern_document()
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;

    let mut local = BTreeMap::new();
    if let (Some(character), Some(file)) = (character, chat) {
        let loaded = state
            .services
            .chat_service
            .get_chat(character, file)
            .await
            .map_err(|error| {
                ApiError::from(error)
                    .with_context(&format!("Failed to load chat {character}/{file}"))
            })?;
        local = tt_application::services::macro_service::object(
            loaded.chat_metadata.get("variables"),
        );
    }

    Ok(VariablesResponse {
        local,
        global: tt_application::services::macro_service::object(
            document.pointer("/extension_settings/variables/global"),
        ),
    })
}

async fn build_global_variables_patch(
    state: &AppState,
    global: BTreeMap<String, JsonValue>,
) -> Result<UserSettingsPatchDto, ApiError> {
    let settings_service = &state.services.settings_service;
    let legacy = settings_service
        .get_sillytavern_settings()
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;
    let document: JsonValue = serde_json::from_str(&legacy.settings).map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("Stored settings are not valid JSON: {error}"),
        )
    })?;
    let mut extension_settings = match document.get("extension_settings") {
        Some(JsonValue::Object(map)) => map.clone(),
        Some(_) => {
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Stored settings extension_settings is not an object",
            ));
        }
        None => Map::new(),
    };
    let mut variables = match extension_settings.get("variables") {
        Some(JsonValue::Object(map)) => map.clone(),
        Some(_) => {
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Stored settings extension_settings.variables is not an object",
            ));
        }
        None => Map::new(),
    };
    variables.insert(
        "global".to_string(),
        JsonValue::Object(global.into_iter().collect::<Map<String, JsonValue>>()),
    );
    extension_settings.insert("variables".to_string(), JsonValue::Object(variables));
    let revision = legacy.rusttavern_settings_revision;
    Ok(UserSettingsPatchDto {
        hash_algorithm: revision.hash_algorithm,
        base_hash: revision.settings_hash,
        ops: vec![UserSettingsPatchOpDto::Set {
            path: vec!["extension_settings".to_string()],
            value: JsonValue::Object(extension_settings),
        }],
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn put_request_reads_local_and_global_maps() {
        let request: PutVariablesRequest = serde_json::from_value(json!({
            "character": "Alice",
            "chat": "chat.jsonl",
            "local": { "hp": 10 },
            "global": { "gold": "3" }
        }))
        .expect("put request");
        assert_eq!(request.character.as_deref(), Some("Alice"));
        assert_eq!(request.local.expect("local").get("hp"), Some(&json!(10)));
        assert_eq!(request.global.expect("global").get("gold"), Some(&json!("3")));
    }
}
