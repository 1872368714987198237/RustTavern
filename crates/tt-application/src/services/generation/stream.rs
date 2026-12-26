//! Turning the upstream stream into [`StreamItem`]s.
//!
//! The gateway hands over the `data:` payloads of the provider's SSE stream
//! as they arrived. Three of the four Custom formats (OpenAI-compatible,
//! OpenAI Responses, Gemini Interactions) reach this code already in the
//! OpenAI chunk shape — the HTTP adapter normalises the last two — and
//! Claude Messages arrives as Claude's own events. Both are read here; the
//! state machine downstream sees one vocabulary.

use serde_json::Value;

use super::machine::{StreamItem, TokenUsage};

/// Which wire shape the chunks have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WireFormat {
    /// `chat.completion.chunk` objects and a final `[DONE]`.
    #[default]
    OpenAi,
    /// Anthropic's Messages events, ending with `message_stop`.
    Claude,
}

impl WireFormat {
    /// From `custom_api_format`; anything unknown is OpenAI-compatible, as
    /// the gateway treats it.
    pub fn from_custom_api_format(value: &str) -> Self {
        match value.trim() {
            "claude_messages" => Self::Claude,
            _ => Self::OpenAi,
        }
    }
}

/// A chunk that cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StreamError {
    /// The provider sent an `error` object.
    #[error("{message}")]
    Upstream { code: String, message: String },
    /// Not JSON, and not `[DONE]`.
    #[error("Invalid JSON in the upstream stream: {0}")]
    InvalidJson(String),
}

/// Reads one upstream payload. `[DONE]` and `message_stop` both come back as
/// [`StreamItem::End`]; a payload can carry several items (a chunk with text
/// and a finish reason).
pub fn parse_chunk(raw: &str, wire: WireFormat) -> Result<Vec<StreamItem>, StreamError> {
    let raw = raw.trim();
    if wire == WireFormat::OpenAi && raw == "[DONE]" {
        return Ok(vec![StreamItem::End]);
    }
    let value: Value = serde_json::from_str(raw).map_err(|_| StreamError::InvalidJson(raw.chars().take(200).collect()))?;
    match wire {
        WireFormat::OpenAi => parse_openai(&value),
        WireFormat::Claude => parse_claude(&value),
    }
}

fn upstream_error(value: &Value) -> Option<StreamError> {
    let error = value.get("error")?;
    // `code` is a number on some OpenAI-compatible servers.
    let text = |key: &str| {
        error
            .get(key)
            .and_then(|found| found.as_str().map(str::to_string).or_else(|| found.as_i64().map(|number| number.to_string())))
            .unwrap_or_default()
    };
    let code = text("code");
    let code = if code.is_empty() { text("type") } else { code };
    let message = text("message");
    Some(StreamError::Upstream {
        code,
        message: if message.is_empty() { error.to_string() } else { message },
    })
}

fn parse_openai(value: &Value) -> Result<Vec<StreamItem>, StreamError> {
    if let Some(error) = upstream_error(value) {
        return Err(error);
    }
    let mut items = Vec::new();
    if let Some(usage) = value.get("usage").filter(|usage| usage.is_object()) {
        let cached = usage.pointer("/prompt_tokens_details/cached_tokens").and_then(Value::as_u64).map(|n| n as u32);
        items.push(StreamItem::Usage(TokenUsage {
            prompt_tokens: usage.get("prompt_tokens").and_then(Value::as_u64).unwrap_or(0) as u32,
            completion_tokens: usage.get("completion_tokens").and_then(Value::as_u64).unwrap_or(0) as u32,
            cached_tokens: cached,
        }));
    }
    let Some(choice) = value.get("choices").and_then(Value::as_array).and_then(|choices| choices.first()) else {
        return Ok(items);
    };
    let delta = choice.get("delta").or_else(|| choice.get("message"));
    if let Some(delta) = delta {
        if let Some(content) = delta.get("content").and_then(Value::as_str)
            && !content.is_empty()
        {
            items.push(StreamItem::Text(content.to_string()));
        }
        let reasoning = delta.get("reasoning_content").or_else(|| delta.get("reasoning")).and_then(Value::as_str).unwrap_or_default();
        if !reasoning.is_empty() {
            items.push(StreamItem::Reasoning(reasoning.to_string()));
        }
        if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
            for (position, call) in calls.iter().enumerate() {
                let index = call.get("index").and_then(Value::as_u64).map(|n| n as usize).unwrap_or(position);
                let function = call.get("function");
                let id = call.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()).map(str::to_string);
                let name = function.and_then(|f| f.get("name")).and_then(Value::as_str).filter(|name| !name.is_empty()).map(str::to_string);
                if id.is_some() || name.is_some() {
                    items.push(StreamItem::ToolCallStart { index, id, name });
                }
                if let Some(fragment) = function.and_then(|f| f.get("arguments")).and_then(Value::as_str)
                    && !fragment.is_empty()
                {
                    items.push(StreamItem::ToolCallArguments { index, fragment: fragment.to_string() });
                }
            }
        }
    }
    if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
        items.push(StreamItem::Finish(reason.to_string()));
    }
    Ok(items)
}

/// Claude reports `input_tokens` without the cache tokens; the prompt the
/// model saw is all three added up, and the cached part is the two cache
/// counters together.
fn claude_usage(usage: &Value) -> TokenUsage {
    let count = |key: &str| usage.get(key).and_then(Value::as_u64);
    let cache_creation = count("cache_creation_input_tokens");
    let cache_read = count("cache_read_input_tokens");
    let prompt_tokens = count("input_tokens")
        .unwrap_or(0)
        .saturating_add(cache_creation.unwrap_or(0))
        .saturating_add(cache_read.unwrap_or(0));
    let cached_tokens = match (cache_creation, cache_read) {
        (None, None) => None,
        (creation, read) => Some(creation.unwrap_or(0).saturating_add(read.unwrap_or(0))),
    };
    let clamp = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
    TokenUsage {
        prompt_tokens: clamp(prompt_tokens),
        completion_tokens: clamp(count("output_tokens").unwrap_or(0)),
        cached_tokens: cached_tokens.map(clamp),
    }
}

fn parse_claude(value: &Value) -> Result<Vec<StreamItem>, StreamError> {
    if let Some(error) = upstream_error(value) {
        return Err(error);
    }
    let kind = value.get("type").and_then(Value::as_str).unwrap_or_default();
    let items = match kind {
        "message_start" => {
            let usage = value.pointer("/message/usage").map(claude_usage).unwrap_or_default();
            vec![StreamItem::Usage(usage)]
        }
        "content_block_start" => {
            let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            let block = value.get("content_block");
            match block.and_then(|b| b.get("type")).and_then(Value::as_str) {
                Some("tool_use") => vec![StreamItem::ToolCallStart {
                    index,
                    id: block.and_then(|b| b.get("id")).and_then(Value::as_str).map(str::to_string),
                    name: block.and_then(|b| b.get("name")).and_then(Value::as_str).map(str::to_string),
                }],
                _ => Vec::new(),
            }
        }
        "content_block_delta" => {
            let index = value.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            let delta = value.get("delta");
            let text = |key: &str| delta.and_then(|d| d.get(key)).and_then(Value::as_str).unwrap_or_default().to_string();
            match delta.and_then(|d| d.get("type")).and_then(Value::as_str) {
                Some("text_delta") => vec![StreamItem::Text(text("text"))],
                Some("thinking_delta") => vec![StreamItem::Reasoning(text("thinking"))],
                Some("input_json_delta") => vec![StreamItem::ToolCallArguments { index, fragment: text("partial_json") }],
                _ => Vec::new(),
            }
        }
        "message_delta" => {
            let mut items = Vec::new();
            if let Some(reason) = value.pointer("/delta/stop_reason").and_then(Value::as_str) {
                items.push(StreamItem::Finish(reason.to_string()));
            }
            let usage = value.get("usage").map(claude_usage).unwrap_or_default();
            items.push(StreamItem::Usage(usage));
            items
        }
        "message_stop" => vec![StreamItem::End],
        _ => Vec::new(),
    };
    Ok(items.into_iter().filter(|item| !matches!(item, StreamItem::Text(t) | StreamItem::Reasoning(t) if t.is_empty())).collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parse(value: serde_json::Value, wire: WireFormat) -> Vec<StreamItem> {
        parse_chunk(&value.to_string(), wire).expect("chunk parses")
    }

    #[test]
    fn openai_text_reasoning_and_finish_come_out_in_order() {
        let items = parse(
            json!({"id": "c1", "object": "chat.completion.chunk", "choices": [{"index": 0, "delta": {"content": "Hel"}, "finish_reason": null}]}),
            WireFormat::OpenAi,
        );
        assert_eq!(items, vec![StreamItem::Text("Hel".into())]);
        let items = parse(json!({"choices": [{"delta": {"reasoning_content": "hmm"}}]}), WireFormat::OpenAi);
        assert_eq!(items, vec![StreamItem::Reasoning("hmm".into())]);
        let items = parse(json!({"choices": [{"delta": {}, "finish_reason": "stop"}]}), WireFormat::OpenAi);
        assert_eq!(items, vec![StreamItem::Finish("stop".into())]);
        assert_eq!(parse_chunk("[DONE]", WireFormat::OpenAi).unwrap(), vec![StreamItem::End]);
        assert!(parse(json!({"choices": [{"delta": {"content": null}}]}), WireFormat::OpenAi).is_empty(), "a keep-alive chunk");
    }

    #[test]
    fn openai_tool_calls_split_into_start_and_argument_fragments() {
        let items = parse(
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "call_1", "type": "function", "function": {"name": "roll", "arguments": ""}}]}}]}),
            WireFormat::OpenAi,
        );
        assert_eq!(items, vec![StreamItem::ToolCallStart { index: 0, id: Some("call_1".into()), name: Some("roll".into()) }]);
        let items = parse(json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "{\"sides\""}}]}}]}), WireFormat::OpenAi);
        assert_eq!(items, vec![StreamItem::ToolCallArguments { index: 0, fragment: "{\"sides\"".into() }]);
        let items = parse(json!({"choices": [{"delta": {"tool_calls": [{"function": {"name": "x"}}]}}]}), WireFormat::OpenAi);
        assert_eq!(items, vec![StreamItem::ToolCallStart { index: 0, id: None, name: Some("x".into()) }], "without an index the position is used");
    }

    #[test]
    fn openai_usage_arrives_in_a_chunk_without_choices() {
        let items = parse(
            json!({"choices": [], "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15, "prompt_tokens_details": {"cached_tokens": 3}}}),
            WireFormat::OpenAi,
        );
        assert_eq!(
            items,
            vec![StreamItem::Usage(TokenUsage { prompt_tokens: 10, completion_tokens: 5, cached_tokens: Some(3) })]
        );
    }

    #[test]
    fn openai_error_objects_and_garbage_fail() {
        let error = parse_chunk(r#"{"error":{"message":"Rate limit","code":429}}"#, WireFormat::OpenAi).unwrap_err();
        assert_eq!(error, StreamError::Upstream { code: "429".into(), message: "Rate limit".into() });
        let error = parse_chunk(r#"{"error":{"type":"overloaded","message":"busy"}}"#, WireFormat::OpenAi).unwrap_err();
        assert_eq!(error, StreamError::Upstream { code: "overloaded".into(), message: "busy".into() });
        assert!(matches!(parse_chunk("<html>bad</html>", WireFormat::OpenAi), Err(StreamError::InvalidJson(_))));
        assert!(matches!(parse_chunk("[DONE]", WireFormat::Claude), Err(StreamError::InvalidJson(_))), "Claude has no [DONE]");
    }

    #[test]
    fn claude_events_read_like_the_legacy_accumulator() {
        let wire = WireFormat::Claude;
        let items = parse(json!({"type": "message_start", "message": {"id": "m", "usage": {"input_tokens": 25, "output_tokens": 1, "cache_read_input_tokens": 10}}}), wire);
        assert_eq!(items, vec![StreamItem::Usage(TokenUsage { prompt_tokens: 35, completion_tokens: 1, cached_tokens: Some(10) })]);
        let items = parse(
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 20, "output_tokens": 2, "cache_creation_input_tokens": 5, "cache_read_input_tokens": 10}}}),
            wire,
        );
        assert_eq!(items, vec![StreamItem::Usage(TokenUsage { prompt_tokens: 35, completion_tokens: 2, cached_tokens: Some(15) })]);
        let items = parse(json!({"type": "message_start", "message": {"usage": {"input_tokens": 12, "output_tokens": 0}}}), wire);
        assert_eq!(items, vec![StreamItem::Usage(TokenUsage { prompt_tokens: 12, completion_tokens: 0, cached_tokens: None })]);
        assert!(parse(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}), wire).is_empty());
        assert_eq!(parse(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Hel"}}), wire), vec![StreamItem::Text("Hel".into())]);
        assert_eq!(parse(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "thinking_delta", "thinking": "hmm"}}), wire), vec![StreamItem::Reasoning("hmm".into())]);
        assert!(parse(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "signature_delta", "signature": "abc"}}), wire).is_empty());
        assert!(parse(json!({"type": "content_block_stop", "index": 0}), wire).is_empty());
        assert_eq!(
            parse(json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 15}}), wire),
            vec![StreamItem::Finish("end_turn".into()), StreamItem::Usage(TokenUsage { prompt_tokens: 0, completion_tokens: 15, cached_tokens: None })]
        );
        assert_eq!(
            parse(
                json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"input_tokens": 4, "cache_creation_input_tokens": 1, "cache_read_input_tokens": 2, "output_tokens": 15}}),
                wire,
            ),
            vec![StreamItem::Finish("end_turn".into()), StreamItem::Usage(TokenUsage { prompt_tokens: 7, completion_tokens: 15, cached_tokens: Some(3) })]
        );
        assert_eq!(parse(json!({"type": "message_stop"}), wire), vec![StreamItem::End]);
    }

    #[test]
    fn claude_tool_use_blocks_become_tool_calls() {
        let wire = WireFormat::Claude;
        let items = parse(json!({"type": "content_block_start", "index": 1, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "roll", "input": {}}}), wire);
        assert_eq!(items, vec![StreamItem::ToolCallStart { index: 1, id: Some("toolu_1".into()), name: Some("roll".into()) }]);
        let items = parse(json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": "{\"sides\":20}"}}), wire);
        assert_eq!(items, vec![StreamItem::ToolCallArguments { index: 1, fragment: "{\"sides\":20}".into() }]);
        let error = parse_chunk(r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#, wire).unwrap_err();
        assert_eq!(error, StreamError::Upstream { code: "overloaded_error".into(), message: "Overloaded".into() });
    }

    #[test]
    fn the_wire_format_follows_custom_api_format() {
        assert_eq!(WireFormat::from_custom_api_format("claude_messages"), WireFormat::Claude);
        assert_eq!(WireFormat::from_custom_api_format("openai_compat"), WireFormat::OpenAi);
        assert_eq!(WireFormat::from_custom_api_format(""), WireFormat::OpenAi);
        assert_eq!(WireFormat::from_custom_api_format("openai_responses"), WireFormat::OpenAi);
        assert_eq!(WireFormat::from_custom_api_format("gemini_interactions"), WireFormat::OpenAi);
    }
}
