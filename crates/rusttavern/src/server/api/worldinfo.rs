//! `/api/v1/worldinfo` — world info books ("lorebooks").
//!
//! A book is returned as its stored JSON (ST's `{ "entries": { ... } }`
//! shape); this phase does not reshape it.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use serde::Serialize;
use serde_json::Value;

use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Serialize)]
pub struct WorldInfoSummary {
    pub name: String,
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
