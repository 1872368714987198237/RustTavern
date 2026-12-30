use serde_json::{Value, json};

use super::build;

#[test]
fn openai_responses_payload_maps_system_and_tool_turns_to_typed_items() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5",
        "messages": [
            { "role": "system", "content": "sys" },
            { "role": "user", "content": "hi" },
            {
                "role": "assistant",
                "content": "",
                "tool_calls": [{
                    "id": "call_123",
                    "type": "function",
                    "function": {
                        "name": "get_weather",
                        "arguments": "{\"city\":\"Paris\"}"
                    }
                }]
            },
            { "role": "tool", "tool_call_id": "call_123", "content": "ok" }
        ],
        "include": ["file_search_call.results"],
        "stream": true,
        "custom_url": "https://example.com/v1"
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (endpoint, upstream) = build(payload).expect("build should succeed");
    assert_eq!(endpoint, "/responses");

    let request = upstream.as_object().expect("request must be object");
    assert_eq!(request.get("model").and_then(|v| v.as_str()), Some("gpt-5"));

    let input = request
        .get("input")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    assert_eq!(input[0]["role"], "developer");
    assert_eq!(input[0]["content"], "sys");
    assert_eq!(input[1]["content"], "hi");
    assert_eq!(input[2]["type"], "function_call");
    assert_eq!(input[2]["call_id"], "call_123");
    assert_eq!(input[2]["name"], "get_weather");
    assert_eq!(input[3]["type"], "function_call_output");
    assert_eq!(input[3]["call_id"], "call_123");
    assert_eq!(input[3]["output"], "ok");

    let include = request
        .get("include")
        .and_then(Value::as_array)
        .expect("include should exist");
    assert!(
        include
            .iter()
            .any(|value| value == "file_search_call.results")
    );
    assert!(
        include
            .iter()
            .any(|value| value == "reasoning.encrypted_content")
    );
}

#[test]
fn openai_responses_payload_converts_openai_image_url_blocks() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5.5",
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": "describe" },
                {
                    "type": "image_url",
                    "image_url": {
                        "url": "data:image/png;base64,AAAA",
                        "detail": "high"
                    }
                }
            ]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");

    assert_eq!(
        upstream["input"],
        json!([{
            "role": "user",
            "content": [
                { "type": "input_text", "text": "describe" },
                {
                    "type": "input_image",
                    "image_url": "data:image/png;base64,AAAA",
                    "detail": "high"
                }
            ]
        }])
    );
}

#[test]
fn openai_responses_payload_preserves_text_around_image() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5.5",
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": "before" },
                {
                    "type": "image_url",
                    "image_url": { "url": "data:image/png;base64,AAAA" }
                },
                { "type": "text", "text": "after" }
            ]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");

    assert_eq!(
        upstream["input"],
        json!([{
            "role": "user",
            "content": [
                { "type": "input_text", "text": "before" },
                {
                    "type": "input_image",
                    "image_url": "data:image/png;base64,AAAA"
                },
                { "type": "input_text", "text": "after" }
            ]
        }])
    );
}

#[test]
fn openai_responses_payload_preserves_remote_image_url_and_detail() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5.5",
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": "look" },
                {
                    "type": "image_url",
                    "image_url": {
                        "url": "https://example.com/cat.png",
                        "detail": "original"
                    }
                }
            ]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");
    let content = upstream
        .pointer("/input/0/content")
        .and_then(Value::as_array)
        .expect("content should be an array");

    assert_eq!(content[1]["type"], "input_image");
    assert_eq!(content[1]["image_url"], "https://example.com/cat.png");
    assert_eq!(content[1]["detail"], "original");
}

#[test]
fn openai_responses_payload_accepts_native_input_image_file_id() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5.5",
        "messages": [{
            "role": "user",
            "content": [
                { "type": "input_text", "text": "describe" },
                {
                    "type": "input_image",
                    "file_id": "file_123",
                    "detail": "low"
                }
            ]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");

    assert_eq!(
        upstream["input"],
        json!([{
            "role": "user",
            "content": [
                { "type": "input_text", "text": "describe" },
                {
                    "type": "input_image",
                    "file_id": "file_123",
                    "detail": "low"
                }
            ]
        }])
    );
}

#[test]
fn openai_responses_payload_rejects_image_url_without_url() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5.5",
        "messages": [{
            "role": "user",
            "content": [{
                "type": "image_url",
                "image_url": { "detail": "high" }
            }]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let error = build(payload).expect_err("missing image url should fail");
    assert!(error.to_string().contains("missing url"));
}

#[test]
fn openai_responses_payload_rejects_audio_video_content_parts() {
    let audio_payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5.5",
        "messages": [{
            "role": "user",
            "content": [{
                "type": "audio_url",
                "audio_url": { "url": "data:audio/mpeg;base64,AAAA" }
            }]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let audio_error = build(audio_payload).expect_err("audio should fail");
    assert!(audio_error.to_string().contains("audio or video"));

    let video_payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5.5",
        "messages": [{
            "role": "user",
            "content": [{
                "type": "video_url",
                "video_url": { "url": "data:video/mp4;base64,AAAA" }
            }]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let video_error = build(video_payload).expect_err("video should fail");
    assert!(video_error.to_string().contains("audio or video"));
}

#[test]
fn openai_responses_payload_rejects_image_content_outside_user_messages() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5.5",
        "messages": [{
            "role": "system",
            "content": [{
                "type": "image_url",
                "image_url": { "url": "data:image/png;base64,AAAA" }
            }]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let error = build(payload).expect_err("system image should fail");
    assert!(
        error
            .to_string()
            .contains("only supported on user messages")
    );
}

#[test]
fn openai_responses_payload_orders_pre56_extremes() {
    for (requested, expected) in [("xhigh", "high"), ("max", "xhigh")] {
        let payload = json!({
            "chat_completion_source": "custom",
            "custom_api_format": "openai_responses",
            "model": "gpt-5.2",
            "messages": [{ "role": "user", "content": "hi" }],
            "reasoning_effort": requested
        })
        .as_object()
        .cloned()
        .expect("payload must be object");
        let (_endpoint, upstream) = build(payload).expect("build should succeed");
        assert_eq!(
            upstream
                .pointer("/reasoning/effort")
                .and_then(Value::as_str),
            Some(expected)
        );
    }
}

#[test]
fn openai_responses_payload_uses_gpt56_extremes_and_text_verbosity() {
    for (requested, expected) in [("min", "none"), ("xhigh", "xhigh"), ("max", "max")] {
        let payload = json!({
            "chat_completion_source": "custom",
            "custom_api_format": "openai_responses",
            "model": "gpt-5.6-terra",
            "messages": [{ "role": "user", "content": "hi" }],
            "reasoning_effort": requested,
            "verbosity": "high"
        })
        .as_object()
        .cloned()
        .expect("payload must be object");

        let (_endpoint, upstream) = build(payload).expect("build should succeed");
        assert_eq!(
            upstream
                .pointer("/reasoning/effort")
                .and_then(Value::as_str),
            Some(expected)
        );
        assert_eq!(
            upstream.pointer("/text/verbosity").and_then(Value::as_str),
            Some("high")
        );
        assert!(upstream.get("verbosity").is_none());
    }
}

#[test]
fn openai_responses_payload_lifts_function_tools() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5",
        "messages": [{ "role": "user", "content": "hi" }],
        "tools": [{
            "type": "function",
            "function": {
                "name": "get_weather",
                "description": "desc",
                "parameters": { "type": "object", "properties": {} }
            }
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");
    let request = upstream.as_object().expect("request must be object");
    let tools = request.get("tools").and_then(|v| v.as_array()).unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["type"], "function");
    assert_eq!(tools[0]["name"], "get_weather");
    assert_eq!(tools[0]["strict"], false);
}

#[test]
fn openai_responses_maps_specific_tool_choice_to_native_shape() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5",
        "messages": [{ "role": "user", "content": "hi" }],
        "tools": [{
            "type": "function",
            "function": {
                "name": "get_weather",
                "parameters": { "type": "object" }
            }
        }],
        "tool_choice": {
            "type": "function",
            "function": { "name": "get_weather" }
        }
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_, upstream) = build(payload).expect("build should succeed");
    assert_eq!(
        upstream.get("tool_choice"),
        Some(&json!({ "type": "function", "name": "get_weather" }))
    );
}

#[test]
fn openai_responses_payload_replays_native_output_items() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5",
        "messages": [
            { "role": "user", "content": "hi" },
            {
                "role": "assistant",
                "content": "",
                "native": {
                    "openai_responses": {
                        "responseId": "resp_1",
                        "output": [{
                            "id": "fc_1",
                            "type": "function_call",
                            "call_id": "call_1",
                            "name": "workspace_write_file",
                            "arguments": "{\"path\":\"output/main.md\",\"content\":\"hi\"}"
                        }]
                    }
                }
            },
            { "role": "tool", "tool_call_id": "call_1", "content": "ok" }
        ]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");
    let input = upstream
        .get("input")
        .and_then(Value::as_array)
        .expect("input should exist");

    assert_eq!(input[1]["type"], "function_call");
    assert_eq!(input[1]["call_id"], "call_1");
    assert_eq!(input[2]["type"], "function_call_output");
    assert_eq!(input[2]["call_id"], "call_1");
}

#[test]
fn openai_responses_payload_keeps_non_trailing_tool_outputs_typed() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5",
        "messages": [
            { "role": "user", "content": "start" },
            {
                "role": "assistant",
                "content": "",
                "native": {
                    "openai_responses": {
                        "responseId": "resp_1",
                        "output": [{
                            "id": "fc_1",
                            "type": "function_call",
                            "call_id": "call_1",
                            "name": "workspace_write_file",
                            "arguments": "{\"path\":\"output/main.md\",\"content\":\"draft\"}"
                        }]
                    }
                }
            },
            { "role": "tool", "tool_call_id": "call_1", "content": "wrote draft" },
            {
                "role": "assistant",
                "content": "checking",
                "native": {
                    "openai_responses": {
                        "responseId": "resp_2",
                        "output": [{
                            "id": "fc_2",
                            "type": "function_call",
                            "call_id": "call_2",
                            "name": "workspace_read_file",
                            "arguments": "{\"path\":\"output/main.md\"}"
                        }]
                    }
                }
            },
            { "role": "tool", "tool_call_id": "call_2", "content": "draft" }
        ]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");
    let input = upstream
        .get("input")
        .and_then(Value::as_array)
        .expect("input should exist");

    assert_eq!(input[2]["type"], "function_call_output");
    assert_eq!(input[2]["call_id"], "call_1");
    assert_eq!(input[4]["type"], "function_call_output");
    assert_eq!(input[4]["call_id"], "call_2");
}

#[test]
fn openai_responses_payload_leaves_additional_include_to_service_layer() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5",
        "messages": [{ "role": "user", "content": "hi" }],
        "custom_include_body": "{\"include\":[\"file_search_call.results\"]}"
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");
    let include = upstream
        .get("include")
        .and_then(Value::as_array)
        .expect("include should exist");

    assert!(
        include
            .iter()
            .any(|value| value == "reasoning.encrypted_content")
    );
    assert!(
        !include
            .iter()
            .any(|value| value == "file_search_call.results")
    );
}

#[test]
fn openai_responses_payload_rejects_orphan_tool_output() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5",
        "messages": [
            { "role": "user", "content": "hi" },
            { "role": "tool", "tool_call_id": "call_1", "content": "orphan" }
        ]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let error = build(payload).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("without preceding function_call")
    );
}

#[test]
fn openai_responses_payload_allows_incremental_tool_output_after_previous_response() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "openai_responses",
        "model": "gpt-5",
        "previous_response_id": "resp_123",
        "messages": [
            { "role": "tool", "tool_call_id": "call_123", "content": "ok" }
        ],
        "custom_url": "https://example.com/v1"
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_, upstream) = build(payload).expect("build should succeed");
    assert_eq!(upstream["previous_response_id"], json!("resp_123"));
    assert_eq!(
        upstream["input"],
        json!([{
            "type": "function_call_output",
            "call_id": "call_123",
            "output": "ok"
        }])
    );
}
