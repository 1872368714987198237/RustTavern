use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue};
use reqwest::{Client, RequestBuilder, StatusCode};
use serde_json::Value;

use tt_adapter_http::{HttpClientPool, HttpClientProfile};
use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_completion_repository::{
    ChatCompletionApiConfig, ChatCompletionCancelReceiver, ChatCompletionRepository,
    ChatCompletionRepositoryGenerateResponse, ChatCompletionSource, ChatCompletionStreamSender,
    ModelListTransport,
};

mod claude;
mod gemini_interactions;
mod gemini_models;
mod normalizers;
mod openai_compatible;
mod openai_responses;
mod response_body;
mod sse;

#[derive(Debug, Clone, Copy)]
struct PromptCachePerformanceUsage {
    cache_creation_input_tokens: u64,
    cache_read_input_tokens: u64,
    input_tokens: u64,
}

pub struct HttpChatCompletionRepository {
    http_clients: Arc<HttpClientPool>,
    openai_responses_ws_sessions: openai_responses::ResponsesWsSessionPool,
}

impl HttpChatCompletionRepository {
    pub fn new(http_clients: Arc<HttpClientPool>) -> Self {
        Self {
            http_clients,
            openai_responses_ws_sessions: openai_responses::ResponsesWsSessionPool::default(),
        }
    }

    fn client(&self) -> Result<Client, DomainError> {
        self.http_clients.client(HttpClientProfile::ChatCompletion)
    }

    fn stream_client(&self) -> Result<Client, DomainError> {
        self.http_clients
            .client(HttpClientProfile::ChatCompletionStream)
    }

    fn websocket_client(&self) -> Result<(Client, u64), DomainError> {
        self.http_clients
            .client_with_revision(HttpClientProfile::ChatCompletionWebSocket)
    }

    fn build_url(base_url: &str, path: &str) -> String {
        format!("{}{}", base_url.trim_end_matches('/'), path)
    }

    fn apply_bearer_auth(request: RequestBuilder, api_key: &str) -> RequestBuilder {
        if api_key.trim().is_empty() {
            request
        } else {
            request.header(AUTHORIZATION, format!("Bearer {api_key}"))
        }
    }

    fn apply_openai_auth(
        request: RequestBuilder,
        config: &ChatCompletionApiConfig,
    ) -> RequestBuilder {
        if let Some(authorization_header) = config.authorization_header.as_deref() {
            Self::apply_header_if_present(request, "Authorization", authorization_header)
        } else {
            Self::apply_bearer_auth(request, &config.api_key)
        }
    }

    fn apply_header_if_present(
        request: RequestBuilder,
        header_name: &str,
        header_value: &str,
    ) -> RequestBuilder {
        if header_value.trim().is_empty() {
            request
        } else {
            request.header(header_name, header_value)
        }
    }

    fn apply_extra_headers(
        request: RequestBuilder,
        headers: &HashMap<String, String>,
    ) -> RequestBuilder {
        Self::apply_extra_headers_with_filter(request, headers, |_, _| false)
    }

    fn apply_additional_headers(
        request: RequestBuilder,
        config: &ChatCompletionApiConfig,
    ) -> RequestBuilder {
        Self::apply_extra_headers(request, &config.additional_headers)
    }

    fn apply_extra_headers_with_filter<F>(
        request: RequestBuilder,
        headers: &HashMap<String, String>,
        mut should_skip: F,
    ) -> RequestBuilder
    where
        F: FnMut(&str, &str) -> bool,
    {
        let mut header_map = HeaderMap::new();

        for (key, value) in headers {
            if should_skip(key, value) {
                continue;
            }

            let key = key.trim();
            let value = value.trim();
            if key.is_empty() || value.is_empty() {
                continue;
            }

            let header_name = match HeaderName::from_bytes(key.as_bytes()) {
                Ok(header_name) => header_name,
                Err(_) => return request.header(key, value),
            };
            let header_value = match HeaderValue::from_str(value) {
                Ok(header_value) => header_value,
                Err(_) => return request.header(header_name, value),
            };

            header_map.insert(header_name, header_value);
        }

        if header_map.is_empty() {
            request
        } else {
            request.headers(header_map)
        }
    }

    async fn map_error_response(
        provider_name: &str,
        response: reqwest::Response,
        default_message: &str,
    ) -> DomainError {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        Self::map_error_status(provider_name, status, &body, default_message)
    }

    fn map_error_status(
        provider_name: &str,
        status: StatusCode,
        body: &str,
        default_message: &str,
    ) -> DomainError {
        let message = extract_error_message(body, default_message);

        match status {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                DomainError::AuthenticationError(message)
            }
            StatusCode::BAD_REQUEST => DomainError::InvalidData(message),
            StatusCode::TOO_MANY_REQUESTS => DomainError::rate_limited(format!(
                "{provider_name} endpoint failed with status {}: {message}",
                status.as_u16()
            )),
            status if is_retryable_status(status) => DomainError::transient(format!(
                "{provider_name} endpoint failed with status {}: {message}",
                status.as_u16()
            )),
            _ => DomainError::InternalError(format!(
                "{provider_name} endpoint failed with status {}: {message}",
                status.as_u16()
            )),
        }
    }

    fn map_transport_error(label: &str, error: reqwest::Error) -> DomainError {
        let failure = crate::http_error::reqwest_transport_failure(&error);
        tracing::warn!(
            operation = label,
            code = %failure.code,
            category = %failure.category,
            endpoint = failure.endpoint.as_deref().unwrap_or(""),
            timeout = error.is_timeout(),
            connect = error.is_connect(),
            body = error.is_body(),
            request = error.is_request(),
            "upstream transport request failed",
        );
        DomainError::upstream_failure(failure)
    }
}

fn payload_contains_cache_control(value: &Value) -> bool {
    match value {
        Value::Object(object) => {
            object.contains_key("cache_control")
                || object.values().any(payload_contains_cache_control)
        }
        Value::Array(array) => array.iter().any(payload_contains_cache_control),
        _ => false,
    }
}

fn is_retryable_status(status: StatusCode) -> bool {
    matches!(status.as_u16(), 408 | 425 | 429 | 500 | 502 | 503 | 504)
}

fn log_prompt_cache_performance_if_present(
    provider_name: &str,
    model: Option<&str>,
    value: &Value,
) -> bool {
    let Some(usage) = find_prompt_cache_performance_usage(value) else {
        return false;
    };

    let total_input_tokens =
        usage.cache_creation_input_tokens + usage.cache_read_input_tokens + usage.input_tokens;

    match model.map(str::trim).filter(|value| !value.is_empty()) {
        Some(model) => {
            tracing::info!(
                "{provider_name} prompt cache usage: model={model} cache_read_input_tokens={} cache_creation_input_tokens={} input_tokens={} total_input_tokens={}",
                usage.cache_read_input_tokens,
                usage.cache_creation_input_tokens,
                usage.input_tokens,
                total_input_tokens,
            );
        }
        None => {
            tracing::info!(
                "{provider_name} prompt cache usage: cache_read_input_tokens={} cache_creation_input_tokens={} input_tokens={} total_input_tokens={}",
                usage.cache_read_input_tokens,
                usage.cache_creation_input_tokens,
                usage.input_tokens,
                total_input_tokens,
            );
        }
    }

    true
}

fn find_prompt_cache_performance_usage(value: &Value) -> Option<PromptCachePerformanceUsage> {
    if let Some(usage) = value.get("usage").and_then(Value::as_object)
        && let Some(parsed) = parse_prompt_cache_performance_usage(usage)
    {
        return Some(parsed);
    }

    if let Some(message_usage) = value
        .get("message")
        .and_then(Value::as_object)
        .and_then(|message| message.get("usage"))
        .and_then(Value::as_object)
        && let Some(parsed) = parse_prompt_cache_performance_usage(message_usage)
    {
        return Some(parsed);
    }

    None
}

fn parse_prompt_cache_performance_usage(
    usage: &serde_json::Map<String, Value>,
) -> Option<PromptCachePerformanceUsage> {
    let cache_creation_input_tokens = value_to_u64(usage.get("cache_creation_input_tokens"))?;
    let cache_read_input_tokens = value_to_u64(usage.get("cache_read_input_tokens"))?;
    let input_tokens = value_to_u64(usage.get("input_tokens"))?;

    Some(PromptCachePerformanceUsage {
        cache_creation_input_tokens,
        cache_read_input_tokens,
        input_tokens,
    })
}

fn value_to_u64(value: Option<&Value>) -> Option<u64> {
    value.and_then(|value| {
        value.as_u64().or_else(|| {
            value
                .as_i64()
                .filter(|number| *number >= 0)
                .and_then(|number| u64::try_from(number).ok())
        })
    })
}

#[async_trait]
impl ChatCompletionRepository for HttpChatCompletionRepository {
    async fn list_models(
        &self,
        source: ChatCompletionSource,
        config: &ChatCompletionApiConfig,
    ) -> Result<Value, DomainError> {
        let source_name = source.display_name();

        match config.model_list_transport {
            ModelListTransport::OpenAi => {
                openai_compatible::list_models(self, config, source_name).await
            }
            ModelListTransport::Claude => claude::list_models(self, config).await,
            ModelListTransport::Gemini => gemini_models::list_models(self, config).await,
        }

    }

    async fn generate(
        &self,
        source: ChatCompletionSource,
        config: &ChatCompletionApiConfig,
        endpoint_path: &str,
        payload: &Value,
    ) -> Result<ChatCompletionRepositoryGenerateResponse, DomainError> {
        let source_name = source.display_name();

        match source {
            ChatCompletionSource::Custom => {
                if endpoint_path == "/responses" {
                        openai_responses::generate(
                            self,
                            config,
                            endpoint_path,
                            payload,
                            "Custom OpenAI Responses",
                        )
                        .await
                    } else if endpoint_path == "/interactions" {
                        gemini_interactions::generate(
                            self,
                            config,
                            endpoint_path,
                            payload,
                            "Custom Gemini Interactions",
                        )
                        .await
                    } else if endpoint_path == "/messages" {
                        claude::generate(
                            self,
                            config,
                            endpoint_path,
                            payload,
                            "Custom Claude Messages",
                        )
                        .await
                    } else {
                        openai_compatible::generate(self, config, endpoint_path, payload, source_name)
                            .await
                            .map(ChatCompletionRepositoryGenerateResponse::from_body)
                    }
            }
        }
    }

    async fn generate_stream(
        &self,
        source: ChatCompletionSource,
        config: &ChatCompletionApiConfig,
        endpoint_path: &str,
        payload: &Value,
        sender: ChatCompletionStreamSender,
        cancel: ChatCompletionCancelReceiver,
    ) -> Result<(), DomainError> {
        let source_name = source.display_name();

        match source {
            ChatCompletionSource::Custom => {
                if endpoint_path == "/responses" {
                        openai_responses::generate_stream(
                            self,
                            config,
                            endpoint_path,
                            payload,
                            "Custom OpenAI Responses",
                            sender,
                            cancel,
                        )
                        .await
                    } else if endpoint_path == "/interactions" {
                        gemini_interactions::generate_stream(
                            self,
                            config,
                            endpoint_path,
                            payload,
                            "Custom Gemini Interactions",
                            sender,
                            cancel,
                        )
                        .await
                    } else if endpoint_path == "/messages" {
                        claude::generate_stream(
                            self,
                            config,
                            endpoint_path,
                            payload,
                            "Custom Claude Messages",
                            sender,
                            cancel,
                        )
                        .await
                    } else {
                        openai_compatible::generate_stream(
                            self,
                            config,
                            endpoint_path,
                            payload,
                            source_name,
                            sender,
                            cancel,
                        )
                        .await
                    }
            }
        }
    }

    async fn close_provider_session(&self, session_id: &str) {
        self.openai_responses_ws_sessions.close(session_id).await;
    }
}

fn extract_error_message(body: &str, default_message: &str) -> String {
    let body = body.trim();
    if body.is_empty() {
        return default_message.to_string();
    }

    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(message) = value
            .get("error")
            .and_then(Value::as_object)
            .and_then(|error| error.get("message"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return message.to_string();
        }

        if let Some(message) = value
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return message.to_string();
        }
    }

    body.to_string()
}

#[cfg(test)]
mod tests;
