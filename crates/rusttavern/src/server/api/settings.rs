//! `/api/v1/settings` — both settings documents in one response, plus patching.
//!
//! `rusttavern` is this backend's own settings; `sillytavern` is the big
//! settings document the legacy frontend owns (connections, presets in use,
//! regex rules, UI state), parsed from its stored text so the client gets an
//! object instead of a string. `revision` changes whenever anything in the
//! document is saved, which is what a client caches on.

use std::sync::Arc;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_application::dto::settings_dto::{
    RustTavernSettingsDto, UpdateRustTavernSettingsDto, UserSettingsPatchDto,
    UserSettingsPatchOpDto, UserSettingsRevisionDto,
};
use tt_application::errors::ApplicationError;

use super::regex::body_error;
use super::sync_events;
use crate::app::AppState;
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Serialize, TS)]
pub struct SettingsResponse {
    pub rusttavern: RustTavernSettingsDto,
    pub sillytavern: Value,
    pub revision: UserSettingsRevisionDto,
}

/// `PATCH /api/v1/settings` — patch the SillyTavern document with a JSON merge
/// patch (`patch`) or explicit ops (`ops`), and/or update RustTavern settings.
#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct PatchSettingsRequest {
    #[serde(default)]
    pub patch: Option<Value>,
    #[serde(default)]
    pub ops: Option<Vec<UserSettingsPatchOpDto>>,
    #[serde(default)]
    pub rusttavern: Option<UpdateRustTavernSettingsDto>,
}

/// `GET /api/v1/settings`
pub async fn get(State(server): State<Arc<ServerState>>) -> Result<Json<SettingsResponse>, ApiError> {
    log_api("get_settings");
    let state = app_state(&server).await?;
    read_settings(&state).await.map(Json)
}

/// `PATCH /api/v1/settings`
pub async fn patch(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    payload: Result<Json<PatchSettingsRequest>, JsonRejection>,
) -> Result<Json<SettingsResponse>, ApiError> {
    log_api("patch_settings");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    apply_settings_patch(&state, request).await?;
    sync_events::publish_resource_changed(&state, &headers, "settings", "updated", Some("user"));
    read_settings(&state).await.map(Json)
}

async fn read_settings(state: &AppState) -> Result<SettingsResponse, ApiError> {
    let settings_service = &state.services.settings_service;
    let (rusttavern, legacy) = tokio::join!(
        settings_service.get_rusttavern_settings(),
        settings_service.get_sillytavern_settings()
    );
    let rusttavern = rusttavern.map_err(|error| {
        ApiError::from(error).with_context("Failed to read RustTavern settings")
    })?;
    let legacy =
        legacy.map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;
    let sillytavern = serde_json::from_str::<Value>(&legacy.settings).map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("Stored settings are not valid JSON: {error}"),
        )
    })?;

    Ok(SettingsResponse {
        rusttavern,
        sillytavern,
        revision: legacy.rusttavern_settings_revision,
    })
}

async fn apply_settings_patch(
    state: &AppState,
    request: PatchSettingsRequest,
) -> Result<(), ApiError> {
    let PatchSettingsRequest {
        patch,
        ops,
        rusttavern,
    } = request;
    if patch.is_none() && ops.is_none() && rusttavern.is_none() {
        return Err(ApiError::bad_request(
            "PATCH /api/v1/settings requires patch, ops or rusttavern",
        ));
    }
    if patch.is_some() && ops.is_some() {
        return Err(ApiError::bad_request(
            "Provide either patch or ops, not both",
        ));
    }

    let settings_service = &state.services.settings_service;
    if patch.is_some() || ops.is_some() {
        let mut last_conflict = None;
        let mut applied = false;
        for attempt in 0..4 {
            let current = settings_service
                .get_sillytavern_settings()
                .await
                .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;
            let document: Value = serde_json::from_str(&current.settings).map_err(|error| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    format!("Stored settings are not valid JSON: {error}"),
                )
            })?;
            let patch_ops = match &patch {
                Some(patch) => json_merge_patch_ops(&document, patch)?,
                None => ops.clone().unwrap_or_default(),
            };
            let revision = current.rusttavern_settings_revision;
            match settings_service
                .save_user_settings_patch(UserSettingsPatchDto {
                    hash_algorithm: revision.hash_algorithm,
                    base_hash: revision.settings_hash,
                    ops: patch_ops,
                })
                .await
            {
                Ok(_) => {
                    applied = true;
                    break;
                }
                Err(ApplicationError::Conflict(message)) if attempt + 1 < 4 => {
                    last_conflict = Some(message);
                    settings_service.clear_cache().await;
                }
                Err(error) => {
                    return Err(ApiError::from(error).with_context("Failed to patch settings"));
                }
            }
        }
        if !applied {
            return Err(ApiError::from(ApplicationError::Conflict(
                last_conflict.unwrap_or_else(|| "The settings changed while saving".to_string()),
            ))
            .with_context("Failed to patch settings"));
        }
    }

    if let Some(rusttavern) = rusttavern {
        settings_service
            .update_rusttavern_settings(rusttavern)
            .await
            .map_err(|error| {
                ApiError::from(error).with_context("Failed to update RustTavern settings")
            })?;
    }
    Ok(())
}

/// Turns an RFC 7396 JSON merge patch into patch operations. Current values
/// are needed only to skip deleting keys that do not exist (the settings
/// service rejects deleting a missing path).
fn json_merge_patch_ops(
    current: &Value,
    patch: &Value,
) -> Result<Vec<UserSettingsPatchOpDto>, ApiError> {
    if !patch.is_object() {
        return Err(ApiError::bad_request(
            "Settings patch must be a JSON object",
        ));
    }
    let mut ops = Vec::new();
    collect_merge_patch_ops(&mut Vec::new(), Some(current), patch, &mut ops);
    Ok(ops)
}

fn collect_merge_patch_ops(
    path: &mut Vec<String>,
    current: Option<&Value>,
    patch: &Value,
    ops: &mut Vec<UserSettingsPatchOpDto>,
) {
    if patch.is_null() {
        if !path.is_empty() && current.is_some() {
            ops.push(UserSettingsPatchOpDto::Delete { path: path.clone() });
        }
        return;
    }
    if let Some(patch_object) = patch.as_object() {
        if let Some(current_object) = current.and_then(Value::as_object) {
            for (key, value) in patch_object {
                path.push(key.clone());
                collect_merge_patch_ops(path, current_object.get(key), value, ops);
                path.pop();
            }
            return;
        }
        let cleaned = merge_patch_value(&Value::Object(serde_json::Map::new()), patch);
        ops.push(UserSettingsPatchOpDto::Set {
            path: path.clone(),
            value: cleaned,
        });
        return;
    }
    ops.push(UserSettingsPatchOpDto::Set {
        path: path.clone(),
        value: patch.clone(),
    });
}

fn merge_patch_value(current: &Value, patch: &Value) -> Value {
    let Value::Object(patch_object) = patch else {
        return patch.clone();
    };
    let mut target = match current {
        Value::Object(object) => object.clone(),
        _ => serde_json::Map::new(),
    };
    for (key, patch_value) in patch_object {
        if patch_value.is_null() {
            target.remove(key);
        } else {
            let merged = match target.get(key) {
                Some(existing) => merge_patch_value(existing, patch_value),
                None => merge_patch_value(&Value::Null, patch_value),
            };
            target.insert(key.clone(), merged);
        }
    }
    Value::Object(target)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn merge_patch_updates_and_deletes_nested_keys() {
        let current = json!({
            "name1": "Bob",
            "power_user": { "theme": "dark", "keep": true }
        });
        let patch = json!({
            "name1": "Alice",
            "power_user": { "theme": "light", "keep": null, "missing": null }
        });
        let ops = json_merge_patch_ops(&current, &patch).expect("ops");
        assert_eq!(ops.len(), 3);
        assert!(ops.iter().any(|op| matches!(
            op,
            UserSettingsPatchOpDto::Set { path, value }
                if path == &vec!["name1".to_string()] && value == &json!("Alice")
        )));
        assert!(ops.iter().any(|op| matches!(
            op,
            UserSettingsPatchOpDto::Set { path, value }
                if path == &vec!["power_user".to_string(), "theme".to_string()]
                    && value == &json!("light")
        )));
        // Existing nested key deletion is emitted; missing keys are skipped.
        // `keep` is present so it gets a Delete; `missing` does not.
        assert!(ops.iter().any(|op| matches!(
            op,
            UserSettingsPatchOpDto::Delete { path }
                if path == &vec!["power_user".to_string(), "keep".to_string()]
        )));
        assert!(!ops.iter().any(|op| matches!(
            op,
            UserSettingsPatchOpDto::Delete { path }
                if path.contains(&"missing".to_string())
        )));
    }

    #[test]
    fn merge_patch_creates_missing_parent_objects() {
        let current = json!({});
        let patch = json!({ "extension_settings": { "variables": { "global": { "gold": 3 } } } });
        let ops = json_merge_patch_ops(&current, &patch).expect("ops");
        assert_eq!(ops.len(), 1);
        match &ops[0] {
            UserSettingsPatchOpDto::Set { path, value } => {
                assert_eq!(path, &vec!["extension_settings".to_string()]);
                assert_eq!(value.pointer("/variables/global/gold"), Some(&json!(3)));
            }
            other => panic!("unexpected op: {other:?}"),
        }
    }

    #[test]
    fn merge_patch_rejects_non_object_patch() {
        let error = json_merge_patch_ops(&json!({}), &json!([])).unwrap_err();
        assert_eq!(error.status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn concurrent_patches_merge_and_publish_resource_changed_with_client_id() {
        use axum::body::{Body, to_bytes};
        use axum::http::{Method, Request};
        use tower::ServiceExt;

        let (server, state, root) = crate::server::api::slash::tests::test_state("settings-sync").await;
        let router = crate::server::api::routes().with_state(server);
        let mut changes = state.resource_events.subscribe();

        let send = |client: &'static str, field: &'static str, value: &'static str| {
            let router = router.clone();
            async move {
                let body = json!({ "patch": { field: value } });
                let response = router
                    .oneshot(
                        Request::builder()
                            .method(Method::PATCH)
                            .uri("/api/v1/settings")
                            .header("content-type", "application/json")
                            .header("x-rt-client-id", client)
                            .body(Body::from(body.to_string()))
                            .expect("request"),
                    )
                    .await
                    .expect("response");
                let status = response.status();
                let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
                let json: Value = serde_json::from_slice(&bytes).expect("json");
                (status, json)
            }
        };
        let (phone, pc) = tokio::join!(
            send("phone-1", "name1", "PhoneUser"),
            send("pc-1", "name2", "PcChar")
        );
        assert_eq!(phone.0, StatusCode::OK, "{}", phone.1);
        assert_eq!(pc.0, StatusCode::OK, "{}", pc.1);

        let response = router
            .clone()
            .oneshot(Request::builder().uri("/api/v1/settings").body(Body::empty()).expect("request"))
            .await
            .expect("response");
        let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
        let settings: Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(settings["sillytavern"]["name1"], json!("PhoneUser"));
        assert_eq!(settings["sillytavern"]["name2"], json!("PcChar"));

        let mut seen_clients = Vec::new();
        let mut last_revision = 0;
        for _ in 0..2 {
            let event = tokio::time::timeout(std::time::Duration::from_secs(2), changes.recv())
                .await
                .expect("resource event arrives")
                .expect("resource event");
            assert_eq!(event.resource, "settings");
            assert_eq!(event.action, "updated");
            assert_eq!(event.target.as_deref(), Some("user"));
            assert!(event.revision > last_revision);
            last_revision = event.revision;
            assert!(!event.timestamp.is_empty());
            seen_clients.push(event.origin_client_id.expect("client id"));
        }
        seen_clients.sort();
        assert_eq!(seen_clients, vec!["pc-1".to_string(), "phone-1".to_string()]);

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn patch_request_parses_patch_ops_and_rusttavern() {
        let request: PatchSettingsRequest = serde_json::from_value(json!({
            "patch": { "name1": "Alice" }
        }))
        .expect("patch request");
        assert!(request.patch.is_some());
        assert!(request.ops.is_none());

        let request: PatchSettingsRequest = serde_json::from_value(json!({
            "ops": [{ "op": "delete", "path": ["old"] }]
        }))
        .expect("ops request");
        assert_eq!(request.ops.expect("ops").len(), 1);
    }
}
