//! The `/api/v1` client: request shapes, the `x-tt-invoke` header, the
//! `{"error": {"code", "message"}}` contract, and the generation stream.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use base64::Engine;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::sse::{SseMessage, SseParser};

/// Where the `rusttavern` server listens and how to authenticate.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    /// `http://host:port`, without a trailing slash.
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    /// Start a local `rusttavern` with this client; see `server_launcher`.
    #[serde(default)]
    pub launch_server: bool,
}

impl Connection {
    pub fn local() -> Self {
        Self {
            base_url: "http://127.0.0.1:8000".to_string(),
            ..Self::default()
        }
    }

    /// The port of `base_url`, when it names one.
    pub fn port(&self) -> Option<u16> {
        let base = self.base();
        let authority = base
            .trim_start_matches("https://")
            .trim_start_matches("http://");
        let host = authority.split(['/', '?', '#']).next()?;
        let port = match host.rsplit_once(':') {
            Some((_, port)) => port,
            None => return None,
        };
        port.trim_matches(['[', ']']).parse::<u16>().ok()
    }

    fn base(&self) -> String {
        self.base_url.trim().trim_end_matches('/').to_string()
    }

    fn authorization(&self) -> Option<String> {
        (!self.username.is_empty() || !self.password.is_empty()).then(|| {
            format!(
                "Basic {}",
                base64::engine::general_purpose::STANDARD
                    .encode(format!("{}:{}", self.username, self.password))
            )
        })
    }
}

/// A failure with the server's stable code when it sent one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: Option<u16>,
    pub code: String,
    pub message: String,
    /// Structured `error.details` body (e.g. the 409 chat conflict payload).
    pub details: Option<Box<Value>>,
}

impl ApiError {
    fn transport(message: impl Into<String>) -> Self {
        Self {
            status: None,
            code: "transport".to_string(),
            message: message.into(),
            details: None,
        }
    }

    /// Parsed `details` of an HTTP 409 chat conflict, when this error is one.
    pub fn conflict(&self) -> Option<ChatConflict> {
        if self.status != Some(409) && self.code != "conflict" {
            return None;
        }
        serde_json::from_value(self.details.as_deref().cloned()?).ok()
    }

    /// Reads the error body; anything that is not the contract is kept as text.
    fn from_body(status: u16, body: &str) -> Self {
        let parsed = serde_json::from_str::<Value>(body).ok();
        let error = parsed.as_ref().and_then(|value| value.get("error"));
        match error {
            Some(error) => Self {
                status: Some(status),
                code: error
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_string(),
                message: error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or(body)
                    .to_string(),
                details: error.get("details").cloned().map(Box::new),
            },
            None => Self {
                status: Some(status),
                code: "http".to_string(),
                message: format!("HTTP {status}: {}", body.trim()),
                details: None,
            },
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl From<ureq::Error> for ApiError {
    fn from(error: ureq::Error) -> Self {
        match error {
            // Error statuses come back as responses; see `send`.
            ureq::Error::StatusCode(status) => Self::from_body(status, ""),
            other => Self::transport(other.to_string()),
        }
    }
}

/// Path segment as the server expects it; `/` never appears inside a name.
pub fn enc(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Character {
    pub name: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub chat: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatSummary {
    pub file_name: String,
    pub message_count: usize,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub date: i64,
}

/// One tool call of a reply, live from the stream or stored in `extra.tool_runs`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ToolRun {
    #[serde(default)]
    pub call_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub arguments: String,
    /// Unset while the call is still running.
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub data: Value,
    #[serde(default)]
    pub card_kind: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct MessageExtra {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_runs: Vec<ToolRun>,
    /// Unknown `extra` fields are kept so a save round-trips them intact.
    #[serde(flatten)]
    pub rest: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Message {
    pub name: String,
    #[serde(default)]
    pub is_user: bool,
    #[serde(default)]
    pub is_system: bool,
    #[serde(default)]
    pub send_date: String,
    #[serde(default)]
    pub mes: String,
    #[serde(default)]
    pub extra: Option<MessageExtra>,
    #[serde(default)]
    pub message_id: String,
    #[serde(default)]
    pub additional: serde_json::Map<String, Value>,
}

impl Message {
    /// Stable message id from any of the places the backend exposes it.
    pub fn message_id(&self) -> String {
        if !self.message_id.is_empty() {
            return self.message_id.clone();
        }
        if let Some(id) = self.additional.get("message_id").and_then(Value::as_str) {
            return id.to_string();
        }
        if let Some(extra) = &self.extra {
            if let Some(id) = extra
                .rest
                .get("additional")
                .and_then(|value| value.get("message_id"))
                .and_then(Value::as_str)
            {
                return id.to_string();
            }
            if let Some(id) = extra.rest.get("message_id").and_then(Value::as_str) {
                return id.to_string();
            }
        }
        String::new()
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Chat {
    pub file_name: String,
    #[serde(default)]
    pub character_name: String,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub messages: Vec<Message>,
    /// Hash of the full chat, sent as `base_hash` on `PUT /api/v1/chats/...`.
    #[serde(default)]
    pub chat_hash: String,
    /// Total messages on the server (before tail pagination).
    #[serde(default)]
    pub total_messages: usize,
    /// Index of the first message in `messages` when a tail window was read.
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub chat_metadata: Value,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Started {
    pub generation_id: String,
    #[serde(default)]
    pub estimated_prompt_tokens: usize,
}

/// A saved connection of `GET /api/v1/connections`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub models_cache: Vec<String>,
}

/// What the server is using right now.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ActiveConnection {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub show_thoughts: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Connections {
    #[serde(default)]
    pub active_profile_id: Option<String>,
    #[serde(default)]
    pub active: ActiveConnection,
    #[serde(default)]
    pub profiles: Vec<Profile>,
}

impl Connections {
    /// The active profile, by id or (no id set) the one that is the only candidate.
    pub fn active_profile(&self) -> Option<&Profile> {
        let id = self.active_profile_id.as_deref()?;
        self.profiles.iter().find(|profile| profile.id == id)
    }
}

/// `POST /api/v1/connections/quick-switch`: every field left `None` keeps
/// its current value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct QuickSwitch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// An empty string is the server's "auto".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_thoughts: Option<bool>,
}

/// `POST /api/v1/assistant/ensure`: the built-in assistant card's name and
/// the topic chat that was created, when `create_chat` was asked for.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Assistant {
    pub character: AssistantName,
    #[serde(default)]
    pub chat: Option<String>,
}

/// The one field of the card this client needs.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AssistantName {
    pub name: String,
}

/// `POST /api/v1/dice/roll`; `character` and `chat` are needed to record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DiceRoll {
    pub formula: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dc: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_under: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_event: Option<bool>,
}

/// One `2d20kh1`-style group of a formula: its dice and which were kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct DiceTerm {
    /// `dice` or `constant`.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub expression: String,
    #[serde(default)]
    pub negative: bool,
    #[serde(default)]
    pub rolls: Vec<i64>,
    #[serde(default)]
    pub kept_indices: Vec<usize>,
    #[serde(default)]
    pub subtotal: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct DiceResult {
    #[serde(default)]
    pub formula: String,
    #[serde(default)]
    pub label: Option<String>,
    pub total: i64,
    #[serde(default)]
    pub terms: Vec<DiceTerm>,
    #[serde(default)]
    pub is_critical_success: bool,
    #[serde(default)]
    pub is_critical_failure: bool,
    #[serde(default)]
    pub dc: Option<i64>,
    #[serde(default)]
    pub target_under: Option<i64>,
    #[serde(default)]
    pub success: Option<bool>,
    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default)]
    pub summary: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Rolled {
    pub result: DiceResult,
    #[serde(default)]
    pub widget_event: Option<WidgetEvent>,
}

/// How a chat reacts to widget events (`snake_case` on the wire).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReactionMode {
    #[default]
    Queue,
    Auto,
    Silent,
}

impl ReactionMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queue => "队列",
            Self::Auto => "自动",
            Self::Silent => "静默",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WidgetEvent {
    pub id: String,
    pub source: String,
    pub event: String,
    pub summary: String,
    pub state_patch: Option<Value>,
    pub reaction: Option<ReactionMode>,
    pub created_at: String,
    pub consumed: bool,
}

/// The state before one patch, kept so the chat can be rolled back to it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct StateSnapshot {
    pub version: u64,
    pub reason: String,
    pub source: String,
    pub timestamp: String,
    pub state: Value,
}

/// `GET /api/v1/interactive/state` of one chat.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct InteractiveState {
    pub state: Value,
    pub version: u64,
    pub reaction_mode: ReactionMode,
    pub history: Vec<StateSnapshot>,
    pub widget_events: Vec<WidgetEvent>,
}

impl InteractiveState {
    pub fn pending(&self) -> impl Iterator<Item = &WidgetEvent> {
        self.widget_events.iter().filter(|event| !event.consumed)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Consumed {
    #[serde(default)]
    pub consumed: Vec<WidgetEvent>,
    #[serde(default)]
    pub remaining_pending: usize,
}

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
    fn parse(json: &str) -> Option<Self> {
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

    fn is_terminal(&self) -> bool {
        matches!(self, Self::Done { .. } | Self::Error { .. })
    }
}

/// A stable per-process identifier attached to write requests as
/// `X-RT-Client-Id`, so the server can tag `resource_changed` events with
/// their origin and this client can ignore its own echo.
pub fn client_id() -> &'static str {
    static ID: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        format!("desktop-{}-{nanos:x}", std::process::id())
    });
    ID.as_str()
}

/// Every request carries the CSRF header and, when set, the credentials.
/// Write requests also carry `X-RT-Client-Id` for conflict-free multi-client
/// sync.
fn prepared<S>(
    request: ureq::RequestBuilder<S>,
    authorization: &Option<String>,
    write: bool,
) -> ureq::RequestBuilder<S> {
    let request = request.header("x-tt-invoke", "1");
    let request = if write {
        request.header("X-RT-Client-Id", client_id())
    } else {
        request
    };
    match authorization {
        Some(authorization) => request.header("Authorization", authorization.as_str()),
        None => request,
    }
}

fn on_frame(message: &SseMessage) -> Option<StreamFrame> {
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

fn on_global_event(message: &SseMessage) -> Option<GlobalEvent> {
    GlobalEvent::parse(message)
}

/// One cold backup entry of `GET /api/v1/backups`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct BackupItem {
    #[serde(alias = "id")]
    pub file_name: String,
    pub character: String,
    #[serde(alias = "chat")]
    pub chat_name: String,
    pub created_at: String,
    #[serde(alias = "size")]
    pub size_bytes: u64,
    pub message_count: Option<usize>,
    pub preview: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct BackupsList {
    pub backups: Vec<BackupItem>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct BackupCreated {
    pub created: bool,
    pub backup: Option<BackupItem>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct BackupRestored {
    pub restored: bool,
    pub character: String,
    pub chat: String,
    pub message_count: usize,
    pub safety_backup: Option<String>,
}

/// Serializes messages into the `PUT /api/v1/chats/...` request body.
pub fn save_chat_body(
    messages: &[Message],
    base_hash: Option<&str>,
    user_name: Option<&str>,
    chat_metadata: Option<&Value>,
) -> Value {
    let messages: Vec<Value> = messages
        .iter()
        .map(|message| {
            let mut additional = message.additional.clone();
            let message_id = message.message_id();
            if !message_id.is_empty() {
                additional.insert("message_id".to_string(), Value::String(message_id));
            }
            let mut value = serde_json::json!({
                "name": message.name,
                "is_user": message.is_user,
                "is_system": message.is_system,
                "send_date": message.send_date,
                "mes": message.mes,
                "additional": additional,
            });
            if let Some(extra) = &message.extra
                && let Ok(extra) = serde_json::to_value(extra)
            {
                value["extra"] = extra;
            }
            value
        })
        .collect();
    let mut body = serde_json::json!({ "messages": messages });
    if let Some(base_hash) = base_hash.filter(|hash| !hash.is_empty()) {
        body["base_hash"] = Value::String(base_hash.to_string());
    }
    if let Some(user_name) = user_name.filter(|name| !name.is_empty()) {
        body["user_name"] = Value::String(user_name.to_string());
    }
    if let Some(metadata) = chat_metadata.filter(|metadata| !metadata.is_null()) {
        body["chat_metadata"] = metadata.clone();
    }
    body
}

/// `PUT /api/v1/chats/{character}/{file}` answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct SavedChat {
    pub saved: bool,
    pub file_name: String,
    pub chat_hash: String,
}

/// `error.details` of an HTTP 409 conflict on `PUT /api/v1/chats/...`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ChatConflict {
    pub current_hash: String,
    pub latest_metadata: Value,
    pub latest_messages: Vec<Message>,
}

/// `POST /api/v1/chats/checkpoint` request body.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CheckpointRequest {
    pub character: String,
    pub chat_file: String,
    pub keep_until_index: usize,
    pub save_branch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_label: Option<String>,
}

/// `POST /api/v1/chats/checkpoint` answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CheckpointResponse {
    pub restored: bool,
    pub character: String,
    pub chat_file: String,
    pub remaining_messages: usize,
    pub chat_hash: String,
    pub branch_file: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WidgetCardBadge {
    pub label: String,
    pub value: String,
    /// `neutral`, `accent`, `success`, `warning`, or `danger`.
    pub tone: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WidgetCardRow {
    pub key: String,
    pub value: String,
    pub tone: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct WidgetCardAction {
    pub id: String,
    pub label: String,
    /// `interactive_event` for `POST /api/v1/interactive/events`, or
    /// `dice_roll` for `POST /api/v1/dice/roll`.
    pub event_type: String,
    pub summary: String,
    pub payload: Value,
    pub tone: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct WidgetStateCard {
    pub id: String,
    /// `cards`, `stats`, or `status`.
    pub kind: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub version: u64,
    pub badges: Vec<WidgetCardBadge>,
    pub rows: Vec<WidgetCardRow>,
    pub actions: Vec<WidgetCardAction>,
}

/// `GET /api/v1/interactive/cards?character=&chat=`
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct WidgetCardsResponse {
    pub version: u64,
    pub pending_event_count: usize,
    pub cards: Vec<WidgetStateCard>,
}

/// One outgoing message of `POST /api/v1/prompt/assemble`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AssembledMessage {
    pub role: String,
    pub content: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PromptPart {
    pub messages: Vec<AssembledMessage>,
    pub total_tokens: usize,
    pub max_context: usize,
}

/// Token breakdown of `POST /api/v1/prompt/assemble` (carries `max_context`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PromptBreakdown {
    pub system: usize,
    pub character: usize,
    pub world_info: usize,
    pub history: usize,
    pub other: usize,
    pub total: usize,
    pub max_context: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PresetEntryInspector {
    pub identifier: String,
    pub name: String,
    pub role: String,
    pub enabled: bool,
    pub activated: bool,
    pub skip_reason: Option<String>,
    pub injection_position: i64,
    pub injection_depth: u32,
    pub token_count: usize,
    pub content_preview: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WorldInfoEntryInspector {
    pub uid: u64,
    pub comment: String,
    pub keys: Vec<String>,
    pub activated: bool,
    pub skip_reason: Option<String>,
    pub position: String,
    pub depth: u32,
    pub token_count: usize,
    pub content_preview: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct MacroEffectInspect {
    pub macro_name: String,
    pub raw: String,
    pub resolved: String,
    pub changed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RegexEffectInspect {
    pub script_name: String,
    pub placement: String,
    pub matched: bool,
    pub before_preview: String,
    pub after_preview: String,
}

/// `POST /api/v1/prompt/assemble` answer.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct PromptAssemble {
    #[serde(default)]
    pub messages: Vec<AssembledMessage>,
    #[serde(default)]
    pub total_tokens: usize,
    #[serde(default)]
    pub max_context: usize,
    #[serde(default)]
    pub preset_entries: Vec<PresetEntryInspector>,
    #[serde(default)]
    pub world_info_entries: Vec<WorldInfoEntryInspector>,
    #[serde(default)]
    pub macro_effects: Vec<MacroEffectInspect>,
    #[serde(default)]
    pub regex_effects: Vec<RegexEffectInspect>,
    #[serde(default)]
    pub wire_payload_preview: Value,
    /// Older server shape nests the prompt under `prompt`.
    #[serde(default)]
    pub prompt: Option<PromptPart>,
    /// Token breakdown (the server puts `max_context` here).
    #[serde(default)]
    pub breakdown: Option<PromptBreakdown>,
}

impl PromptAssemble {
    /// Normalizes nested `prompt` / `breakdown` fields into the top-level view.
    pub fn normalized(mut self) -> Self {
        if let Some(part) = self.prompt.take() {
            if self.messages.is_empty() {
                self.messages = part.messages;
            }
            if self.total_tokens == 0 {
                self.total_tokens = part.total_tokens;
            }
            if self.max_context == 0 {
                self.max_context = part.max_context;
            }
        }
        if self.max_context == 0
            && let Some(breakdown) = self.breakdown.take()
        {
            self.max_context = breakdown.max_context;
        }
        self
    }
}

/// One topic of a Cherry Studio import preview/result.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CherryTopicSummary {
    pub topic_id: String,
    pub title: String,
    pub assistant_name: String,
    pub character_name: String,
    pub chat_file: Option<String>,
    pub message_count: usize,
}

/// `POST /api/v1/import/cherry-studio` (`dry_run: true` previews).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CherryImportSummary {
    pub dry_run: bool,
    pub assistants_imported: usize,
    pub topics_imported: usize,
    pub messages_imported: usize,
    pub warnings: Vec<String>,
    pub topics: Vec<CherryTopicSummary>,
}

pub struct Client {
    call: ureq::Agent,
    stream: ureq::Agent,
    base: String,
    authorization: Option<String>,
}

impl Client {
    pub fn new(connection: &Connection) -> Self {
        let call: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            // Keep the error body: the server's `{"error": {code, message}}`.
            .http_status_as_error(false)
            .build()
            .into();
        // A stream idles between tokens; only the per-read timeout applies.
        let stream: ureq::Agent = ureq::Agent::config_builder()
            .timeout_per_read(Some(Duration::from_secs(300)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            call,
            stream,
            base: connection.base(),
            authorization: connection.authorization(),
        }
    }

    /// One request with the CSRF header and the credentials. An error status
    /// is answered as `Err` with the server's error contract.
    fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<ureq::http::Response<ureq::Body>, ApiError> {
        let url = format!("{}{}", self.base, path);
        let write = method != "GET";
        let response = match (method, body) {
            ("POST", Some(body)) => {
                prepared(self.call.post(&url), &self.authorization, write).send_json(body)
            }
            ("PATCH", Some(body)) => {
                prepared(self.call.patch(&url), &self.authorization, write).send_json(body)
            }
            ("PUT", Some(body)) => {
                prepared(self.call.put(&url), &self.authorization, write).send_json(body)
            }
            ("POST", None) => prepared(self.call.post(&url), &self.authorization, write)
                .send_empty(),
            _ => prepared(self.call.get(&url), &self.authorization, false).call(),
        }
        .map_err(ApiError::from)?;
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(response);
        }
        let text = response.into_body().read_to_string().unwrap_or_default();
        Err(ApiError::from_body(status, &text))
    }

    fn json<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, ApiError> {
        self.send(method, path, body)?
            .into_body()
            .read_json::<T>()
            .map_err(|error| ApiError::transport(format!("{path}: {error}")))
    }

    /// `GET /api/v1/health`: text `ok` once the backend is initialised.
    pub fn health(&self) -> Result<(), ApiError> {
        let body = self
            .send("GET", "/api/v1/health", None)?
            .into_body()
            .read_to_string()
            .map_err(|error| ApiError::transport(error.to_string()))?;
        if body.trim() == "ok" {
            Ok(())
        } else {
            Err(ApiError::transport("/api/v1/health: expected \"ok\""))
        }
    }

    /// `GET /api/v1/health` every 300 ms until it answers `ok`, for a server
    /// this client just started. `Err` is the last answer, or the timeout.
    pub fn wait_health(&self, limit: Duration) -> Result<(), ApiError> {
        let started = std::time::Instant::now();
        let mut last = ApiError::transport("/api/v1/health: no answer");
        while started.elapsed() < limit {
            match self.health() {
                Ok(()) => return Ok(()),
                Err(error) => last = error,
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        Err(last)
    }
    /// `GET /api/v1/characters`
    pub fn characters(&self) -> Result<Vec<Character>, ApiError> {
        self.json("GET", "/api/v1/characters", None)
    }

    /// `GET /api/v1/characters/{name}/chats`
    pub fn chats(&self, character: &str) -> Result<Vec<ChatSummary>, ApiError> {
        self.json(
            "GET",
            &format!("/api/v1/characters/{}/chats", enc(character)),
            None,
        )
    }

    /// `GET /api/v1/chats/{character}/{file}` (full chat).
    pub fn chat(&self, character: &str, file: &str) -> Result<Chat, ApiError> {
        self.chat_page(character, file, None, None)
    }

    /// `GET /api/v1/chats/{character}/{file}?tail=&before=` (windowed chat).
    pub fn chat_page(
        &self,
        character: &str,
        file: &str,
        tail: Option<usize>,
        before: Option<usize>,
    ) -> Result<Chat, ApiError> {
        let mut query = Vec::new();
        if let Some(tail) = tail {
            query.push(format!("tail={tail}"));
        }
        if let Some(before) = before {
            query.push(format!("before={before}"));
        }
        let suffix = if query.is_empty() {
            String::new()
        } else {
            format!("?{}", query.join("&"))
        };
        self.json(
            "GET",
            &format!("/api/v1/chats/{}/{}{suffix}", enc(character), enc(file)),
            None,
        )
    }

    /// `PUT /api/v1/chats/{character}/{file}` with an optional `base_hash`.
    pub fn save_chat(
        &self,
        character: &str,
        file: &str,
        messages: &[Message],
        base_hash: Option<&str>,
        user_name: Option<&str>,
        chat_metadata: Option<&Value>,
    ) -> Result<SavedChat, ApiError> {
        let body = save_chat_body(messages, base_hash, user_name, chat_metadata);
        self.json(
            "PUT",
            &format!("/api/v1/chats/{}/{}", enc(character), enc(file)),
            Some(&body),
        )
    }

    /// `POST /api/v1/chats/checkpoint`
    pub fn checkpoint(&self, request: &CheckpointRequest) -> Result<CheckpointResponse, ApiError> {
        let body = serde_json::to_value(request)
            .map_err(|error| ApiError::transport(error.to_string()))?;
        self.json("POST", "/api/v1/chats/checkpoint", Some(&body))
    }

    /// `GET /api/v1/interactive/cards?character=&chat=`
    pub fn cards(&self, character: &str, chat: &str) -> Result<WidgetCardsResponse, ApiError> {
        self.json(
            "GET",
            &format!(
                "/api/v1/interactive/cards?character={}&chat={}",
                enc(character),
                enc(chat)
            ),
            None,
        )
    }

    /// `POST /api/v1/interactive/events`
    pub fn post_interactive_event(&self, body: &Value) -> Result<Value, ApiError> {
        self.json("POST", "/api/v1/interactive/events", Some(body))
    }

    /// `POST /api/v1/prompt/assemble`
    pub fn assemble_prompt(&self, body: &Value) -> Result<PromptAssemble, ApiError> {
        self.json::<PromptAssemble>("POST", "/api/v1/prompt/assemble", Some(body))
            .map(PromptAssemble::normalized)
    }

    /// `POST /api/v1/chats/{character}`; the server seeds the greeting.
    pub fn create_chat(&self, character: &str) -> Result<Chat, ApiError> {
        #[derive(Deserialize)]
        struct Created {
            chat: Chat,
        }
        let created: Created =
            self.json("POST", &format!("/api/v1/chats/{}", enc(character)), None)?;
        Ok(created.chat)
    }

    /// `POST /api/v1/generation/start`; `text` is appended for `normal`.
    pub fn start(
        &self,
        character: &str,
        chat: &str,
        operation: &str,
        text: Option<&str>,
        enable_tools: Option<bool>,
    ) -> Result<Started, ApiError> {
        let body = serde_json::json!({
            "character": character,
            "chat": chat,
            "operation": operation,
            "text": text,
            "enable_tools": enable_tools,
        });
        self.json("POST", "/api/v1/generation/start", Some(&body))
    }

    /// `GET /api/v1/connections`
    pub fn connections(&self) -> Result<Connections, ApiError> {
        self.json("GET", "/api/v1/connections", None)
    }

    /// `POST /api/v1/connections/quick-switch`
    pub fn quick_switch(&self, switch: &QuickSwitch) -> Result<Connections, ApiError> {
        let body =
            serde_json::to_value(switch).map_err(|error| ApiError::transport(error.to_string()))?;
        self.json("POST", "/api/v1/connections/quick-switch", Some(&body))
    }

    /// `POST /api/v1/assistant/ensure`; with `create_chat` the answer's
    /// `chat` is the new topic.
    pub fn ensure_assistant(&self, create_chat: bool) -> Result<Assistant, ApiError> {
        let body = serde_json::json!({ "create_chat": create_chat });
        self.json("POST", "/api/v1/assistant/ensure", Some(&body))
    }

    /// `POST /api/v1/dice/roll`
    pub fn roll_dice(&self, roll: &DiceRoll) -> Result<Rolled, ApiError> {
        let body =
            serde_json::to_value(roll).map_err(|error| ApiError::transport(error.to_string()))?;
        self.json("POST", "/api/v1/dice/roll", Some(&body))
    }

    /// `GET /api/v1/interactive/state?character=&chat=`
    pub fn interactive_state(
        &self,
        character: &str,
        chat: &str,
    ) -> Result<InteractiveState, ApiError> {
        self.json(
            "GET",
            &format!(
                "/api/v1/interactive/state?character={}&chat={}",
                enc(character),
                enc(chat)
            ),
            None,
        )
    }

    /// `PATCH /api/v1/interactive/state`: a JSON merge patch on the state,
    /// the reaction mode, or both.
    pub fn patch_interactive_state(
        &self,
        character: &str,
        chat: &str,
        patch: Option<&Value>,
        reaction_mode: Option<ReactionMode>,
    ) -> Result<InteractiveState, ApiError> {
        let body = serde_json::json!({
            "character": character,
            "chat": chat,
            "patch": patch,
            "reaction_mode": reaction_mode,
            "source": "desktop",
        });
        self.json("PATCH", "/api/v1/interactive/state", Some(&body))
    }

    /// `POST /api/v1/interactive/state/rollback`
    pub fn rollback_interactive_state(
        &self,
        character: &str,
        chat: &str,
        target_version: u64,
    ) -> Result<InteractiveState, ApiError> {
        let body = serde_json::json!({
            "character": character,
            "chat": chat,
            "target_version": target_version,
        });
        self.json("POST", "/api/v1/interactive/state/rollback", Some(&body))
    }

    /// `POST /api/v1/interactive/events/consume`; `None` marks every
    /// pending event consumed.
    pub fn consume_widget_events(
        &self,
        character: &str,
        chat: &str,
        event_ids: Option<&[String]>,
    ) -> Result<Consumed, ApiError> {
        let body = serde_json::json!({
            "character": character,
            "chat": chat,
            "event_ids": event_ids,
        });
        self.json("POST", "/api/v1/interactive/events/consume", Some(&body))
    }

    /// `GET /api/v1/events?since_revision=<N>` (+ `Last-Event-ID`): the global
    /// SSE feed. Carries `resource_changed` when another device (or the
    /// server) edits characters, chats, settings, connections or presets.
    /// Runs until `cancel` is raised or the socket closes; callers reconnect
    /// while active. `connected` fires once after the HTTP stream is accepted,
    /// before any event is read.
    pub fn stream_events(
        &self,
        since_revision: Option<u64>,
        cancel: &std::sync::atomic::AtomicBool,
        mut deliver: impl FnMut(GlobalEvent),
        mut connected: impl FnMut(),
    ) -> Result<(), ApiError> {
        let url = match since_revision {
            Some(revision) => format!("{}/api/v1/events?since_revision={revision}", self.base),
            None => format!("{}/api/v1/events", self.base),
        };
        let request = prepared(self.stream.get(&url), &self.authorization, false);
        let request = match since_revision {
            Some(revision) => request.header("Last-Event-ID", &revision.to_string()),
            None => request,
        };
        let response = request.call().map_err(ApiError::from)?;
        if !(200..300).contains(&response.status().as_u16()) {
            let status = response.status().as_u16();
            let text = response.into_body().read_to_string().unwrap_or_default();
            return Err(ApiError::from_body(status, &text));
        }
        connected();
        let reader = BufReader::new(response.into_body().into_reader());
        let mut parser = SseParser::new();
        for line in reader.lines() {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Ok(());
            }
            let line = line.map_err(|error| ApiError::transport(error.to_string()))?;
            let Some(message) = parser.push_line(&line) else {
                continue;
            };
            if let Some(event) = on_global_event(&message) {
                deliver(event);
            }
        }
        if let Some(event) = parser.finish().and_then(|message| on_global_event(&message)) {
            deliver(event);
        }
        Ok(())
    }

    /// `GET /api/v1/backups?character=&chat=`
    pub fn backups(
        &self,
        character: Option<&str>,
        chat: Option<&str>,
    ) -> Result<BackupsList, ApiError> {
        let mut query = Vec::new();
        if let Some(character) = character.filter(|value| !value.is_empty()) {
            query.push(format!("character={}", enc(character)));
        }
        if let Some(chat) = chat.filter(|value| !value.is_empty()) {
            query.push(format!("chat={}", enc(chat)));
        }
        let path = if query.is_empty() {
            "/api/v1/backups".to_string()
        } else {
            format!("/api/v1/backups?{}", query.join("&"))
        };
        self.json("GET", &path, None)
    }

    /// `POST /api/v1/backups/create`
    pub fn create_backup(&self, character: &str, chat: &str) -> Result<BackupCreated, ApiError> {
        let body = serde_json::json!({ "character": character, "chat": chat });
        self.json("POST", "/api/v1/backups/create", Some(&body))
    }

    /// `POST /api/v1/backups/restore`: the server saves a safety backup of
    /// the live chat before restoring `file_name`.
    pub fn restore_backup(
        &self,
        file_name: &str,
        character: &str,
        chat: &str,
    ) -> Result<BackupRestored, ApiError> {
        let body = serde_json::json!({
            "file_name": file_name,
            "character": character,
            "chat": chat,
        });
        self.json("POST", "/api/v1/backups/restore", Some(&body))
    }

    /// `POST /api/v1/import/cherry-studio`: with `dry_run` it only reports
    /// what would be imported.
    pub fn import_cherry_studio(
        &self,
        data: &Value,
        dry_run: bool,
    ) -> Result<CherryImportSummary, ApiError> {
        let body = serde_json::json!({ "data": data, "dry_run": dry_run });
        self.json("POST", "/api/v1/import/cherry-studio", Some(&body))
    }

    /// `POST /api/v1/generation/abort`
    pub fn abort(&self, generation_id: Option<&str>) -> Result<bool, ApiError> {
        #[derive(Deserialize)]
        struct Aborted {
            aborted: bool,
        }
        let body = serde_json::json!({ "generation_id": generation_id });
        let aborted: Aborted = self.json("POST", "/api/v1/generation/abort", Some(&body))?;
        Ok(aborted.aborted)
    }

    /// `POST /api/v1/slash/execute` with a script typed in the composer.
    pub fn slash(&self, character: &str, chat: &str, command: &str) -> Result<Value, ApiError> {
        let body = serde_json::json!({
            "character": character,
            "chat": chat,
            "command": command,
            "source": "chat_input",
        });
        self.json("POST", "/api/v1/slash/execute", Some(&body))
    }

    /// `GET /api/v1/settings`
    pub fn settings(&self) -> Result<Value, ApiError> {
        self.json("GET", "/api/v1/settings", None)
    }

    /// `PATCH /api/v1/settings` with a JSON merge patch.
    pub fn patch_settings(&self, patch: Value) -> Result<Value, ApiError> {
        self.json(
            "PATCH",
            "/api/v1/settings",
            Some(&serde_json::json!({ "patch": patch })),
        )
    }

    /// `GET /api/v1/presets/chat_completion`
    pub fn presets(&self) -> Result<Vec<String>, ApiError> {
        self.json("GET", "/api/v1/presets/chat_completion", None)
    }

    /// `GET /api/v1/stream/{id}` until it ends, `cancel` is raised, or the
    /// socket closes. Frames arrive in order; replayed history first.
    pub fn stream(
        &self,
        generation_id: &str,
        cancel: &std::sync::atomic::AtomicBool,
        mut deliver: impl FnMut(StreamFrame),
    ) -> Result<(), ApiError> {
        let url = format!("{}/api/v1/stream/{}", self.base, enc(generation_id));
        let request = prepared(self.stream.get(&url), &self.authorization, false);
        let response = request.call().map_err(ApiError::from)?;
        if !(200..300).contains(&response.status().as_u16()) {
            let status = response.status().as_u16();
            let text = response.into_body().read_to_string().unwrap_or_default();
            return Err(ApiError::from_body(status, &text));
        }
        let reader = BufReader::new(response.into_body().into_reader());
        let mut parser = SseParser::new();
        for line in reader.lines() {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Ok(());
            }
            let line = line.map_err(|error| ApiError::transport(error.to_string()))?;
            let Some(message) = parser.push_line(&line) else {
                continue;
            };
            if let Some(frame) = on_frame(&message) {
                let terminal = frame.is_terminal();
                deliver(frame);
                if terminal {
                    return Ok(());
                }
            }
        }
        // A stream that ended without the closing blank line.
        if let Some(frame) = parser.finish().and_then(|message| on_frame(&message)) {
            deliver(frame);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;

    use serde_json::json;

    use super::*;

    #[test]
    fn connection_normalizes_the_base_and_builds_basic_auth() {
        let anonymous = Connection {
            base_url: "http://127.0.0.1:8000//".to_string(),
            ..Connection::default()
        };
        assert_eq!(anonymous.base(), "http://127.0.0.1:8000");
        assert_eq!(anonymous.authorization(), None);

        let named = Connection {
            base_url: "http://h:1".to_string(),
            username: "u".to_string(),
            password: "p:w".to_string(),
            ..Connection::default()
        };
        assert_eq!(named.authorization().as_deref(), Some("Basic dTpwOnc="));
    }

    #[test]
    fn the_port_of_the_base_url_is_read_when_it_names_one() {
        let with = |base_url: &str| Connection {
            base_url: base_url.to_string(),
            ..Connection::default()
        };
        assert_eq!(with("http://127.0.0.1:8000").port(), Some(8000));
        assert_eq!(with("https://[::1]:8443/").port(), Some(8443));
        assert_eq!(with("http://localhost").port(), None);
        assert_eq!(with("http://host").port(), None);
        assert_eq!(with("").port(), None);
        assert_eq!(Connection::local().port(), Some(8000));
    }
    #[test]
    fn path_segments_are_percent_encoded() {
        assert_eq!(enc("Alice (v2).jsonl"), "Alice%20%28v2%29.jsonl");
        assert_eq!(enc("角色"), "%E8%A7%92%E8%89%B2");
    }

    #[test]
    fn the_error_contract_is_kept_and_other_bodies_stay_text() {
        let error = ApiError::from_body(
            409,
            r#"{"error":{"code":"conflict","message":"A generation is already running"}}"#,
        );
        assert_eq!(
            error,
            ApiError {
                status: Some(409),
                code: "conflict".to_string(),
                message: "A generation is already running".to_string(),
                details: None,
            }
        );
        assert_eq!(ApiError::from_body(502, "<html>").code, "http");
    }

    #[test]
    fn frames_read_their_fields_and_end_the_stream() {
        let delta = StreamFrame::parse(r#"{"type":"delta","reasoning":"嗯"}"#).unwrap();
        assert_eq!(
            delta,
            StreamFrame::Delta {
                text: String::new(),
                reasoning: "嗯".to_string()
            }
        );
        let done = StreamFrame::parse(
            r#"{"type":"done","status":"finished","text":"hi","message_index":4,"persisted":true}"#,
        )
        .unwrap();
        assert_eq!(
            done,
            StreamFrame::Done {
                text: "hi".to_string(),
                message_index: Some(4)
            }
        );
        assert!(done.is_terminal());
        assert!(StreamFrame::parse(r#"{"type":"usage"}"#).is_none());
        assert!(StreamFrame::parse("not json").is_none());
    }

    #[test]
    fn tool_frames_read_their_fields_and_are_not_terminal() {
        let request = StreamFrame::parse(
            r#"{"type":"tool_call_request","call_id":"call_1","name":"roll_dice","arguments":"{\"formula\":\"1d20\"}","delegated":true}"#,
        )
        .unwrap();
        assert_eq!(
            request,
            StreamFrame::ToolCallRequest {
                call_id: "call_1".to_string(),
                name: "roll_dice".to_string(),
                arguments: r#"{"formula":"1d20"}"#.to_string(),
                delegated: true,
            }
        );
        let result = StreamFrame::parse(
            r#"{"type":"tool_result","call_id":"call_1","name":"roll_dice","ok":true,"content":"15","data":{"total":15},"card_kind":"dice"}"#,
        )
        .unwrap();
        assert_eq!(
            result,
            StreamFrame::ToolResult {
                call_id: "call_1".to_string(),
                name: "roll_dice".to_string(),
                ok: true,
                content: "15".to_string(),
                data: serde_json::json!({ "total": 15 }),
                card_kind: Some("dice".to_string()),
            }
        );
        assert!(!request.is_terminal() && !result.is_terminal());
        // `data` and `card_kind` are optional on the wire.
        let bare = StreamFrame::parse(
            r#"{"type":"tool_result","call_id":"c","name":"n","ok":false,"content":"x"}"#,
        )
        .unwrap();
        assert!(matches!(
            bare,
            StreamFrame::ToolResult {
                data: Value::Null,
                card_kind: None,
                ..
            }
        ));
    }

    #[test]
    fn the_stream_delivers_tool_frames_between_the_text() {
        let (address, _) = serve(
            "data: {\"type\":\"delta\",\"text\":\"let me\"}\n\n\
             data: {\"type\":\"tool_call_request\",\"call_id\":\"c1\",\"name\":\"roll_dice\",\"arguments\":\"{}\",\"delegated\":false}\n\n\
             data: {\"type\":\"tool_result\",\"call_id\":\"c1\",\"name\":\"roll_dice\",\"ok\":true,\"content\":\"17\",\"data\":{\"total\":17},\"card_kind\":\"dice\"}\n\n\
             data: {\"type\":\"delta\",\"text\":\"done\"}\n\n\
             data: {\"type\":\"done\",\"text\":\"let me done\",\"message_index\":2}\n\n",
        );
        let connection = Connection {
            base_url: format!("http://{address}"),
            ..Connection::default()
        };
        let mut frames = Vec::new();
        Client::new(&connection)
            .stream("g", &AtomicBool::new(false), |frame| frames.push(frame))
            .unwrap();
        assert_eq!(
            frames,
            vec![
                StreamFrame::Delta {
                    text: "let me".to_string(),
                    reasoning: String::new()
                },
                StreamFrame::ToolCallRequest {
                    call_id: "c1".to_string(),
                    name: "roll_dice".to_string(),
                    arguments: "{}".to_string(),
                    delegated: false
                },
                StreamFrame::ToolResult {
                    call_id: "c1".to_string(),
                    name: "roll_dice".to_string(),
                    ok: true,
                    content: "17".to_string(),
                    data: serde_json::json!({ "total": 17 }),
                    card_kind: Some("dice".to_string())
                },
                StreamFrame::Delta {
                    text: "done".to_string(),
                    reasoning: String::new()
                },
                StreamFrame::Done {
                    text: "let me done".to_string(),
                    message_index: Some(2)
                },
            ]
        );
    }

    #[test]
    fn switch_and_dice_bodies_leave_unset_fields_out() {
        let switch = serde_json::to_value(QuickSwitch {
            model: Some("gpt-5".to_string()),
            reasoning_effort: Some(String::new()),
            show_thoughts: Some(true),
            ..QuickSwitch::default()
        })
        .unwrap();
        assert_eq!(
            switch,
            serde_json::json!({ "model": "gpt-5", "reasoning_effort": "", "show_thoughts": true })
        );
        let roll = serde_json::to_value(DiceRoll {
            formula: "2d20kh1".to_string(),
            ..DiceRoll::default()
        })
        .unwrap();
        assert_eq!(roll, serde_json::json!({ "formula": "2d20kh1" }));
    }

    #[test]
    fn connections_find_the_active_profile_and_dice_results_read_their_terms() {
        let connections: Connections = serde_json::from_value(serde_json::json!({
            "active_profile_id": "p2",
            "active": { "source": "custom", "format": "openai_compat", "url": "https://x", "reverse_proxy": "",
                        "model": "m", "secret_id": null, "preset": "default", "reasoning_effort": null, "show_thoughts": true },
            "secrets": [],
            "profiles": [
                { "id": "p1", "name": "A", "format": "openai_compat", "url": "u", "model": "a", "models_cache": [] },
                { "id": "p2", "name": "B", "format": "claude_messages", "url": "u", "model": "m", "models_cache": ["m", "n"] }
            ]
        }))
        .unwrap();
        assert_eq!(
            connections
                .active_profile()
                .map(|profile| profile.models_cache.as_slice()),
            Some(&["m".to_string(), "n".to_string()][..])
        );
        assert!(Connections::default().active_profile().is_none());

        let rolled: Rolled = serde_json::from_value(serde_json::json!({
            "result": {
                "formula": "2d20kh1", "normalized": "2d20kh1", "label": "感知", "secret": false, "total": 18,
                "terms": [{ "kind": "dice", "expression": "2d20kh1", "negative": false, "rolls": [18, 4], "kept_indices": [0], "subtotal": 18 }],
                "is_critical_success": false, "is_critical_failure": false, "dc": 15, "target_under": null,
                "success": true, "tier": null, "summary": "感知 18"
            },
            "widget_event": { "id": "evt-1", "source": "dice", "event": "dice_rolled", "summary": "感知 18", "consumed": false }
        }))
        .unwrap();
        assert_eq!(rolled.result.total, 18);
        assert_eq!(rolled.result.terms[0].kept_indices, [0]);
        assert_eq!(rolled.result.success, Some(true));
        assert_eq!(
            rolled
                .widget_event
                .as_ref()
                .map(|event| event.event.as_str()),
            Some("dice_rolled")
        );
    }

    #[test]
    fn interactive_state_reads_its_history_queue_and_reaction_mode() {
        let state: InteractiveState = serde_json::from_value(serde_json::json!({
            "state": { "hp": 10, "gold": 30 },
            "version": 3,
            "reaction_mode": "auto",
            "history": [
                { "version": 3, "reason": "dice", "source": "pi_tool", "timestamp": "t", "state": { "hp": 12 } },
                { "version": 2, "reason": "start", "source": "api", "timestamp": "t", "state": { "hp": 12, "gold": 0 } }
            ],
            "widget_events": [
                { "id": "e1", "source": "dice", "event": "dice_rolled", "summary": "18", "consumed": true },
                { "id": "e2", "source": "dice", "event": "dice_rolled", "summary": "4", "consumed": false }
            ]
        }))
        .unwrap();
        assert_eq!(state.version, 3);
        assert_eq!(state.reaction_mode, ReactionMode::Auto);
        assert_eq!(
            state
                .pending()
                .map(|event| event.id.as_str())
                .collect::<Vec<_>>(),
            ["e2"]
        );
        assert_eq!(state.history[0].state["hp"], 12);
        let empty: InteractiveState = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(empty.reaction_mode, ReactionMode::Queue);
        assert_eq!(
            serde_json::to_value(ReactionMode::Silent).unwrap(),
            serde_json::json!("silent")
        );
        // Stored tool runs live in `extra.tool_runs` in the stream's shape.
        let extra: MessageExtra = serde_json::from_value(serde_json::json!({
            "tool_runs": [{ "call_id": "c", "name": "update_state", "arguments": "{}", "ok": true, "content": "", "data": null, "card_kind": "state" }]
        }))
        .unwrap();
        assert_eq!(extra.tool_runs[0].card_kind.as_deref(), Some("state"));
        assert_eq!(ToolRun::default().ok, None);
    }

    /// What the test server answers `/dice/roll`, `/assistant/ensure` and
    /// `/generation/start` with; everything else gets the caller's `reply`.
    const DICE: &str = r#"{"result":{"formula":"1d20","normalized":"1d20","label":null,"secret":false,"total":20,"terms":[],"is_critical_success":true,"is_critical_failure":false,"dc":null,"target_under":null,"success":null,"tier":null,"summary":"20"}}"#;
    const ASSISTANT: &str = r#"{"character":{"name":"助手","avatar":"__assistant__.png","description":"","system_prompt":"p","tags":[]},"chat":"topic.jsonl","system_prompt":"p"}"#;
    const STARTED: &str = r#"{"generation_id":"g-1","estimated_prompt_tokens":0}"#;

    /// One-shot HTTP server answering every request with `reply`, except the
    /// paths above; each request's head and body are recorded.
    fn answer(reply: &'static str) -> (String, mpsc::Receiver<(String, String)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok((mut socket, _)) = listener.accept() {
                let mut request = Vec::new();
                let mut chunk = [0u8; 4096];
                // Head first, then exactly as many body bytes as it announces.
                let (head, body) = loop {
                    if let Some(at) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                        let len = String::from_utf8_lossy(&request[..at])
                            .lines()
                            .find_map(|line| line.trim().strip_prefix("content-length:"))
                            .and_then(|len| len.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if request.len() >= at + 4 + len {
                            break (
                                String::from_utf8_lossy(&request[..at]).to_lowercase(),
                                String::from_utf8_lossy(&request[at + 4..]).to_string(),
                            );
                        }
                    }
                    let Ok(read) = socket.read(&mut chunk) else {
                        break (String::new(), String::new());
                    };
                    assert!(read > 0);
                    request.extend_from_slice(&chunk[..read]);
                };
                let _ = tx.send((head.clone(), body));
                let reply = if head.contains("/dice/roll") {
                    DICE
                } else if head.contains("/assistant/ensure") {
                    ASSISTANT
                } else if head.contains("/generation/start") {
                    STARTED
                } else {
                    reply
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                let _ = socket.write_all(response.as_bytes());
            }
        });
        (address, rx)
    }

    fn client(address: &str) -> Client {
        Client::new(&Connection {
            base_url: format!("http://{address}"),
            ..Connection::default()
        })
    }

    #[test]
    fn wave_requests_carry_their_method_path_and_body() {
        let (address, requests) = answer(r#"{"consumed":[],"remaining_pending":0}"#);
        let client = client(&address);
        let state = serde_json::json!({ "hp": 10 });
        client
            .quick_switch(&QuickSwitch {
                profile_id: Some("p1".to_string()),
                ..Default::default()
            })
            .unwrap();
        client.ensure_assistant(true).unwrap();
        client
            .roll_dice(&DiceRoll {
                formula: "1d20".to_string(),
                dc: Some(15),
                character: Some("Alice".to_string()),
                chat: Some("c.jsonl".to_string()),
                record_event: Some(true),
                ..Default::default()
            })
            .unwrap();
        client
            .patch_interactive_state("Alice", "c.jsonl", Some(&state), Some(ReactionMode::Auto))
            .unwrap();
        client
            .rollback_interactive_state("Alice", "c.jsonl", 2)
            .unwrap();
        client
            .consume_widget_events("Alice", "c.jsonl", None)
            .unwrap();
        client.interactive_state("Alice", "c.jsonl").unwrap();
        client
            .start("Alice", "c.jsonl", "normal", None, Some(true))
            .unwrap();
        drop(client);
        let mut seen: Vec<(String, Value)> = Vec::new();
        while let Ok((head, body)) = requests.try_recv() {
            // `METHOD /path HTTP/1.1` (the head is recorded lower-cased), and
            // the body parsed, so key order does not matter.
            let mut words = head.split_whitespace();
            let request = format!(
                "{} {}",
                words.next().unwrap_or_default().to_uppercase(),
                words.next().unwrap_or_default()
            );
            let body = serde_json::from_str::<Value>(&body).unwrap_or(Value::Null);
            seen.push((request, body));
        }
        let expected = |request: &str, body: Value| (request.to_string(), body);
        assert_eq!(
            seen,
            vec![
                expected(
                    "POST /api/v1/connections/quick-switch",
                    json!({ "profile_id": "p1" })
                ),
                expected(
                    "POST /api/v1/assistant/ensure",
                    json!({ "create_chat": true })
                ),
                expected(
                    "POST /api/v1/dice/roll",
                    json!({ "formula": "1d20", "dc": 15, "character": "Alice", "chat": "c.jsonl", "record_event": true })
                ),
                expected(
                    "PATCH /api/v1/interactive/state",
                    json!({ "character": "Alice", "chat": "c.jsonl", "patch": { "hp": 10 }, "reaction_mode": "auto", "source": "desktop" })
                ),
                expected(
                    "POST /api/v1/interactive/state/rollback",
                    json!({ "character": "Alice", "chat": "c.jsonl", "target_version": 2 })
                ),
                expected(
                    "POST /api/v1/interactive/events/consume",
                    json!({ "character": "Alice", "chat": "c.jsonl", "event_ids": null })
                ),
                expected(
                    "GET /api/v1/interactive/state?character=alice&chat=c.jsonl",
                    Value::Null
                ),
                expected(
                    "POST /api/v1/generation/start",
                    json!({ "character": "Alice", "chat": "c.jsonl", "operation": "normal", "text": null, "enable_tools": true })
                ),
            ]
        );
    }

    #[test]
    fn dice_and_assistant_answers_are_read_from_the_wire() {
        let (address, _) = answer(
            r#"{"result":{"formula":"1d20","normalized":"1d20","label":null,"secret":false,"total":20,"terms":[],"is_critical_success":true,"is_critical_failure":false,"dc":null,"target_under":null,"success":null,"tier":null,"summary":"20"}}"#,
        );
        let rolled = client(&address)
            .roll_dice(&DiceRoll {
                formula: "1d20".to_string(),
                ..DiceRoll::default()
            })
            .unwrap();
        assert!(rolled.result.is_critical_success);
        assert_eq!(rolled.widget_event, None);
        let (address, _) = answer(
            r#"{"character":{"name":"助手","avatar":"__assistant__.png","description":"","system_prompt":"p","tags":[]},"chat":"topic.jsonl","system_prompt":"p"}"#,
        );
        let assistant = client(&address).ensure_assistant(true).unwrap();
        assert_eq!(
            (assistant.character.name.as_str(), assistant.chat.as_deref()),
            ("助手", Some("topic.jsonl"))
        );
    }
    #[test]
    fn quick_switch_reads_the_new_overview() {
        let (address, _) = answer(
            r#"{"active_profile_id":"p1","active":{"source":"custom","format":"openai_compat","url":"","reverse_proxy":"","model":"m","secret_id":null,"preset":"default","reasoning_effort":"low","show_thoughts":true},"profiles":[],"secrets":[]}"#,
        );
        let switched = client(&address)
            .quick_switch(&QuickSwitch::default())
            .unwrap();
        assert_eq!(switched.active.reasoning_effort.as_deref(), Some("low"));
        assert_eq!(switched.active.show_thoughts, Some(true));
    }

    /// Answers one request with the recorded headers and a canned SSE body.
    fn serve(body: &'static str) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let read = socket.read(&mut chunk).unwrap();
                assert!(read > 0);
                request.extend_from_slice(&chunk[..read]);
            }
            let _ = tx.send(String::from_utf8(request).unwrap());
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).unwrap();
        });
        (address, rx)
    }

    #[test]
    fn the_stream_sends_the_csrf_header_and_delivers_frames_in_order() {
        let (address, request) = serve(
            "data: {\"type\":\"started\"}\n\n\
             data: {\"type\":\"delta\",\"text\":\"a\"}\n\n\
             data: {\"type\":\"delta\",\"text\":\"b\"}\n\n\
             data: {\"type\":\"done\",\"text\":\"ab\",\"message_index\":1}\n\n",
        );
        let connection = Connection {
            base_url: format!("http://{address}"),
            username: "u".to_string(),
            password: "p".to_string(),
            ..Connection::default()
        };
        let mut frames = Vec::new();
        Client::new(&connection)
            .stream("gen-1", &AtomicBool::new(false), |frame| frames.push(frame))
            .unwrap();
        assert_eq!(
            frames,
            vec![
                StreamFrame::Started,
                StreamFrame::Delta {
                    text: "a".to_string(),
                    reasoning: String::new()
                },
                StreamFrame::Delta {
                    text: "b".to_string(),
                    reasoning: String::new()
                },
                StreamFrame::Done {
                    text: "ab".to_string(),
                    message_index: Some(1)
                },
            ]
        );
        let request = request.recv().unwrap().to_lowercase();
        assert!(request.starts_with("get /api/v1/stream/gen-1 "));
        assert!(request.contains("x-tt-invoke: 1"));
        assert!(
            request.contains("authorization: basic dtpw"),
            "request headers: {request}"
        );
    }

    #[test]
    fn a_cancelled_stream_stops_before_the_first_frame() {
        let (address, _request) = serve("data: {\"type\":\"delta\",\"text\":\"late\"}\n\n");
        let connection = Connection {
            base_url: format!("http://{address}"),
            ..Connection::default()
        };
        let mut frames = 0;
        Client::new(&connection)
            .stream("x", &AtomicBool::new(true), |_| frames += 1)
            .unwrap();
        assert_eq!(frames, 0);
    }

    #[test]
    fn retry_scheduled_frames_are_parsed_and_are_not_terminal() {
        let frame = StreamFrame::parse(
            r#"{"type":"retry_scheduled","attempt":2,"max_retries":3,"delay_ms":1500,"reason":"输出为空","observed_tokens":0}"#,
        )
        .unwrap();
        assert_eq!(
            frame,
            StreamFrame::RetryScheduled {
                attempt: 2,
                max_retries: 3,
                delay_ms: 1500,
                reason: "输出为空".to_string(),
                observed_tokens: Some(0),
            }
        );
        assert!(!frame.is_terminal());
        // Optional observed_tokens may be omitted.
        let bare = StreamFrame::parse(
            r#"{"type":"retry_scheduled","attempt":1,"max_retries":2,"delay_ms":500,"reason":"API 错误"}"#,
        )
        .unwrap();
        assert!(matches!(
            bare,
            StreamFrame::RetryScheduled {
                observed_tokens: None,
                ..
            }
        ));
    }

    #[test]
    fn write_requests_tag_the_client_id_and_get_requests_do_not() {
        let (address, requests) = answer("{}");
        let client = client(&address);
        client.settings().unwrap();
        client.patch_settings(json!({ "x": 1 })).unwrap();
        drop(client);
        let mut seen = Vec::new();
        while let Ok((head, _body)) = requests.try_recv() {
            let line = head.lines().next().unwrap_or_default().to_string();
            seen.push((line, head.contains("x-rt-client-id:")));
        }
        assert_eq!(seen.len(), 2);
        assert!(seen[0].0.starts_with("get /api/v1/settings"));
        assert!(!seen[0].1, "GET must not carry a client id header");
        assert!(seen[1].0.starts_with("patch /api/v1/settings"));
        assert!(seen[1].1, "write request must carry x-rt-client-id");
        assert!(client_id().starts_with("desktop-"));
        assert_eq!(client_id(), client_id());
    }

    #[test]
    fn backups_and_cherry_import_requests_carry_their_method_path_and_body() {
        let (address, requests) = answer(r#"{"backups":[]}"#);
        let client = client(&address);
        let listed = client.backups(Some("Alice"), Some("c.jsonl")).unwrap();
        assert!(listed.backups.is_empty());
        client.create_backup("Alice", "c.jsonl").unwrap();
        client.restore_backup("Alice-c.jsonl.bak", "Alice", "c.jsonl").unwrap();
        client
            .import_cherry_studio(&json!({ "messages": [] }), true)
            .unwrap();
        drop(client);
        let mut seen: Vec<(String, Value)> = Vec::new();
        while let Ok((head, body)) = requests.try_recv() {
            let mut words = head.split_whitespace();
            let request = format!(
                "{} {}",
                words.next().unwrap_or_default().to_uppercase(),
                words.next().unwrap_or_default()
            );
            let body = serde_json::from_str::<Value>(&body).unwrap_or(Value::Null);
            seen.push((request, body));
        }
        assert_eq!(
            seen,
            vec![
                (
                    "GET /api/v1/backups?character=alice&chat=c.jsonl".to_string(),
                    Value::Null
                ),
                (
                    "POST /api/v1/backups/create".to_string(),
                    json!({ "character": "Alice", "chat": "c.jsonl" })
                ),
                (
                    "POST /api/v1/backups/restore".to_string(),
                    json!({ "file_name": "Alice-c.jsonl.bak", "character": "Alice", "chat": "c.jsonl" })
                ),
                (
                    "POST /api/v1/import/cherry-studio".to_string(),
                    json!({ "data": { "messages": [] }, "dry_run": true })
                ),
            ]
        );
    }

    #[test]
    fn global_resource_changed_events_parse_with_aliases() {
        let message = SseMessage {
            event: Some("resource_changed".to_string()),
            data: r#"{"resource":"chat","action":"updated","target":"c.jsonl","origin_client_id":"pc-1","timestamp":"t","revision":4}"#.to_string(),
        };
        let event = GlobalEvent::parse(&message).unwrap();
        assert_eq!(
            event,
            GlobalEvent::ResourceChanged(ResourceChanged {
                resource: "chat".to_string(),
                action: "updated".to_string(),
                target: Some("c.jsonl".to_string()),
                origin_client_id: Some("pc-1".to_string()),
                generation_id: None,
                timestamp: "t".to_string(),
                revision: Some(4),
            })
        );
        // Sibling backend spelling (`client_id`, `id`, `secondary_id`) also reads.
        let aliased = GlobalEvent::parse(&SseMessage {
            event: Some("resource_changed".to_string()),
            data: r#"{"resource":"settings","action":"updated","id":"user","client_id":"phone-2"}"#.to_string(),
        })
        .unwrap();
        assert!(matches!(
            &aliased,
            GlobalEvent::ResourceChanged(ResourceChanged {
                origin_client_id: Some(id),
                target: Some(target),
                ..
            }) if id == "phone-2" && target == "user"
        ));
        assert!(GlobalEvent::parse(&SseMessage { event: None, data: "{}".into() }).is_none());
    }

    #[test]
    fn conflict_details_parse_current_hash_and_latest_messages() {
        let error = ApiError::from_body(
            409,
            r#"{"error":{"code":"conflict","message":"Chat was modified on another device","details":{"current_hash":"h2","latest_metadata":{"chat_id":9},"latest_messages":[{"name":"Alice","mes":"new","is_user":false,"message_id":"m-2"}]}}}"#,
        );
        assert_eq!(error.status, Some(409));
        let conflict = error.conflict().expect("409 details parse");
        assert_eq!(conflict.current_hash, "h2");
        assert_eq!(conflict.latest_metadata["chat_id"], 9);
        assert_eq!(conflict.latest_messages.len(), 1);
        assert_eq!(conflict.latest_messages[0].mes, "new");
        assert_eq!(conflict.latest_messages[0].message_id(), "m-2");
        assert!(
            ApiError::from_body(
                400,
                r#"{"error":{"code":"bad_request","message":"nope"}}"#
            )
            .conflict()
            .is_none()
        );
    }

    #[test]
    fn widget_cards_parse_badges_rows_and_actions() {
        let cards: WidgetCardsResponse = serde_json::from_value(json!({
            "version": 5,
            "pending_event_count": 2,
            "cards": [{
                "id": "stats",
                "kind": "stats",
                "title": "冒险者",
                "subtitle": "第 2 层",
                "version": 5,
                "badges": [{ "label": "HP", "value": "12/15", "tone": "warning" }],
                "rows": [{ "key": "金币", "value": "30", "tone": "accent" }],
                "actions": [{
                    "id": "attack",
                    "label": "攻击",
                    "event_type": "interactive_event",
                    "summary": "挥剑",
                    "payload": { "source": "native_cards", "event": "attack", "summary": "挥剑" },
                    "tone": "danger"
                }]
            }]
        }))
        .unwrap();
        assert_eq!(cards.version, 5);
        assert_eq!(cards.pending_event_count, 2);
        let card = &cards.cards[0];
        assert_eq!(card.subtitle.as_deref(), Some("第 2 层"));
        assert_eq!(card.badges[0].tone, "warning");
        assert_eq!(card.rows[0].tone.as_deref(), Some("accent"));
        assert_eq!(card.actions[0].event_type, "interactive_event");
        assert_eq!(card.actions[0].payload["event"], "attack");
        assert_eq!(card.actions[0].tone.as_deref(), Some("danger"));
    }

    #[test]
    fn checkpoint_request_and_response_round_trip() {
        let request = CheckpointRequest {
            character: "Alice".to_string(),
            chat_file: "story.jsonl".to_string(),
            keep_until_index: 4,
            save_branch: true,
            branch_label: Some("before-boss".to_string()),
        };
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            json!({
                "character": "Alice",
                "chat_file": "story.jsonl",
                "keep_until_index": 4,
                "save_branch": true,
                "branch_label": "before-boss"
            })
        );
        let response: CheckpointResponse = serde_json::from_value(json!({
            "restored": true,
            "character": "Alice",
            "chat_file": "story.jsonl",
            "remaining_messages": 5,
            "chat_hash": "abc",
            "branch_file": "story-branch.jsonl"
        }))
        .unwrap();
        assert!(response.restored);
        assert_eq!(response.remaining_messages, 5);
        assert_eq!(response.branch_file.as_deref(), Some("story-branch.jsonl"));
    }

    #[test]
    fn save_chat_body_carries_base_hash_and_message_ids() {
        let messages = vec![Message {
            name: "Alice".to_string(),
            mes: "hi".to_string(),
            message_id: "m-1".to_string(),
            ..Message::default()
        }];
        let body = save_chat_body(
            &messages,
            Some("hash-1"),
            Some("Bob"),
            Some(&json!({ "chat_id": 3 })),
        );
        assert_eq!(body["base_hash"], "hash-1");
        assert_eq!(body["user_name"], "Bob");
        assert_eq!(body["chat_metadata"]["chat_id"], 3);
        assert_eq!(body["messages"][0]["mes"], "hi");
        assert_eq!(body["messages"][0]["additional"]["message_id"], "m-1");
        let bare = save_chat_body(&messages, None, None, None);
        assert!(bare.get("base_hash").is_none());
    }

    #[test]
    fn prompt_assemble_normalizes_breakdown_max_context() {
        let prompt: PromptAssemble = serde_json::from_value::<PromptAssemble>(json!({
            "messages": [{ "role": "system", "content": "hello" }],
            "total_tokens": 12,
            "breakdown": { "system": 12, "max_context": 4096, "total": 12 },
            "preset_entries": [{
                "identifier": "main", "name": "Main", "role": "system",
                "enabled": true, "activated": true, "skip_reason": null,
                "injection_position": 0, "injection_depth": 0,
                "token_count": 12, "content_preview": "hello"
            }],
            "world_info_entries": [],
            "macro_effects": [],
            "regex_effects": [],
            "wire_payload_preview": { "model": "m" }
        }))
        .unwrap()
        .normalized();
        assert_eq!(prompt.max_context, 4096);
        assert_eq!(prompt.total_tokens, 12);
        assert_eq!(prompt.messages[0].role, "system");
        assert_eq!(prompt.preset_entries[0].identifier, "main");
        assert_eq!(prompt.wire_payload_preview["model"], "m");
    }

    #[test]
    fn save_chat_sends_put_with_base_hash() {
        let (address, requests) =
            answer(r#"{"saved":true,"file_name":"c.jsonl","chat_hash":"h2"}"#);
        let client = client(&address);
        let saved = client
            .save_chat(
                "Alice",
                "c.jsonl",
                &[Message {
                    name: "Alice".to_string(),
                    mes: "hi".to_string(),
                    ..Message::default()
                }],
                Some("h1"),
                Some("Bob"),
                None,
            )
            .unwrap();
        assert!(saved.saved);
        assert_eq!(saved.chat_hash, "h2");
        drop(client);
        let (head, body) = requests.try_recv().unwrap();
        assert!(head.starts_with("put /api/v1/chats/alice/c.jsonl "));
        let body: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["base_hash"], "h1");
        assert_eq!(body["messages"][0]["mes"], "hi");
    }

    #[test]
    fn events_stream_sends_since_revision_and_last_event_id_and_parses_resync() {
        let (address, request) = serve(
            "event: resync\ndata: {\"reason\":\"history_gap\",\"current_revision\":12}\n\n",
        );
        let client = client(&address);
        let mut events = Vec::new();
        client
            .stream_events(
                Some(7),
                &AtomicBool::new(false),
                |event| events.push(event),
                || {},
            )
            .unwrap();
        assert_eq!(
            events,
            vec![GlobalEvent::Resync {
                current_revision: Some(12)
            }]
        );
        let request = request.recv().unwrap().to_lowercase();
        assert!(
            request.starts_with("get /api/v1/events?since_revision=7 "),
            "request line: {request}"
        );
        assert!(
            request.contains("last-event-id: 7"),
            "request headers: {request}"
        );
    }
}
