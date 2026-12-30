use serde_json::{Value, json};

use {
    super::normalize_claude_response,
    super::normalize_gemini_interactions_response,
    super::normalize_openai_responses_response,
};

#[test]
fn normalize_claude_tool_use_preserves_signature() {
    let response = json!({
        "id": "claude-response",
        "model": "claude-3-5-sonnet-latest",
        "content": [{
            "type": "tool_use",
            "id": "call_weather",
            "name": "weather",
            "input": { "city": "Paris" },
            "signature": "sig_1"
        }],
        "stop_reason": "tool_use"
    });

    let normalized = normalize_claude_response(response).body;
    let tool_call = normalized
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(Value::as_object)
        .and_then(|choice| choice.get("message"))
        .and_then(Value::as_object)
        .and_then(|message| message.get("tool_calls"))
        .and_then(Value::as_array)
        .and_then(|calls| calls.first())
        .and_then(Value::as_object)
        .expect("tool call should exist");

    assert_eq!(
        tool_call
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        "call_weather"
    );
    assert_eq!(
        tool_call
            .get("signature")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        "sig_1"
    );

    let native_content = normalized
        .pointer("/choices/0/message/native/claude/content")
        .and_then(Value::as_array)
        .expect("claude native content should be preserved");
    assert_eq!(native_content[0]["type"], "tool_use");
}

#[test]
fn normalize_claude_visible_thinking_becomes_reasoning_content() {
    let response = json!({
        "id": "claude-response",
        "model": "claude-3-5-sonnet-latest",
        "content": [
            { "type": "thinking", "thinking": "Need to inspect the workspace." },
            { "type": "text", "text": "I will inspect the workspace." }
        ],
        "stop_reason": "end_turn"
    });

    let normalized = normalize_claude_response(response).body;
    let message = normalized
        .pointer("/choices/0/message")
        .and_then(Value::as_object)
        .expect("message should exist");

    assert_eq!(
        message.get("reasoning_content").and_then(Value::as_str),
        Some("Need to inspect the workspace.")
    );
    assert_eq!(
        message.get("content").and_then(Value::as_str),
        Some("I will inspect the workspace.")
    );
    assert_eq!(
        normalized
            .pointer("/choices/0/message/native/claude/content/0/type")
            .and_then(Value::as_str),
        Some("thinking")
    );
}

#[test]
fn normalize_claude_refusal_preserves_stop_details() {
    let response = json!({
        "id": "claude-response",
        "model": "claude-fable-5",
        "content": [],
        "stop_reason": "refusal",
        "stop_details": {
            "category": "safety_classifier"
        }
    });

    let normalized = normalize_claude_response(response).body;

    assert_eq!(
        normalized
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str),
        Some("refusal")
    );
    assert_eq!(
        normalized.get("stop_reason").and_then(Value::as_str),
        Some("refusal")
    );
    assert_eq!(
        normalized
            .pointer("/stop_details/category")
            .and_then(Value::as_str),
        Some("safety_classifier")
    );
    assert_eq!(
        normalized
            .pointer("/choices/0/message/native/claude/stop_details/category")
            .and_then(Value::as_str),
        Some("safety_classifier")
    );
}

#[test]
fn normalize_claude_reports_synthetic_tool_call_id() {
    let response = json!({
        "id": "claude-response",
        "model": "claude-3-5-sonnet-latest",
        "content": [{
            "type": "tool_use",
            "name": "workspace_write_file",
            "input": { "path": "output/main.md", "content": "hi" }
        }],
        "stop_reason": "tool_use"
    });

    let normalized = normalize_claude_response(response);
    assert_eq!(
        normalized.normalization_report.synthetic_tool_call_ids(),
        &["tool_call_0".to_string()]
    );
}

#[test]
fn normalize_openai_responses_function_call_returns_openai_tool_calls() {
    let response = json!({
        "id": "resp_1",
        "model": "gpt-5",
        "output_text": "",
        "usage": {
            "input_tokens": 5,
            "output_tokens": 3,
            "total_tokens": 8
        },
        "output": [
            {
                "id": "msg_1",
                "type": "message",
                "role": "assistant",
                "content": [
                    { "type": "output_text", "text": "hello" }
                ]
            },
            {
                "id": "fc_1",
                "type": "function_call",
                "call_id": "call_weather",
                "name": "weather",
                "arguments": "{\"city\":\"Paris\"}"
            }
        ]
    });

    let normalized = normalize_openai_responses_response(response).body;
    assert_eq!(
        normalized.get("object").and_then(Value::as_str),
        Some("chat.completion")
    );

    let message = normalized
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(Value::as_object)
        .and_then(|choice| choice.get("message"))
        .and_then(Value::as_object)
        .expect("message should exist");

    assert_eq!(
        message.get("content").and_then(Value::as_str),
        Some("hello")
    );

    let tool_call = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .and_then(|calls| calls.first())
        .and_then(Value::as_object)
        .expect("tool call should exist");

    assert_eq!(
        tool_call.get("id").and_then(Value::as_str),
        Some("call_weather")
    );
    assert_eq!(
        message
            .get("native")
            .and_then(Value::as_object)
            .and_then(|native| native.get("openai_responses"))
            .and_then(Value::as_object)
            .and_then(|responses| responses.get("output"))
            .and_then(Value::as_array)
            .and_then(|output| output.get(1))
            .and_then(|item| item.get("call_id"))
            .and_then(Value::as_str),
        Some("call_weather")
    );
}

#[test]
fn normalize_openai_responses_preserves_refusal_text() {
    let response = json!({
        "id": "resp_1",
        "model": "gpt-5.6",
        "output": [{
            "type": "message",
            "role": "assistant",
            "content": [{
                "type": "refusal",
                "refusal": "Cannot comply."
            }]
        }]
    });

    let normalized = normalize_openai_responses_response(response).body;
    assert_eq!(
        normalized
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str),
        Some("Cannot comply.")
    );
}

#[test]
fn normalize_openai_responses_reasoning_summary_becomes_reasoning_content() {
    let response = json!({
        "id": "resp_1",
        "model": "gpt-5",
        "output": [
            {
                "id": "rs_1",
                "type": "reasoning",
                "summary": [
                    { "type": "summary_text", "text": "Need to inspect the workspace." }
                ]
            },
            {
                "id": "msg_1",
                "type": "message",
                "role": "assistant",
                "content": [
                    { "type": "output_text", "text": "I will inspect the workspace." }
                ]
            }
        ]
    });

    let normalized = normalize_openai_responses_response(response).body;
    let message = normalized
        .pointer("/choices/0/message")
        .and_then(Value::as_object)
        .expect("message should exist");

    assert_eq!(
        message.get("reasoning_content").and_then(Value::as_str),
        Some("Need to inspect the workspace.")
    );
    assert_eq!(
        message.get("content").and_then(Value::as_str),
        Some("I will inspect the workspace.")
    );
    assert_eq!(
        normalized
            .pointer("/choices/0/message/native/openai_responses/output/0/type")
            .and_then(Value::as_str),
        Some("reasoning")
    );
}

#[test]
fn normalize_gemini_interactions_preserves_native_steps_and_signatures() {
    let response = json!({
        "status": "completed",
        "model": "gemini-3-flash-preview",
        "usage": {
            "total_input_tokens": 10,
            "total_output_tokens": 5,
            "total_thought_tokens": 3,
            "total_tool_use_tokens": 50,
            "total_tokens": 18
        },
        "steps": [
            {
                "type": "thought",
                "signature": "sig_thought",
                "summary": [{ "type": "text", "text": "Thinking..." }]
            },
            { "type": "function_call", "id": "call_1", "name": "get_weather", "arguments": { "location": "Paris" }, "signature": "sig_fc" },
            { "type": "url_context_call", "id": "browse_001", "arguments": { "urls": ["https://example.com"] }, "signature": "sig_url" },
            {
                "type": "model_output",
                "content": [
                    { "type": "text", "text": "Done" },
                    { "type": "text", "text": "." }
                ]
            }
        ]
    });

    let normalized = normalize_gemini_interactions_response(response)
        .expect("response should normalize")
        .body;

    let message = normalized
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(Value::as_object)
        .and_then(|choice| choice.get("message"))
        .and_then(Value::as_object)
        .expect("message should exist");

    assert_eq!(
        message.get("reasoning_content").and_then(Value::as_str),
        Some("Thinking...")
    );
    assert_eq!(
        message.get("content").and_then(Value::as_str),
        Some("Done.")
    );

    let tool_call = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .and_then(|calls| calls.first())
        .and_then(Value::as_object)
        .expect("tool call should exist");

    assert_eq!(tool_call.get("id").and_then(Value::as_str), Some("call_1"));
    assert_eq!(
        tool_call.get("signature").and_then(Value::as_str),
        Some("sig_fc")
    );

    let native_steps = message
        .get("native")
        .and_then(Value::as_object)
        .and_then(|native| native.get("gemini_interactions"))
        .and_then(Value::as_object)
        .and_then(|interactions| interactions.get("steps"))
        .and_then(Value::as_array)
        .expect("native steps should exist");

    assert!(
        native_steps
            .iter()
            .any(|step| step.get("type").and_then(Value::as_str) == Some("url_context_call"))
    );
    assert_eq!(normalized["usage"]["prompt_tokens"], 10);
    assert_eq!(normalized["usage"]["completion_tokens"], 8);
    assert_eq!(normalized["usage"]["total_tokens"], 18);
}

#[test]
fn normalize_gemini_interactions_maps_incomplete_text_to_length() {
    let response = json!({
        "status": "incomplete",
        "model": "gemini-3.6-flash",
        "steps": [{
            "type": "model_output",
            "content": [{ "type": "text", "text": "Partial answer" }]
        }]
    });

    let normalized = normalize_gemini_interactions_response(response)
        .expect("partial text should normalize")
        .body;

    assert_eq!(
        normalized["choices"][0]["message"]["content"],
        "Partial answer"
    );
    assert_eq!(normalized["choices"][0]["finish_reason"], "length");
}

#[test]
fn normalize_gemini_interactions_rejects_unusable_responses() {
    for response in [
        json!({ "status": "incomplete", "steps": [] }),
        json!({
            "status": "completed",
            "steps": [{ "type": "thought", "signature": "" }]
        }),
        json!({
            "status": "requires_action",
            "steps": [{ "type": "function_call", "name": "get_weather", "arguments": {} }]
        }),
    ] {
        assert!(normalize_gemini_interactions_response(response).is_err());
    }
}
