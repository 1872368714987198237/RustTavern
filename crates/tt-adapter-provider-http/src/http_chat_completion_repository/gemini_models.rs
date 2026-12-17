//! Model listing for Custom connections that speak the Gemini protocol.

use reqwest::header::ACCEPT;
use reqwest::RequestBuilder;
use serde_json::{Value, json};

use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_completion_repository::ChatCompletionApiConfig;

use super::HttpChatCompletionRepository;
use super::response_body::read_upstream_json_body;

const GEMINI_API_VERSION: &str = "v1beta";

pub(super) async fn list_models(
    repository: &HttpChatCompletionRepository,
    config: &ChatCompletionApiConfig,
) -> Result<Value, DomainError> {
    let url = build_gemini_url(&config.base_url, "models");

    let client = repository.client()?;
    let request = client.get(url).header(ACCEPT, "application/json");
    let request = apply_gemini_auth(request, config);
    let request = HttpChatCompletionRepository::apply_extra_headers(request, &config.extra_headers);
    let request = HttpChatCompletionRepository::apply_additional_headers(request, config);

    let response = request.send().await.map_err(|error| {
        HttpChatCompletionRepository::map_transport_error("Status request failed", error)
    })?;

    if !response.status().is_success() {
        return Err(HttpChatCompletionRepository::map_error_response(
            "Google Gemini",
            response,
            "Failed to list models",
        )
        .await);
    }

    let body = read_upstream_json_body("Google Gemini", "list_models", response).await?;

    let models = body
        .get("models")
        .and_then(Value::as_array)
        .map(|models| {
            models
                .iter()
                .filter(|model| {
                    model
                        .get("supportedGenerationMethods")
                        .and_then(Value::as_array)
                        .is_some_and(|methods| {
                            methods
                                .iter()
                                .any(|entry| entry.as_str() == Some("generateContent"))
                        })
                })
                .filter_map(|model| {
                    let id = model
                        .get("name")
                        .and_then(Value::as_str)
                        .map(|name| name.trim_start_matches("models/"))
                        .map(str::trim)
                        .filter(|name| !name.is_empty())?;

                    Some(json!({ "id": id }))
                })
                .collect::<Vec<Value>>()
        })
        .unwrap_or_default();

    Ok(json!({ "data": models }))
}

fn apply_gemini_auth(
    request: reqwest::RequestBuilder,
    config: &ChatCompletionApiConfig,
) -> reqwest::RequestBuilder {
    if let Some(authorization_header) = config.authorization_header.as_deref() {
        return HttpChatCompletionRepository::apply_header_if_present(
            request,
            "Authorization",
            authorization_header,
        );
    }

    let request = HttpChatCompletionRepository::apply_header_if_present(
        request,
        "x-goog-api-key",
        &config.api_key,
    );

    if config.api_key.trim().is_empty() {
        request
    } else {
        request.query(&[("key", config.api_key.as_str())])
    }
}

fn build_gemini_url(base_url: &str, suffix: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    let suffix = suffix.trim_start_matches('/');

    if trimmed.ends_with("/v1") || trimmed.ends_with("/v1beta") {
        format!("{trimmed}/{suffix}")
    } else {
        format!("{trimmed}/{GEMINI_API_VERSION}/{suffix}")
    }
}
