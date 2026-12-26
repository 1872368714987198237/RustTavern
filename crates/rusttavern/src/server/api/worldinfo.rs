//! `/api/v1/worldinfo` — world info books ("lorebooks").
//!
//! A book is returned as its stored JSON (ST's `{ "entries": { ... } }`
//! shape); this phase does not reshape it.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State, rejection::JsonRejection};
use axum::http::HeaderMap;
use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

use super::regex::body_error;
use super::sync_events;
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Serialize, TS)]
pub struct WorldInfoSummary {
    pub name: String,
}

#[derive(Debug, Serialize, TS)]
pub struct SavedWorldInfoResponse {
    pub saved: bool,
    pub name: String,
}

#[derive(Debug, Serialize, TS)]
pub struct DeletedWorldInfoResponse {
    pub deleted: bool,
}

/// `GET /api/v1/worldinfo`
pub async fn list(
    State(server): State<Arc<ServerState>>,
) -> Result<Json<Vec<WorldInfoSummary>>, ApiError> {
    log_api("list_world_info");
    let state = app_state(&server).await?;
    state
        .services
        .world_info_service
        .list_world_names()
        .await
        .map(|names| {
            Json(
                names
                    .into_iter()
                    .map(|name| WorldInfoSummary { name })
                    .collect(),
            )
        })
        .map_err(|error| ApiError::from(error).with_context("Failed to list world info"))
}

/// `GET /api/v1/worldinfo/{name}`
pub async fn get(
    State(server): State<Arc<ServerState>>,
    Path(name): Path<String>,
) -> Result<Json<Value>, ApiError> {
    log_api("get_world_info");
    let state = app_state(&server).await?;
    state
        .services
        .world_info_service
        .get_world_info(&name)
        .await
        .map(Json)
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to get world info {name}"))
        })
}

/// `PUT /api/v1/worldinfo/{name}` — create or replace a world info book.
pub async fn put(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path(name): Path<String>,
    payload: Result<Json<Value>, JsonRejection>,
) -> Result<Json<SavedWorldInfoResponse>, ApiError> {
    log_api("save_world_info");
    let Json(data) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    state
        .services
        .world_info_service
        .save_world_info(&name, data)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to save world info {name}"))
        })?;
    sync_events::publish_resource_changed(&state, &headers, "worldinfo", "updated", Some(&name));
    Ok(Json(SavedWorldInfoResponse {
        saved: true,
        name,
    }))
}

/// `DELETE /api/v1/worldinfo/{name}`
pub async fn delete(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Json<DeletedWorldInfoResponse>, ApiError> {
    log_api("delete_world_info");
    let state = app_state(&server).await?;
    state
        .services
        .world_info_service
        .delete_world_info(&name)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to delete world info {name}"))
        })?;
    sync_events::publish_resource_changed(&state, &headers, "worldinfo", "deleted", Some(&name));
    Ok(Json(DeletedWorldInfoResponse { deleted: true }))
}
