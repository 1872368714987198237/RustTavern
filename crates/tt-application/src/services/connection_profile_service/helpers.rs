use super::*;

pub(super) fn with_context(error: ApplicationError, context: &str) -> ApplicationError {
    match error {
        ApplicationError::NotFound(message) => {
            ApplicationError::NotFound(format!("{context}: {message}"))
        }
        ApplicationError::ValidationError(message) => {
            ApplicationError::ValidationError(format!("{context}: {message}"))
        }
        ApplicationError::Conflict(message) => {
            ApplicationError::Conflict(format!("{context}: {message}"))
        }
        ApplicationError::Unauthorized(message) => {
            ApplicationError::Unauthorized(format!("{context}: {message}"))
        }
        ApplicationError::PermissionDenied(message) => {
            ApplicationError::PermissionDenied(format!("{context}: {message}"))
        }
        ApplicationError::RateLimited(message) => {
            ApplicationError::RateLimited(format!("{context}: {message}"))
        }
        ApplicationError::Transient(message) => {
            ApplicationError::Transient(format!("{context}: {message}"))
        }
        ApplicationError::Cancelled(message) => {
            ApplicationError::Cancelled(format!("{context}: {message}"))
        }
        ApplicationError::InternalError(message) => {
            ApplicationError::InternalError(format!("{context}: {message}"))
        }
        ApplicationError::UpstreamFailure(failure) => {
            ApplicationError::InternalError(format!("{context}: {failure}"))
        }
    }
}

pub fn validate_format(raw: &str) -> Result<String, ApplicationError> {
    let format = raw.trim();
    if VALID_FORMATS.contains(&format) {
        Ok(format.to_string())
    } else {
        Err(ApplicationError::ValidationError(format!(
            "Unsupported custom_api_format: {}",
            raw.trim()
        )))
    }
}

pub(super) fn normalize_optional(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

pub(super) fn settings_internal(message: impl Into<String>) -> ApplicationError {
    ApplicationError::InternalError(message.into())
}

pub fn read_profiles(document: &Value) -> Result<Vec<ConnectionProfile>, ApplicationError> {
    match document.get(PROFILES_KEY) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(value @ Value::Array(_)) => {
            serde_json::from_value::<Vec<ConnectionProfile>>(value.clone()).map_err(|error| {
                settings_internal(format!("Stored connection profiles are invalid: {error}"))
            })
        }
        Some(_) => Err(settings_internal(format!(
            "Stored {PROFILES_KEY} is not an array"
        ))),
    }
}

pub(super) fn profiles_value(profiles: &[ConnectionProfile]) -> Result<Value, ApplicationError> {
    serde_json::to_value(profiles).map_err(|error| {
        settings_internal(format!("Failed to serialize connection profiles: {error}"))
    })
}

pub(super) fn read_active_profile_id(document: &Value) -> Option<String> {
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

pub(super) fn setting_string(document: &Value, key: &str) -> String {
    setting(document, key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_string()
}

pub(super) fn setting_optional_string(document: &Value, key: &str) -> Option<String> {
    normalize_optional(&setting_string(document, key))
}

pub(super) fn read_active_summary(document: &Value) -> ActiveConnectionSummary {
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

pub fn mask_secret_value(value: &str) -> String {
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

pub(super) struct ConnectionSync {
    pub(super) format: String,
    pub(super) url: String,
    pub(super) model: String,
    pub(super) reverse_proxy: Option<String>,
    pub(super) secret_id: Option<String>,
    pub(super) reasoning_effort: Option<String>,
    pub(super) show_thoughts: Option<bool>,
    pub(super) preset: Option<String>,
}

impl ConnectionSync {
    pub(super) fn from_profile(profile: &ConnectionProfile) -> Self {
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

    pub(super) fn from_active(document: &Value) -> Self {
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

pub(super) fn sync_connection_ops(
    document: &Value,
    sync: &ConnectionSync,
) -> Result<Vec<UserSettingsPatchOpDto>, ApplicationError> {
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

pub(super) fn build_profile(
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
