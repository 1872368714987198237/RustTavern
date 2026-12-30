use serde_json::{Map, Value, json};

use tt_ports::repositories::chat_completion_repository::{
    ChatCompletionNormalizationReport, ChatCompletionRepositoryGenerateResponse,
};

use super::{
    as_non_empty_str, build_openai_tool_call, current_unix_timestamp, extract_reasoning_texts,
    synthetic_tool_call_id, to_openai_arguments,
};

pub(super) fn normalize_openai_responses_response(
    response: Value,
) -> ChatCompletionRepositoryGenerateResponse {
    let mut report = ChatCompletionNormalizationReport::default();
    let output_items = response
        .get("output")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let mut text_parts = Vec::new();
    let mut reasoning_parts = Vec::new();
    let mut tool_calls = Vec::new();

    for (index, item) in output_items.iter().enumerate() {
        let Some(item_object) = item.as_object() else {
            continue;
        };

        match item_object
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
        {
            "message" => {
                if item_object.get("role").and_then(Value::as_str) != Some("assistant") {
                    continue;
                }

                let content = item_object
                    .get("content")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();

                for part in content {
                    let Some(part_object) = part.as_object() else {
                        continue;
                    };

                    let text = match part_object.get("type").and_then(Value::as_str) {
                        Some("output_text") => part_object.get("text"),
                        Some("refusal") => part_object.get("refusal"),
                        _ => None,
                    };

                    if let Some(text) = text
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                    {
                        text_parts.push(text.to_string());
                    }
                }
            }
            "function_call" => {
                let name = as_non_empty_str(item_object.get("name")).unwrap_or("tool");
                let call_id = as_non_empty_str(item_object.get("call_id"))
                    .map(str::to_string)
                    .or_else(|| as_non_empty_str(item_object.get("id")).map(str::to_string))
                    .unwrap_or_else(|| synthetic_tool_call_id(&mut report, index));
                let arguments = to_openai_arguments(
                    item_object
                        .get("arguments")
                        .cloned()
                        .unwrap_or_else(|| Value::String("{}".to_string())),
                );
                let signature = as_non_empty_str(item_object.get("signature")).map(str::to_string);

                tool_calls.push(build_openai_tool_call(
                    &call_id,
                    name,
                    arguments,
                    signature.as_deref(),
                ));
            }
            "reasoning" | "thinking" => {
                reasoning_parts.extend(extract_reasoning_texts(item_object));
            }
            _ => {}
        }
    }

    let mut content = text_parts.join("\n\n");
    if content.is_empty()
        && let Some(output_text) = response
            .get("output_text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    {
        content = output_text.to_string();
    }

    let mut message = Map::new();
    message.insert("role".to_string(), Value::String("assistant".to_string()));
    message.insert("content".to_string(), Value::String(content));
    if !reasoning_parts.is_empty() {
        message.insert(
            "reasoning_content".to_string(),
            Value::String(reasoning_parts.join("\n\n")),
        );
    }
    if !tool_calls.is_empty() {
        message.insert("tool_calls".to_string(), Value::Array(tool_calls));
    }
    if !output_items.is_empty() {
        message.insert(
            "native".to_string(),
            json!({
                "openai_responses": {
                    "responseId": response.get("id"),
                    "output": output_items,
                }
            }),
        );
    }

    let finish_reason = if message.contains_key("tool_calls") {
        "tool_calls".to_string()
    } else {
        "stop".to_string()
    };

    let mut choice = Map::new();
    choice.insert(
        "index".to_string(),
        Value::Number(serde_json::Number::from(0)),
    );
    choice.insert("message".to_string(), Value::Object(message));
    choice.insert("finish_reason".to_string(), Value::String(finish_reason));

    let mut normalized = Map::new();
    normalized.insert(
        "id".to_string(),
        response
            .get("id")
            .cloned()
            .unwrap_or_else(|| Value::String("openai-responses-chat-completion".to_string())),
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

    if let Some(usage) = map_openai_responses_usage(response.get("usage")) {
        normalized.insert("usage".to_string(), usage);
    }

    ChatCompletionRepositoryGenerateResponse::new(Value::Object(normalized), report)
}

fn map_openai_responses_usage(raw_usage: Option<&Value>) -> Option<Value> {
    let usage = raw_usage?.as_object()?;

    let prompt_tokens = usage
        .get("input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let completion_tokens = usage
        .get("output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let total_tokens = usage
        .get("total_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(prompt_tokens + completion_tokens);

    Some(json!({
        "prompt_tokens": prompt_tokens,
        "completion_tokens": completion_tokens,
        "total_tokens": total_tokens,
    }))
}

