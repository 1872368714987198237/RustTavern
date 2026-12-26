//! `/api/v1/connections` and `/api/v1/secrets` — multi-connection profiles,
//! safe secret management, remote model discovery and quick switching.
//!
//! Profiles and the active profile id live in the SillyTavern settings
//! document. API keys never do: they are written to the secret repository and
//! only their ids are kept on a profile. Responses expose masked values only.

use std::sync::Arc;
use std::time::Instant;

use axum::Json;
use axum::extract::{Path, Query, State, rejection::JsonRejection};
use axum::http::{HeaderMap, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_application::dto::chat_completion_dto::ChatCompletionStatusRequestDto;
use tt_application::dto::settings_dto::{UserSettingsPatchDto, UserSettingsPatchOpDto};
use tt_application::errors::ApplicationError;
use tt_domain::models::secret::SecretKeys;

use super::regex::body_error;
use super::sync_events;
use crate::app::AppState;
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

const PROFILES_KEY: &str = "rusttavern_connection_profiles";
const ACTIVE_PROFILE_ID_KEY: &str = "rusttavern_active_profile_id";
const VALID_FORMATS: [&str; 4] = [
    "openai_compat",
    "openai_responses",
    "claude_messages",
    "gemini_interactions",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct ConnectionProfile {
    pub id: String,
    pub name: String,
    pub format: String,
    pub url: String,
    pub model: String,
    #[serde(default)]
    pub reverse_proxy: Option<String>,
    #[serde(default)]
    pub secret_id: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub show_thoughts: Option<bool>,
    #[serde(default)]
    pub models_cache: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct ActiveConnectionSummary {
    pub source: String,
    pub format: String,
    pub url: String,
    pub reverse_proxy: String,
    pub model: String,
    pub secret_id: Option<String>,
    pub preset: Option<String>,
    pub reasoning_effort: Option<String>,
    pub show_thoughts: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct SecretSummary {
    pub id: String,
    pub label: String,
    pub masked_value: String,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ConnectionsOverviewResponse {
    pub active_profile_id: Option<String>,
    pub active: ActiveConnectionSummary,
    pub profiles: Vec<ConnectionProfile>,
    pub secrets: Vec<SecretSummary>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct ConnectionProfileUpsertRequest {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    pub format: String,
    pub url: String,
    pub model: String,
    #[serde(default)]
    pub reverse_proxy: Option<String>,
    #[serde(default)]
    pub secret_id: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub show_thoughts: Option<bool>,
    #[serde(default)]
    pub models_cache: Option<Vec<String>>,
    #[serde(default)]
    pub activate: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ConnectionProfileResponse {
    pub profile: ConnectionProfile,
    pub overview: ConnectionsOverviewResponse,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct QuickSwitchRequest {
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub show_thoughts: Option<bool>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct ConnectionModelsRequest {
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub reverse_proxy: Option<String>,
    #[serde(default)]
    pub secret_id: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ConnectionModelsResponse {
    pub ok: bool,
    pub latency_ms: u64,
    pub models: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct SecretsListQuery {
    #[serde(default)]
    pub key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct SecretsListResponse {
    pub key: String,
    pub items: Vec<SecretSummary>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct SecretCreateRequest {
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub label: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct SecretCreateResponse {
    pub id: String,
    pub key: String,
    pub label: String,
    pub masked_value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct SecretDeleteResponse {
    pub deleted: bool,
}

/// `GET /api/v1/connections`
pub async fn list(
    State(server): State<Arc<ServerState>>,
) -> Result<Json<ConnectionsOverviewResponse>, ApiError> {
    log_api("list_connections");
    let state = app_state(&server).await?;
    read_overview(&state).await.map(Json)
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
    let response = upsert_profile(&state, None, request, false).await?;
    sync_events::publish_resource_changed(&state, &headers, "connections", "created", Some(&response.profile.id));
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
    let response = upsert_profile(&state, Some(id.as_str()), request, true).await?;
    sync_events::publish_resource_changed(&state, &headers, "connections", "updated", Some(&response.profile.id));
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
    let overview = remove_profile(&state, &id).await?;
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
    let overview = activate(&state, &id).await?;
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
    let overview = quick_switch_connection(&state, request).await?;
    let target = overview.active_profile_id.clone();
    sync_events::publish_resource_changed(&state, &headers, "connections", "updated", target.as_deref());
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
    fetch_models(&state, request).await.map(Json)
}

/// `GET /api/v1/secrets?key=api_key_custom`
pub async fn list_secrets(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<SecretsListQuery>,
) -> Result<Json<SecretsListResponse>, ApiError> {
    log_api("list_secrets");
    let state = app_state(&server).await?;
    list_secrets_for_key(&state, query.key).await.map(Json)
}

/// `POST /api/v1/secrets`
pub async fn create_secret(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<SecretCreateRequest>, JsonRejection>,
) -> Result<Json<SecretCreateResponse>, ApiError> {
    log_api("create_secret");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    create_secret_value(&state, request).await.map(Json)
}

/// `DELETE /api/v1/secrets/{key}/{id}`
pub async fn delete_secret(
    State(server): State<Arc<ServerState>>,
    Path((key, id)): Path<(String, String)>,
) -> Result<Json<SecretDeleteResponse>, ApiError> {
    log_api("delete_secret");
    let state = app_state(&server).await?;
    delete_secret_value(&state, &key, &id).await.map(Json)
}

pub(crate) fn validate_format(raw: &str) -> Result<String, ApiError> {
    let format = raw.trim();
    if VALID_FORMATS.contains(&format) {
        Ok(format.to_string())
    } else {
        Err(ApiError::bad_request(format!(
            "Unsupported custom_api_format: {}",
            raw.trim()
        )))
    }
}

fn normalize_optional(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn settings_internal(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", message)
}

async fn read_document(state: &AppState) -> Result<Arc<Value>, ApiError> {
    state
        .services
        .settings_service
        .sillytavern_document()
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))
}

pub(crate) fn read_profiles(document: &Value) -> Result<Vec<ConnectionProfile>, ApiError> {
    match document.get(PROFILES_KEY) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(value @ Value::Array(_)) => serde_json::from_value::<Vec<ConnectionProfile>>(
            value.clone(),
        )
        .map_err(|error| {
            settings_internal(format!("Stored connection profiles are invalid: {error}"))
        }),
        Some(_) => Err(settings_internal(format!(
            "Stored {PROFILES_KEY} is not an array"
        ))),
    }
}

fn profiles_value(profiles: &[ConnectionProfile]) -> Result<Value, ApiError> {
    serde_json::to_value(profiles).map_err(|error| {
        settings_internal(format!("Failed to serialize connection profiles: {error}"))
    })
}

fn read_active_profile_id(document: &Value) -> Option<String> {
    document
        .get(ACTIVE_PROFILE_ID_KEY)
        .and_then(Value::as_str)
        .and_then(normalize_optional)
}

fn setting<'a>(document: &'a Value, key: &str) -> Option<&'a Value> {
    document
        .get(key)
        .or_else(|| document.get("oai_settings").and_then(|nested| nested.get(key)))
}

fn setting_string(document: &Value, key: &str) -> String {
    setting(document, key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_string()
}

fn setting_optional_string(document: &Value, key: &str) -> Option<String> {
    normalize_optional(&setting_string(document, key))
}

fn read_active_summary(document: &Value) -> ActiveConnectionSummary {
    let source = setting_string(document, "chat_completion_source");
    let format = setting_string(document, "custom_api_format");
    ActiveConnectionSummary {
        source: if source.is_empty() {
            "custom".to_string()
        } else {
            source
        },
        format: if format.is_empty() {
            "openai_compat".to_string()
        } else {
            format
        },
        url: setting_string(document, "custom_url"),
        reverse_proxy: setting_string(document, "reverse_proxy"),
        model: setting_string(document, "custom_model"),
        secret_id: setting_optional_string(document, "secret_id"),
        preset: setting_optional_string(document, "preset_settings_openai"),
        reasoning_effort: setting_optional_string(document, "reasoning_effort"),
        show_thoughts: setting(document, "show_thoughts").and_then(Value::as_bool),
    }
}

fn mask_secret_value(value: &str) -> String {
    const THRESHOLD: usize = 10;
    const EXPOSED_SUFFIX: usize = 3;
    let chars = value.chars().collect::<Vec<_>>();
    if chars.len() <= THRESHOLD {
        return "*".repeat(THRESHOLD);
    }

    let suffix = chars[chars.len() - EXPOSED_SUFFIX..]
        .iter()
        .collect::<String>();
    format!("{}{}", "*".repeat(THRESHOLD - EXPOSED_SUFFIX), suffix)
}

async fn read_secret_summaries(state: &AppState, key: &str) -> Result<Vec<SecretSummary>, ApiError> {
    let state_dto = state
        .services
        .secret_service
        .read_secret_state()
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to read secrets"))?;
    let expose = state.services.secret_service.read_settings().allow_keys_exposure;
    let items = state_dto
        .states
        .get(key)
        .cloned()
        .flatten()
        .unwrap_or_default();
    Ok(items
        .into_iter()
        .map(|item| SecretSummary {
            id: item.id,
            label: item.label,
            masked_value: if expose {
                mask_secret_value(&item.value)
            } else {
                item.value
            },
            active: item.active,
        })
        .collect())
}

async fn read_overview(state: &AppState) -> Result<ConnectionsOverviewResponse, ApiError> {
    let document = read_document(state).await?;
    let profiles = read_profiles(&document)?;
    let active_profile_id = read_active_profile_id(&document);
    let active = read_active_summary(&document);
    let secrets = read_secret_summaries(state, SecretKeys::CUSTOM).await?;
    Ok(ConnectionsOverviewResponse {
        active_profile_id,
        active,
        profiles,
        secrets,
    })
}

struct ConnectionSync {
    format: String,
    url: String,
    model: String,
    reverse_proxy: Option<String>,
    secret_id: Option<String>,
    reasoning_effort: Option<String>,
    show_thoughts: Option<bool>,
    preset: Option<String>,
}

impl ConnectionSync {
    fn from_profile(profile: &ConnectionProfile) -> Self {
        Self {
            format: profile.format.clone(),
            url: profile.url.clone(),
            model: profile.model.clone(),
            reverse_proxy: profile.reverse_proxy.clone(),
            secret_id: profile.secret_id.clone(),
            reasoning_effort: profile.reasoning_effort.clone(),
            show_thoughts: profile.show_thoughts,
            preset: None,
        }
    }

    fn from_active(document: &Value) -> Self {
        let active = read_active_summary(document);
        let reverse_proxy = normalize_optional(&active.reverse_proxy);
        Self {
            format: active.format,
            url: active.url,
            model: active.model,
            reverse_proxy,
            secret_id: active.secret_id,
            reasoning_effort: active.reasoning_effort,
            show_thoughts: active.show_thoughts,
            preset: None,
        }
    }
}

fn option_string_value(value: Option<&str>) -> Value {
    match value {
        Some(value) => Value::String(value.to_string()),
        None => Value::Null,
    }
}

fn option_bool_value(value: Option<bool>) -> Value {
    match value {
        Some(value) => Value::Bool(value),
        None => Value::Null,
    }
}

fn sync_connection_ops(
    document: &Value,
    sync: &ConnectionSync,
) -> Result<Vec<UserSettingsPatchOpDto>, ApiError> {
    let format = validate_format(&sync.format)?;
    let mut fields = vec![
        (
            "chat_completion_source",
            Value::String("custom".to_string()),
        ),
        ("custom_api_format", Value::String(format)),
        ("custom_url", Value::String(sync.url.clone())),
        ("custom_model", Value::String(sync.model.clone())),
        (
            "reverse_proxy",
            Value::String(sync.reverse_proxy.clone().unwrap_or_default()),
        ),
        (
            "secret_id",
            option_string_value(sync.secret_id.as_deref()),
        ),
        (
            "reasoning_effort",
            option_string_value(sync.reasoning_effort.as_deref()),
        ),
        ("show_thoughts", option_bool_value(sync.show_thoughts)),
    ];
    if let Some(preset) = &sync.preset {
        fields.push(("preset_settings_openai", Value::String(preset.clone())));
    }

    let mut oai_settings = document
        .get("oai_settings")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut ops = Vec::with_capacity(fields.len() + 1);
    for (key, value) in fields {
        ops.push(UserSettingsPatchOpDto::Set {
            path: vec![key.to_string()],
            value: value.clone(),
        });
        oai_settings.insert(key.to_string(), value);
    }
    ops.push(UserSettingsPatchOpDto::Set {
        path: vec!["oai_settings".to_string()],
        value: Value::Object(oai_settings),
    });
    Ok(ops)
}

async fn save_settings_mutation<F>(
    state: &AppState,
    context: &str,
    mutate: F,
) -> Result<(), ApiError>
where
    F: Fn(&Value) -> Result<Vec<UserSettingsPatchOpDto>, ApiError>,
{
    for attempt in 0..4 {
        let legacy = state
            .services
            .settings_service
            .get_sillytavern_settings()
            .await
            .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;
        let document: Value = serde_json::from_str(&legacy.settings).map_err(|error| {
            settings_internal(format!("Stored settings are not valid JSON: {error}"))
        })?;
        let ops = mutate(&document)?;
        let revision = legacy.rusttavern_settings_revision;
        match state
            .services
            .settings_service
            .save_user_settings_patch(UserSettingsPatchDto {
                hash_algorithm: revision.hash_algorithm,
                base_hash: revision.settings_hash,
                ops,
            })
            .await
        {
            Ok(_) => return Ok(()),
            Err(ApplicationError::Conflict(_)) if attempt + 1 < 4 => {
                state.services.settings_service.clear_cache().await;
            }
            Err(error) => return Err(ApiError::from(error).with_context(context)),
        }
    }
    Err(
        ApiError::from(ApplicationError::Conflict(
            "The settings changed while saving".to_string(),
        ))
        .with_context(context),
    )
}

async fn rotate_secret_if_present(
    state: &AppState,
    secret_id: Option<&str>,
) -> Result<(), ApiError> {
    let Some(secret_id) = secret_id.and_then(normalize_optional) else {
        return Ok(());
    };
    match state
        .services
        .secret_service
        .rotate_secret(SecretKeys::CUSTOM, &secret_id)
        .await
    {
        Ok(()) => Ok(()),
        Err(ApplicationError::NotFound(_)) => Ok(()),
        Err(error) => {
            Err(ApiError::from(error).with_context("Failed to rotate api_key_custom secret"))
        }
    }
}

fn build_profile(
    id: &str,
    request: &ConnectionProfileUpsertRequest,
    format: &str,
    new_secret_id: Option<&str>,
    existing: Option<&ConnectionProfile>,
) -> ConnectionProfile {
    let secret_id = match (new_secret_id, request.secret_id.as_deref()) {
        (Some(secret_id), _) => Some(secret_id.to_string()),
        (None, Some(raw)) => normalize_optional(raw),
        (None, None) => existing.and_then(|profile| profile.secret_id.clone()),
    };
    let reverse_proxy = match request.reverse_proxy.as_deref() {
        Some(raw) => normalize_optional(raw),
        None => existing.and_then(|profile| profile.reverse_proxy.clone()),
    };
    let reasoning_effort = match request.reasoning_effort.as_deref() {
        Some(raw) => normalize_optional(raw),
        None => existing.and_then(|profile| profile.reasoning_effort.clone()),
    };
    let show_thoughts = request
        .show_thoughts
        .or_else(|| existing.and_then(|profile| profile.show_thoughts));
    let models_cache = request.models_cache.clone().unwrap_or_else(|| {
        existing
            .map(|profile| profile.models_cache.clone())
            .unwrap_or_default()
    });

    ConnectionProfile {
        id: id.to_string(),
        name: request.name.trim().to_string(),
        format: format.to_string(),
        url: request.url.trim().to_string(),
        model: request.model.trim().to_string(),
        reverse_proxy,
        secret_id,
        reasoning_effort,
        show_thoughts,
        models_cache,
    }
}

async fn upsert_profile(
    state: &AppState,
    path_id: Option<&str>,
    request: ConnectionProfileUpsertRequest,
    require_existing: bool,
) -> Result<ConnectionProfileResponse, ApiError> {
    let format = validate_format(&request.format)?;
    let body_id = request.id.as_deref().and_then(normalize_optional);
    let profile_id = path_id
        .and_then(normalize_optional)
        .or(body_id)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    if require_existing {
        let document = read_document(state).await?;
        let profiles = read_profiles(&document)?;
        if !profiles.iter().any(|profile| profile.id == profile_id) {
            return Err(ApiError::not_found(format!(
                "Connection profile {profile_id}"
            )));
        }
    }

    let name = request.name.trim().to_string();
    let new_secret_id = match request.api_key.as_deref().and_then(normalize_optional) {
        Some(api_key) => Some(
            state
                .services
                .secret_service
                .write_secret(SecretKeys::CUSTOM, &api_key, Some(name.as_str()))
                .await
                .map_err(|error| {
                    ApiError::from(error).with_context("Failed to write api_key_custom")
                })?,
        ),
        None => None,
    };
    let activate_requested = request.activate.unwrap_or(false);

    save_settings_mutation(state, "Failed to save connection profile", |document| {
        let mut profiles = read_profiles(document)?;
        let existing_index = profiles.iter().position(|profile| profile.id == profile_id);
        if require_existing && existing_index.is_none() {
            return Err(ApiError::not_found(format!(
                "Connection profile {profile_id}"
            )));
        }
        let existing = existing_index.map(|index| profiles[index].clone());
        let profile = build_profile(
            &profile_id,
            &request,
            &format,
            new_secret_id.as_deref(),
            existing.as_ref(),
        );
        match existing_index {
            Some(index) => profiles[index] = profile.clone(),
            None => profiles.push(profile.clone()),
        }
        let is_active = read_active_profile_id(document).as_deref() == Some(profile_id.as_str());
        let should_sync = activate_requested || is_active;
        let mut ops = vec![UserSettingsPatchOpDto::Set {
            path: vec![PROFILES_KEY.to_string()],
            value: profiles_value(&profiles)?,
        }];
        if activate_requested {
            ops.push(UserSettingsPatchOpDto::Set {
                path: vec![ACTIVE_PROFILE_ID_KEY.to_string()],
                value: Value::String(profile.id.clone()),
            });
        }
        if should_sync {
            ops.extend(sync_connection_ops(
                document,
                &ConnectionSync::from_profile(&profile),
            )?);
        }
        Ok(ops)
    })
    .await?;

    let document = read_document(state).await?;
    let active_id = read_active_profile_id(&document);
    let profile = read_profiles(&document)?
        .into_iter()
        .find(|profile| profile.id == profile_id)
        .ok_or_else(|| {
            settings_internal(format!("Connection profile {profile_id} was not saved"))
        })?;
    if active_id.as_deref() == Some(profile.id.as_str()) {
        rotate_secret_if_present(state, profile.secret_id.as_deref()).await?;
    }
    let overview = read_overview(state).await?;
    Ok(ConnectionProfileResponse { profile, overview })
}

async fn remove_profile(
    state: &AppState,
    id: &str,
) -> Result<ConnectionsOverviewResponse, ApiError> {
    let id = id
        .trim()
        .to_string();
    save_settings_mutation(state, "Failed to delete connection profile", |document| {
        let mut profiles = read_profiles(document)?;
        let Some(index) = profiles.iter().position(|profile| profile.id == id) else {
            return Err(ApiError::not_found(format!(
                "Connection profile {id}"
            )));
        };
        profiles.remove(index);
        let mut ops = vec![UserSettingsPatchOpDto::Set {
            path: vec![PROFILES_KEY.to_string()],
            value: profiles_value(&profiles)?,
        }];
        if read_active_profile_id(document).as_deref() == Some(id.as_str()) {
            ops.push(UserSettingsPatchOpDto::Set {
                path: vec![ACTIVE_PROFILE_ID_KEY.to_string()],
                value: Value::Null,
            });
        }
        Ok(ops)
    })
    .await?;
    read_overview(state).await
}

async fn activate(state: &AppState, id: &str) -> Result<ConnectionsOverviewResponse, ApiError> {
    let id = id.trim().to_string();
    save_settings_mutation(state, "Failed to activate connection profile", |document| {
        let profiles = read_profiles(document)?;
        let Some(profile) = profiles.iter().find(|profile| profile.id == id) else {
            return Err(ApiError::not_found(format!(
                "Connection profile {id}"
            )));
        };
        let mut ops = vec![UserSettingsPatchOpDto::Set {
            path: vec![ACTIVE_PROFILE_ID_KEY.to_string()],
            value: Value::String(profile.id.clone()),
        }];
        ops.extend(sync_connection_ops(
            document,
            &ConnectionSync::from_profile(profile),
        )?);
        Ok(ops)
    })
    .await?;

    let document = read_document(state).await?;
    let secret_id = read_profiles(&document)?
        .into_iter()
        .find(|profile| profile.id == id)
        .and_then(|profile| profile.secret_id);
    rotate_secret_if_present(state, secret_id.as_deref()).await?;
    read_overview(state).await
}

async fn quick_switch_connection(
    state: &AppState,
    request: QuickSwitchRequest,
) -> Result<ConnectionsOverviewResponse, ApiError> {
    let requested_profile_id = request.profile_id.as_deref().and_then(normalize_optional);
    save_settings_mutation(state, "Failed to quick-switch connection", |document| {
        let mut profiles = read_profiles(document)?;
        let target_id = requested_profile_id
            .clone()
            .or_else(|| read_active_profile_id(document));
        let target_index = target_id
            .as_ref()
            .and_then(|id| profiles.iter().position(|profile| &profile.id == id));
        if requested_profile_id.is_some() && target_index.is_none() {
            return Err(ApiError::not_found(format!(
                "Connection profile {}",
                requested_profile_id.as_deref().unwrap_or_default()
            )));
        }

        let mut sync = match target_index {
            Some(index) => ConnectionSync::from_profile(&profiles[index]),
            None => ConnectionSync::from_active(document),
        };
        if let Some(model) = request.model.as_deref() {
            sync.model = model.trim().to_string();
        }
        if let Some(preset) = request.preset.as_deref() {
            sync.preset = Some(preset.trim().to_string());
        }
        if let Some(reasoning_effort) = request.reasoning_effort.as_deref() {
            sync.reasoning_effort = normalize_optional(reasoning_effort);
        }
        if let Some(show_thoughts) = request.show_thoughts {
            sync.show_thoughts = Some(show_thoughts);
        }

        let mut profiles_changed = false;
        let mut profile_to_activate = None;
        if let Some(index) = target_index {
            let profile = &mut profiles[index];
            if let Some(model) = request.model.as_deref() {
                profile.model = model.trim().to_string();
                profiles_changed = true;
            }
            if let Some(reasoning_effort) = request.reasoning_effort.as_deref() {
                profile.reasoning_effort = normalize_optional(reasoning_effort);
                profiles_changed = true;
            }
            if let Some(show_thoughts) = request.show_thoughts {
                profile.show_thoughts = Some(show_thoughts);
                profiles_changed = true;
            }
            if requested_profile_id.is_some() {
                profile_to_activate = Some(profile.id.clone());
            }
        }

        let mut ops = Vec::new();
        if profiles_changed {
            ops.push(UserSettingsPatchOpDto::Set {
                path: vec![PROFILES_KEY.to_string()],
                value: profiles_value(&profiles)?,
            });
        }
        if let Some(id) = profile_to_activate {
            ops.push(UserSettingsPatchOpDto::Set {
                path: vec![ACTIVE_PROFILE_ID_KEY.to_string()],
                value: Value::String(id),
            });
        }
        ops.extend(sync_connection_ops(document, &sync)?);
        Ok(ops)
    })
    .await?;

    let document = read_document(state).await?;
    let active_id = read_active_profile_id(&document);
    let secret_id = active_id
        .and_then(|id| {
            read_profiles(&document)
                .ok()
                .and_then(|profiles| profiles.into_iter().find(|profile| profile.id == id))
        })
        .and_then(|profile| profile.secret_id);
    rotate_secret_if_present(state, secret_id.as_deref()).await?;
    read_overview(state).await
}

async fn list_secrets_for_key(
    state: &AppState,
    key: Option<String>,
) -> Result<SecretsListResponse, ApiError> {
    let key = key
        .as_deref()
        .and_then(normalize_optional)
        .unwrap_or_else(|| SecretKeys::CUSTOM.to_string());
    let items = read_secret_summaries(state, &key).await?;
    Ok(SecretsListResponse { key, items })
}

async fn create_secret_value(
    state: &AppState,
    request: SecretCreateRequest,
) -> Result<SecretCreateResponse, ApiError> {
    let key = request
        .key
        .as_deref()
        .and_then(normalize_optional)
        .unwrap_or_else(|| SecretKeys::CUSTOM.to_string());
    let value = request.value.trim();
    if value.is_empty() {
        return Err(ApiError::bad_request("Secret value cannot be empty"));
    }
    let label = request.label.as_deref().and_then(normalize_optional);
    let stored_label = label.as_deref().unwrap_or("Unlabeled");
    let id = state
        .services
        .secret_service
        .write_secret(&key, value, Some(stored_label))
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to write secret"))?;
    Ok(SecretCreateResponse {
        id,
        key,
        label: stored_label.to_string(),
        masked_value: mask_secret_value(value),
    })
}

async fn delete_secret_value(
    state: &AppState,
    key: &str,
    id: &str,
) -> Result<SecretDeleteResponse, ApiError> {
    let items = read_secret_summaries(state, key).await?;
    if !items.iter().any(|item| item.id == id) {
        return Ok(SecretDeleteResponse { deleted: false });
    }
    state
        .services
        .secret_service
        .delete_secret(key, Some(id))
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to delete secret"))?;
    Ok(SecretDeleteResponse { deleted: true })
}

fn extract_model_ids(body: &Value) -> Vec<String> {
    let mut ids = Vec::new();
    match body {
        Value::Array(items) => collect_model_entries(items, &mut ids),
        Value::Object(object) => {
            if let Some(Value::Array(items)) = object.get("data") {
                collect_model_entries(items, &mut ids);
            }
            if let Some(Value::Array(items)) = object.get("models") {
                collect_model_entries(items, &mut ids);
            }
        }
        _ => {}
    }
    ids.sort();
    ids.dedup();
    ids
}

fn collect_model_entries(items: &[Value], out: &mut Vec<String>) {
    for item in items {
        match item {
            Value::String(raw) => push_model_id(raw, out),
            Value::Object(object) => {
                if let Some(id) = object.get("id").and_then(Value::as_str) {
                    push_model_id(id, out);
                } else if let Some(name) = object.get("name").and_then(Value::as_str) {
                    push_model_id(name, out);
                }
            }
            _ => {}
        }
    }
}

fn push_model_id(raw: &str, out: &mut Vec<String>) {
    let trimmed = raw.trim();
    let trimmed = trimmed
        .strip_prefix("models/")
        .unwrap_or(trimmed)
        .trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_string());
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

async fn cache_models(
    state: &AppState,
    profile_id: &str,
    models: &[String],
) -> Result<(), ApiError> {
    let models = models.to_vec();
    save_settings_mutation(state, "Failed to cache connection models", |document| {
        let mut profiles = read_profiles(document)?;
        let Some(index) = profiles
            .iter()
            .position(|profile| profile.id == profile_id)
        else {
            return Ok(Vec::new());
        };
        profiles[index].models_cache = models.clone();
        Ok(vec![UserSettingsPatchOpDto::Set {
            path: vec![PROFILES_KEY.to_string()],
            value: profiles_value(&profiles)?,
        }])
    })
    .await
}

async fn fetch_models(
    state: &AppState,
    request: ConnectionModelsRequest,
) -> Result<ConnectionModelsResponse, ApiError> {
    let document = read_document(state).await?;
    let profiles = read_profiles(&document)?;
    let profile = match request.profile_id.as_deref().and_then(normalize_optional) {
        Some(profile_id) => Some(
            profiles
                .into_iter()
                .find(|profile| profile.id == profile_id)
                .ok_or_else(|| {
                    ApiError::not_found(format!("Connection profile {profile_id}"))
                })?,
        ),
        None => None,
    };
    let active = read_active_summary(&document);
    let base_format = profile
        .as_ref()
        .map(|profile| profile.format.clone())
        .unwrap_or(active.format);
    let base_url = profile
        .as_ref()
        .map(|profile| profile.url.trim().to_string())
        .unwrap_or(active.url);
    let base_reverse_proxy = profile
        .as_ref()
        .map(|profile| profile.reverse_proxy.clone())
        .unwrap_or_else(|| normalize_optional(&active.reverse_proxy));
    let base_secret_id = profile
        .as_ref()
        .map(|profile| profile.secret_id.clone())
        .unwrap_or(active.secret_id);

    let format = match request.format.as_deref() {
        Some(raw) => validate_format(raw)?,
        None => validate_format(&base_format)?,
    };
    let url = match request.url.as_deref() {
        Some(raw) => raw.trim().to_string(),
        None => base_url,
    };
    let reverse_proxy = match request.reverse_proxy.as_deref() {
        Some(raw) => normalize_optional(raw),
        None => base_reverse_proxy,
    };
    let secret_id = match request.secret_id.as_deref() {
        Some(raw) => normalize_optional(raw),
        None => base_secret_id,
    };
    let api_key = request.api_key.as_deref().and_then(normalize_optional);

    let dto = ChatCompletionStatusRequestDto {
        chat_completion_source: "custom".to_string(),
        custom_api_format: format,
        reverse_proxy: reverse_proxy.unwrap_or_default(),
        custom_url: url,
        secret_id,
        custom_api_key: api_key,
        ..Default::default()
    };

    let started = Instant::now();
    let result = state.services.chat_completion_service.get_status(dto).await;
    let latency_ms = elapsed_ms(started);
    match result {
        Ok(body) => {
            let models = extract_model_ids(&body);
            if let Some(profile) = &profile {
                cache_models(state, &profile.id, &models).await?;
            }
            Ok(ConnectionModelsResponse {
                ok: true,
                latency_ms,
                models,
                error: None,
            })
        }
        Err(error) => Ok(ConnectionModelsResponse {
            ok: false,
            latency_ms,
            models: Vec::new(),
            error: Some(error.to_string()),
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use async_trait::async_trait;
    use serde_json::json;
    use tt_application::services::bundled_template_service::BundledTemplateService;
    use tt_application::services::host_resource_service::HostResourceService;
    use tt_application::services::runtime_paths_service::RuntimePathsService;
    use tt_application::services::user_media_service::UserMediaService;
    use tt_adapter_http::HttpClientPool;
    use tt_domain::errors::DomainError;
    use tt_ports::bundled_template::BundledTemplateStore;
    use tt_ports::host_resource::{
        HostResourceAssetStore, HostResourceSourceRequest, HostResourceStoreError,
        OpenedHostResource,
    };
    use tt_ports::runtime_paths::{
        RuntimeModeInfo, RuntimePathConfigInfo, RuntimePathConfigStore, RuntimePathsSnapshot,
    };
    use tt_ports::user_media::{UserMediaEntry, UserMediaStore, UserMediaStoreError};

    use crate::app::context::AppContext;
    use crate::app::events::EventBus;
    use crate::app::host_handles::HostHandles;
    use crate::app::{BackendReadiness, StartupProfile};
    use crate::infrastructure::assets::ResourceRoots;
    use crate::infrastructure::logging::devtools::BackendLogStore;
    use crate::infrastructure::logging::llm_api_logs::LlmApiLogStore;
    use crate::infrastructure::paths::RuntimePaths;
    use crate::server::stream::StreamRegistry;

    use super::*;

    struct EmptyHostStore;

    impl HostResourceAssetStore for EmptyHostStore {
        fn open(
            &self,
            _request: HostResourceSourceRequest<'_>,
        ) -> Result<OpenedHostResource, HostResourceStoreError> {
            Err(HostResourceStoreError::internal("no assets in tests"))
        }
    }

    struct EmptyMediaStore;

    #[async_trait]
    impl UserMediaStore for EmptyMediaStore {
        async fn write_file(
            &self,
            _relative_path: &Path,
            _bytes: Vec<u8>,
        ) -> Result<(), UserMediaStoreError> {
            Err(UserMediaStoreError::internal("read-only test store"))
        }

        async fn ensure_folder(&self, _relative_folder: &Path) -> Result<(), UserMediaStoreError> {
            Err(UserMediaStoreError::internal("read-only test store"))
        }

        async fn list_files(
            &self,
            _relative_folder: &Path,
        ) -> Result<Vec<UserMediaEntry>, UserMediaStoreError> {
            Ok(Vec::new())
        }

        async fn list_folders(&self) -> Result<Vec<String>, UserMediaStoreError> {
            Ok(Vec::new())
        }

        async fn delete_file(&self, _relative_path: &Path) -> Result<(), UserMediaStoreError> {
            Err(UserMediaStoreError::internal("read-only test store"))
        }
    }

    struct EmptyRuntimePathsStore;

    #[async_trait]
    impl RuntimePathConfigStore for EmptyRuntimePathsStore {
        fn load_config(
            &self,
            _app_root: &Path,
        ) -> Result<Option<RuntimePathConfigInfo>, DomainError> {
            Ok(None)
        }

        async fn request_data_root_change(
            &self,
            _app_root: &Path,
            _current_data_root: &Path,
            _raw_target: &str,
        ) -> Result<(), DomainError> {
            Err(DomainError::InvalidData("read-only test store".to_string()))
        }
    }

    struct EmptyTemplateStore;

    impl BundledTemplateStore for EmptyTemplateStore {
        fn read_text(&self, _relative_path: &str) -> Result<String, DomainError> {
            Err(DomainError::NotFound("no templates in tests".to_string()))
        }
    }

    async fn test_state(label: &str) -> (Arc<AppState>, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "rusttavern-connections-api-test-{label}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).expect("create test root");
        let runtime_paths = RuntimePaths {
            app_root: root.clone(),
            data_root: root.join("data"),
            log_root: root.join("logs"),
        };
        let startup_profile =
            StartupProfile::load(&runtime_paths.data_root).expect("startup profile");
        let events = Arc::new(EventBus::new());
        let llm_api_log_store = Arc::new(LlmApiLogStore::new(
            Arc::clone(&events),
            runtime_paths.log_root.clone(),
        ));
        let resources = Arc::new(ResourceRoots::new(root.clone()));
        let app_context = Arc::new(AppContext {
            http_client_pool: Arc::new(HttpClientPool::new("rusttavern-test")),
            llm_api_log_store: Arc::clone(&llm_api_log_store),
            resources: Arc::clone(&resources),
        });
        let streams = StreamRegistry::new();
        let host_handles = HostHandles {
            backend_errors: Arc::new(crate::app::backend_errors::BackendErrorHub::new(
                Arc::clone(&events),
            )),
            backend_readiness: Arc::new(BackendReadiness::new()),
            observability: Arc::new(crate::app::dev_observability::DevObservabilityHub::new(
                runtime_paths.clone(),
                Arc::new(BackendLogStore::new(Arc::clone(&events))),
                Arc::clone(&llm_api_log_store),
            )),
            host_resources: Arc::new(HostResourceService::new(false, Arc::new(EmptyHostStore))),
            user_media: Arc::new(UserMediaService::new(Arc::new(EmptyMediaStore))),
            runtime_paths: Arc::new(RuntimePathsService::new(
                RuntimePathsSnapshot {
                    mode: RuntimeModeInfo::Standard,
                    app_root: runtime_paths.app_root.clone(),
                    data_root: runtime_paths.data_root.clone(),
                },
                Arc::new(EmptyRuntimePathsStore),
            )),
            templates: Arc::new(BundledTemplateService::new(Arc::new(EmptyTemplateStore))),
            resources: Arc::clone(&resources),
            streams,
            data_root: runtime_paths.data_root.clone(),
        };
        let state = Arc::new(
            AppState::new(app_context, runtime_paths, startup_profile, host_handles)
                .await
                .expect("app state"),
        );
        (state, root)
    }

    fn profile_request(
        name: &str,
        format: &str,
        url: &str,
        model: &str,
    ) -> ConnectionProfileUpsertRequest {
        ConnectionProfileUpsertRequest {
            name: name.to_string(),
            format: format.to_string(),
            url: url.to_string(),
            model: model.to_string(),
            ..Default::default()
        }
    }

    async fn settings_value(state: &AppState) -> Value {
        let response = state
            .services
            .settings_service
            .get_sillytavern_settings()
            .await
            .expect("settings");
        serde_json::from_str(&response.settings).expect("settings json")
    }

    async fn seed_preset(state: &AppState, preset: &str) {
        let legacy = state
            .services
            .settings_service
            .get_sillytavern_settings()
            .await
            .expect("settings");
        state
            .services
            .settings_service
            .save_user_settings_patch(UserSettingsPatchDto {
                hash_algorithm: legacy.rusttavern_settings_revision.hash_algorithm,
                base_hash: legacy.rusttavern_settings_revision.settings_hash,
                ops: vec![
                    UserSettingsPatchOpDto::Set {
                        path: vec!["preset_settings_openai".to_string()],
                        value: Value::String(preset.to_string()),
                    },
                    UserSettingsPatchOpDto::Set {
                        path: vec!["oai_settings".to_string()],
                        value: json!({ "custom_model": "old", "keep": true }),
                    },
                ],
            })
            .await
            .expect("seed preset");
    }

    #[tokio::test]
    async fn creating_profile_with_api_key_stores_only_the_secret_id() {
        let (state, _root) = test_state("create").await;
        let raw_key = "sk-test-secret-1234567890";
        let request = ConnectionProfileUpsertRequest {
            name: "Primary".to_string(),
            format: "openai_compat".to_string(),
            url: "https://api.example.com/v1".to_string(),
            model: "gpt-4o".to_string(),
            api_key: Some(raw_key.to_string()),
            activate: Some(true),
            ..Default::default()
        };
        let response = upsert_profile(&state, None, request, false)
            .await
            .expect("create profile");

        assert_eq!(response.profile.name, "Primary");
        assert_eq!(response.profile.format, "openai_compat");
        let secret_id = response.profile.secret_id.clone().expect("secret id");
        assert_eq!(
            response.overview.active_profile_id.as_deref(),
            Some(response.profile.id.as_str())
        );
        assert_eq!(response.overview.secrets.len(), 1);
        let secret = &response.overview.secrets[0];
        assert_eq!(secret.id, secret_id);
        assert_eq!(secret.label, "Primary");
        assert_eq!(secret.masked_value, mask_secret_value(raw_key));
        assert_ne!(secret.masked_value, raw_key);
        assert!(secret.active);

        let settings = settings_value(&state).await;
        assert!(!settings.to_string().contains(raw_key));
        assert_eq!(
            settings["rusttavern_connection_profiles"][0]["secret_id"],
            Value::String(secret_id)
        );
        assert_eq!(settings["chat_completion_source"], "custom");
        assert_eq!(settings["oai_settings"]["custom_model"], "gpt-4o");
        assert_eq!(
            settings["oai_settings"]["custom_url"],
            "https://api.example.com/v1"
        );
    }

    #[tokio::test]
    async fn updating_profile_replaces_fields_and_secret() {
        let (state, _root) = test_state("update").await;
        let created = upsert_profile(
            &state,
            None,
            profile_request("Primary", "openai_compat", "https://a/v1", "m1"),
            false,
        )
        .await
        .expect("create profile");
        let id = created.profile.id.clone();

        let updated = upsert_profile(
            &state,
            Some(&id),
            ConnectionProfileUpsertRequest {
                name: "Updated".to_string(),
                format: "claude_messages".to_string(),
                url: "https://b/v1".to_string(),
                model: "m2".to_string(),
                api_key: Some("sk-updated-secret-abcdef".to_string()),
                reasoning_effort: Some("high".to_string()),
                show_thoughts: Some(true),
                ..Default::default()
            },
            true,
        )
        .await
        .expect("update profile");

        assert_eq!(updated.profile.id, id);
        assert_eq!(updated.profile.name, "Updated");
        assert_eq!(updated.profile.format, "claude_messages");
        assert_eq!(updated.profile.url, "https://b/v1");
        assert_eq!(updated.profile.model, "m2");
        assert_eq!(updated.profile.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(updated.profile.show_thoughts, Some(true));
        let secret_id = updated.profile.secret_id.clone().expect("new secret id");
        let secret = updated
            .overview
            .secrets
            .iter()
            .find(|item| item.id == secret_id)
            .expect("updated secret");
        assert!(secret.active);

        let error = upsert_profile(
            &state,
            Some("missing-profile"),
            profile_request("Missing", "openai_compat", "https://c/v1", "m3"),
            true,
        )
        .await
        .expect_err("missing profile");
        assert_eq!(error.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn activating_profile_syncs_settings_and_rotates_secret() {
        let (state, _root) = test_state("activate").await;
        let first = upsert_profile(
            &state,
            None,
            ConnectionProfileUpsertRequest {
                name: "Claude".to_string(),
                format: "claude_messages".to_string(),
                url: "https://claude.example/v1".to_string(),
                model: "claude-sonnet".to_string(),
                reverse_proxy: Some("http://proxy:8080".to_string()),
                api_key: Some("sk-claude-secret-123456".to_string()),
                reasoning_effort: Some("high".to_string()),
                show_thoughts: Some(true),
                activate: Some(false),
                ..Default::default()
            },
            false,
        )
        .await
        .expect("create first profile");
        let second = upsert_profile(
            &state,
            None,
            profile_request("Second", "openai_compat", "https://second/v1", "m2"),
            false,
        )
        .await
        .expect("create second profile");
        assert!(first.overview.active_profile_id.is_none());
        assert!(second.overview.active_profile_id.is_none());
        let first_secret_id = first.profile.secret_id.clone().expect("first secret id");
        let active_before = activate(&state, &second.profile.id)
            .await
            .expect("activate second");
        assert_eq!(
            active_before.active_profile_id.as_deref(),
            Some(second.profile.id.as_str())
        );

        seed_preset(&state, "MyPreset").await;
        let active = activate(&state, &first.profile.id)
            .await
            .expect("activate first");

        assert_eq!(
            active.active_profile_id.as_deref(),
            Some(first.profile.id.as_str())
        );
        assert_eq!(active.active.source, "custom");
        assert_eq!(active.active.format, "claude_messages");
        assert_eq!(active.active.url, "https://claude.example/v1");
        assert_eq!(active.active.model, "claude-sonnet");
        assert_eq!(active.active.reverse_proxy, "http://proxy:8080");
        assert_eq!(active.active.secret_id.as_deref(), Some(first_secret_id.as_str()));
        assert_eq!(active.active.reasoning_effort.as_deref(), Some("high"));
        assert_eq!(active.active.show_thoughts, Some(true));
        assert_eq!(active.active.preset.as_deref(), Some("MyPreset"));
        let active_secret = active
            .secrets
            .iter()
            .find(|secret| secret.id == first_secret_id)
            .expect("active secret");
        assert!(active_secret.active);

        let settings = settings_value(&state).await;
        for (key, expected) in [
            ("chat_completion_source", json!("custom")),
            ("custom_api_format", json!("claude_messages")),
            ("custom_url", json!("https://claude.example/v1")),
            ("custom_model", json!("claude-sonnet")),
            ("reverse_proxy", json!("http://proxy:8080")),
            ("secret_id", json!(first_secret_id)),
            ("reasoning_effort", json!("high")),
            ("show_thoughts", json!(true)),
        ] {
            assert_eq!(settings[key], expected, "top-level {key}");
            assert_eq!(settings["oai_settings"][key], expected, "oai_settings.{key}");
        }
        assert_eq!(settings["preset_settings_openai"], "MyPreset");
        assert_eq!(settings["oai_settings"]["keep"], true);
    }

    #[tokio::test]
    async fn quick_switch_updates_model_preset_reasoning_and_persists_to_profile() {
        let (state, _root) = test_state("quick-switch").await;
        let created = upsert_profile(
            &state,
            None,
            ConnectionProfileUpsertRequest {
                activate: Some(true),
                ..profile_request("Primary", "openai_compat", "https://a/v1", "old-model")
            },
            false,
        )
        .await
        .expect("create profile");
        let id = created.profile.id.clone();

        let switched = quick_switch_connection(
            &state,
            QuickSwitchRequest {
                model: Some("gpt-5-mini".to_string()),
                preset: Some("MyPreset".to_string()),
                reasoning_effort: Some("medium".to_string()),
                show_thoughts: Some(true),
                ..Default::default()
            },
        )
        .await
        .expect("quick switch");

        assert_eq!(switched.active_profile_id.as_deref(), Some(id.as_str()));
        assert_eq!(switched.active.model, "gpt-5-mini");
        assert_eq!(switched.active.preset.as_deref(), Some("MyPreset"));
        assert_eq!(switched.active.reasoning_effort.as_deref(), Some("medium"));
        assert_eq!(switched.active.show_thoughts, Some(true));
        let profile = switched
            .profiles
            .iter()
            .find(|profile| profile.id == id)
            .expect("profile");
        assert_eq!(profile.model, "gpt-5-mini");
        assert_eq!(profile.reasoning_effort.as_deref(), Some("medium"));
        assert_eq!(profile.show_thoughts, Some(true));

        let settings = settings_value(&state).await;
        assert_eq!(settings["custom_model"], "gpt-5-mini");
        assert_eq!(settings["oai_settings"]["custom_model"], "gpt-5-mini");
        assert_eq!(settings["preset_settings_openai"], "MyPreset");
        assert_eq!(settings["oai_settings"]["preset_settings_openai"], "MyPreset");
        assert_eq!(settings["reasoning_effort"], "medium");
        assert_eq!(settings["oai_settings"]["reasoning_effort"], "medium");
        assert_eq!(settings["show_thoughts"], true);
        assert_eq!(settings["oai_settings"]["show_thoughts"], true);

        let second = upsert_profile(
            &state,
            None,
            profile_request("Second", "gemini_interactions", "https://gemini/v1beta", "gemini-2.5-pro"),
            false,
        )
        .await
        .expect("create second profile");
        let switched_second = quick_switch_connection(
            &state,
            QuickSwitchRequest {
                profile_id: Some(second.profile.id.clone()),
                model: Some("gemini-2.5-flash".to_string()),
                ..Default::default()
            },
        )
        .await
        .expect("switch to second");
        assert_eq!(
            switched_second.active_profile_id.as_deref(),
            Some(second.profile.id.as_str())
        );
        assert_eq!(switched_second.active.format, "gemini_interactions");
        assert_eq!(switched_second.active.model, "gemini-2.5-flash");
        let second_after = switched_second
            .profiles
            .iter()
            .find(|profile| profile.id == second.profile.id)
            .expect("second profile");
        assert_eq!(second_after.model, "gemini-2.5-flash");
    }

    #[tokio::test]
    async fn deleting_profile_clears_the_active_profile() {
        let (state, _root) = test_state("delete").await;
        let created = upsert_profile(
            &state,
            None,
            ConnectionProfileUpsertRequest {
                activate: Some(true),
                ..profile_request("Primary", "openai_compat", "https://a/v1", "m1")
            },
            false,
        )
        .await
        .expect("create profile");
        let id = created.profile.id.clone();

        let overview = remove_profile(&state, &id).await.expect("delete profile");
        assert!(overview.active_profile_id.is_none());
        assert!(overview.profiles.is_empty());

        let error = remove_profile(&state, &id).await.expect_err("missing profile");
        assert_eq!(error.status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn secrets_crud_only_exposes_masked_values() {
        let (state, _root) = test_state("secrets").await;
        let raw = "sk-secret-abcdefghij";
        let created = create_secret_value(
            &state,
            SecretCreateRequest {
                value: raw.to_string(),
                label: Some("Primary".to_string()),
                ..Default::default()
            },
        )
        .await
        .expect("create secret");
        assert_eq!(created.key, "api_key_custom");
        assert_eq!(created.label, "Primary");
        assert_eq!(created.masked_value, mask_secret_value(raw));
        assert_ne!(created.masked_value, raw);
        assert!(!created.masked_value.contains("abcdefghij"));

        let listed = list_secrets_for_key(&state, None).await.expect("list secrets");
        assert_eq!(listed.key, "api_key_custom");
        assert_eq!(listed.items.len(), 1);
        assert_eq!(listed.items[0].id, created.id);
        assert_eq!(listed.items[0].masked_value, created.masked_value);
        assert!(listed.items[0].active);

        let other = list_secrets_for_key(&state, Some("api_key_openai".to_string()))
            .await
            .expect("list other key");
        assert_eq!(other.key, "api_key_openai");
        assert!(other.items.is_empty());

        let second = create_secret_value(
            &state,
            SecretCreateRequest {
                value: "sk-second-secret-xyz".to_string(),
                ..Default::default()
            },
        )
        .await
        .expect("create second secret");
        assert_eq!(second.label, "Unlabeled");
        let listed = list_secrets_for_key(&state, None).await.expect("list secrets");
        assert_eq!(listed.items.len(), 2);
        assert!(
            listed
                .items
                .iter()
                .find(|item| item.id == second.id)
                .expect("second")
                .active
        );
        assert!(
            !listed
                .items
                .iter()
                .find(|item| item.id == created.id)
                .expect("first")
                .active
        );

        let deleted = delete_secret_value(&state, "api_key_custom", &created.id)
            .await
            .expect("delete secret");
        assert!(deleted.deleted);
        let deleted_again = delete_secret_value(&state, "api_key_custom", &created.id)
            .await
            .expect("delete secret again");
        assert!(!deleted_again.deleted);
        let listed = list_secrets_for_key(&state, None).await.expect("list secrets");
        assert_eq!(listed.items.len(), 1);
        assert_eq!(listed.items[0].id, second.id);
        assert!(listed.items[0].active);
    }

    #[test]
    fn model_list_parser_handles_openai_claude_gemini_and_array_shapes() {
        assert_eq!(
            extract_model_ids(&json!({
                "data": [
                    { "id": "gpt-4o" },
                    { "id": "gpt-4o-mini" },
                    { "id": "gpt-4o" }
                ]
            })),
            vec!["gpt-4o", "gpt-4o-mini"]
        );
        assert_eq!(
            extract_model_ids(&json!({
                "data": [{ "id": "claude-sonnet-4", "type": "model" }]
            })),
            vec!["claude-sonnet-4"]
        );
        assert_eq!(
            extract_model_ids(&json!({
                "models": [
                    { "name": "models/gemini-2.5-pro" },
                    { "name": "models/gemini-2.5-flash" }
                ]
            })),
            vec!["gemini-2.5-flash", "gemini-2.5-pro"]
        );
        assert_eq!(
            extract_model_ids(&json!({ "data": ["z-model", "a-model"] })),
            vec!["a-model", "z-model"]
        );
        assert_eq!(
            extract_model_ids(&json!(["b-model", "a-model"])),
            vec!["a-model", "b-model"]
        );
    }

    #[tokio::test]
    async fn invalid_format_is_rejected_with_bad_request() {
        let (state, _root) = test_state("invalid-format").await;
        let error = upsert_profile(
            &state,
            None,
            profile_request("Bad", "not_a_format", "https://x/v1", "m"),
            false,
        )
        .await
        .expect_err("invalid format");
        assert_eq!(error.status, StatusCode::BAD_REQUEST);
        assert_eq!(error.code, "bad_request");

        let error = fetch_models(
            &state,
            ConnectionModelsRequest {
                format: Some("not_a_format".to_string()),
                url: Some("https://x/v1".to_string()),
                ..Default::default()
            },
        )
        .await
        .expect_err("invalid format for models");
        assert_eq!(error.status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn models_request_without_endpoint_reports_diagnostic_at_http_200() {
        let (state, _root) = test_state("models-diagnostic").await;
        let response = fetch_models(&state, ConnectionModelsRequest::default())
            .await
            .expect("diagnostic response");
        assert!(!response.ok);
        assert!(response.models.is_empty());
        assert!(
            response
                .error
                .as_deref()
                .expect("error message")
                .contains("Custom endpoint is missing")
        );
    }

    #[tokio::test]
    async fn caching_models_updates_the_profile_cache() {
        let (state, _root) = test_state("models-cache").await;
        let created = upsert_profile(
            &state,
            None,
            profile_request("Primary", "openai_compat", "https://a/v1", "m1"),
            false,
        )
        .await
        .expect("create profile");
        let models = vec!["a-model".to_string(), "b-model".to_string()];
        cache_models(&state, &created.profile.id, &models)
            .await
            .expect("cache models");
        let overview = read_overview(&state).await.expect("overview");
        let profile = overview
            .profiles
            .iter()
            .find(|profile| profile.id == created.profile.id)
            .expect("profile");
        assert_eq!(profile.models_cache, models);
    }
}
