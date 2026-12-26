use serde_json::{Map, Value};

use crate::errors::ApplicationError;
use tt_ports::repositories::chat_completion_repository::ChatCompletionSource;

mod claude;
mod claude_messages;
mod content_parts;
mod custom;
mod gemini_interactions;
mod openai;
mod openai_reasoning;
mod openai_responses;
mod prompt_post_processing;
mod shared;
mod tool_calls;
mod tool_choice;

/// Turn the frontend payload into the upstream endpoint path and request body.
///
/// The only source is `Custom`; `custom_api_format` picks the wire format
/// (OpenAI-compatible chat completions, OpenAI Responses, Claude Messages,
/// Gemini Interactions).
pub(super) fn build_payload(
    source: ChatCompletionSource,
    payload: Map<String, Value>,
) -> Result<(String, Value), ApplicationError> {
    let mut payload = payload;

    prompt_post_processing::apply_custom_prompt_post_processing(&mut payload);

    match source {
        ChatCompletionSource::Custom => custom::build(payload),
    }
}

pub(super) fn validate_upstream_tool_transcript(
    endpoint_path: &str,
    upstream_payload: &Value,
) -> Result<(), ApplicationError> {
    if endpoint_path != "/chat/completions" {
        return Ok(());
    }

    tool_calls::validate_openai_chat_tool_transcript(upstream_payload.get("messages"), false)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::build_payload;
    use tt_ports::repositories::chat_completion_repository::ChatCompletionSource;

    #[test]
    fn custom_openai_responses_replays_native_function_call_through_payload_boundary() {
        let payload = json!({
            "chat_completion_source": "custom",
            "custom_api_format": "openai_responses",
            "model": "gpt-5",
            "messages": [
                { "role": "user", "content": "hi" },
                {
                    "role": "assistant",
                    "content": "",
                    "native": {
                        "openai_responses": {
                            "responseId": "resp_1",
                            "output": [{
                                "id": "fc_1",
                                "type": "function_call",
                                "call_id": "call_1",
                                "name": "workspace_write_file",
                                "arguments": "{\"path\":\"output/main.md\",\"content\":\"hi\"}"
                            }]
                        }
                    }
                },
                { "role": "tool", "tool_call_id": "call_1", "content": "ok" }
            ]
        })
        .as_object()
        .cloned()
        .expect("payload must be object");

        let (endpoint, upstream) =
            build_payload(ChatCompletionSource::Custom, payload).expect("payload should build");

        assert_eq!(endpoint, "/responses");
        let input = upstream
            .get("input")
            .and_then(Value::as_array)
            .expect("responses input should exist");
        assert_eq!(input[1]["type"], "function_call");
        assert_eq!(input[1]["call_id"], "call_1");
        assert_eq!(input[2]["type"], "function_call_output");
        assert_eq!(input[2]["call_id"], "call_1");
    }

    #[test]
    fn multimodal_custom_requests_translate_for_openai_claude_and_gemini() {
        use crate::services::generation::machine::Operation;
        use crate::services::generation::request;
        use crate::services::prompt_assembly::{AttachmentKind, ChatAttachment, ChatCompletionSettings, OutgoingMessage};

        let data_url = "data:image/png;base64,iVBORw0KGgo=";
        let messages = vec![
            OutgoingMessage {
                role: "system".to_string(),
                content: "sys".to_string(),
                name: None,
                attachments: Vec::new(),
                source: String::new(),
            },
            OutgoingMessage {
                role: "user".to_string(),
                content: "what is this?".to_string(),
                name: None,
                attachments: vec![ChatAttachment {
                    id: "img-1".to_string(),
                    kind: AttachmentKind::Image,
                    name: "screen.png".to_string(),
                    mime_type: "image/png".to_string(),
                    data_url: Some(data_url.to_string()),
                    text_content: None,
                }],
                source: String::new(),
            },
        ];

        for (format, endpoint) in [
            ("openai_compat", "/chat/completions"),
            ("claude_messages", "/messages"),
            ("gemini_interactions", "/interactions"),
        ] {
            let document = json!({
                "custom_model": "test-model",
                "custom_url": "http://localhost:1234/v1",
                "custom_api_format": format,
                "openai_max_tokens": 300,
                "power_user": { "custom_stopping_strings": "[]" }
            });
            let settings = ChatCompletionSettings::from_documents(None, &document);
            let prepared = request::prepare(
                &document,
                &settings,
                Operation::Normal,
                messages.clone(),
                &|text| text.to_string(),
            )
            .unwrap_or_else(|error| panic!("{format} prepare failed: {error}"));
            let (built_endpoint, upstream) = build_payload(ChatCompletionSource::Custom, prepared.payload)
                .unwrap_or_else(|error| panic!("{format} payload build failed: {error}"));
            assert_eq!(built_endpoint, endpoint, "{format}");
            let serialized = serde_json::to_string(&upstream).expect("upstream json");
            assert!(serialized.contains("iVBORw0KGgo="), "{format} lost the image data: {serialized}");
            if format == "openai_compat" {
                assert_eq!(
                    upstream["messages"][1]["content"][1],
                    json!({ "type": "image_url", "image_url": { "url": data_url } }),
                    "OpenAI-compatible keeps the multimodal array"
                );
            }
        }
    }

    #[test]
    fn custom_openai_responses_rejects_orphan_tool_output_through_payload_boundary() {
        let payload = json!({
            "chat_completion_source": "custom",
            "custom_api_format": "openai_responses",
            "model": "gpt-5",
            "messages": [
                { "role": "user", "content": "hi" },
                { "role": "tool", "tool_call_id": "call_1", "content": "orphan" }
            ]
        })
        .as_object()
        .cloned()
        .expect("payload must be object");

        let error = build_payload(ChatCompletionSource::Custom, payload)
            .expect_err("orphan tool output must fail");

        assert!(
            error
                .to_string()
                .contains("without preceding function_call")
        );
    }
}
