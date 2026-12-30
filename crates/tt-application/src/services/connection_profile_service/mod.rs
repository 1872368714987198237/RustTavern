//! Connection profile & secret orchestration service.
//!
//! Profiles and the active profile id live in the SillyTavern settings
//! document. API keys never do: they are written to the secret repository and
//! only their ids are kept on a profile. Responses expose masked values only.

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_domain::models::secret::SecretKeys;

use crate::dto::settings_dto::{UserSettingsPatchDto, UserSettingsPatchOpDto};
use crate::errors::ApplicationError;
use crate::services::chat_completion_service::ChatCompletionService;
use crate::services::secret_service::SecretService;
use crate::services::settings_service::SettingsService;

mod helpers;
mod probe;

use helpers::{
    ConnectionSync, build_profile, normalize_optional, profiles_value, read_active_profile_id,
    read_active_summary, settings_internal, sync_connection_ops, with_context,
};
pub use helpers::{mask_secret_value, read_profiles, validate_format};
#[cfg(test)]
mod tests;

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

pub struct ConnectionProfileService {
    settings_service: Arc<SettingsService>,
    secret_service: Arc<SecretService>,
    chat_completion_service: Arc<ChatCompletionService>,
}

impl ConnectionProfileService {
    pub fn new(
        settings_service: Arc<SettingsService>,
        secret_service: Arc<SecretService>,
        chat_completion_service: Arc<ChatCompletionService>,
    ) -> Self {
        Self {
            settings_service,
            secret_service,
            chat_completion_service,
        }
    }

    pub fn validate_format(raw: &str) -> Result<String, ApplicationError> {
        validate_format(raw)
    }

    pub fn mask_secret_value(value: &str) -> String {
        mask_secret_value(value)
    }

    pub async fn read_overview(&self) -> Result<ConnectionsOverviewResponse, ApplicationError> {
        let document = self.read_document().await?;
        let profiles = read_profiles(&document)?;
        let active_profile_id = read_active_profile_id(&document);
        let active = read_active_summary(&document);
        let secrets = self.read_secret_summaries(SecretKeys::CUSTOM).await?;
        Ok(ConnectionsOverviewResponse {
            active_profile_id,
            active,
            profiles,
            secrets,
        })
    }

    pub async fn upsert_profile(
        &self,
        path_id: Option<&str>,
        request: ConnectionProfileUpsertRequest,
        require_existing: bool,
    ) -> Result<ConnectionProfileResponse, ApplicationError> {
        let format = validate_format(&request.format)?;
        let body_id = request.id.as_deref().and_then(normalize_optional);
        let profile_id = path_id
            .and_then(normalize_optional)
            .or(body_id)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

        if require_existing {
            let document = self.read_document().await?;
            let profiles = read_profiles(&document)?;
            if !profiles.iter().any(|profile| profile.id == profile_id) {
                return Err(ApplicationError::NotFound(format!(
                    "Connection profile {profile_id}"
                )));
            }
        }

        let name = request.name.trim().to_string();
        let new_secret_id = match request.api_key.as_deref().and_then(normalize_optional) {
            Some(api_key) => Some(
                self.secret_service
                    .write_secret(SecretKeys::CUSTOM, &api_key, Some(name.as_str()))
                    .await
                    .map_err(|error| {
                        with_context(error, "Failed to write api_key_custom")
                    })?,
            ),
            None => None,
        };
        let activate_requested = request.activate.unwrap_or(false);

        let save_result = self
            .save_settings_mutation("Failed to save connection profile", |document| {
                let mut profiles = read_profiles(document)?;
                let existing_index = profiles.iter().position(|profile| profile.id == profile_id);
                if require_existing && existing_index.is_none() {
                    return Err(ApplicationError::NotFound(format!(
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
                let is_active =
                    read_active_profile_id(document).as_deref() == Some(profile_id.as_str());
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
            .await;

        if let Err(error) = save_result {
            if let Some(secret_id) = new_secret_id.as_deref() {
                let _ = self
                    .secret_service
                    .delete_secret(SecretKeys::CUSTOM, Some(secret_id))
                    .await;
            }
            return Err(error);
        }

        let document = self.read_document().await?;
        let active_id = read_active_profile_id(&document);
        let profile = read_profiles(&document)?
            .into_iter()
            .find(|profile| profile.id == profile_id)
            .ok_or_else(|| {
                settings_internal(format!("Connection profile {profile_id} was not saved"))
            })?;
        if active_id.as_deref() == Some(profile.id.as_str()) {
            self.rotate_secret_if_present(profile.secret_id.as_deref())
                .await?;
        }
        let overview = self.read_overview().await?;
        Ok(ConnectionProfileResponse { profile, overview })
    }

    pub async fn remove_profile(
        &self,
        id: &str,
    ) -> Result<ConnectionsOverviewResponse, ApplicationError> {
        let id = id.trim().to_string();
        self.save_settings_mutation("Failed to delete connection profile", |document| {
            let mut profiles = read_profiles(document)?;
            let Some(index) = profiles.iter().position(|profile| profile.id == id) else {
                return Err(ApplicationError::NotFound(format!(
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
        self.read_overview().await
    }

    pub async fn activate_profile(
        &self,
        id: &str,
    ) -> Result<ConnectionsOverviewResponse, ApplicationError> {
        let id = id.trim().to_string();
        self.save_settings_mutation("Failed to activate connection profile", |document| {
            let profiles = read_profiles(document)?;
            let Some(profile) = profiles.iter().find(|profile| profile.id == id) else {
                return Err(ApplicationError::NotFound(format!(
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

        let document = self.read_document().await?;
        let secret_id = read_profiles(&document)?
            .into_iter()
            .find(|profile| profile.id == id)
            .and_then(|profile| profile.secret_id);
        self.rotate_secret_if_present(secret_id.as_deref()).await?;
        self.read_overview().await
    }

    pub async fn quick_switch(
        &self,
        request: QuickSwitchRequest,
    ) -> Result<ConnectionsOverviewResponse, ApplicationError> {
        let requested_profile_id = request.profile_id.as_deref().and_then(normalize_optional);
        self.save_settings_mutation("Failed to quick-switch connection", |document| {
            let mut profiles = read_profiles(document)?;
            let target_id = requested_profile_id
                .clone()
                .or_else(|| read_active_profile_id(document));
            let target_index = target_id
                .as_ref()
                .and_then(|id| profiles.iter().position(|profile| &profile.id == id));
            if requested_profile_id.is_some() && target_index.is_none() {
                return Err(ApplicationError::NotFound(format!(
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

        let document = self.read_document().await?;
        let active_id = read_active_profile_id(&document);
        let secret_id = active_id
            .and_then(|id| {
                read_profiles(&document)
                    .ok()
                    .and_then(|profiles| profiles.into_iter().find(|profile| profile.id == id))
            })
            .and_then(|profile| profile.secret_id);
        self.rotate_secret_if_present(secret_id.as_deref()).await?;
        self.read_overview().await
    }

    pub async fn list_secrets(
        &self,
        key: Option<String>,
    ) -> Result<SecretsListResponse, ApplicationError> {
        let key = key
            .as_deref()
            .and_then(normalize_optional)
            .unwrap_or_else(|| SecretKeys::CUSTOM.to_string());
        let items = self.read_secret_summaries(&key).await?;
        Ok(SecretsListResponse { key, items })
    }

    pub async fn create_secret(
        &self,
        request: SecretCreateRequest,
    ) -> Result<SecretCreateResponse, ApplicationError> {
        let key = request
            .key
            .as_deref()
            .and_then(normalize_optional)
            .unwrap_or_else(|| SecretKeys::CUSTOM.to_string());
        let value = request.value.trim();
        if value.is_empty() {
            return Err(ApplicationError::ValidationError(
                "Secret value cannot be empty".to_string(),
            ));
        }
        let label = request.label.as_deref().and_then(normalize_optional);
        let stored_label = label.as_deref().unwrap_or("Unlabeled");
        let id = self
            .secret_service
            .write_secret(&key, value, Some(stored_label))
            .await
            .map_err(|error| with_context(error, "Failed to write secret"))?;
        Ok(SecretCreateResponse {
            id,
            key,
            label: stored_label.to_string(),
            masked_value: mask_secret_value(value),
        })
    }

    pub async fn delete_secret(
        &self,
        key: &str,
        id: &str,
    ) -> Result<SecretDeleteResponse, ApplicationError> {
        let items = self.read_secret_summaries(key).await?;
        if !items.iter().any(|item| item.id == id) {
            return Ok(SecretDeleteResponse { deleted: false });
        }
        self.secret_service
            .delete_secret(key, Some(id))
            .await
            .map_err(|error| with_context(error, "Failed to delete secret"))?;
        Ok(SecretDeleteResponse { deleted: true })
    }

    async fn read_document(&self) -> Result<Arc<Value>, ApplicationError> {
        self.settings_service
            .sillytavern_document()
            .await
            .map_err(|error| with_context(error, "Failed to read settings"))
    }

    async fn read_secret_summaries(
        &self,
        key: &str,
    ) -> Result<Vec<SecretSummary>, ApplicationError> {
        let state_dto = self
            .secret_service
            .read_secret_state()
            .await
            .map_err(|error| with_context(error, "Failed to read secrets"))?;
        let expose = self.secret_service.read_settings().allow_keys_exposure;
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

    async fn save_settings_mutation<F>(
        &self,
        context: &str,
        mutate: F,
    ) -> Result<(), ApplicationError>
    where
        F: Fn(&Value) -> Result<Vec<UserSettingsPatchOpDto>, ApplicationError>,
    {
        for attempt in 0..4 {
            let legacy = self
                .settings_service
                .get_sillytavern_settings()
                .await
                .map_err(|error| with_context(error, "Failed to read settings"))?;
            let document: Value = serde_json::from_str(&legacy.settings).map_err(|error| {
                settings_internal(format!("Stored settings are not valid JSON: {error}"))
            })?;
            let ops = mutate(&document)?;
            let revision = legacy.rusttavern_settings_revision;
            match self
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
                    self.settings_service.clear_cache().await;
                }
                Err(error) => return Err(with_context(error, context)),
            }
        }
        Err(with_context(
            ApplicationError::Conflict("The settings changed while saving".to_string()),
            context,
        ))
    }

    async fn rotate_secret_if_present(
        &self,
        secret_id: Option<&str>,
    ) -> Result<(), ApplicationError> {
        let Some(secret_id) = secret_id.and_then(normalize_optional) else {
            return Ok(());
        };
        match self
            .secret_service
            .rotate_secret(SecretKeys::CUSTOM, &secret_id)
            .await
        {
            Ok(()) => Ok(()),
            Err(ApplicationError::NotFound(_)) => Ok(()),
            Err(error) => Err(with_context(
                error,
                "Failed to rotate api_key_custom secret",
            )),
        }
    }
}
