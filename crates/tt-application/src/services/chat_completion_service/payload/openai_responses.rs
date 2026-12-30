use serde_json::{Map, Number, Value, json};

use crate::errors::ApplicationError;
use tt_ports::repositories::chat_completion_repository::CHAT_COMPLETION_PROVIDER_STATE_FIELD;

use super::openai_reasoning::normalize_openai_reasoning_effort;

mod input;

use input::build_input_items;

const REASONING_ENCRYPTED_CONTENT: &str = "reasoning.encrypted_content";

pub(super) fn build(payload: Map<String, Value>) -> Result<(String, Value), ApplicationError> {
    let request = build_openai_responses_payload(&payload)?;

    let mut upstream_payload = Value::Object(request);
    copy_internal_provider_state(&payload, &mut upstream_payload)?;
    finalize_openai_responses_payload(&mut upstream_payload)?;

    Ok(("/responses".to_string(), upstream_payload))
}

fn build_openai_responses_payload(
    payload: &Map<String, Value>,
) -> Result<Map<String, Value>, ApplicationError> {
    let model = payload
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ApplicationError::ValidationError(
                "OpenAI Responses request is missing model".to_string(),
            )
        })?;

    let previous_response_id = non_empty_string(payload.get("previous_response_id"));
    let input = build_input_items(payload.get("messages"), previous_response_id.is_some())?;

    let mut request = Map::new();
    request.insert("model".to_string(), Value::String(model.to_string()));
    request.insert("input".to_string(), Value::Array(input));
    request.insert(
        "store".to_string(),
        payload
            .get("store")
            .filter(|value| !value.is_null())
            .cloned()
            .unwrap_or(Value::Bool(false)),
    );

    for key in [
        "stream",
        "temperature",
        "top_p",
        "seed",
        "metadata",
        "parallel_tool_calls",
        "include",
    ] {
        if let Some(value) = payload.get(key).filter(|value| !value.is_null()) {
            request.insert(key.to_string(), value.clone());
        }
    }
    if let Some(previous_response_id) = previous_response_id {
        request.insert(
            "previous_response_id".to_string(),
            Value::String(previous_response_id),
        );
    }

    if let Some(max_tokens) = payload
        .get("max_tokens")
        .or_else(|| payload.get("max_completion_tokens"))
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
    {
        request.insert(
            "max_output_tokens".to_string(),
            Value::Number(Number::from(max_tokens)),
        );
    }

    if let Some(reasoning_effort) = payload
        .get("reasoning_effort")
        .and_then(Value::as_str)
        .and_then(|value| normalize_openai_reasoning_effort(value, model))
    {
        request.insert(
            "reasoning".to_string(),
            json!({ "effort": reasoning_effort }),
        );
    }

    if let Some(verbosity) = payload
        .get("verbosity")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty() && !value.eq_ignore_ascii_case("auto"))
    {
        request.insert("text".to_string(), json!({ "verbosity": verbosity }));
    }

    if let Some(tools) = payload.get("tools").and_then(Value::as_array)
        && !tools.is_empty()
    {
        request.insert(
            "tools".to_string(),
            Value::Array(map_openai_tools_to_responses(tools)),
        );

        if let Some(tool_choice) = payload.get("tool_choice") {
            request.insert(
                "tool_choice".to_string(),
                map_openai_tool_choice_to_responses(tool_choice.clone()),
            );
        }
    }

    ensure_reasoning_encrypted_include(&mut request)?;

    Ok(request)
}

fn copy_internal_provider_state(
    source: &Map<String, Value>,
    upstream_payload: &mut Value,
) -> Result<(), ApplicationError> {
    let Some(provider_state) = source.get(CHAT_COMPLETION_PROVIDER_STATE_FIELD) else {
        return Ok(());
    };
    let object = upstream_payload.as_object_mut().ok_or_else(|| {
        ApplicationError::InternalError("OpenAI Responses payload must be an object".to_string())
    })?;
    object.insert(
        CHAT_COMPLETION_PROVIDER_STATE_FIELD.to_string(),
        provider_state.clone(),
    );
    Ok(())
}

fn finalize_openai_responses_payload(payload: &mut Value) -> Result<(), ApplicationError> {
    let object = payload.as_object_mut().ok_or_else(|| {
        ApplicationError::InternalError("OpenAI Responses payload must be an object".to_string())
    })?;

    validate_openai_responses_payload(object)?;
    ensure_reasoning_encrypted_include(object)?;
    validate_openai_responses_payload(object)
}

fn validate_openai_responses_payload(object: &Map<String, Value>) -> Result<(), ApplicationError> {
    non_empty_string(object.get("model")).ok_or_else(|| {
        ApplicationError::ValidationError("OpenAI Responses payload is missing model".to_string())
    })?;

    if object.get("input").and_then(Value::as_array).is_none() {
        return Err(ApplicationError::ValidationError(
            "OpenAI Responses payload is missing input array".to_string(),
        ));
    }

    if let Some(store) = object.get("store")
        && !store.is_boolean()
    {
        return Err(ApplicationError::ValidationError(
            "OpenAI Responses store must be a boolean".to_string(),
        ));
    }

    if let Some(include) = object.get("include") {
        validate_include(include)?;
    }

    Ok(())
}

fn ensure_reasoning_encrypted_include(
    object: &mut Map<String, Value>,
) -> Result<(), ApplicationError> {
    let entry = object
        .entry("include".to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    let items = entry.as_array_mut().ok_or_else(|| {
        ApplicationError::ValidationError("OpenAI Responses include must be an array".to_string())
    })?;
    let encrypted = Value::String(REASONING_ENCRYPTED_CONTENT.to_string());
    if !items.iter().any(|item| item == &encrypted) {
        items.push(encrypted);
    }

    Ok(())
}

fn validate_include(include: &Value) -> Result<(), ApplicationError> {
    let items = include.as_array().ok_or_else(|| {
        ApplicationError::ValidationError("OpenAI Responses include must be an array".to_string())
    })?;

    if items.iter().all(Value::is_string) {
        Ok(())
    } else {
        Err(ApplicationError::ValidationError(
            "OpenAI Responses include entries must be strings".to_string(),
        ))
    }
}

fn non_empty_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn map_openai_tools_to_responses(tools: &[Value]) -> Vec<Value> {
    tools
        .iter()
        .filter_map(|tool| tool.as_object())
        .map(|tool| {
            let tool_type = tool.get("type").and_then(Value::as_str).unwrap_or_default();

            if tool_type != "function" {
                return Value::Object(tool.clone());
            }

            let strict = tool
                .get("strict")
                .and_then(Value::as_bool)
                .or_else(|| {
                    tool.get("function")
                        .and_then(Value::as_object)
                        .and_then(|f| f.get("strict"))
                        .and_then(Value::as_bool)
                })
                .unwrap_or(false);

            if let Some(function) = tool.get("function").and_then(Value::as_object) {
                let mut mapped = Map::new();
                mapped.insert("type".to_string(), Value::String("function".to_string()));
                if let Some(name) = function.get("name").and_then(Value::as_str) {
                    mapped.insert("name".to_string(), Value::String(name.to_string()));
                }
                if let Some(description) = function.get("description").and_then(Value::as_str) {
                    mapped.insert(
                        "description".to_string(),
                        Value::String(description.to_string()),
                    );
                }
                if let Some(parameters) = function.get("parameters") {
                    mapped.insert("parameters".to_string(), parameters.clone());
                }
                mapped.insert("strict".to_string(), Value::Bool(strict));
                return Value::Object(mapped);
            }

            let mut mapped = Map::new();
            mapped.insert("type".to_string(), Value::String("function".to_string()));
            if let Some(name) = tool.get("name").and_then(Value::as_str) {
                mapped.insert("name".to_string(), Value::String(name.to_string()));
            }
            if let Some(description) = tool.get("description").and_then(Value::as_str) {
                mapped.insert(
                    "description".to_string(),
                    Value::String(description.to_string()),
                );
            }
            if let Some(parameters) = tool.get("parameters") {
                mapped.insert("parameters".to_string(), parameters.clone());
            }
            mapped.insert("strict".to_string(), Value::Bool(strict));
            Value::Object(mapped)
        })
        .collect()
}

fn map_openai_tool_choice_to_responses(tool_choice: Value) -> Value {
    let Value::Object(object) = tool_choice else {
        return tool_choice;
    };

    let tool_type = object
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();

    if tool_type == "function" {
        if let Some(function) = object.get("function").and_then(Value::as_object)
            && let Some(name) = function.get("name").and_then(Value::as_str)
        {
            return json!({
                "type": "function",
                "name": name,
            });
        }

        if object.get("name").and_then(Value::as_str).is_some() {
            return Value::Object(object);
        }
    }

    if tool_type == "allowed_tools" {
        let mut mapped = object.clone();
        if let Some(tools) = mapped.get_mut("tools").and_then(Value::as_array_mut) {
            for tool in tools.iter_mut() {
                let Value::Object(tool_object) = tool else {
                    continue;
                };
                if tool_object.get("type").and_then(Value::as_str) != Some("function") {
                    continue;
                }
                if tool_object.get("name").and_then(Value::as_str).is_some() {
                    continue;
                }
                if let Some(function) = tool_object.get("function").and_then(Value::as_object)
                    && let Some(name) = function.get("name").and_then(Value::as_str)
                {
                    tool_object.insert("name".to_string(), Value::String(name.to_string()));
                }
                tool_object.remove("function");
            }
        }
        return Value::Object(mapped);
    }

    Value::Object(object)
}

#[cfg(test)]
mod tests;
