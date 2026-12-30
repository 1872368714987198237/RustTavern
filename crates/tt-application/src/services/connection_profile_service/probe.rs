//! Remote model discovery for connection profiles.

use std::time::Instant;

use serde_json::Value;

use super::{
    ConnectionModelsRequest, ConnectionModelsResponse, ConnectionProfileService, PROFILES_KEY,
    normalize_optional, profiles_value, read_active_summary, read_profiles, validate_format,
};
use crate::dto::chat_completion_dto::ChatCompletionStatusRequestDto;
use crate::dto::settings_dto::UserSettingsPatchOpDto;
use crate::errors::ApplicationError;

impl ConnectionProfileService {
    pub async fn fetch_models(
        &self,
        request: ConnectionModelsRequest,
    ) -> Result<ConnectionModelsResponse, ApplicationError> {
        let document = self.read_document().await?;
        let profiles = read_profiles(&document)?;
        let profile = match request.profile_id.as_deref().and_then(normalize_optional) {
            Some(profile_id) => Some(
                profiles
                    .into_iter()
                    .find(|profile| profile.id == profile_id)
                    .ok_or_else(|| {
                        ApplicationError::NotFound(format!("Connection profile {profile_id}"))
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
        let result = self.chat_completion_service.get_status(dto).await;
        let latency_ms = elapsed_ms(started);
        match result {
            Ok(body) => {
                let models = extract_model_ids(&body);
                if let Some(profile) = &profile {
                    self.cache_models(&profile.id, &models).await?;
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

    pub async fn cache_models(
        &self,
        profile_id: &str,
        models: &[String],
    ) -> Result<(), ApplicationError> {
        let models = models.to_vec();
        self.save_settings_mutation("Failed to cache connection models", |document| {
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
}

pub(super) fn extract_model_ids(body: &Value) -> Vec<String> {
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
