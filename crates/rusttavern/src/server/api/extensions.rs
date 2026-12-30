//! `/api/v1/extensions` — Pi-style single-file JavaScript extensions.
//!
//! Thin HTTP façade over `PiExtensionService`: extensions live under
//! `<data_root>/_tauritavern/pi-extensions/` (see `FilePiExtensionStore`).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path as AxumPath, State, rejection::JsonRejection};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

pub use tt_application::services::pi_extension_service::{
    ExtensionsListResponse, PiExtensionDeleteResponse, PiExtensionDetail, PiExtensionSummary,
    PiExtensionToggleRequest, PiExtensionUpsertRequest,
};
#[cfg(test)]
pub use tt_application::services::pi_extension_service::MAX_EXTENSION_CODE_BYTES;

use super::regex::body_error;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

/// `GET /api/v1/extensions`
pub async fn list(
    State(server): State<Arc<ServerState>>,
) -> Result<Json<ExtensionsListResponse>, ApiError> {
    log_api("list_extensions");
    let state = app_state(&server).await?;
    let response = state.services.pi_extension_service.list().await?;
    Ok(Json(response))
}

/// `POST /api/v1/extensions` — create an extension (`201`), or update it
/// when an existing `id` is supplied (`200`).
pub async fn create(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    payload: Result<Json<PiExtensionUpsertRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    log_api("upsert_extension");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let (detail, created) = state
        .services
        .pi_extension_service
        .upsert(request, None)
        .await?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "extensions",
        if created { "created" } else { "updated" },
        Some(detail.summary.id.as_str()),
    );
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(detail)).into_response())
}

/// `GET /api/v1/extensions/{id}`
pub async fn get(
    State(server): State<Arc<ServerState>>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<PiExtensionDetail>, ApiError> {
    log_api("get_extension");
    let state = app_state(&server).await?;
    let detail = state.services.pi_extension_service.get(&id).await?;
    Ok(Json(detail))
}

/// `PUT /api/v1/extensions/{id}` — update an existing extension.
pub async fn update(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<PiExtensionUpsertRequest>, JsonRejection>,
) -> Result<Json<PiExtensionDetail>, ApiError> {
    log_api("update_extension");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let (detail, _) = state
        .services
        .pi_extension_service
        .upsert(request, Some(&id))
        .await?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "extensions",
        "updated",
        Some(detail.summary.id.as_str()),
    );
    Ok(Json(detail))
}

/// `DELETE /api/v1/extensions/{id}`
pub async fn delete(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<PiExtensionDeleteResponse>, ApiError> {
    log_api("delete_extension");
    let state = app_state(&server).await?;
    state.services.pi_extension_service.delete(&id).await?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "extensions",
        "deleted",
        Some(&id),
    );
    Ok(Json(PiExtensionDeleteResponse { deleted: true }))
}

/// `PATCH /api/v1/extensions/{id}/toggle`
pub async fn toggle(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<PiExtensionToggleRequest>, JsonRejection>,
) -> Result<Json<PiExtensionSummary>, ApiError> {
    log_api("toggle_extension");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let summary = state
        .services
        .pi_extension_service
        .toggle(&id, request.enabled)
        .await?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "extensions",
        "updated",
        Some(&id),
    );
    Ok(Json(summary))
}

#[cfg(test)]
mod tests;
