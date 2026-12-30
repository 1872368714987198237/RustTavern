use serde_json::{Map, Value, json};

use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_completion_repository::{
    ChatCompletionNormalizationReport, ChatCompletionRepositoryGenerateResponse,
};

use super::{
    as_non_empty_str, build_openai_tool_call, current_unix_timestamp, extract_reasoning_texts,
    to_openai_arguments,
};

pub(super) fn normalize_gemini_interactions_response(
    response: Value,
) -> Result<ChatCompletionRepositoryGenerateResponse, DomainError> {
    let status = response
        .get("status")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            DomainError::InternalError("Gemini Interactions response is missing status".to_string())
        })?;

    let incomplete = match status {
        "completed" | "requires_action" => false,
        "incomplete" => true,
        "failed" => {
            let message = response
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("Gemini Interactions response failed");
            return Err(DomainError::InternalError(message.to_string()));
        }
        other => {
            return Err(DomainError::InternalError(format!(
                "Gemini Interactions response did not complete (status: {other})"
            )));
        }
    };

    let steps = response
        .get("steps")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| {
            DomainError::InternalError(
                "Gemini Interactions response is missing steps array".to_string(),
            )
        })?;
    if steps.is_empty() {
        return Err(DomainError::InternalError(
            "Gemini Interactions response contains no output steps".to_string(),
        ));
    }

    let mut text = String::new();
    let mut reasoning_parts = Vec::new();
    let mut tool_calls = Vec::new();

    for (index, step) in steps.iter().enumerate() {
        let step_object = step.as_object().ok_or_else(|| {
            DomainError::InternalError(format!(
                "Gemini Interactions step {index} must be an object"
            ))
        })?;
        let step_type = step_object
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                DomainError::InternalError(format!(
                    "Gemini Interactions step {index} is missing type"
                ))
            })?;

        match step_type {
            "model_output" => {
                let content = step_object
                    .get("content")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        DomainError::InternalError(format!(
                            "Gemini Interactions model_output step {index} is missing content array"
                        ))
                    })?;

                for (content_index, block) in content.iter().enumerate() {
                    let block = block.as_object().ok_or_else(|| {
                        DomainError::InternalError(format!(
                            "Gemini Interactions model_output content {content_index} in step {index} must be an object"
                        ))
                    })?;
                    match block.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            let fragment = block.get("text").and_then(Value::as_str).ok_or_else(
                                || {
                                    DomainError::InternalError(format!(
                                        "Gemini Interactions text content {content_index} in step {index} is missing text"
                                    ))
                                },
                            )?;
                            text.push_str(fragment);
                        }
                        Some(other) => {
                            return Err(DomainError::InternalError(format!(
                                "Gemini Interactions model_output content type is unsupported: {other}"
                            )));
                        }
                        None => {
                            return Err(DomainError::InternalError(format!(
                                "Gemini Interactions model_output content {content_index} in step {index} is missing type"
                            )));
                        }
                    }
                }
            }
            "thought" => {
                reasoning_parts.extend(extract_reasoning_texts(step_object));
            }
            "function_call" => {
                let id = as_non_empty_str(step_object.get("id")).ok_or_else(|| {
                    DomainError::InternalError(format!(
                        "Gemini Interactions function_call step {index} is missing id"
                    ))
                })?;
                let name = as_non_empty_str(step_object.get("name")).ok_or_else(|| {
                    DomainError::InternalError(format!(
                        "Gemini Interactions function_call step {index} is missing name"
                    ))
                })?;
                let arguments = step_object
                    .get("arguments")
                    .and_then(Value::as_object)
                    .cloned()
                    .ok_or_else(|| {
                        DomainError::InternalError(format!(
                            "Gemini Interactions function_call step {index} is missing arguments object"
                        ))
                    })?;
                let arguments = to_openai_arguments(Value::Object(arguments));
                let signature = step_object.get("signature").and_then(Value::as_str);

                tool_calls.push(build_openai_tool_call(id, name, arguments, signature));
            }
            _ => {}
        }
    }

    let has_tool_calls = !tool_calls.is_empty();
    if text.is_empty() && !has_tool_calls {
        return Err(DomainError::InternalError(
            "Gemini Interactions response contains no consumable model output".to_string(),
        ));
    }

    let mut message = Map::new();
    message.insert("role".to_string(), Value::String("assistant".to_string()));
    message.insert("content".to_string(), Value::String(text));
    if !reasoning_parts.is_empty() {
        message.insert(
            "reasoning_content".to_string(),
            Value::String(reasoning_parts.join("\n\n")),
        );
    }
    if has_tool_calls {
        message.insert("tool_calls".to_string(), Value::Array(tool_calls));
    }
    message.insert(
        "native".to_string(),
        json!({ "gemini_interactions": { "steps": steps } }),
    );

    let finish_reason = if has_tool_calls {
        "tool_calls".to_string()
    } else if incomplete {
        "length".to_string()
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
            .unwrap_or_else(|| Value::String("gemini-interactions-chat-completion".to_string())),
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

    if let Some(usage) = map_gemini_interactions_usage(response.get("usage")) {
        normalized.insert("usage".to_string(), usage);
    }

    Ok(ChatCompletionRepositoryGenerateResponse::new(
        Value::Object(normalized),
        ChatCompletionNormalizationReport::default(),
    ))
}

pub(super) fn map_gemini_interactions_usage(raw_usage: Option<&Value>) -> Option<Value> {
    let usage = raw_usage?.as_object()?;

    let prompt_tokens = usage
        .get("total_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let output_tokens = usage
        .get("total_output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let thought_tokens = usage
        .get("total_thought_tokens")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let completion_tokens = output_tokens + thought_tokens;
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

