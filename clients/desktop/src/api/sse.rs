//! Generation stream frames and global `/api/v1/events` frames.

use serde::Deserialize;
use serde_json::Value;

use crate::sse::SseMessage;

/// One frame of a generation stream (`GenerationEvent`, `type`-tagged).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamFrame {
    Started,
    Delta {
        text: String,
        reasoning: String,
    },
    Done {
        text: String,
        message_index: Option<usize>,
    },
    Error {
        code: String,
        message: String,
    },
    /// A tool call the host is about to run (`delegated`: the client must
    /// answer it; this client only shows it).
    ToolCallRequest {
        call_id: String,
        name: String,
        arguments: String,
        delegated: bool,
    },
    /// The outcome of one executed tool call.
    ToolResult {
        call_id: String,
        name: String,
        ok: bool,
        content: String,
        data: Value,
        card_kind: Option<String>,
    },
    /// The generation engine scheduled an automatic retry after a failed or
    /// empty attempt.
    RetryScheduled {
        attempt: u32,
        max_retries: u32,
        delay_ms: u64,
        reason: String,
        observed_tokens: Option<u32>,
    },
}

impl StreamFrame {
    pub(super) fn parse(json: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(json).ok()?;
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        match value.get("type")?.as_str()? {
            "started" => Some(Self::Started),
            "delta" => Some(Self::Delta {
                text: text("text"),
                reasoning: text("reasoning"),
            }),
            "tool_call_request" => Some(Self::ToolCallRequest {
                call_id: text("call_id"),
                name: text("name"),
                arguments: text("arguments"),
                delegated: value
                    .get("delegated")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            }),
            "tool_result" => Some(Self::ToolResult {
                call_id: text("call_id"),
                name: text("name"),
                ok: value.get("ok").and_then(Value::as_bool).unwrap_or(false),
                content: text("content"),
                data: value.get("data").cloned().unwrap_or(Value::Null),
                card_kind: value
                    .get("card_kind")
                    .and_then(Value::as_str)
                    .filter(|kind| !kind.is_empty())
                    .map(str::to_string),
            }),
            "retry_scheduled" => Some(Self::RetryScheduled {
                attempt: value.get("attempt").and_then(Value::as_u64).unwrap_or(0) as u32,
                max_retries: value
                    .get("max_retries")
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as u32,
                delay_ms: value.get("delay_ms").and_then(Value::as_u64).unwrap_or(0),
                reason: text("reason"),
                observed_tokens: value
                    .get("observed_tokens")
                    .and_then(Value::as_u64)
                    .map(|v| v as u32),
            }),
            // `html`, `tool_call` and `usage` are not shown by this client.
            "done" => Some(Self::Done {
                text: text("text"),
                message_index: value
                    .get("message_index")
                    .and_then(Value::as_u64)
                    .map(|v| v as usize),
            }),
            "error" => Some(Self::Error {
                code: text("code"),
                message: text("message"),
            }),
            _ => None,
        }
    }

    pub(super) fn is_terminal(&self) -> bool {
        matches!(self, Self::Done { .. } | Self::Error { .. })
    }
}

pub(super) fn on_frame(message: &SseMessage) -> Option<StreamFrame> {
    StreamFrame::parse(&message.data)
}

/// Payload of a `resource_changed` frame on `GET /api/v1/events`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct ResourceChanged {
    pub resource: String,
    pub action: String,
    #[serde(alias = "id", alias = "secondary_id")]
    pub target: Option<String>,
    #[serde(alias = "client_id")]
    pub origin_client_id: Option<String>,
    pub generation_id: Option<String>,
    pub timestamp: String,
    pub revision: Option<u64>,
}

/// One frame of the global `/api/v1/events` SSE feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GlobalEvent {
    ResourceChanged(ResourceChanged),
    /// The server could not replay from our revision: refresh open slices.
    Resync { current_revision: Option<u64> },
    Other { event: String, data: String },
}

impl GlobalEvent {
    pub fn parse(message: &SseMessage) -> Option<Self> {
        match message.event.as_deref() {
            Some("resource_changed") => serde_json::from_str::<ResourceChanged>(&message.data)
                .ok()
                .map(Self::ResourceChanged),
            Some("resync") => {
                let current_revision = serde_json::from_str::<Value>(&message.data)
                    .ok()
                    .and_then(|value| {
                        value
                            .get("current_revision")
                            .and_then(Value::as_u64)
                            .or_else(|| value.get("skipped").and_then(Value::as_u64))
                    });
                Some(Self::Resync { current_revision })
            }
            Some(event) => Some(Self::Other {
                event: event.to_string(),
                data: message.data.clone(),
            }),
            None => None,
        }
    }
}

pub(super) fn on_global_event(message: &SseMessage) -> Option<GlobalEvent> {
    GlobalEvent::parse(message)
}
