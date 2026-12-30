use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_completion_repository::ChatCompletionStreamSender;

use super::terminal_response_from_event;

pub(super) struct ResponsesStreamState {
    created: u64,
    model: String,
    response_id: Option<String>,
    sent_role: bool,
    saw_tool_call: bool,
    done_sent: bool,
}

impl ResponsesStreamState {
    pub(super) fn new(model: String) -> Self {
        Self {
            created: current_unix_timestamp(),
            model,
            response_id: None,
            sent_role: false,
            saw_tool_call: false,
            done_sent: false,
        }
    }

    pub(super) fn handle_event(
        &mut self,
        sender: &ChatCompletionStreamSender,
        event: &Value,
    ) -> Result<(), DomainError> {
        if self.done_sent {
            return Ok(());
        }

        if terminal_response_from_event(event)?.is_some() {
            let finish_reason = if self.saw_tool_call {
                "tool_calls"
            } else {
                "stop"
            };

            self.send_delta(sender, json!({}), Some(finish_reason));
            let _ = sender.send("[DONE]".to_string());
            self.done_sent = true;
            return Ok(());
        }

        if let Some(response_id) = event
            .get("response_id")
            .and_then(Value::as_str)
            .or_else(|| event.pointer("/response/id").and_then(Value::as_str))
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            self.response_id = Some(response_id.to_string());
        }

        if let Some(event_type) = event.get("type").and_then(Value::as_str) {
            match event_type {
                "response.output_text.delta" | "response.text.delta" | "response.refusal.delta" => {
                    if let Some(delta) = event.get("delta").and_then(Value::as_str)
                        && !delta.is_empty()
                    {
                        self.send_delta(sender, json!({ "content": delta }), None);
                    }
                }
                "response.reasoning_text.delta"
                | "response.reasoning_summary_text.delta"
                | "response.reasoning.delta" => {
                    if let Some(delta) = event.get("delta").and_then(Value::as_str)
                        && !delta.is_empty()
                    {
                        self.send_delta(sender, json!({ "reasoning_content": delta }), None);
                    }
                }
                "response.output_item.done" => {
                    let Some(item) = event.get("item").and_then(Value::as_object) else {
                        return Ok(());
                    };

                    if item.get("type").and_then(Value::as_str) != Some("function_call") {
                        return Ok(());
                    }

                    let call_id = item
                        .get("call_id")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|value| !value.is_empty());
                    let name = item
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|value| !value.is_empty());
                    let arguments = item
                        .get("arguments")
                        .and_then(Value::as_str)
                        .unwrap_or_default();

                    let (Some(call_id), Some(name)) = (call_id, name) else {
                        return Ok(());
                    };

                    self.saw_tool_call = true;

                    let output_index = event
                        .get("output_index")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;

                    self.send_delta(
                        sender,
                        json!({
                            "tool_calls": [{
                                "index": output_index,
                                "id": call_id,
                                "type": "function",
                                "function": {
                                    "name": name,
                                    "arguments": arguments
                                }
                            }]
                        }),
                        None,
                    );
                }
                _ => {}
            }
        }

        Ok(())
    }

    pub(super) fn ensure_completed(&self, cancelled: bool) -> Result<(), DomainError> {
        if self.done_sent || cancelled {
            return Ok(());
        }

        Err(DomainError::transient(
            "OpenAI Responses stream closed before response.completed".to_string(),
        ))
    }

    fn send_delta(
        &mut self,
        sender: &ChatCompletionStreamSender,
        delta: Value,
        finish_reason: Option<&str>,
    ) {
        if !self.sent_role {
            self.sent_role = true;
            let role_chunk = self.build_chunk(json!({ "role": "assistant" }), None);
            if let Ok(payload) = serde_json::to_string(&role_chunk) {
                let _ = sender.send(payload);
            }
        }

        let chunk = self.build_chunk(delta, finish_reason);
        if let Ok(payload) = serde_json::to_string(&chunk) {
            let _ = sender.send(payload);
        }
    }

    fn build_chunk(&self, delta: Value, finish_reason: Option<&str>) -> Value {
        let id = self
            .response_id
            .clone()
            .unwrap_or_else(|| "openai-responses-stream".to_string());

        json!({
            "id": id,
            "object": "chat.completion.chunk",
            "created": self.created,
            "model": self.model,
            "choices": [{
                "index": 0,
                "delta": delta,
                "finish_reason": finish_reason
            }]
        })
    }
}

fn current_unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

