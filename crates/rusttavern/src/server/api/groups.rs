//! `/api/v1/groups` — group chats (several characters in one chat).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::Json;
use tt_domain::models::group::Group;

use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

/// `GET /api/v1/groups`
pub async fn list(State(server): State<Arc<ServerState>>) -> Result<Json<Vec<Group>>, ApiError> {
    log_api("list_groups");
    let state = app_state(&server).await?;
    state
        .services
        .group_service
        .get_all_groups()
        .await
        .map(Json)
        .map_err(|error| ApiError::from(error).with_context("Failed to list groups"))
}

/// `GET /api/v1/groups/{id}`
pub async fn get(
    State(server): State<Arc<ServerState>>,
    Path(id): Path<String>,
) -> Result<Json<Group>, ApiError> {
    log_api("get_group");
    let state = app_state(&server).await?;
    state
        .services
        .group_service
        .get_group(&id)
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to get group"))?
        .map(Json)
        .ok_or_else(|| ApiError::not_found(format!("Group {id}")))
}
