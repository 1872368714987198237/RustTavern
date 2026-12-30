//! The generation state machine: one in-flight generation as pure state,
//! no I/O and no runtime.
//!
//! The async shell in `super` feeds it the items it parses from the upstream
//! stream ([`StreamItem`]) and forwards the events it returns ([`GenerationEvent`])
//! to the SSE stream. Every transition is a plain method, so the rules —
//! what a delta does, what an abort keeps, what `done` carries — are tested
//! without a tokio runtime.
//!
//! The phases follow the legacy `StreamingProcessor`: the text grows while
//! it streams, the finished text is kept when it is finished or stopped,
//! and an error leaves nothing behind.

use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

use super::cleanup::{StoppingStrings, strip_trailing_partial};
use super::tools::ToolRunRecord;
use crate::services::prompt_assembly::GenerationType;

/// Which chat operation a generation is part of; decides how the chat is
/// treated before the prompt and how the reply is persisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    /// A new reply after everything that is in the chat.
    #[default]
    Normal,
    /// Another swipe for the last reply.
    Swipe,
    /// More text for the last reply.
    Continue,
    /// The user's next message; nothing is persisted.
    Impersonate,
    /// The last reply is replaced by a new one.
    Regenerate,
    /// A normal prompt whose reply is not written to the chat (side-by-side
    /// comparison and other read-only generations).
    Quiet,
}

impl Operation {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "normal" | "" => Some(Self::Normal),
            "swipe" => Some(Self::Swipe),
            "continue" => Some(Self::Continue),
            "impersonate" => Some(Self::Impersonate),
            "regenerate" => Some(Self::Regenerate),
            "quiet" => Some(Self::Quiet),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Swipe => "swipe",
            Self::Continue => "continue",
            Self::Impersonate => "impersonate",
            Self::Regenerate => "regenerate",
            Self::Quiet => "quiet",
        }
    }

    /// The kind the prompt assembler builds for.
    pub fn generation_type(self) -> GenerationType {
        match self {
            Self::Normal | Self::Regenerate | Self::Quiet => GenerationType::Normal,
            Self::Swipe => GenerationType::Swipe,
            Self::Continue => GenerationType::Continue,
            Self::Impersonate => GenerationType::Impersonate,
        }
    }

    /// Whether the reply ends up in the chat.
    pub fn persists(self) -> bool {
        !matches!(self, Self::Impersonate | Self::Quiet)
    }
}

/// Where a generation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Registered, the request not yet answered.
    Starting,
    /// The upstream is sending.
    Streaming,
    /// Done; the reply was persisted when the operation persists one.
    Finished,
    /// The upstream failed; nothing was persisted.
    Failed,
    /// Stopped by the user; the text so far is kept as finished text.
    Aborted,
}

impl Phase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Streaming => "streaming",
            Self::Finished => "finished",
            Self::Failed => "failed",
            Self::Aborted => "aborted",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Finished | Self::Failed | Self::Aborted)
    }
}

/// Token counts the API reported; zero where it reported nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, TS)]
pub struct TokenUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    /// Part of the prompt that was served from the provider's cache.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cached_tokens: Option<u32>,
}

impl TokenUsage {
    pub fn total(&self) -> u32 {
        self.prompt_tokens + self.completion_tokens
    }

    /// Fills in what `later` has and this one does not.
    pub fn merge(&mut self, later: TokenUsage) {
        if later.prompt_tokens > 0 {
            self.prompt_tokens = later.prompt_tokens;
        }
        if later.completion_tokens > 0 {
            self.completion_tokens = later.completion_tokens;
        }
        if later.cached_tokens.is_some() {
            self.cached_tokens = later.cached_tokens;
        }
    }
}

/// One tool call, as the Function Calling loop will receive it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, TS)]
pub struct ToolCall {
    pub index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
    /// The JSON arguments, concatenated as they streamed.
    pub arguments: String,
}

/// One thing an upstream chunk meant, in the order the stream said it.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamItem {
    Text(String),
    Reasoning(String),
    ToolCallStart { index: usize, id: Option<String>, name: Option<String> },
    ToolCallArguments { index: usize, fragment: String },
    Usage(TokenUsage),
    Finish(String),
    /// The stream ended normally (`[DONE]` or `message_stop`).
    End,
}

/// What the machine has collected, for `done` and for persisting.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GenerationResult {
    /// The text, cut at the first stopping string.
    pub text: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Option<TokenUsage>,
    pub finish_reason: Option<String>,
    /// SillyTavern's `gen_started`, `gen_finished`.
    pub started: chrono::DateTime<chrono::Utc>,
    pub finished: chrono::DateTime<chrono::Utc>,
    /// What the reply was made with, for `extra.api` / `extra.model`.
    pub api: String,
    pub model: String,
    /// The tool calls executed during this generation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_runs: Vec<ToolRunRecord>,
}

/// What the state machine needs to know about the outside.
#[derive(Debug, Clone, Default)]
pub struct MachineOptions {
    /// The user's stopping strings, already macro-expanded; the text is cut
    /// at the first one (the API gets them as `stop` too, this is the guard).
    pub stop_strings: StoppingStrings,
    /// `show_thoughts`: whether reasoning is collected and sent.
    pub collect_reasoning: bool,
    /// `chat_completion_source` and the model, as the reply's `extra` records them.
    pub api: String,
    pub model: String,
}

/// The calibration numbers of one request, for `done`.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct CalibrationReport {
    /// The multiplier the prompt estimate was scaled by.
    pub applied: f64,
    /// The multiplier after this request's usage was recorded.
    pub updated: f64,
    pub samples: u32,
}

/// A frame of `GET /api/v1/stream/{id}` for a generation, in wire shape.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum GenerationEvent {
    Started {
        generation_id: String,
        operation: Operation,
    },
    /// Incremental text or reasoning; the empty one is left out.
    Delta {
        #[serde(skip_serializing_if = "String::is_empty")]
        #[ts(optional = nullable)]
        text: String,
        #[serde(skip_serializing_if = "String::is_empty")]
        #[ts(optional = nullable)]
        reasoning: String,
    },
    /// The message rendered so far, with the text it was rendered from.
    Html {
        html: String,
        text: String,
        is_final: bool,
    },
    /// A tool call with its complete arguments.
    ToolCall {
        #[serde(flatten)]
        call: ToolCall,
    },
    /// A tool call about to be executed by the local or delegated runner.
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
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        card_kind: Option<String>,
    },
    Usage {
        #[serde(flatten)]
        usage: TokenUsage,
    },
    /// Another attempt will start after `delay_ms`; the stream stays open.
    RetryScheduled {
        attempt: u32,
        max_retries: u32,
        delay_ms: u64,
        reason: String,
    },
    Done {
        generation_id: String,
        status: Phase,
        operation: Operation,
        text: String,
        reasoning: String,
        tool_calls: Vec<ToolCall>,
        usage: Option<TokenUsage>,
        /// Where the reply was stored; `None` for impersonate.
        message_index: Option<usize>,
        swipe_id: Option<u32>,
        /// The reply was written to the chat file.
        persisted: bool,
        /// The stored `mes` of the reply: the text after the cleanup rules
        /// ran, and for a continuation the whole message.
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        message_text: Option<String>,
        /// The token-usage calibration this request applied, and the one
        /// its usage produced.
        calibration: Option<CalibrationReport>,
    },
    Error {
        code: String,
        message: String,
    },
}

impl GenerationEvent {
    /// The wire `type` of the frame.
    pub fn event_name(&self) -> &'static str {
        match self {
            Self::Started { .. } => "started",
            Self::Delta { .. } => "delta",
            Self::Html { .. } => "html",
            Self::ToolCall { .. } => "tool_call",
            Self::ToolCallRequest { .. } => "tool_call_request",
            Self::ToolResult { .. } => "tool_result",
            Self::Usage { .. } => "usage",
            Self::RetryScheduled { .. } => "retry_scheduled",
            Self::Done { .. } => "done",
            Self::Error { .. } => "error",
        }
    }

    pub fn kind(&self) -> &'static str {
        self.event_name()
    }
}

/// A failure as the status and the `error` frame carry it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct GenerationError {
    pub code: String,
    pub message: String,
}

/// The message a reply was stored as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedMessage {
    pub index: usize,
    pub swipe_id: u32,
    /// The stored `mes`.
    pub text: String,
}

/// What `GET /api/v1/generation/status` sees.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct GenerationSnapshot {
    pub generation_id: String,
    pub operation: Operation,
    pub phase: Phase,
    pub text: String,
    pub reasoning: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Option<TokenUsage>,
    pub message_index: Option<usize>,
    pub swipe_id: Option<u32>,
    pub persisted: bool,
    pub error: Option<GenerationError>,
}

/// One generation, from registration to a terminal phase.
#[derive(Debug)]
pub struct GenerationMachine {
    id: String,
    operation: Operation,
    options: MachineOptions,
    phase: Phase,
    /// The text as it streamed, before the stopping strings cut it.
    raw: String,
    text: String,
    reasoning: String,
    tool_calls: Vec<ToolCall>,
    usage: Option<TokenUsage>,
    /// Usage of the rounds that already finished, kept across a tool loop.
    completed_usage: Option<TokenUsage>,
    /// Usage of the round currently streaming.
    round_usage: Option<TokenUsage>,
    finish_reason: Option<String>,
    error: Option<GenerationError>,
    started: chrono::DateTime<chrono::Utc>,
    finished: Option<chrono::DateTime<chrono::Utc>>,
    /// Set when a stopping string was seen: the upstream may keep sending.
    stopped: bool,
    message: Option<PersistedMessage>,
    calibration: Option<CalibrationReport>,
    tool_runs: Vec<ToolRunRecord>,
}

impl GenerationMachine {
    pub fn new(id: impl Into<String>, operation: Operation, options: MachineOptions, started: chrono::DateTime<chrono::Utc>) -> Self {
        Self {
            id: id.into(),
            operation,
            options,
            phase: Phase::Starting,
            raw: String::new(),
            text: String::new(),
            reasoning: String::new(),
            tool_calls: Vec::new(),
            usage: None,
            completed_usage: None,
            round_usage: None,
            finish_reason: None,
            error: None,
            started,
            finished: None,
            stopped: false,
            message: None,
            calibration: None,
            tool_runs: Vec::new(),
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn operation(&self) -> Operation {
        self.operation
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn is_terminal(&self) -> bool {
        self.phase.is_terminal()
    }

    pub fn is_aborted(&self) -> bool {
        self.phase == Phase::Aborted
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn reasoning(&self) -> &str {
        &self.reasoning
    }

    pub fn tool_calls(&self) -> &[ToolCall] {
        &self.tool_calls
    }

    pub fn usage(&self) -> Option<TokenUsage> {
        self.usage
    }

    pub fn error(&self) -> Option<&GenerationError> {
        self.error.as_ref()
    }

    /// The text to render: the text without a trailing fragment of a
    /// stopping string, which the legacy frontend hid while streaming.
    pub fn display_text(&self) -> &str {
        strip_trailing_partial(&self.text, &self.options.stop_strings)
    }

    /// Whether a stopping string completed: the upstream has nothing more
    /// worth waiting for.
    pub fn is_stopped(&self) -> bool {
        self.stopped
    }

    /// Everything the status endpoint reports.
    pub fn snapshot(&self) -> GenerationSnapshot {
        GenerationSnapshot {
            generation_id: self.id.clone(),
            operation: self.operation,
            phase: self.phase,
            text: self.text.clone(),
            reasoning: self.reasoning.clone(),
            tool_calls: self.tool_calls.clone(),
            usage: self.usage,
            message_index: self.message.as_ref().map(|message| message.index),
            swipe_id: self.message.as_ref().map(|message| message.swipe_id),
            persisted: self.message.is_some(),
            error: self.error.clone(),
        }
    }

    /// The collected result; `None` until [`Self::finish`] ran.
    pub fn result(&self) -> Option<GenerationResult> {
        self.finished.map(|finished| GenerationResult {
            text: self.text.clone(),
            reasoning: self.reasoning.clone(),
            tool_calls: self.tool_calls.clone(),
            usage: self.usage,
            finish_reason: self.finish_reason.clone(),
            started: self.started,
            finished,
            api: self.options.api.clone(),
            model: self.options.model.clone(),
            tool_runs: self.tool_runs.clone(),
        })
    }
}

mod helpers;
mod transitions;

pub use self::helpers::{HtmlThrottle, RenderCache};

#[cfg(test)]
mod tests;
