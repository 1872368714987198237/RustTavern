use std::collections::HashMap;

use reqwest::Client;
use reqwest::header::AUTHORIZATION;
use tokio::sync::mpsc;

use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_completion_repository::ChatCompletionApiConfig;

use super::HttpChatCompletionRepository;

#[test]
fn apply_extra_headers_with_filter_skips_matching_headers() {
    let mut headers = HashMap::new();
    headers.insert("anthropic-beta".to_string(), "prompt-caching".to_string());
    headers.insert("x-custom".to_string(), "value".to_string());

    let request = Client::new().get("https://example.com");
    let request = HttpChatCompletionRepository::apply_extra_headers_with_filter(
        request,
        &headers,
        |key, _| key.eq_ignore_ascii_case("anthropic-beta"),
    );
    let request = request.build().expect("request should build");

    assert!(request.headers().get("anthropic-beta").is_none());
    assert_eq!(
        request
            .headers()
            .get("x-custom")
            .and_then(|value| value.to_str().ok()),
        Some("value")
    );
}

#[test]
fn apply_extra_headers_skips_empty_keys_and_values() {
    let mut headers = HashMap::new();
    headers.insert("x-empty-value".to_string(), "   ".to_string());
    headers.insert("   ".to_string(), "value".to_string());
    headers.insert("x-valid".to_string(), "ok".to_string());

    let request = Client::new().get("https://example.com");
    let request = HttpChatCompletionRepository::apply_extra_headers(request, &headers);
    let request = request.build().expect("request should build");

    assert!(request.headers().get("x-empty-value").is_none());
    assert!(request.headers().get("   ").is_none());
    assert_eq!(
        request
            .headers()
            .get("x-valid")
            .and_then(|value| value.to_str().ok()),
        Some("ok")
    );
}

#[test]
fn apply_openai_auth_prefers_explicit_authorization_header() {
    let config = ChatCompletionApiConfig {
        model_list_transport: tt_ports::repositories::chat_completion_repository::ModelListTransport::OpenAi,
        base_url: "https://example.com/v1".to_string(),
        api_key: "saved-secret".to_string(),
        authorization_header: Some("Bearer override".to_string()),
        extra_headers: HashMap::new(),
        additional_headers: HashMap::new(),
        anthropic_beta_header_mode:
            tt_ports::repositories::chat_completion_repository::AnthropicBetaHeaderMode::None,
    };

    let request = Client::new().get("https://example.com");
    let request = HttpChatCompletionRepository::apply_openai_auth(request, &config);
    let request = request.build().expect("request should build");

    let values = request
        .headers()
        .get_all(AUTHORIZATION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect::<Vec<_>>();

    assert_eq!(values, vec!["Bearer override"]);
}

#[test]
fn additional_headers_replace_existing_header_values() {
    let config = ChatCompletionApiConfig {
        model_list_transport: tt_ports::repositories::chat_completion_repository::ModelListTransport::OpenAi,
        base_url: "https://example.com/v1".to_string(),
        api_key: "saved-secret".to_string(),
        authorization_header: None,
        extra_headers: HashMap::new(),
        additional_headers: HashMap::from([(
            "Authorization".to_string(),
            "Bearer final".to_string(),
        )]),
        anthropic_beta_header_mode:
            tt_ports::repositories::chat_completion_repository::AnthropicBetaHeaderMode::None,
    };

    let request = Client::new().get("https://example.com");
    let request = HttpChatCompletionRepository::apply_openai_auth(request, &config);
    let request = HttpChatCompletionRepository::apply_additional_headers(request, &config);
    let request = request.build().expect("request should build");

    let values = request
        .headers()
        .get_all(AUTHORIZATION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect::<Vec<_>>();

    assert_eq!(values, vec!["Bearer final"]);
}

#[test]
fn error_status_classification_marks_retryable_provider_failures() {
    let rate_limited = HttpChatCompletionRepository::map_error_status(
        "OpenAI",
        reqwest::StatusCode::TOO_MANY_REQUESTS,
        r#"{"error":{"message":"slow down"}}"#,
        "Generation request failed",
    );
    assert!(matches!(rate_limited, DomainError::RateLimited { .. }));

    let gateway_timeout = HttpChatCompletionRepository::map_error_status(
        "OpenAI",
        reqwest::StatusCode::BAD_GATEWAY,
        "upstream unavailable",
        "Generation request failed",
    );
    assert!(matches!(gateway_timeout, DomainError::Transient(_)));

    let bad_request = HttpChatCompletionRepository::map_error_status(
        "OpenAI",
        reqwest::StatusCode::BAD_REQUEST,
        r#"{"error":{"message":"bad payload"}}"#,
        "Generation request failed",
    );
    assert!(matches!(bad_request, DomainError::InvalidData(_)));
}

#[test]
fn forward_sse_events_extracts_data_payloads() {
    let (sender, mut receiver) = mpsc::unbounded_channel::<String>();
    let mut buffer =
        b"event: message\r\ndata: {\"chunk\":1}\n\n: ping\ndata: [DONE]\n\n".to_vec();

    fn noop(_: &[u8]) -> Result<(), DomainError> {
        Ok(())
    }
    let mut hook = noop;
    let mut accumulator = super::sse::SseEventAccumulator::default();
    let result = HttpChatCompletionRepository::forward_sse_events(
        &mut buffer,
        &mut accumulator,
        &sender,
        &mut hook,
    );
    assert!(result.is_ok());

    assert_eq!(receiver.try_recv().ok(), Some("{\"chunk\":1}".to_string()));
    assert_eq!(receiver.try_recv().ok(), Some("[DONE]".to_string()));
    assert!(receiver.try_recv().is_err());
    assert!(buffer.is_empty());
}

#[test]
fn forward_sse_events_keeps_partial_line_in_buffer() {
    let (sender, mut receiver) = mpsc::unbounded_channel::<String>();
    let mut buffer = b"data: {\"chunk\":1}".to_vec();

    fn noop(_: &[u8]) -> Result<(), DomainError> {
        Ok(())
    }
    let mut hook = noop;
    let mut accumulator = super::sse::SseEventAccumulator::default();
    let result = HttpChatCompletionRepository::forward_sse_events(
        &mut buffer,
        &mut accumulator,
        &sender,
        &mut hook,
    );
    assert!(result.is_ok());
    assert_eq!(receiver.try_recv().ok(), None);
    assert_eq!(buffer, b"data: {\"chunk\":1}".to_vec());
}

#[test]
fn forward_sse_events_combines_multiline_data_fields() {
    let (sender, mut receiver) = mpsc::unbounded_channel::<String>();
    let mut buffer = b"data: first\ndata: second\n\n".to_vec();

    fn noop(_: &[u8]) -> Result<(), DomainError> {
        Ok(())
    }
    let mut hook = noop;
    let mut accumulator = super::sse::SseEventAccumulator::default();
    HttpChatCompletionRepository::forward_sse_events(
        &mut buffer,
        &mut accumulator,
        &sender,
        &mut hook,
    )
    .unwrap();

    assert_eq!(receiver.try_recv().ok(), Some("first\nsecond".to_string()));
    assert!(receiver.try_recv().is_err());
    assert!(buffer.is_empty());
}

#[test]
fn forward_sse_events_can_flush_pending_event_at_end_of_stream() {
    let (sender, mut receiver) = mpsc::unbounded_channel::<String>();
    let mut buffer = b"data: tail\n".to_vec();

    fn noop(_: &[u8]) -> Result<(), DomainError> {
        Ok(())
    }
    let mut hook = noop;
    let mut accumulator = super::sse::SseEventAccumulator::default();
    HttpChatCompletionRepository::forward_sse_events(
        &mut buffer,
        &mut accumulator,
        &sender,
        &mut hook,
    )
    .unwrap();

    // No blank line yet, so no event dispatched.
    assert!(receiver.try_recv().is_err());

    accumulator.finish(&sender, &mut hook).unwrap();

    assert_eq!(receiver.try_recv().ok(), Some("tail".to_string()));
    assert!(receiver.try_recv().is_err());
}
