//! `/api/v1/connections` and `/api/v1/secrets` — thin HTTP handlers over
//! `ConnectionProfileService`.
//!
//! Profiles and the active profile id live in the SillyTavern settings
//! document. API keys never do: they are written to the secret repository and
//! only their ids are kept on a profile. Responses expose masked values only.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State, rejection::JsonRejection};
use axum::http::HeaderMap;
use serde_json::Value;

pub use tt_application::services::connection_profile_service::{
    ConnectionModelsRequest, ConnectionModelsResponse, ConnectionProfile,
    ConnectionProfileResponse, ConnectionProfileUpsertRequest, ConnectionsOverviewResponse,
    QuickSwitchRequest, SecretCreateRequest, SecretCreateResponse, SecretDeleteResponse,
    SecretsListQuery, SecretsListResponse,
};
#[cfg(test)]
pub use tt_application::services::connection_profile_service::{
    ActiveConnectionSummary, SecretSummary,
};

use super::regex::body_error;
use super::sync_events;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

/// `GET /api/v1/connections`
pub async fn list(
    State(server): State<Arc<ServerState>>,
) -> Result<Json<ConnectionsOverviewResponse>, ApiError> {
    log_api("list_connections");
    let state = app_state(&server).await?;
    state
        .services
        .connection_profile_service
        .read_overview()
        .await
        .map(Json)
        .map_err(ApiError::from)
}

/// `POST /api/v1/connections/profiles`
pub async fn create_profile(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    payload: Result<Json<ConnectionProfileUpsertRequest>, JsonRejection>,
) -> Result<Json<ConnectionProfileResponse>, ApiError> {
    log_api("create_connection_profile");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let response = state
        .services
        .connection_profile_service
        .upsert_profile(None, request, false)
        .await
        .map_err(ApiError::from)?;
    sync_events::publish_resource_changed(
        &state,
        &headers,
        "connections",
        "created",
        Some(&response.profile.id),
    );
    Ok(Json(response))
}

/// `PUT /api/v1/connections/profiles/{id}`
pub async fn update_profile(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    payload: Result<Json<ConnectionProfileUpsertRequest>, JsonRejection>,
) -> Result<Json<ConnectionProfileResponse>, ApiError> {
    log_api("update_connection_profile");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let response = state
        .services
        .connection_profile_service
        .upsert_profile(Some(id.as_str()), request, true)
        .await
        .map_err(ApiError::from)?;
    sync_events::publish_resource_changed(
        &state,
        &headers,
        "connections",
        "updated",
        Some(&response.profile.id),
    );
    Ok(Json(response))
}

/// `DELETE /api/v1/connections/profiles/{id}`
pub async fn delete_profile(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<ConnectionsOverviewResponse>, ApiError> {
    log_api("delete_connection_profile");
    let state = app_state(&server).await?;
    let overview = state
        .services
        .connection_profile_service
        .remove_profile(&id)
        .await
        .map_err(ApiError::from)?;
    sync_events::publish_resource_changed(&state, &headers, "connections", "deleted", Some(&id));
    Ok(Json(overview))
}

/// `POST /api/v1/connections/profiles/{id}/activate`
pub async fn activate_profile(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<ConnectionsOverviewResponse>, ApiError> {
    log_api("activate_connection_profile");
    let state = app_state(&server).await?;
    let overview = state
        .services
        .connection_profile_service
        .activate_profile(&id)
        .await
        .map_err(ApiError::from)?;
    sync_events::publish_resource_changed(&state, &headers, "connections", "activated", Some(&id));
    Ok(Json(overview))
}

/// `POST /api/v1/connections/quick-switch`
pub async fn quick_switch(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    payload: Result<Json<QuickSwitchRequest>, JsonRejection>,
) -> Result<Json<ConnectionsOverviewResponse>, ApiError> {
    log_api("quick_switch_connection");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let overview = state
        .services
        .connection_profile_service
        .quick_switch(request)
        .await
        .map_err(ApiError::from)?;
    let target = overview.active_profile_id.clone();
    sync_events::publish_resource_changed(
        &state,
        &headers,
        "connections",
        "updated",
        target.as_deref(),
    );
    Ok(Json(overview))
}

/// `POST /api/v1/connections/models`
pub async fn list_models(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<ConnectionModelsRequest>, JsonRejection>,
) -> Result<Json<ConnectionModelsResponse>, ApiError> {
    log_api("list_connection_models");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    state
        .services
        .connection_profile_service
        .fetch_models(request)
        .await
        .map(Json)
        .map_err(ApiError::from)
}

/// `GET /api/v1/secrets?key=api_key_custom`
pub async fn list_secrets(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<SecretsListQuery>,
) -> Result<Json<SecretsListResponse>, ApiError> {
    log_api("list_secrets");
    let state = app_state(&server).await?;
    state
        .services
        .connection_profile_service
        .list_secrets(query.key)
        .await
        .map(Json)
        .map_err(ApiError::from)
}

/// `POST /api/v1/secrets`
pub async fn create_secret(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<SecretCreateRequest>, JsonRejection>,
) -> Result<Json<SecretCreateResponse>, ApiError> {
    log_api("create_secret");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    state
        .services
        .connection_profile_service
        .create_secret(request)
        .await
        .map(Json)
        .map_err(ApiError::from)
}

/// `DELETE /api/v1/secrets/{key}/{id}`
pub async fn delete_secret(
    State(server): State<Arc<ServerState>>,
    Path((key, id)): Path<(String, String)>,
) -> Result<Json<SecretDeleteResponse>, ApiError> {
    log_api("delete_secret");
    let state = app_state(&server).await?;
    state
        .services
        .connection_profile_service
        .delete_secret(&key, &id)
        .await
        .map(Json)
        .map_err(ApiError::from)
}

pub(crate) fn validate_format(raw: &str) -> Result<String, ApiError> {
    tt_application::services::connection_profile_service::validate_format(raw)
        .map_err(ApiError::from)
}

pub(crate) fn read_profiles(document: &Value) -> Result<Vec<ConnectionProfile>, ApiError> {
    tt_application::services::connection_profile_service::read_profiles(document)
        .map_err(ApiError::from)
}

#[cfg(test)]
mod tests;
