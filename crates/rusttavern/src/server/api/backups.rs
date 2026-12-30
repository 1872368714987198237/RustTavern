//! Cold snapshot & rollback API (`/api/v1/backups`).
//!
//! Thin HTTP layer: parameter extraction, `BackupService` dispatch, error
//! mapping and sync-event publication. All IO and business rules live in
//! `tt-application::services::backup_service` / `tt-adapter-storage-core`.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State, rejection::JsonRejection};
use axum::http::HeaderMap;

pub use tt_application::services::backup_service::{
    BackupCreateRequest, BackupDeleteResponse, BackupItem, BackupPreviewQuery,
    BackupPreviewResponse, BackupRestoreRequest, BackupRestoreResponse, BackupsListQuery,
    BackupsListResponse,
};
#[cfg(test)]
pub use tt_application::services::backup_service::BackupPreviewMessage;

use super::regex::body_error;
use super::sync_events;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

#[cfg(test)]
mod tests;

/// `GET /api/v1/backups?scope=all|chat|character|settings`
pub async fn list(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<BackupsListQuery>,
) -> Result<Json<BackupsListResponse>, ApiError> {
    log_api("list_backups");
    let state = app_state(&server).await?;
    let response = state
        .services
        .backup_service
        .list(query)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `GET /api/v1/backups/preview?backup_id=…`
pub async fn preview(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<BackupPreviewQuery>,
) -> Result<Json<BackupPreviewResponse>, ApiError> {
    log_api("preview_backup");
    let state = app_state(&server).await?;
    let response = state
        .services
        .backup_service
        .preview(query)
        .await
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `POST /api/v1/backups/create`
pub async fn create(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    payload: Result<Json<BackupCreateRequest>, JsonRejection>,
) -> Result<Json<BackupItem>, ApiError> {
    log_api("create_backup");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let item = state
        .services
        .backup_service
        .create(request)
        .await
        .map_err(ApiError::from)?;
    sync_events::publish_resource_changed(&state, &headers, "backup", "created", Some(&item.id));
    Ok(Json(item))
}

/// `POST /api/v1/backups/restore`
pub async fn restore(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    payload: Result<Json<BackupRestoreRequest>, JsonRejection>,
) -> Result<Json<BackupRestoreResponse>, ApiError> {
    log_api("restore_backup");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let outcome = state
        .services
        .backup_service
        .restore(request)
        .await
        .map_err(ApiError::from)?;
    let response = outcome.response;
    sync_events::publish_resource_changed(
        &state,
        &headers,
        outcome.resource,
        "restored",
        Some(&response.target),
    );
    if let Some(safety_id) = response.safety_backup_id.as_deref() {
        sync_events::publish_resource_changed(&state, &headers, "backup", "created", Some(safety_id));
    }
    Ok(Json(response))
}

/// `DELETE /api/v1/backups/{backup_id}`
pub async fn delete(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    AxumPath(backup_id): AxumPath<String>,
) -> Result<Json<BackupDeleteResponse>, ApiError> {
    log_api("delete_backup");
    let state = app_state(&server).await?;
    let response = state
        .services
        .backup_service
        .delete(&backup_id)
        .await
        .map_err(ApiError::from)?;
    sync_events::publish_resource_changed(
        &state,
        &headers,
        "backup",
        "deleted",
        Some(response.backup_id.trim()),
    );
    Ok(Json(response))
}
