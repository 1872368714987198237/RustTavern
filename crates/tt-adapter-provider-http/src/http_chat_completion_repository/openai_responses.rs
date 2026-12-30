use reqwest::StatusCode;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use serde_json::Value;
use tokio::sync::mpsc;

use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_completion_repository::{
    CHAT_COMPLETION_PROVIDER_STATE_FIELD, ChatCompletionApiConfig, ChatCompletionCancelReceiver,
    ChatCompletionRepositoryGenerateResponse, ChatCompletionStreamSender,
};

use super::HttpChatCompletionRepository;
use super::normalizers;
use super::response_body::{log_upstream_body_parse_failure, read_upstream_json_body};

mod streaming;
mod ws_pool;
mod ws_transport;

pub(super) use streaming::ResponsesStreamState;
pub(super) use ws_pool::ResponsesWsSessionPool;
use ws_pool::generate_persistent_ws;

#[cfg(test)]
use ws_transport::{
    build_ws_upgrade_request, response_create_event, responses_ws_upgrade_url, responses_ws_url,
    ws_connection_key,
};

const OPERATION_GENERATE_STREAM_HTTP: &str = "generate_stream_http";
const OPERATION_GENERATE_PERSISTENT_WS: &str = "generate_persistent_ws";

pub(super) async fn generate(
    repository: &HttpChatCompletionRepository,
    config: &ChatCompletionApiConfig,
    endpoint_path: &str,
    payload: &Value,
    provider_name: &str,
) -> Result<ChatCompletionRepositoryGenerateResponse, DomainError> {
    if let Some(session_id) = provider_session_id(payload)? {
        return generate_persistent_ws(
            &repository.openai_responses_ws_sessions,
            repository,
            config,
            endpoint_path,
            payload,
            &session_id,
        )
        .await;
    }

    generate_http(repository, config, endpoint_path, payload, provider_name).await
}

async fn generate_http(
    repository: &HttpChatCompletionRepository,
    config: &ChatCompletionApiConfig,
    endpoint_path: &str,
    payload: &Value,
    provider_name: &str,
) -> Result<ChatCompletionRepositoryGenerateResponse, DomainError> {
    let url = HttpChatCompletionRepository::build_url(&config.base_url, endpoint_path);

    let client = repository.client()?;
    let http_payload = upstream_payload(payload)?;
    let request = client
        .post(url)
        .header(CONTENT_TYPE, "application/json")
        .header(ACCEPT, "application/json")
        .json(&http_payload);

    let request = HttpChatCompletionRepository::apply_openai_auth(request, config);
    let request = HttpChatCompletionRepository::apply_extra_headers(request, &config.extra_headers);
    let request = HttpChatCompletionRepository::apply_additional_headers(request, config);

    let response = request.send().await.map_err(|error| {
        HttpChatCompletionRepository::map_transport_error("Generation request failed", error)
    })?;

    if !response.status().is_success() {
        return Err(HttpChatCompletionRepository::map_error_response(
            provider_name,
            response,
            "Generation request failed",
        )
        .await);
    }

    let body = read_upstream_json_body(provider_name, "generate", response).await?;
    validate_terminal_response(&body)?;

    Ok(normalizers::normalize_openai_responses_response(body))
}

pub(super) async fn generate_stream(
    repository: &HttpChatCompletionRepository,
    config: &ChatCompletionApiConfig,
    endpoint_path: &str,
    payload: &Value,
    provider_name: &str,
    sender: ChatCompletionStreamSender,
    cancel: ChatCompletionCancelReceiver,
) -> Result<(), DomainError> {
    generate_stream_http(
        repository,
        config,
        endpoint_path,
        payload,
        provider_name,
        sender,
        cancel,
    )
    .await
}

async fn generate_stream_http(
    repository: &HttpChatCompletionRepository,
    config: &ChatCompletionApiConfig,
    endpoint_path: &str,
    payload: &Value,
    provider_name: &str,
    sender: ChatCompletionStreamSender,
    cancel: ChatCompletionCancelReceiver,
) -> Result<(), DomainError> {
    let url = HttpChatCompletionRepository::build_url(&config.base_url, endpoint_path);

    let client = repository.stream_client()?;
    let http_payload = upstream_payload(payload)?;
    let request = client
        .post(url)
        .header(CONTENT_TYPE, "application/json")
        .header(ACCEPT, "text/event-stream")
        .json(&http_payload);

    let request = HttpChatCompletionRepository::apply_openai_auth(request, config);
    let request = HttpChatCompletionRepository::apply_extra_headers(request, &config.extra_headers);
    let request = HttpChatCompletionRepository::apply_additional_headers(request, config);

    let response = request.send().await.map_err(|error| {
        HttpChatCompletionRepository::map_transport_error("Generation request failed", error)
    })?;

    if !response.status().is_success() {
        return Err(HttpChatCompletionRepository::map_error_response(
            provider_name,
            response,
            "Generation request failed",
        )
        .await);
    }

    let model = payload
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let mut state = ResponsesStreamState::new(model);
    let cancelled = cancel.clone();

    let (dummy_sender, dummy_receiver) = mpsc::unbounded_channel::<String>();
    drop(dummy_receiver);

    HttpChatCompletionRepository::stream_sse_response_internal(
        provider_name,
        response,
        dummy_sender,
        cancel,
        |payload| {
            if payload == b"[DONE]" {
                return Ok(());
            }
            let event = parse_sse_event(payload, OPERATION_GENERATE_STREAM_HTTP)?;
            state.handle_event(&sender, &event)
        },
    )
    .await?;

    let was_cancelled = *cancelled.borrow();
    state.ensure_completed(was_cancelled)
}

fn upstream_payload(payload: &Value) -> Result<Value, DomainError> {
    let mut object = payload.as_object().cloned().ok_or_else(|| {
        DomainError::InvalidData("OpenAI Responses payload must be an object".to_string())
    })?;
    object.remove(CHAT_COMPLETION_PROVIDER_STATE_FIELD);
    Ok(Value::Object(object))
}

fn provider_session_id(payload: &Value) -> Result<Option<String>, DomainError> {
    let Some(provider_state) = payload.get(CHAT_COMPLETION_PROVIDER_STATE_FIELD) else {
        return Ok(None);
    };
    let session_id = provider_state
        .get("sessionId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            DomainError::InvalidData(
                "OpenAI Responses provider state is missing sessionId".to_string(),
            )
        })?;
    Ok(Some(session_id.to_string()))
}

fn response_from_ws_payload(payload: &[u8], operation: &str) -> Result<Option<Value>, DomainError> {
    let event = parse_ws_event(payload, operation)?;
    terminal_response_from_event(&event).map(|response| response.cloned())
}

fn terminal_response_from_event(event: &Value) -> Result<Option<&Value>, DomainError> {
    let event_type = event
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();

    match event_type {
        "response.completed" | "response.done" => {
            let response = event.get("response").ok_or_else(|| {
                DomainError::InternalError(
                    "OpenAI Responses completion event is missing response".to_string(),
                )
            })?;
            validate_terminal_response(response)?;
            Ok(Some(response))
        }
        "response.incomplete" => Err(response_incomplete_error(
            event.get("response").unwrap_or(event),
        )),
        "response.failed" | "error" => Err(response_failure_error(
            event.get("response").unwrap_or(event),
        )),
        _ => Ok(None),
    }
}

fn validate_terminal_response(response: &Value) -> Result<(), DomainError> {
    match response.get("status").and_then(Value::as_str) {
        None | Some("completed") => Ok(()),
        Some("incomplete") => Err(response_incomplete_error(response)),
        Some("failed") => Err(response_failure_error(response)),
        Some(status) => Err(DomainError::InternalError(format!(
            "OpenAI Responses response did not complete (status: {status})"
        ))),
    }
}

fn response_incomplete_error(response: &Value) -> DomainError {
    let reason = response
        .pointer("/incomplete_details/reason")
        .and_then(Value::as_str)
        .unwrap_or("unspecified reason");

    DomainError::InternalError(format!("OpenAI Responses response incomplete: {reason}"))
}

fn response_failure_error(response: &Value) -> DomainError {
    let message = response
        .get("error")
        .and_then(|error| error.get("message"))
        .or_else(|| response.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("OpenAI Responses response failed");

    DomainError::InternalError(message.to_string())
}

fn parse_ws_event(payload: &[u8], operation: &str) -> Result<Value, DomainError> {
    serde_json::from_slice(payload).map_err(|error| {
        log_upstream_body_parse_failure(
            "OpenAI Responses",
            operation,
            StatusCode::SWITCHING_PROTOCOLS,
            "application/json",
            payload,
            &error,
        );
        DomainError::transient(format!(
            "model.upstream_invalid_response: OpenAI Responses WebSocket event is not valid JSON ({operation}): {error}"
        ))
    })
}

fn parse_sse_event(payload: &[u8], operation: &str) -> Result<Value, DomainError> {
    serde_json::from_slice(payload).map_err(|error| {
        log_upstream_body_parse_failure(
            "OpenAI Responses",
            operation,
            StatusCode::OK,
            "text/event-stream",
            payload,
            &error,
        );
        DomainError::InternalError(format!(
            "model.upstream_invalid_response: OpenAI Responses stream event is not valid JSON ({operation}): {error}"
        ))
    })
}

#[cfg(test)]
mod tests;
