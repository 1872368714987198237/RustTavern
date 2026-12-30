use serde_json::json;
use tokio::sync::mpsc;

use super::*;

fn apply(
    state: &mut InteractionsStreamState,
    sender: &ChatCompletionStreamSender,
    event: Value,
) -> Result<(), DomainError> {
    state.handle_event(sender, &serde_json::to_vec(&event).unwrap())
}

fn apply_all(
    state: &mut InteractionsStreamState,
    sender: &ChatCompletionStreamSender,
    events: Value,
) {
    for event in events.as_array().unwrap() {
        apply(state, sender, event.clone()).unwrap();
    }
}

fn drain(receiver: &mut mpsc::UnboundedReceiver<String>) -> (Vec<Value>, bool) {
    let mut chunks = Vec::new();
    let mut done = false;
    while let Ok(payload) = receiver.try_recv() {
        if payload == "[DONE]" {
            done = true;
        } else {
            chunks.push(serde_json::from_str(&payload).unwrap());
        }
    }
    (chunks, done)
}

#[test]
fn stream_rebuilds_projected_and_opaque_steps() {
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let mut state = InteractionsStreamState::new("gemini-3.6-flash".to_string());

    apply_all(
        &mut state,
        &sender,
        json!([
            {
                "event_type": "interaction.created",
                "interaction": { "id": "", "status": "in_progress" }
            },
            { "event_type": "interaction.in_progress", "interaction_id": "" },
            { "event_type": "interaction.status_update", "status": "in_progress" },
            {
                "event_type": "step.start",
                "index": 0,
                "step": {
                    "type": "thought",
                    "summary": [{ "type": "text", "text": "think " }]
                }
            },
            {
                "event_type": "step.delta",
                "index": 0,
                "delta": {
                    "type": "thought_summary",
                    "content": { "type": "text", "text": "more" }
                }
            },
            {
                "event_type": "step.delta",
                "index": 0,
                "delta": { "type": "thought_signature", "signature": "" }
            },
            { "event_type": "step.stop", "index": 0 },
            {
                "event_type": "step.start",
                "index": 1,
                "step": { "type": "google_search_call", "id": "search_1", "signature": "" }
            },
            {
                "event_type": "step.delta",
                "index": 1,
                "delta": {
                    "type": "google_search_call",
                    "arguments": { "queries": ["Rust"] },
                    "signature": "search_signature"
                }
            },
            { "event_type": "step.stop", "index": 1 },
            {
                "event_type": "step.start",
                "index": 2,
                "step": {
                    "type": "model_output",
                    "content": [{ "type": "text", "text": "Hel" }]
                }
            },
            {
                "event_type": "step.delta",
                "index": 2,
                "delta": { "type": "text", "text": "lo" }
            },
            {
                "event_type": "step.delta",
                "index": 2,
                "delta": {
                    "type": "text_annotation_delta",
                    "annotations": [{
                        "type": "url_citation",
                        "url": "https://www.rust-lang.org/",
                        "start_index": 0,
                        "end_index": 5
                    }]
                }
            },
            { "event_type": "step.stop", "index": 2 },
            {
            "event_type": "interaction.completed",
            "interaction": {
                "id": "",
                "status": "incomplete",
                "usage": {
                    "total_input_tokens": 3,
                    "total_output_tokens": 2,
                    "total_thought_tokens": 4,
                    "total_tokens": 9
                }
            }
            }
        ]),
    );

    let (chunks, done) = drain(&mut receiver);
    let reasoning = chunks
        .iter()
        .filter_map(|chunk| {
            chunk
                .pointer("/choices/0/delta/reasoning_content")
                .and_then(Value::as_str)
        })
        .collect::<String>();
    let text = chunks
        .iter()
        .filter_map(|chunk| {
            chunk
                .pointer("/choices/0/delta/content")
                .and_then(Value::as_str)
        })
        .collect::<String>();
    let terminal = chunks
        .iter()
        .find(|chunk| chunk.pointer("/choices/0/delta/native").is_some())
        .unwrap();

    assert_eq!(reasoning, "think more");
    assert_eq!(text, "Hello");
    assert_eq!(
        terminal.pointer("/choices/0/delta/native/gemini_interactions/steps/0/summary/0/text"),
        Some(&json!("think "))
    );
    assert_eq!(
        terminal.pointer("/choices/0/delta/native/gemini_interactions/steps/0/summary/1/text"),
        Some(&json!("more"))
    );
    assert_eq!(
        terminal.pointer("/choices/0/delta/native/gemini_interactions/steps/0/signature"),
        Some(&json!(""))
    );
    assert_eq!(
        terminal
            .pointer("/choices/0/delta/native/gemini_interactions/steps/1/arguments/queries/0"),
        Some(&json!("Rust"))
    );
    assert_eq!(
        terminal.pointer("/choices/0/delta/native/gemini_interactions/steps/2/content/0/text"),
        Some(&json!("Hello"))
    );
    assert_eq!(
        terminal.pointer(
            "/choices/0/delta/native/gemini_interactions/steps/2/content/0/annotations/0/type"
        ),
        Some(&json!("url_citation"))
    );
    assert_eq!(terminal["usage"]["prompt_tokens"], json!(3));
    assert_eq!(terminal["usage"]["completion_tokens"], json!(6));
    assert_eq!(terminal["usage"]["total_tokens"], json!(9));
    assert_eq!(terminal["choices"][0]["finish_reason"], json!("length"));
    assert!(done);
    state.ensure_completed(false).unwrap();
}

#[test]
fn stream_emits_completed_function_calls_with_contiguous_ordinals() {
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let mut state = InteractionsStreamState::new("gemini-3.6-flash".to_string());

    apply_all(
        &mut state,
        &sender,
        json!([
            {
                "event_type": "step.start",
                "index": 0,
                "step": {
                    "type": "function_call",
                    "id": "call_weather",
                    "name": "get_weather",
                    "arguments": {},
                    "signature": "opaque"
                }
            },
            {
                "event_type": "step.delta",
                "index": 0,
                "delta": { "type": "arguments_delta", "arguments": "{\"city\":\"" }
            },
            {
                "event_type": "step.delta",
                "index": 0,
                "delta": { "type": "arguments_delta", "arguments": "Paris\"}" }
            }
        ]),
    );
    assert!(receiver.try_recv().is_err());
    apply_all(
        &mut state,
        &sender,
        json!([
            { "event_type": "step.stop", "index": 0 },
            {
                "event_type": "step.start",
                "index": 1,
                "step": {
                    "type": "function_call",
                    "id": "call_time",
                    "name": "get_time",
                    "arguments": {}
                }
            },
            { "event_type": "step.stop", "index": 1 },
            {
                "event_type": "interaction.completed",
                "interaction": { "id": "", "status": "requires_action" }
            }
        ]),
    );

    let (chunks, done) = drain(&mut receiver);
    let tool_calls = chunks
        .iter()
        .filter_map(|chunk| chunk.pointer("/choices/0/delta/tool_calls/0"))
        .collect::<Vec<_>>();
    let terminal = chunks
        .iter()
        .find(|chunk| chunk.pointer("/choices/0/delta/native").is_some())
        .unwrap();

    assert_eq!(tool_calls.len(), 2);
    assert_eq!(tool_calls[0]["index"], json!(0));
    assert_eq!(tool_calls[0]["id"], json!("call_weather"));
    assert_eq!(
        tool_calls[0]["function"]["arguments"],
        json!("{\"city\":\"Paris\"}")
    );
    assert_eq!(tool_calls[0]["signature"], json!("opaque"));
    assert_eq!(tool_calls[1]["index"], json!(1));
    assert_eq!(tool_calls[1]["function"]["arguments"], json!("{}"));
    assert_eq!(
        terminal.pointer("/choices/0/delta/native/gemini_interactions/steps/0/arguments/city"),
        Some(&json!("Paris"))
    );
    assert_eq!(terminal["choices"][0]["finish_reason"], json!("tool_calls"));
    assert!(done);
}

#[test]
fn stream_rejects_invalid_order_payloads_and_premature_eof() {
    let (sender, _receiver) = mpsc::unbounded_channel();

    let mut state = InteractionsStreamState::new("gemini-3.6-flash".to_string());
    let schema_error = apply(
        &mut state,
        &sender,
        json!({
            "event_type": "step.delta",
            "index": 0,
            "delta": { "type": "text", "text": "orphan" }
        }),
    )
    .expect_err("orphan delta must fail");
    assert!(
        matches!(schema_error, DomainError::InternalError(message) if !message.contains("model.upstream_invalid_response"))
    );

    let json_error = state
        .handle_event(&sender, b"{")
        .expect_err("invalid JSON must fail");
    assert!(
        matches!(json_error, DomainError::Transient(message) if message.contains("model.upstream_invalid_response"))
    );

    let mut state = InteractionsStreamState::new("gemini-3.6-flash".to_string());
    apply(
        &mut state,
        &sender,
        json!({
            "event_type": "step.start",
            "index": 0,
            "step": { "type": "thought" }
        }),
    )
    .unwrap();
    assert!(
        apply(
            &mut state,
            &sender,
            json!({
                "event_type": "step.delta",
                "index": 0,
                "delta": { "type": "thought_signature" }
            }),
        )
        .is_err()
    );

    let state = InteractionsStreamState::new("gemini-3.6-flash".to_string());
    assert!(state.ensure_completed(false).is_err());
    state.ensure_completed(true).unwrap();
}
