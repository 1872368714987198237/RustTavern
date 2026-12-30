use std::collections::HashMap;

use serde_json::json;

use reqwest::Client;

use super::*;
use tt_ports::repositories::chat_completion_repository::AnthropicBetaHeaderMode;

#[test]
fn responses_ws_url_maps_http_schemes() {
    assert_eq!(
        responses_ws_url("https://api.openai.com/v1", "/responses").unwrap(),
        "wss://api.openai.com/v1/responses"
    );
    assert_eq!(
        responses_ws_url("http://localhost:8080/v1", "/responses").unwrap(),
        "ws://localhost:8080/v1/responses"
    );
}

#[test]
fn responses_ws_upgrade_url_maps_ws_schemes_back_to_http() {
    assert_eq!(
        responses_ws_upgrade_url("wss://api.openai.com/v1", "/responses").unwrap(),
        "https://api.openai.com/v1/responses"
    );
    assert_eq!(
        responses_ws_upgrade_url("ws://localhost:8080/v1", "/responses").unwrap(),
        "http://localhost:8080/v1/responses"
    );
}

#[test]
fn response_create_event_removes_http_only_fields() {
    let mut payload = json!({
        "model": "gpt-test",
        "input": [],
        "stream": true,
        "background": false,
        "include": ["reasoning.encrypted_content"]
    });
    payload.as_object_mut().unwrap().insert(
        CHAT_COMPLETION_PROVIDER_STATE_FIELD.to_string(),
        json!({ "sessionId": "run_1" }),
    );
    let event = response_create_event(&payload).unwrap();

    assert_eq!(event["type"], json!("response.create"));
    assert!(event.get("stream").is_none());
    assert!(event.get("background").is_none());
    assert!(event.get(CHAT_COMPLETION_PROVIDER_STATE_FIELD).is_none());
    assert_eq!(event["model"], json!("gpt-test"));
    assert_eq!(event["input"], json!([]));
}

#[test]
fn websocket_request_prefers_explicit_authorization_header() {
    let config = ChatCompletionApiConfig {
        model_list_transport: tt_ports::repositories::chat_completion_repository::ModelListTransport::OpenAi,
        base_url: "https://api.openai.com/v1".to_string(),
        api_key: "secret".to_string(),
        authorization_header: Some("Bearer override".to_string()),
        extra_headers: HashMap::new(),
        additional_headers: HashMap::new(),
        anthropic_beta_header_mode: AnthropicBetaHeaderMode::None,
    };

    let client = Client::new();
    let request = build_ws_upgrade_request(&client, &config, "/responses", "test-key").unwrap();

    assert_eq!(
        request
            .headers()
            .get("authorization")
            .and_then(|value| value.to_str().ok()),
        Some("Bearer override")
    );
    assert_eq!(
        request
            .headers()
            .get("sec-websocket-key")
            .and_then(|value| value.to_str().ok()),
        Some("test-key")
    );
}

#[test]
fn ws_connection_key_includes_transport_revision() {
    let config = ChatCompletionApiConfig {
        model_list_transport: tt_ports::repositories::chat_completion_repository::ModelListTransport::OpenAi,
        base_url: "https://api.openai.com/v1".to_string(),
        api_key: "secret".to_string(),
        authorization_header: None,
        extra_headers: HashMap::new(),
        additional_headers: HashMap::new(),
        anthropic_beta_header_mode: AnthropicBetaHeaderMode::None,
    };

    let first = ws_connection_key(&config, "/responses", 1).unwrap();
    let second = ws_connection_key(&config, "/responses", 2).unwrap();

    assert_ne!(first, second);
    assert!(first.contains("\n1\nBearer secret\n"));
    assert!(second.contains("\n2\nBearer secret\n"));
}

#[test]
fn non_completed_responses_fail() {
    let incomplete = json!({
        "status": "incomplete",
        "incomplete_details": { "reason": "max_output_tokens" }
    });
    let error = validate_terminal_response(&incomplete).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Internal error: OpenAI Responses response incomplete: max_output_tokens"
    );

    let failed = json!({
        "status": "failed",
        "error": { "message": "provider rejected the response" }
    });
    assert_eq!(
        validate_terminal_response(&failed).unwrap_err().to_string(),
        "Internal error: provider rejected the response"
    );
}

#[test]
fn responses_stream_emits_each_completed_tool_call_once() {
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let mut state = ResponsesStreamState::new("gpt-5.6".to_string());

    state
        .handle_event(
            &sender,
            &json!({
                "type": "response.created",
                "response": { "id": "resp_1" }
            }),
        )
        .unwrap();
    state
        .handle_event(
            &sender,
            &json!({
                "type": "response.output_item.done",
                "output_index": 0,
                "item": {
                    "type": "function_call",
                    "call_id": "call_weather",
                    "name": "weather",
                    "arguments": "{\"city\":\"Paris\"}"
                }
            }),
        )
        .unwrap();
    state
        .handle_event(
            &sender,
            &json!({
                "type": "response.completed",
                "response": { "id": "resp_1", "status": "completed" }
            }),
        )
        .unwrap();

    let mut tool_calls = Vec::new();
    let mut saw_done = false;
    while let Ok(payload) = receiver.try_recv() {
        if payload == "[DONE]" {
            saw_done = true;
            continue;
        }
        let chunk: Value = serde_json::from_str(&payload).unwrap();
        if let Some(tool_call) = chunk.pointer("/choices/0/delta/tool_calls/0") {
            tool_calls.push(tool_call.clone());
        }
    }

    assert_eq!(tool_calls.len(), 1);
    assert_eq!(tool_calls[0]["id"], json!("call_weather"));
    assert_eq!(tool_calls[0]["function"]["name"], json!("weather"));
    assert_eq!(
        tool_calls[0]["function"]["arguments"],
        json!("{\"city\":\"Paris\"}")
    );
    assert!(saw_done);
    state.ensure_completed(false).unwrap();
}

#[test]
fn responses_stream_preserves_refusal_text() {
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let mut state = ResponsesStreamState::new("gpt-5.6".to_string());

    state
        .handle_event(
            &sender,
            &json!({ "type": "response.refusal.delta", "delta": "Cannot comply." }),
        )
        .unwrap();

    let mut content = None;
    while let Ok(payload) = receiver.try_recv() {
        let chunk: Value = serde_json::from_str(&payload).unwrap();
        content = content.or_else(|| {
            chunk
                .pointer("/choices/0/delta/content")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    }
    assert_eq!(content.as_deref(), Some("Cannot comply."));
}

#[test]
fn responses_stream_requires_a_terminal_event_unless_cancelled() {
    let state = ResponsesStreamState::new("gpt-5.6".to_string());

    assert!(state.ensure_completed(false).is_err());
    state.ensure_completed(true).unwrap();
}
