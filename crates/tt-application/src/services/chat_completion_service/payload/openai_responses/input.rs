use std::collections::HashSet;

use serde_json::{Map, Value, json};

use crate::errors::ApplicationError;

use super::super::content_parts::{InputPart, MediaPart, MediaSource, parse_openai_chat_content};
use super::super::shared::message_content_to_text;
use super::super::tool_calls::message_tool_call_id;
use super::non_empty_string;

pub(super) fn build_input_items(
    messages: Option<&Value>,
    allow_orphan_tool_outputs: bool,
) -> Result<Vec<Value>, ApplicationError> {
    let Some(messages) = messages else {
        return Ok(Vec::new());
    };

    if let Some(prompt) = messages.as_str() {
        return Ok(vec![json!({
            "role": "user",
            "content": prompt,
        })]);
    }

    let entries = messages.as_array().ok_or_else(|| {
        ApplicationError::ValidationError(
            "OpenAI Responses messages must be a string or an array".to_string(),
        )
    })?;

    ResponsesTranscriptCompiler {
        allow_orphan_tool_outputs,
        ..Default::default()
    }
    .compile(entries)
}

#[derive(Default)]
struct ResponsesTranscriptCompiler {
    input: Vec<Value>,
    function_call_ids: HashSet<String>,
    allow_orphan_tool_outputs: bool,
}

impl ResponsesTranscriptCompiler {
    fn compile(mut self, entries: &[Value]) -> Result<Vec<Value>, ApplicationError> {
        for entry in entries {
            let message = entry.as_object().ok_or_else(|| {
                ApplicationError::ValidationError(
                    "OpenAI Responses message entry must be an object".to_string(),
                )
            })?;
            self.compile_message(message)?;
        }

        Ok(self.input)
    }

    fn compile_message(&mut self, message: &Map<String, Value>) -> Result<(), ApplicationError> {
        let role = non_empty_string(message.get("role"))
            .map(|role| role.to_ascii_lowercase())
            .ok_or_else(|| {
                ApplicationError::ValidationError(
                    "OpenAI Responses message entry is missing role".to_string(),
                )
            })?;

        match role.as_str() {
            "assistant" => self.compile_assistant_message(message),
            "tool" | "function" => self.compile_tool_message(message),
            "system" => {
                self.input.push(json!({
                    "role": "developer",
                    "content": responses_input_message_content(message.get("content"), false)?,
                }));
                Ok(())
            }
            "developer" | "user" => {
                self.input.push(json!({
                    "role": role,
                    "content": responses_input_message_content(
                        message.get("content"),
                        role == "user",
                    )?,
                }));
                Ok(())
            }
            other => Err(ApplicationError::ValidationError(format!(
                "OpenAI Responses message role is unsupported: {other}"
            ))),
        }
    }

    fn compile_assistant_message(
        &mut self,
        message: &Map<String, Value>,
    ) -> Result<(), ApplicationError> {
        if let Some(native_output) = message_native_openai_responses_output(message)? {
            for item in native_output {
                self.remember_function_call_item(&item)?;
                self.input.push(item);
            }
            return Ok(());
        }

        let text = message_content_to_text(message.get("content"));
        if !text.trim().is_empty() {
            self.input.push(json!({
                "type": "message",
                "role": "assistant",
                "content": [{ "type": "output_text", "text": text }],
            }));
        }

        for call in assistant_function_calls(message.get("tool_calls"))? {
            self.function_call_ids.insert(call.call_id.clone());
            self.input.push(call.into_responses_item());
        }

        Ok(())
    }

    fn compile_tool_message(
        &mut self,
        message: &Map<String, Value>,
    ) -> Result<(), ApplicationError> {
        let call_id = message_tool_call_id(message).ok_or_else(|| {
            ApplicationError::ValidationError(
                "Tool message is missing tool_call_id required for Responses function_call_output"
                    .to_string(),
            )
        })?;

        if !self.allow_orphan_tool_outputs && !self.function_call_ids.contains(&call_id) {
            return Err(ApplicationError::ValidationError(format!(
                "Responses function_call_output references call_id without preceding function_call: {call_id}"
            )));
        }

        self.input.push(json!({
            "type": "function_call_output",
            "call_id": call_id,
            "output": message_content_to_text(message.get("content")),
        }));

        Ok(())
    }

    fn remember_function_call_item(&mut self, item: &Value) -> Result<(), ApplicationError> {
        let object = item.as_object().ok_or_else(|| {
            ApplicationError::ValidationError(
                "OpenAI Responses native output item must be an object".to_string(),
            )
        })?;

        if object.get("type").and_then(Value::as_str) != Some("function_call") {
            return Ok(());
        }

        let call_id = non_empty_string(object.get("call_id")).ok_or_else(|| {
            ApplicationError::ValidationError(
                "OpenAI Responses native function_call item is missing call_id".to_string(),
            )
        })?;
        self.function_call_ids.insert(call_id);

        Ok(())
    }
}

enum ResponsesInputContentPart {
    Text(String),
    Block(Value),
}

fn responses_input_message_content(
    content: Option<&Value>,
    allow_images: bool,
) -> Result<Value, ApplicationError> {
    let parts = parse_openai_chat_content(content)?;

    let mut text = String::new();
    let mut blocks = Vec::with_capacity(parts.len());
    let mut has_blocks = false;

    for part in &parts {
        match responses_input_content_part(part, allow_images)? {
            ResponsesInputContentPart::Text(fragment) => {
                text.push_str(&fragment);
                if !fragment.is_empty() {
                    blocks.push(json!({
                        "type": "input_text",
                        "text": fragment,
                    }));
                }
            }
            ResponsesInputContentPart::Block(block) => {
                has_blocks = true;
                blocks.push(block);
            }
        }
    }

    if !has_blocks {
        return Ok(Value::String(text));
    }

    Ok(Value::Array(blocks))
}

fn responses_input_content_part(
    part: &InputPart,
    allow_images: bool,
) -> Result<ResponsesInputContentPart, ApplicationError> {
    match part {
        InputPart::Text(fragment) => Ok(ResponsesInputContentPart::Text(fragment.clone())),
        InputPart::Image(media) => Ok(ResponsesInputContentPart::Block(responses_input_image(
            media,
            allow_images,
        )?)),
        InputPart::Audio(_) | InputPart::Video(_) => Err(ApplicationError::ValidationError(
            "OpenAI Responses translator does not support audio or video content parts".to_string(),
        )),
        InputPart::Unknown { ty, value } => responses_unknown_input_content_part(ty, value),
    }
}

fn responses_input_image(media: &MediaPart, allow_images: bool) -> Result<Value, ApplicationError> {
    ensure_user_image_content_allowed(allow_images)?;

    let mut block = Map::new();
    block.insert("type".to_string(), Value::String("input_image".to_string()));
    match &media.source {
        MediaSource::DataUrl { mime_type, data } => {
            block.insert(
                "image_url".to_string(),
                Value::String(format!("data:{mime_type};base64,{data}")),
            );
        }
        MediaSource::Url(url) => {
            block.insert("image_url".to_string(), Value::String(url.clone()));
        }
        MediaSource::FileId(file_id) => {
            block.insert("file_id".to_string(), Value::String(file_id.clone()));
        }
    }
    if let Some(detail) = &media.detail {
        block.insert("detail".to_string(), Value::String(detail.clone()));
    }

    Ok(Value::Object(block))
}

fn responses_unknown_input_content_part(
    ty: &Option<String>,
    value: &Value,
) -> Result<ResponsesInputContentPart, ApplicationError> {
    if matches!(ty.as_deref(), Some("input_file" | "file")) {
        return Err(ApplicationError::ValidationError(
            "OpenAI Responses translator does not support file content parts yet".to_string(),
        ));
    }

    unknown_text(value)
        .map(|text| ResponsesInputContentPart::Text(text.to_string()))
        .ok_or_else(|| {
            ApplicationError::ValidationError(match ty.as_deref() {
                Some(ty) => format!("OpenAI Responses content part type is unsupported: {ty}"),
                None => "OpenAI Responses content part is unsupported".to_string(),
            })
        })
}

fn ensure_user_image_content_allowed(allow_images: bool) -> Result<(), ApplicationError> {
    if allow_images {
        return Ok(());
    }

    Err(ApplicationError::ValidationError(
        "OpenAI Responses image content is only supported on user messages".to_string(),
    ))
}

fn unknown_text(value: &Value) -> Option<&str> {
    value.as_object().and_then(|object| {
        object
            .get("text")
            .or_else(|| object.get("content"))
            .and_then(Value::as_str)
    })
}

struct ResponsesFunctionCall {
    call_id: String,
    name: String,
    arguments: String,
}

impl ResponsesFunctionCall {
    fn into_responses_item(self) -> Value {
        json!({
            "type": "function_call",
            "call_id": self.call_id,
            "name": self.name,
            "arguments": self.arguments,
        })
    }
}

fn assistant_function_calls(
    value: Option<&Value>,
) -> Result<Vec<ResponsesFunctionCall>, ApplicationError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };

    let calls = value.as_array().ok_or_else(|| {
        ApplicationError::ValidationError(
            "Assistant tool_calls must be an array for OpenAI Responses".to_string(),
        )
    })?;

    calls
        .iter()
        .map(|call| {
            let object = call.as_object().ok_or_else(|| {
                ApplicationError::ValidationError(
                    "Assistant tool_call entry must be an object".to_string(),
                )
            })?;
            let function = object
                .get("function")
                .and_then(Value::as_object)
                .ok_or_else(|| {
                    ApplicationError::ValidationError(
                        "Assistant tool_call entry is missing function".to_string(),
                    )
                })?;

            let call_id = non_empty_string(object.get("id")).ok_or_else(|| {
                ApplicationError::ValidationError(
                    "Assistant tool_call entry is missing id".to_string(),
                )
            })?;
            let name = non_empty_string(function.get("name")).ok_or_else(|| {
                ApplicationError::ValidationError(
                    "Assistant tool_call function is missing name".to_string(),
                )
            })?;
            let arguments = function_call_arguments(function.get("arguments"))?;

            Ok(ResponsesFunctionCall {
                call_id,
                name,
                arguments,
            })
        })
        .collect()
}

fn function_call_arguments(value: Option<&Value>) -> Result<String, ApplicationError> {
    match value {
        Some(Value::String(arguments)) => Ok(arguments.clone()),
        Some(Value::Null) | None => Ok("{}".to_string()),
        Some(value) => serde_json::to_string(value).map_err(|error| {
            ApplicationError::ValidationError(format!(
                "Assistant tool_call arguments are not serializable: {error}"
            ))
        }),
    }
}

fn message_native_openai_responses_output(
    message: &Map<String, Value>,
) -> Result<Option<Vec<Value>>, ApplicationError> {
    let Some(native) = message.get("native") else {
        return Ok(None);
    };
    let Some(openai_responses) = native.get("openai_responses") else {
        return Ok(None);
    };

    let output = openai_responses
        .get("output")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| {
            ApplicationError::ValidationError(
                "OpenAI Responses native metadata is missing output array".to_string(),
            )
        })?;

    Ok(Some(output))
}

