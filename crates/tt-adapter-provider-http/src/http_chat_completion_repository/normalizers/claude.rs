use serde_json::{Map, Value, json};

use tt_ports::repositories::chat_completion_repository::{
    ChatCompletionNormalizationReport, ChatCompletionRepositoryGenerateResponse,
};

use super::{
    as_non_empty_str, build_openai_tool_call, current_unix_timestamp, extract_reasoning_texts,
    synthetic_tool_call_id, to_openai_arguments,
};

pub(crate) fn normalize_claude_response(
    response: Value,
) -> ChatCompletionRepositoryGenerateResponse {
    let mut report = ChatCompletionNormalizationReport::default();
    let content_blocks = response
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let stop_reason = response
        .get("stop_reason")
        .cloned()
        .filter(|v| !v.is_null());
    let stop_details = response
        .get("stop_details")
        .cloned()
        .filter(|v| !v.is_null());

    let mut text_parts = Vec::new();
    let mut reasoning_parts = Vec::new();
    let mut tool_calls = Vec::new();

    for (index, block) in content_blocks.iter().enumerate() {
        let Some(block_object) = block.as_object() else {
            continue;
        };

        match block_object
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "text" => {
                if let Some(text) = block_object
                    .get("text")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                {
                    text_parts.push(text.to_string());
                }
            }
            "thinking" | "reasoning" => {
                reasoning_parts.extend(extract_reasoning_texts(block_object));
            }
            "tool_use" => {
                let name = as_non_empty_str(block_object.get("name")).unwrap_or("tool");
                let id = as_non_empty_str(block_object.get("id"))
                    .map(str::to_string)
                    .unwrap_or_else(|| synthetic_tool_call_id(&mut report, index));
                let arguments = to_openai_arguments(
                    block_object
                        .get("input")
                        .cloned()
                        .unwrap_or_else(|| Value::Object(Map::new())),
                );
                let signature = as_non_empty_str(block_object.get("signature")).map(str::to_string);

                tool_calls.push(build_openai_tool_call(
                    &id,
                    name,
                    arguments,
                    signature.as_deref(),
                ));
            }
            _ => {}
        }
    }

    let mut message = Map::new();
    message.insert("role".to_string(), Value::String("assistant".to_string()));
    message.insert(
        "content".to_string(),
        Value::String(text_parts.join("\n\n")),
    );
    if !reasoning_parts.is_empty() {
        message.insert(
            "reasoning_content".to_string(),
            Value::String(reasoning_parts.join("\n\n")),
        );
    }
    if !tool_calls.is_empty() {
        message.insert("tool_calls".to_string(), Value::Array(tool_calls));
    }
    let mut native_claude = Map::new();
    if !content_blocks.is_empty() {
        native_claude.insert("content".to_string(), Value::Array(content_blocks.clone()));
    }
    if let Some(value) = stop_reason.clone() {
        native_claude.insert("stop_reason".to_string(), value);
    }
    if let Some(value) = stop_details.clone() {
        native_claude.insert("stop_details".to_string(), value);
    }
    if !native_claude.is_empty() {
        message.insert("native".to_string(), json!({ "claude": native_claude }));
    }

    let finish_reason = map_claude_finish_reason(
        stop_reason.as_ref().and_then(Value::as_str),
        message.contains_key("tool_calls"),
    );

    let mut choice = Map::new();
    choice.insert(
        "index".to_string(),
        Value::Number(serde_json::Number::from(0)),
    );
    choice.insert("message".to_string(), Value::Object(message));
    choice.insert(
        "finish_reason".to_string(),
        finish_reason.map(Value::String).unwrap_or(Value::Null),
    );

    let mut normalized = Map::new();
    normalized.insert(
        "id".to_string(),
        response
            .get("id")
            .cloned()
            .unwrap_or_else(|| Value::String("claude-chat-completion".to_string())),
    );
    normalized.insert(
        "object".to_string(),
        Value::String("chat.completion".to_string()),
    );
    normalized.insert(
        "created".to_string(),
        Value::Number(serde_json::Number::from(current_unix_timestamp())),
    );
    normalized.insert(
        "model".to_string(),
        response
            .get("model")
            .cloned()
            .unwrap_or_else(|| Value::String(String::new())),
    );
    normalized.insert(
        "choices".to_string(),
        Value::Array(vec![Value::Object(choice)]),
    );

    if let Some(usage) = map_claude_usage(response.get("usage")) {
        normalized.insert("usage".to_string(), usage);
    }

    if !content_blocks.is_empty() {
        normalized.insert("content".to_string(), Value::Array(content_blocks));
    }
    if let Some(value) = stop_reason {
        normalized.insert("stop_reason".to_string(), value);
    }
    if let Some(value) = stop_details {
        normalized.insert("stop_details".to_string(), value);
    }

    ChatCompletionRepositoryGenerateResponse::new(Value::Object(normalized), report)
}

fn map_claude_finish_reason(stop_reason: Option<&str>, has_tool_calls: bool) -> Option<String> {
    if has_tool_calls {
        return Some("tool_calls".to_string());
    }

    stop_reason.map(|value| match value {
        "max_tokens" => "length".to_string(),
        "tool_use" => "tool_calls".to_string(),
        "stop_sequence" | "end_turn" => "stop".to_string(),
        other => other.to_string(),
    })
}

fn map_claude_usage(raw_usage: Option<&Value>) -> Option<Value> {
    let usage = raw_usage?.as_object()?;
    let prompt_tokens = usage
        .get("input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let completion_tokens = usage
        .get("output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();

    Some(json!({
        "prompt_tokens": prompt_tokens,
        "completion_tokens": completion_tokens,
        "total_tokens": prompt_tokens + completion_tokens,
    }))
}

