use reqwest::header::{HeaderName, HeaderValue};
use reqwest::{Client, StatusCode};
use serde_json::Value;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;

use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_completion_repository::{
    CHAT_COMPLETION_PROVIDER_STATE_FIELD, ChatCompletionApiConfig,
};

use super::HttpChatCompletionRepository;

pub(super) type ResponsesWsStream = tokio_tungstenite::WebSocketStream<reqwest::Upgraded>;

pub(super) async fn connect_responses_ws(
    client: Client,
    config: &ChatCompletionApiConfig,
    endpoint_path: &str,
) -> Result<ResponsesWsStream, DomainError> {
    let key = generate_key();
    let request = build_ws_upgrade_request(&client, config, endpoint_path, &key)?;
    let response = client.execute(request).await.map_err(|error| {
        DomainError::transient(format!(
            "OpenAI Responses WebSocket upgrade request failed: {error}"
        ))
    })?;

    if response.status() != StatusCode::SWITCHING_PROTOCOLS {
        return Err(HttpChatCompletionRepository::map_error_response(
            "OpenAI Responses WebSocket",
            response,
            "OpenAI Responses WebSocket upgrade failed",
        )
        .await);
    }
    verify_ws_upgrade_response(&response, &key)?;

    let upgraded = response.upgrade().await.map_err(|error| {
        DomainError::transient(format!(
            "OpenAI Responses WebSocket upgrade failed: {error}"
        ))
    })?;
    Ok(tokio_tungstenite::WebSocketStream::from_raw_socket(upgraded, Role::Client, None).await)
}

pub(super) fn build_ws_upgrade_request(
    client: &Client,
    config: &ChatCompletionApiConfig,
    endpoint_path: &str,
    key: &str,
) -> Result<reqwest::Request, DomainError> {
    let url = responses_ws_upgrade_url(&config.base_url, endpoint_path)?;
    let request = client.get(url);
    let request = HttpChatCompletionRepository::apply_openai_auth(request, config);
    let request = HttpChatCompletionRepository::apply_extra_headers(request, &config.extra_headers);
    let request = HttpChatCompletionRepository::apply_additional_headers(request, config);
    let mut request = request.build().map_err(|error| {
        DomainError::InvalidData(format!(
            "Invalid OpenAI Responses WebSocket upgrade request: {error}"
        ))
    })?;

    let key = HeaderValue::from_str(key).map_err(|error| {
        DomainError::InvalidData(format!(
            "Invalid OpenAI Responses WebSocket key header: {error}"
        ))
    })?;
    let headers = request.headers_mut();
    headers.insert(
        HeaderName::from_static("connection"),
        HeaderValue::from_static("Upgrade"),
    );
    headers.insert(
        HeaderName::from_static("upgrade"),
        HeaderValue::from_static("websocket"),
    );
    headers.insert(
        HeaderName::from_static("sec-websocket-version"),
        HeaderValue::from_static("13"),
    );
    headers.insert(HeaderName::from_static("sec-websocket-key"), key);

    Ok(request)
}

fn verify_ws_upgrade_response(response: &reqwest::Response, key: &str) -> Result<(), DomainError> {
    let expected = derive_accept_key(key.as_bytes());
    let accept = response
        .headers()
        .get(HeaderName::from_static("sec-websocket-accept"))
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .ok_or_else(|| {
            DomainError::InternalError(
                "OpenAI Responses WebSocket upgrade missing Sec-WebSocket-Accept".to_string(),
            )
        })?;

    if accept != expected {
        return Err(DomainError::InternalError(
            "OpenAI Responses WebSocket upgrade returned invalid Sec-WebSocket-Accept".to_string(),
        ));
    }

    Ok(())
}

pub(super) fn ws_connection_key(
    config: &ChatCompletionApiConfig,
    endpoint_path: &str,
    transport_revision: u64,
) -> Result<String, DomainError> {
    let mut headers = config
        .extra_headers
        .iter()
        .chain(config.additional_headers.iter())
        .map(|(key, value)| format!("{}={}", key.trim().to_ascii_lowercase(), value.trim()))
        .collect::<Vec<_>>();
    headers.sort_unstable();

    Ok(format!(
        "{}\n{}\n{}\n{}",
        responses_ws_url(&config.base_url, endpoint_path)?,
        transport_revision,
        websocket_authorization_header(config).unwrap_or_default(),
        headers.join("\n")
    ))
}

fn websocket_authorization_header(config: &ChatCompletionApiConfig) -> Option<String> {
    config
        .authorization_header
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            let api_key = config.api_key.trim();
            (!api_key.is_empty()).then(|| format!("Bearer {api_key}"))
        })
}

pub(super) fn responses_ws_upgrade_url(base_url: &str, endpoint_path: &str) -> Result<String, DomainError> {
    let http_url = HttpChatCompletionRepository::build_url(base_url, endpoint_path);
    let mut url = url::Url::parse(&http_url).map_err(|error| {
        DomainError::InvalidData(format!(
            "Invalid OpenAI Responses WebSocket URL {http_url}: {error}"
        ))
    })?;
    let scheme = match url.scheme() {
        "https" | "http" => return Ok(url.to_string()),
        "wss" => "https",
        "ws" => "http",
        other => {
            return Err(DomainError::InvalidData(format!(
                "OpenAI Responses WebSocket URL must use http, https, ws, or wss scheme: {other}"
            )));
        }
    };
    url.set_scheme(scheme).map_err(|_| {
        DomainError::InvalidData(format!("Invalid OpenAI Responses WebSocket URL {http_url}"))
    })?;
    Ok(url.to_string())
}

pub(super) fn responses_ws_url(base_url: &str, endpoint_path: &str) -> Result<String, DomainError> {
    let http_url = HttpChatCompletionRepository::build_url(base_url, endpoint_path);
    let mut url = url::Url::parse(&http_url).map_err(|error| {
        DomainError::InvalidData(format!(
            "Invalid OpenAI Responses WebSocket URL {http_url}: {error}"
        ))
    })?;
    let scheme = match url.scheme() {
        "https" => "wss",
        "http" => "ws",
        "ws" | "wss" => return Ok(url.to_string()),
        other => {
            return Err(DomainError::InvalidData(format!(
                "OpenAI Responses WebSocket URL must use http, https, ws, or wss scheme: {other}"
            )));
        }
    };
    url.set_scheme(scheme).map_err(|_| {
        DomainError::InvalidData(format!("Invalid OpenAI Responses WebSocket URL {http_url}"))
    })?;
    Ok(url.to_string())
}

pub(super) fn response_create_event(payload: &Value) -> Result<Value, DomainError> {
    let mut event = websocket_response_payload(payload)?;
    event.insert(
        "type".to_string(),
        Value::String("response.create".to_string()),
    );
    Ok(Value::Object(event))
}

fn websocket_response_payload(
    payload: &Value,
) -> Result<serde_json::Map<String, Value>, DomainError> {
    let object = payload.as_object().ok_or_else(|| {
        DomainError::InvalidData("OpenAI Responses payload must be an object".to_string())
    })?;
    let mut response = object.clone();
    response.remove("stream");
    response.remove("background");
    response.remove(CHAT_COMPLETION_PROVIDER_STATE_FIELD);
    Ok(response)
}

