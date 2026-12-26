use std::collections::HashMap;
use std::sync::Arc;

use serde_json::Value;

use crate::dto::chat_completion_dto::{
    ChatCompletionGenerateRequestDto, ChatCompletionStatusRequestDto,
};
use crate::errors::ApplicationError;
use tt_domain::models::secret::SecretKeys;
use tt_ports::repositories::chat_completion_repository::{
    AnthropicBetaHeaderMode, ChatCompletionApiConfig, ChatCompletionSource,
};
use tt_ports::repositories::secret_repository::SecretRepository;

use super::additional_parameters::AdditionalParameters;

/// Resolve the endpoint, key and headers for a model-list ("status") request.
pub(super) async fn resolve_status_api_config(
    source: ChatCompletionSource,
    dto: &ChatCompletionStatusRequestDto,
    secret_repository: &Arc<dyn SecretRepository>,
) -> Result<ChatCompletionApiConfig, ApplicationError> {
    let additional_parameters =
        AdditionalParameters::from_status_headers(&dto.custom_include_headers)?;
    let key_source = match normalize_secret_id(dto.custom_api_key.as_deref()) {
        Some(inline_api_key) => CustomKeySource::Inline(inline_api_key),
        None => CustomKeySource::SecretId(normalize_secret_id(dto.secret_id.as_deref())),
    };
    let mut config = resolve_api_config(
        source,
        dto.reverse_proxy.trim(),
        dto.proxy_password.trim(),
        dto.custom_url.trim(),
        additional_parameters.headers()?,
        key_source,
        secret_repository,
    )
    .await?;

    // The model listing speaks the protocol of the connection's wire format.
    config.model_list_transport =
        super::custom_api_format::CustomApiFormat::parse(&dto.custom_api_format)?.model_list_transport();
    Ok(config)
}

/// Resolve the endpoint, key and headers for a generation request.
pub(super) async fn resolve_generate_api_config(
    source: ChatCompletionSource,
    dto: &ChatCompletionGenerateRequestDto,
    additional_parameters: &AdditionalParameters,
    secret_repository: &Arc<dyn SecretRepository>,
) -> Result<ChatCompletionApiConfig, ApplicationError> {
    let reverse_proxy = dto.get_string("reverse_proxy").unwrap_or_default().trim();
    let proxy_password = dto.get_string("proxy_password").unwrap_or_default().trim();
    let custom_url = get_payload_string(&dto.payload, "custom_url")?;
    let secret_id = get_payload_optional_string(&dto.payload, "secret_id")?;
    let additional_headers = additional_parameters.headers()?;

    resolve_api_config(
        source,
        reverse_proxy,
        proxy_password,
        custom_url.trim(),
        additional_headers,
        CustomKeySource::SecretId(secret_id.as_deref()),
        secret_repository,
    )
    .await
}

/// Where the Custom connection's API key comes from: a saved secret id or a
/// temporary inline key supplied for a status check (never persisted).
enum CustomKeySource<'a> {
    SecretId(Option<&'a str>),
    Inline(&'a str),
}

/// The Custom connection: an explicit `custom_url` wins, then the
/// reverse proxy; the key is the proxy password when the proxy is used and
/// the saved `api_key_custom` secret (or a temporary inline key for a status
/// check) otherwise. Additional headers from the request are the user's
/// final say and are passed through untouched.
async fn resolve_api_config(
    source: ChatCompletionSource,
    reverse_proxy: &str,
    proxy_password: &str,
    custom_url: &str,
    additional_headers: HashMap<String, String>,
    key_source: CustomKeySource<'_>,
    secret_repository: &Arc<dyn SecretRepository>,
) -> Result<ChatCompletionApiConfig, ApplicationError> {
    match source {
        ChatCompletionSource::Custom => {
            let base_url = resolve_custom_base_url(custom_url, reverse_proxy)?;
            let uses_reverse_proxy = custom_url.is_empty() && !reverse_proxy.is_empty();

            let api_key = if uses_reverse_proxy {
                proxy_password.to_string()
            } else {
                match key_source {
                    CustomKeySource::Inline(inline_api_key) => inline_api_key.to_string(),
                    CustomKeySource::SecretId(secret_id) => {
                        read_optional_secret(secret_repository, SecretKeys::CUSTOM, secret_id)
                            .await?
                            .unwrap_or_default()
                    }
                }
            };

            Ok(ChatCompletionApiConfig {
                base_url,
                api_key,
                authorization_header: None,
                extra_headers: HashMap::new(),
                additional_headers,
                anthropic_beta_header_mode: AnthropicBetaHeaderMode::None,
                model_list_transport: Default::default(),
            })
        }
    }
}

fn resolve_custom_base_url(
    custom_url: &str,
    reverse_proxy: &str,
) -> Result<String, ApplicationError> {
    if !custom_url.is_empty() {
        return Ok(custom_url.to_string());
    }

    if !reverse_proxy.is_empty() {
        return Ok(reverse_proxy.to_string());
    }

    Err(ApplicationError::ValidationError(
        "Custom endpoint is missing. Please configure custom_url.".to_string(),
    ))
}

fn get_payload_string(
    payload: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<String, ApplicationError> {
    match payload.get(key) {
        None => Ok(String::new()),
        Some(Value::String(value)) => Ok(value.to_string()),
        Some(_) => Err(ApplicationError::ValidationError(format!(
            "Chat completion request field must be a string: {}",
            key
        ))),
    }
}

fn get_payload_optional_string(
    payload: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<String>, ApplicationError> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(normalize_secret_id(Some(value)).map(str::to_string)),
        Some(_) => Err(ApplicationError::ValidationError(format!(
            "Chat completion request field must be a string: {}",
            key
        ))),
    }
}

fn normalize_secret_id(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

async fn read_selected_secret(
    secret_repository: &Arc<dyn SecretRepository>,
    secret_key: &str,
    secret_id: Option<&str>,
) -> Result<Option<String>, ApplicationError> {
    let secret = secret_repository.read_secret(secret_key, secret_id).await?;
    if let (Some(id), None) = (secret_id, secret.as_ref()) {
        return Err(ApplicationError::ValidationError(format!(
            "Secret id not found for {}: {}",
            secret_key, id
        )));
    }

    Ok(secret)
}

async fn read_optional_secret(
    secret_repository: &Arc<dyn SecretRepository>,
    secret_key: &str,
    secret_id: Option<&str>,
) -> Result<Option<String>, ApplicationError> {
    Ok(
        read_selected_secret(secret_repository, secret_key, secret_id)
            .await?
            .filter(|value| !value.trim().is_empty()),
    )
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use async_trait::async_trait;
    use serde_json::json;

    use crate::dto::chat_completion_dto::{
        ChatCompletionGenerateRequestDto, ChatCompletionStatusRequestDto,
    };
    use crate::errors::ApplicationError;
    use tt_domain::errors::DomainError;
    use tt_domain::models::secret::{SecretKeys, Secrets};
    use tt_ports::repositories::chat_completion_repository::{
        ChatCompletionApiConfig, ChatCompletionSource,
    };
    use tt_ports::repositories::secret_repository::SecretRepository;

    use super::super::additional_parameters::AdditionalParameters;
    use super::{resolve_generate_api_config, resolve_status_api_config};

    struct TestSecretRepository {
        secrets: HashMap<(String, Option<String>), String>,
    }

    impl TestSecretRepository {
        fn active(key: &str, value: &str) -> Self {
            Self::with_entries(&[(key, None, value)])
        }

        fn with_entries(entries: &[(&str, Option<&str>, &str)]) -> Self {
            Self {
                secrets: entries
                    .iter()
                    .map(|(key, id, value)| {
                        (
                            ((*key).to_string(), (*id).map(str::to_string)),
                            (*value).to_string(),
                        )
                    })
                    .collect(),
            }
        }
    }

    async fn resolve_generate_for_test(
        source: ChatCompletionSource,
        dto: &ChatCompletionGenerateRequestDto,
        secret_repository: &Arc<dyn SecretRepository>,
    ) -> Result<ChatCompletionApiConfig, ApplicationError> {
        let additional_parameters = AdditionalParameters::from_payload(&dto.payload)?;
        resolve_generate_api_config(source, dto, &additional_parameters, secret_repository).await
    }

    #[async_trait]
    impl SecretRepository for TestSecretRepository {
        async fn save(&self, _secrets: &Secrets) -> Result<(), DomainError> {
            unimplemented!()
        }

        async fn load(&self) -> Result<Secrets, DomainError> {
            unimplemented!()
        }

        async fn clear_cache(&self) -> Result<(), DomainError> {
            Ok(())
        }

        async fn write_secret(
            &self,
            _key: &str,
            _value: &str,
            _label: &str,
        ) -> Result<String, DomainError> {
            unimplemented!()
        }

        async fn read_secret(
            &self,
            key: &str,
            id: Option<&str>,
        ) -> Result<Option<String>, DomainError> {
            Ok(self
                .secrets
                .get(&(key.to_string(), id.map(str::to_string)))
                .cloned())
        }

        async fn delete_secret(&self, _key: &str, _id: Option<&str>) -> Result<(), DomainError> {
            unimplemented!()
        }

        async fn rotate_secret(&self, _key: &str, _id: &str) -> Result<(), DomainError> {
            unimplemented!()
        }

        async fn rename_secret(
            &self,
            _key: &str,
            _id: &str,
            _label: &str,
        ) -> Result<(), DomainError> {
            unimplemented!()
        }
    }

    #[tokio::test]
    async fn custom_status_additional_headers_are_final_overrides() {
        let secret_repository: Arc<dyn SecretRepository> = Arc::new(TestSecretRepository::active(
            SecretKeys::CUSTOM,
            "saved-secret",
        ));
        let dto = ChatCompletionStatusRequestDto {
            chat_completion_source: "custom".to_string(),
            custom_url: "https://example.com/v1".to_string(),
            custom_include_headers: json!("Authorization: \"Bearer override\"\nX-Trace: abc"),
            ..Default::default()
        };

        let config =
            resolve_status_api_config(ChatCompletionSource::Custom, &dto, &secret_repository)
                .await
                .expect("status config should resolve");

        assert_eq!(config.base_url, "https://example.com/v1");
        assert_eq!(config.api_key, "saved-secret");
        assert_eq!(config.authorization_header, None);
        assert_eq!(
            config.additional_headers.get("X-Trace").map(String::as_str),
            Some("abc")
        );
        assert_eq!(
            config.additional_headers.iter().find_map(|(key, value)| key
                .eq_ignore_ascii_case("authorization")
                .then_some(value.as_str())),
            Some("Bearer override")
        );
    }

    #[tokio::test]
    async fn custom_status_accepts_object_form_additional_headers() {
        let secret_repository: Arc<dyn SecretRepository> = Arc::new(TestSecretRepository::active(
            SecretKeys::CUSTOM,
            "saved-secret",
        ));
        let dto = ChatCompletionStatusRequestDto {
            chat_completion_source: "custom".to_string(),
            custom_url: "https://example.com/v1".to_string(),
            custom_include_headers: json!({
                "Content-Type": "application/json",
                "Authorization": "Bearer override"
            }),
            ..Default::default()
        };

        let config =
            resolve_status_api_config(ChatCompletionSource::Custom, &dto, &secret_repository)
                .await
                .expect("status config should resolve");

        assert_eq!(
            config
                .additional_headers
                .get("Content-Type")
                .map(String::as_str),
            Some("application/json")
        );
        assert_eq!(
            config.additional_headers.iter().find_map(|(key, value)| key
                .eq_ignore_ascii_case("authorization")
                .then_some(value.as_str())),
            Some("Bearer override")
        );
    }

    #[tokio::test]
    async fn custom_status_scalar_additional_headers_fail_fast() {
        let secret_repository: Arc<dyn SecretRepository> = Arc::new(TestSecretRepository::active(
            SecretKeys::CUSTOM,
            "saved-secret",
        ));
        let dto = ChatCompletionStatusRequestDto {
            chat_completion_source: "custom".to_string(),
            custom_url: "https://example.com/v1".to_string(),
            custom_include_headers: json!(42),
            ..Default::default()
        };

        let error =
            resolve_status_api_config(ChatCompletionSource::Custom, &dto, &secret_repository)
                .await
                .expect_err("numeric custom headers should fail");

        assert!(error.to_string().contains("custom_include_headers"));
    }

    #[tokio::test]
    async fn custom_generate_falls_back_to_saved_secret_without_authorization_header() {
        let secret_repository: Arc<dyn SecretRepository> = Arc::new(TestSecretRepository::active(
            SecretKeys::CUSTOM,
            "saved-secret",
        ));
        let dto = ChatCompletionGenerateRequestDto {
            payload: json!({
                "chat_completion_source": "custom",
                "custom_url": "https://example.com/v1",
                "custom_include_headers": "X-Trace: abc"
            })
            .as_object()
            .cloned()
            .expect("payload should be an object"),
        };

        let additional_parameters =
            AdditionalParameters::from_payload(&dto.payload).expect("additional parameters parse");
        let config = resolve_generate_api_config(
            ChatCompletionSource::Custom,
            &dto,
            &additional_parameters,
            &secret_repository,
        )
        .await
        .expect("generate config should resolve");

        assert_eq!(config.api_key, "saved-secret");
        assert_eq!(config.authorization_header, None);
        assert_eq!(
            config.additional_headers.get("X-Trace").map(String::as_str),
            Some("abc")
        );
    }

    #[tokio::test]
    async fn custom_generate_secret_id_selects_saved_secret() {
        let secret_repository: Arc<dyn SecretRepository> =
            Arc::new(TestSecretRepository::with_entries(&[
                (SecretKeys::CUSTOM, None, "active-secret"),
                (
                    SecretKeys::CUSTOM,
                    Some("profile-secret"),
                    "selected-secret",
                ),
            ]));
        let dto = ChatCompletionGenerateRequestDto {
            payload: json!({
                "chat_completion_source": "custom",
                "custom_url": "https://example.com/v1",
                "secret_id": "profile-secret",
            })
            .as_object()
            .cloned()
            .expect("payload should be an object"),
        };

        let config =
            resolve_generate_for_test(ChatCompletionSource::Custom, &dto, &secret_repository)
                .await
                .expect("custom config should resolve");

        assert_eq!(config.api_key, "selected-secret");
    }

    #[tokio::test]
    async fn custom_additional_authorization_does_not_hide_missing_secret_id() {
        let secret_repository: Arc<dyn SecretRepository> =
            Arc::new(TestSecretRepository::with_entries(&[]));
        let dto = ChatCompletionGenerateRequestDto {
            payload: json!({
                "chat_completion_source": "custom",
                "custom_url": "https://example.com/v1",
                "custom_include_headers": "Authorization: \"Bearer override\"",
                "secret_id": "missing-secret",
            })
            .as_object()
            .cloned()
            .expect("payload should be an object"),
        };

        let error =
            resolve_generate_for_test(ChatCompletionSource::Custom, &dto, &secret_repository)
                .await
                .expect_err("missing explicit secret id should fail");

        assert!(
            error
                .to_string()
                .contains("Secret id not found for api_key_custom: missing-secret")
        );
    }

    #[tokio::test]
    async fn custom_status_inline_api_key_overrides_saved_secret() {
        let secret_repository: Arc<dyn SecretRepository> = Arc::new(TestSecretRepository::active(
            SecretKeys::CUSTOM,
            "saved-secret",
        ));
        let dto = ChatCompletionStatusRequestDto {
            chat_completion_source: "custom".to_string(),
            custom_url: "https://example.com/v1".to_string(),
            custom_api_key: Some("inline-secret".to_string()),
            ..Default::default()
        };

        let config =
            resolve_status_api_config(ChatCompletionSource::Custom, &dto, &secret_repository)
                .await
                .expect("status config should resolve");

        assert_eq!(config.api_key, "inline-secret");
    }

    #[tokio::test]
    async fn custom_status_prefers_custom_url_secret_over_reverse_proxy_secret() {
        let secret_repository: Arc<dyn SecretRepository> = Arc::new(TestSecretRepository::active(
            SecretKeys::CUSTOM,
            "saved-secret",
        ));
        let dto = ChatCompletionStatusRequestDto {
            chat_completion_source: "custom".to_string(),
            reverse_proxy: "https://proxy.example.com/v1".to_string(),
            proxy_password: "proxy-secret".to_string(),
            custom_url: "https://example.com/v1".to_string(),
            custom_include_headers: json!("X-Trace: abc"),
            ..Default::default()
        };

        let config =
            resolve_status_api_config(ChatCompletionSource::Custom, &dto, &secret_repository)
                .await
                .expect("status config should resolve");

        assert_eq!(config.base_url, "https://example.com/v1");
        assert_eq!(config.api_key, "saved-secret");
        assert_eq!(config.authorization_header, None);
        assert_eq!(
            config.additional_headers.get("X-Trace").map(String::as_str),
            Some("abc")
        );
    }

    #[tokio::test]
    async fn custom_status_uses_proxy_password_when_custom_url_missing_and_reverse_proxy_present() {
        let secret_repository: Arc<dyn SecretRepository> = Arc::new(TestSecretRepository::active(
            SecretKeys::CUSTOM,
            "saved-secret",
        ));
        let dto = ChatCompletionStatusRequestDto {
            chat_completion_source: "custom".to_string(),
            reverse_proxy: "https://proxy.example.com/v1".to_string(),
            proxy_password: "proxy-secret".to_string(),
            custom_url: "".to_string(),
            custom_include_headers: json!("X-Trace: abc"),
            ..Default::default()
        };

        let config =
            resolve_status_api_config(ChatCompletionSource::Custom, &dto, &secret_repository)
                .await
                .expect("status config should resolve");

        assert_eq!(config.base_url, "https://proxy.example.com/v1");
        assert_eq!(config.api_key, "proxy-secret");
        assert_eq!(config.authorization_header, None);
        assert_eq!(
            config.additional_headers.get("X-Trace").map(String::as_str),
            Some("abc")
        );
    }

}
