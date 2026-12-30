use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use tt_ports::repositories::chat_completion_repository::ChatCompletionNormalizationReport;

mod claude;
mod gemini_interactions;
mod openai_responses;

pub(super) use claude::normalize_claude_response;
pub(super) use gemini_interactions::{
    map_gemini_interactions_usage, normalize_gemini_interactions_response,
};
pub(super) use openai_responses::normalize_openai_responses_response;

fn synthetic_tool_call_id(report: &mut ChatCompletionNormalizationReport, index: usize) -> String {
    let id = format!("tool_call_{index}");
    report.record_synthetic_tool_call_id(id.clone());
    id
}

fn current_unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

fn build_openai_tool_call(
    id: &str,
    name: &str,
    arguments: String,
    signature: Option<&str>,
) -> Value {
    let mut tool_call = json!({
        "id": id,
        "type": "function",
        "function": {
            "name": name,
            "arguments": arguments,
        }
    });

    if let Some(signature) = signature
        && let Some(object) = tool_call.as_object_mut()
    {
        object.insert(
            "signature".to_string(),
            Value::String(signature.to_string()),
        );
    }

    tool_call
}

fn as_non_empty_str(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn to_openai_arguments(value: Value) -> String {
    if value.is_string() {
        return value.as_str().unwrap_or_default().to_string();
    }

    serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_string())
}

fn extract_reasoning_texts(object: &Map<String, Value>) -> Vec<String> {
    let mut texts = Vec::new();
    for key in ["text", "thinking", "summary_text", "content", "summary"] {
        if let Some(value) = object.get(key) {
            push_reasoning_texts(&mut texts, value);
        }
    }
    texts
}

fn push_reasoning_texts(texts: &mut Vec<String>, value: &Value) {
    match value {
        Value::String(text) => push_reasoning_text(texts, text),
        Value::Array(items) => {
            for item in items {
                push_reasoning_texts(texts, item);
            }
        }
        Value::Object(object) => {
            for key in ["text", "thinking", "summary_text", "content"] {
                if let Some(value) = object.get(key) {
                    push_reasoning_texts(texts, value);
                }
            }
        }
        _ => {}
    }
}

fn push_reasoning_text(texts: &mut Vec<String>, text: &str) {
    let text = text.trim();
    if !text.is_empty() {
        texts.push(text.to_string());
    }
}


#[cfg(test)]
mod tests;
