//! `/api/v1/quick-replies` — Quick Reply sets stored as SillyTavern JSON files.
//!
//! The files live in `<data_root>/default-user/QuickReplies/*.json` (the same
//! directory `composition/repositories.rs` gives `FileQuickReplyRepository`).
//! Upstream stores the list under the camelCase `qrList` key; this façade
//! exposes the snake_case `qr_list` shape and reads `qrList` transparently.

use std::collections::HashMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State, rejection::JsonRejection};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ts_rs::TS;
use tt_domain::models::filename::sanitize_filename;

use super::regex::body_error;
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct QuickReplyItemDto {
    #[serde(default)]
    pub id: i64,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub icon: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct QuickReplySetDto {
    pub name: String,
    #[serde(default, alias = "qrList")]
    pub qr_list: Vec<QuickReplyItemDto>,
}

#[derive(Debug, Serialize, TS)]
pub struct QuickRepliesListResponse {
    pub sets: Vec<QuickReplySetDto>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct SaveQuickReplySetRequest {
    #[serde(rename = "qr_list", alias = "qrList")]
    pub qr_list: Vec<QuickReplyItemDto>,
    /// Unknown upstream set fields (`disableSend`, `placeBeforeInput`, ...)
    /// are preserved as-is when the set is saved.
    #[serde(flatten, default)]
    pub additional: HashMap<String, Value>,
}

#[derive(Debug, Serialize, TS)]
pub struct QuickReplyDeleteResponse {
    pub deleted: bool,
}

#[derive(Debug, Deserialize)]
struct StoredQuickReplySet {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, alias = "qrList")]
    qr_list: Vec<QuickReplyItemDto>,
}

fn quick_replies_directory(data_root: &std::path::Path) -> std::path::PathBuf {
    data_root.join("default-user").join("QuickReplies")
}

fn validate_quick_reply_name(name: &str) -> Result<String, ApiError> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.contains("..")
    {
        return Err(ApiError::bad_request(format!(
            "Invalid Quick Reply set name: {name:?}"
        )));
    }
    Ok(trimmed.to_string())
}

fn parse_stored_set(file_stem: &str, raw: &str) -> Result<QuickReplySetDto, ApiError> {
    let stored: StoredQuickReplySet = serde_json::from_str(raw).map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("Stored Quick Reply set {file_stem} is not valid JSON: {error}"),
        )
    })?;
    let name = stored
        .name
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| file_stem.to_string());
    Ok(QuickReplySetDto {
        name,
        qr_list: stored.qr_list,
    })
}

fn save_payload(name: &str, request: &SaveQuickReplySetRequest) -> Result<Value, ApiError> {
    let items = serde_json::to_value(&request.qr_list).map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("Failed to serialize Quick Reply items: {error}"),
        )
    })?;
    let mut object: Map<String, Value> = request.additional.clone().into_iter().collect();
    object.remove("name");
    object.remove("qrList");
    object.remove("qr_list");
    object.insert("name".to_string(), json!(name));
    object.insert("qrList".to_string(), items);
    Ok(Value::Object(object))
}

/// `GET /api/v1/quick-replies`
pub async fn list(State(server): State<Arc<ServerState>>) -> Result<Json<QuickRepliesListResponse>, ApiError> {
    log_api("list_quick_replies");
    let _state = app_state(&server).await?;
    let directory = quick_replies_directory(&server.data_root);
    let mut entries = match tokio::fs::read_dir(&directory).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Json(QuickRepliesListResponse { sets: Vec::new() }));
        }
        Err(error) => {
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("Failed to read Quick Replies directory: {error}"),
            ));
        }
    };
    let mut sets = Vec::new();
    while let Some(entry) = entries.next_entry().await.map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("Failed to read Quick Replies directory entry: {error}"),
        )
    })? {
        let path = entry.path();
        let is_json = path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("json"));
        if !path.is_file() || !is_json {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default();
        let raw = tokio::fs::read_to_string(&path).await.map_err(|error| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("Failed to read Quick Reply set {stem}: {error}"),
            )
        })?;
        sets.push(parse_stored_set(stem, &raw)?);
    }
    sets.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(Json(QuickRepliesListResponse { sets }))
}

/// `PUT /api/v1/quick-replies/{name}` — create or replace one set.
pub async fn save(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    Path(name): Path<String>,
    payload: Result<Json<SaveQuickReplySetRequest>, JsonRejection>,
) -> Result<Json<QuickReplySetDto>, ApiError> {
    log_api("save_quick_reply_set");
    let Json(request) = payload.map_err(body_error)?;
    let name = validate_quick_reply_name(&name)?;
    let state = app_state(&server).await?;
    let payload = save_payload(&name, &request)?;
    state
        .services
        .quick_reply_service
        .save_quick_reply_set(payload)
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to save Quick Reply set"))?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "quick_replies",
        "updated",
        Some(name.as_str()),
    );
    Ok(Json(QuickReplySetDto {
        name,
        qr_list: request.qr_list,
    }))
}

/// `DELETE /api/v1/quick-replies/{name}`
pub async fn delete(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    Path(name): Path<String>,
) -> Result<Json<QuickReplyDeleteResponse>, ApiError> {
    log_api("delete_quick_reply_set");
    let name = validate_quick_reply_name(&name)?;
    let state = app_state(&server).await?;
    let filename = sanitize_filename(&format!("{name}.json"));
    if filename.is_empty() {
        return Err(ApiError::bad_request(format!(
            "Invalid Quick Reply set name: {name:?}"
        )));
    }
    let path = quick_replies_directory(&server.data_root).join(&filename);
    let existed = tokio::fs::try_exists(&path).await.map_err(|error| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("Failed to inspect Quick Reply set {name}: {error}"),
        )
    })?;
    let target = name.clone();
    state
        .services
        .quick_reply_service
        .delete_quick_reply_set(json!({ "name": name }))
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to delete Quick Reply set"))?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "quick_replies",
        "deleted",
        Some(&target),
    );
    Ok(Json(QuickReplyDeleteResponse { deleted: existed }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_sets_read_upstream_camel_case_and_fall_back_to_the_file_stem() {
        let parsed = parse_stored_set(
            "Default",
            r#"{"disableSend":false,"qrList":[{"id":0,"label":"Hi","title":"Greet","message":"Hello there","icon":"@risu"}]}"#,
        )
        .expect("upstream set");
        assert_eq!(parsed.name, "Default");
        assert_eq!(parsed.qr_list.len(), 1);
        assert_eq!(parsed.qr_list[0].label, "Hi");
        assert_eq!(parsed.qr_list[0].icon.as_deref(), Some("@risu"));

        let named = parse_stored_set("file", r#"{"name":"Named","qr_list":[]}"#).expect("named set");
        assert_eq!(named.name, "Named");
        assert!(named.qr_list.is_empty());
    }

    #[test]
    fn save_payload_keeps_upstream_fields_and_uses_qr_list_from_the_request() {
        let request = SaveQuickReplySetRequest {
            qr_list: vec![QuickReplyItemDto {
                id: 1,
                label: "Wave".to_string(),
                title: "W".to_string(),
                message: "Hello".to_string(),
                icon: None,
            }],
            additional: HashMap::from([("disableSend".to_string(), Value::Bool(true))]),
        };
        let payload = save_payload("Path Name", &request).expect("payload");
        assert_eq!(payload["name"], json!("Path Name"));
        assert_eq!(payload["disableSend"], json!(true));
        assert_eq!(payload["qrList"][0]["label"], json!("Wave"));
        assert!(payload.get("qr_list").is_none());
    }

    #[test]
    fn request_accepts_both_camel_case_and_snake_case_keys() {
        let camel: SaveQuickReplySetRequest =
            serde_json::from_str(r#"{"name":"A","qrList":[{"label":"x"}]}"#).expect("camel");
        assert_eq!(camel.qr_list.len(), 1);
        let snake: SaveQuickReplySetRequest =
            serde_json::from_str(r#"{"name":"A","qr_list":[{"label":"y"}]}"#).expect("snake");
        assert_eq!(snake.qr_list[0].label, "y");
    }

    #[test]
    fn names_with_traversal_or_separators_are_rejected() {
        for bad in ["", "  ", "a/b", "a\\b", "..", "a..b", "a\0b"] {
            assert!(validate_quick_reply_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(validate_quick_reply_name("  My Set  ").expect("valid"), "My Set");
    }
}
