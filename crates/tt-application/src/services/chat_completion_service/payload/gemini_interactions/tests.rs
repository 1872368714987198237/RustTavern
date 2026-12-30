use serde_json::Value;
use serde_json::json;

use super::build;

fn build_with_messages(messages: Value) -> Value {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "gemini_interactions",
        "model": "gemini-3-flash-preview",
        "messages": messages,
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (endpoint, upstream) = build(payload).expect("build should succeed");
    assert_eq!(endpoint, "/interactions");
    upstream
}

#[test]
fn gemini_interactions_builds_canonical_steps() {
    let payload = json!({
        "model": "gemini-3-flash-preview",
        "messages": [
            { "role": "system", "content": "System rule" },
            { "role": "developer", "content": "Developer rule" },
            { "role": "user", "content": "What is the weather in Paris?" },
            {
                "role": "assistant",
                "content": "Checking",
                "tool_calls": [{
                    "id": "call_1",
                    "type": "function",
                    "function": {
                        "name": "get_weather",
                        "arguments": "{\"location\":\"Paris\"}"
                    },
                    "signature": "sig_1"
                }]
            },
            {
                "role": "tool",
                "tool_call_id": "call_1",
                "name": "wrong_projection_name",
                "content": "Sunny"
            }
        ],
        "tools": [
            {
                "type": "function",
                "function": {
                    "name": "get_weather",
                    "description": "Gets the weather",
                    "parameters": { "type": "object" }
                }
            },
            {
                "type": "google_search",
                "filters": { "safe_search": true }
            }
        ],
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (endpoint, upstream) = build(payload).expect("build should succeed");
    assert_eq!(endpoint, "/interactions");

    let upstream = upstream.as_object().expect("upstream must be object");
    assert_eq!(
        upstream["system_instruction"],
        "System rule\n\nDeveloper rule"
    );
    assert_eq!(upstream["tools"][1]["type"], "google_search");

    let input = upstream
        .get("input")
        .and_then(|v| v.as_array())
        .expect("input must be array");
    assert_eq!(input.len(), 4);
    assert_eq!(
        input[0],
        json!({
            "type": "user_input",
            "content": [{
                "type": "text",
                "text": "What is the weather in Paris?"
            }]
        })
    );
    assert_eq!(
        input[1],
        json!({
            "type": "model_output",
            "content": [{ "type": "text", "text": "Checking" }]
        })
    );
    assert_eq!(
        input[2],
        json!({
            "type": "function_call",
            "id": "call_1",
            "name": "get_weather",
            "arguments": { "location": "Paris" },
            "signature": "sig_1"
        })
    );
    assert_eq!(
        input[3],
        json!({
            "type": "function_result",
            "name": "get_weather",
            "call_id": "call_1",
            "result": [{ "type": "text", "text": "Sunny" }]
        })
    );
}

#[test]
fn gemini_interactions_maps_tool_choice_without_omission() {
    let cases = [
        (json!("auto"), json!("auto")),
        (json!("none"), json!("none")),
        (json!("required"), json!("any")),
        (
            json!({ "type": "function", "function": { "name": "get_weather" } }),
            json!({
                "allowed_tools": { "mode": "any", "tools": ["get_weather"] }
            }),
        ),
    ];

    for (choice, expected) in cases {
        let payload = json!({
            "model": "gemini-3-flash-preview",
            "messages": [{ "role": "user", "content": "hello" }],
            "tools": [{
                "type": "function",
                "function": { "name": "get_weather", "parameters": { "type": "object" } }
            }],
            "tool_choice": choice
        })
        .as_object()
        .cloned()
        .expect("payload must be object");

        let (_, upstream) = build(payload).expect("tool choice should map");
        assert_eq!(
            upstream.pointer("/generation_config/tool_choice"),
            Some(&expected)
        );
    }

    let payload = json!({
        "model": "gemini-3-flash-preview",
        "messages": [{ "role": "user", "content": "hello" }],
        "tools": [{
            "type": "function",
            "function": { "name": "get_weather", "parameters": { "type": "object" } }
        }],
        "tool_choice": "unexpected"
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let error = build(payload).expect_err("unknown choice must fail");
    assert!(error.to_string().contains("provider.tool_choice_invalid"));
}

#[test]
fn gemini_interactions_builds_multimodal_user_blocks() {
    let upstream = build_with_messages(json!([{
        "role": "user",
        "content": [
            { "type": "text", "text": "describe" },
            {
                "type": "image_url",
                "image_url": {
                    "url": "data:image/png;base64,AAAA",
                    "detail": "high"
                }
            },
            {
                "type": "audio_url",
                "audio_url": { "url": "data:audio/wav;base64,BBBB" }
            },
            {
                "type": "video_url",
                "video_url": {
                    "url": "https://example.test/video.mp4",
                    "detail": "low"
                }
            }
        ]
    }]));

    assert_eq!(
        upstream.pointer("/input/0/type"),
        Some(&json!("user_input"))
    );
    assert_eq!(
        upstream.pointer("/input/0/content"),
        Some(&json!([
            { "type": "text", "text": "describe" },
            { "type": "image", "mime_type": "image/png", "data": "AAAA" },
            { "type": "audio", "mime_type": "audio/wav", "data": "BBBB" },
            { "type": "video", "uri": "https://example.test/video.mp4" }
        ]))
    );
}

#[test]
fn gemini_interactions_preserves_native_input_blocks() {
    let native_image = json!({
        "type": "image",
        "uri": "https://example.test/cat.png",
        "mime_type": "image/png"
    });
    let custom_block = json!({
        "type": "custom_block",
        "payload": { "x": true }
    });
    let upstream = build_with_messages(json!([{
        "role": "user",
        "content": [native_image.clone(), custom_block.clone()]
    }]));

    assert_eq!(
        upstream.pointer("/input/0/content"),
        Some(&json!([native_image, custom_block]))
    );
}

#[test]
fn gemini_interactions_rejects_malformed_media_parts() {
    for (content, expected) in [
        (
            json!([{ "type": "image_url", "image_url": { "detail": "high" } }]),
            "missing url",
        ),
        (
            json!([{
                "type": "image_url",
                "image_url": { "url": "data:image/png;base64," }
            }]),
            "invalid data URL",
        ),
    ] {
        let payload = json!({
            "chat_completion_source": "custom",
            "custom_api_format": "gemini_interactions",
            "model": "gemini-3-flash-preview",
            "messages": [{ "role": "user", "content": content }],
        })
        .as_object()
        .cloned()
        .expect("payload must be object");

        let error = build(payload).expect_err("malformed media should fail");
        assert!(error.to_string().contains(expected));
    }
}

#[test]
fn gemini_interactions_rejects_foreign_file_references() {
    for (content, expected) in [
        (
            json!([{ "type": "input_image", "file_id": "file_123" }]),
            "file_id",
        ),
        (
            json!([{ "type": "input_file", "file_id": "file_123" }]),
            "input_file",
        ),
    ] {
        let payload = json!({
            "chat_completion_source": "custom",
            "custom_api_format": "gemini_interactions",
            "model": "gemini-3-flash-preview",
            "messages": [{ "role": "user", "content": content }],
        })
        .as_object()
        .cloned()
        .expect("payload must be object");

        let error = build(payload).expect_err("foreign file references should fail");
        assert!(error.to_string().contains(expected));
    }
}

#[test]
fn gemini_interactions_rejects_system_media() {
    let payload = json!({
        "chat_completion_source": "custom",
        "custom_api_format": "gemini_interactions",
        "model": "gemini-3-flash-preview",
        "messages": [{
            "role": "system",
            "content": [
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }
            ]
        }],
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let error = build(payload).expect_err("system media should fail");
    assert!(
        error
            .to_string()
            .contains("system instruction cannot preserve image input")
    );
}

#[test]
fn gemini_interactions_coalesces_exact_split_native_turn() {
    let native_steps = json!([{
        "type": "function_call",
        "id": "call_1",
        "name": "provider_tool_name",
        "arguments": {},
        "signature": "opaque"
    }]);
    let mut messages = json!([
        {
            "role": "assistant",
            "content": "Visible tool call",
            "native": { "gemini_interactions": { "steps": native_steps.clone() } }
        },
        {
            "role": "assistant",
            "content": "",
            "tool_calls": [{
                "id": "call_1",
                "type": "function",
                "function": { "name": "provider_tool_name", "arguments": "{}" }
            }],
            "native": { "gemini_interactions": { "steps": native_steps.clone() } }
        },
        {
            "role": "tool",
            "tool_call_id": "call_1",
            "name": "different_projection_name",
            "content": [{ "type": "text", "text": "Done" }]
        }
    ]);
    let upstream = build_with_messages(messages.clone());

    assert_eq!(
        upstream.get("input"),
        Some(&json!([
            {
                "type": "function_call",
                "id": "call_1",
                "name": "provider_tool_name",
                "arguments": {},
                "signature": "opaque"
            },
            {
                "type": "function_result",
                "name": "provider_tool_name",
                "call_id": "call_1",
                "result": [{ "type": "text", "text": "Done" }]
            }
        ]))
    );

    let mismatched = messages
        .pointer_mut("/1/native/gemini_interactions/steps/0/name")
        .expect("native name must exist");
    *mismatched = json!("different");
    let payload = json!({
        "model": "gemini-3-flash-preview",
        "messages": messages,
    })
    .as_object()
    .cloned()
    .expect("payload must be object");
    let error = build(payload).expect_err("mismatched split native steps must fail");
    assert!(error.to_string().contains("mismatched native steps"));
}

#[test]
fn gemini_interactions_wraps_json_schema_response_format() {
    let payload = json!({
        "model": "gemini-3-flash-preview",
        "messages": "Return JSON",
        "json_schema": {
            "value": {
                "type": "object",
                "properties": { "answer": { "type": "string" } },
                "required": ["answer"]
            }
        }
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_, upstream) = build(payload).expect("build should succeed");
    assert_eq!(upstream.get("input"), Some(&json!("Return JSON")));
    assert_eq!(
        upstream.get("response_format"),
        Some(&json!({
            "type": "text",
            "mime_type": "application/json",
            "schema": {
                "type": "object",
                "properties": { "answer": { "type": "string" } },
                "required": ["answer"]
            }
        }))
    );

    let malformed = json!({
        "model": "gemini-3-flash-preview",
        "messages": [{ "role": "user", "content": "Return JSON" }],
        "json_schema": {}
    })
    .as_object()
    .cloned()
    .expect("payload must be object");
    assert!(build(malformed).is_err());
}
