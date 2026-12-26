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

use std::time::Instant;

use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;
use tt_domain::models::chat::message_date_format;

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

    /// Starting → Streaming.
    pub fn begin(&mut self) -> Vec<GenerationEvent> {
        if self.phase != Phase::Starting {
            return Vec::new();
        }
        self.phase = Phase::Streaming;
        vec![GenerationEvent::Started {
            generation_id: self.id.clone(),
            operation: self.operation,
        }]
    }

    /// Applies one parsed upstream item while streaming.
    pub fn apply(&mut self, item: StreamItem) -> Vec<GenerationEvent> {
        if self.phase != Phase::Streaming {
            return Vec::new();
        }
        match item {
            StreamItem::Text(delta) => return self.append_text(&delta),
            StreamItem::Reasoning(delta) => {
                if !self.options.collect_reasoning || self.stopped || delta.is_empty() {
                    return Vec::new();
                }
                self.reasoning.push_str(&delta);
                return vec![GenerationEvent::Delta { text: String::new(), reasoning: delta }];
            }
            StreamItem::ToolCallStart { index, id, name } => {
                let call = self.tool_call_mut(index);
                if id.is_some() {
                    call.id = id;
                }
                if name.is_some() {
                    call.name = name;
                }
            }
            StreamItem::ToolCallArguments { index, fragment } => self.tool_call_mut(index).arguments.push_str(&fragment),
            StreamItem::Usage(usage) => {
                let before = self.usage;
                self.round_usage.get_or_insert_with(TokenUsage::default).merge(usage);
                let current = accumulate_usage(self.completed_usage, self.round_usage).unwrap_or_default();
                self.usage = Some(current);
                // The API reports the usage once at the end, or twice (the
                // prompt at the start for Claude, the totals at the end).
                if before != Some(current) {
                    return vec![GenerationEvent::Usage { usage: current }];
                }
            }
            StreamItem::Finish(reason) => self.finish_reason = Some(reason),
            StreamItem::End => {}
        }
        Vec::new()
    }

    /// Clears one failed attempt so the same generation can try again without
    /// emitting another `started` frame.
    pub fn reset_for_retry(&mut self, started: chrono::DateTime<chrono::Utc>) {
        self.phase = Phase::Streaming;
        self.raw.clear();
        self.text.clear();
        self.reasoning.clear();
        self.tool_calls.clear();
        self.usage = None;
        self.completed_usage = None;
        self.round_usage = None;
        self.finish_reason = None;
        self.error = None;
        self.started = started;
        self.finished = None;
        self.stopped = false;
        self.message = None;
        self.calibration = None;
        self.tool_runs.clear();
    }

    /// Starts collecting the next round of a tool loop: the finished round's
    /// usage joins the total, and the text, reasoning and calls reset.
    pub fn start_next_round(&mut self) {
        if self.phase != Phase::Streaming {
            return;
        }
        self.completed_usage = accumulate_usage(self.completed_usage, self.round_usage.take());
        self.usage = self.completed_usage;
        self.raw.clear();
        self.text.clear();
        self.reasoning.clear();
        self.tool_calls.clear();
        self.finish_reason = None;
        self.stopped = false;
    }

    /// Records the tool calls executed during the generation.
    pub fn set_tool_runs(&mut self, runs: Vec<ToolRunRecord>) {
        self.tool_runs = runs;
    }

    /// Streaming → Finished; Aborted stays Aborted. Emits the tool calls with
    /// their complete arguments. The `done` frame follows once the shell
    /// has persisted the reply and recorded the calibration: [`Self::done_event`].
    pub fn finish(&mut self, now: chrono::DateTime<chrono::Utc>) -> Vec<GenerationEvent> {
        match self.phase {
            Phase::Starting | Phase::Streaming => self.phase = Phase::Finished,
            Phase::Aborted if self.finished.is_none() => {}
            _ => return Vec::new(),
        }
        self.finished = Some(now);
        self.text = strip_trailing_partial(&self.text, &self.options.stop_strings).to_string();
        self.tool_calls
            .iter()
            .filter(|call| call.id.is_some() || call.name.is_some() || !call.arguments.is_empty())
            .map(|call| GenerationEvent::ToolCall { call: call.clone() })
            .collect()
    }

    /// The `done` frame for a finished or aborted generation, with whatever
    /// was recorded after [`Self::finish`]. `None` while streaming or after
    /// a failure.
    pub fn done_event(&self) -> Option<GenerationEvent> {
        if !matches!(self.phase, Phase::Finished | Phase::Aborted) {
            return None;
        }
        Some(GenerationEvent::Done {
            generation_id: self.id.clone(),
            status: self.phase,
            operation: self.operation,
            text: self.text.clone(),
            reasoning: self.reasoning.clone(),
            tool_calls: self.tool_calls.clone(),
            usage: self.usage,
            message_index: self.message.as_ref().map(|message| message.index),
            swipe_id: self.message.as_ref().map(|message| message.swipe_id),
            persisted: self.message.is_some(),
            message_text: self.message.as_ref().map(|message| message.text.clone()),
            calibration: self.calibration.clone(),
        })
    }

    /// Anything before a terminal phase → Failed. Nothing is persisted.
    pub fn fail(&mut self, code: impl Into<String>, message: impl Into<String>) -> Vec<GenerationEvent> {
        if self.phase.is_terminal() {
            return Vec::new();
        }
        self.phase = Phase::Failed;
        let error = GenerationError { code: code.into(), message: message.into() };
        self.error = Some(error.clone());
        vec![GenerationEvent::Error { code: error.code, message: error.message }]
    }

    /// Registers the user's stop; the `done` frame follows when the stream
    /// task returns and [`Self::finish`] runs.
    pub fn abort(&mut self) -> bool {
        if self.phase.is_terminal() {
            return false;
        }
        self.phase = Phase::Aborted;
        true
    }

    /// Where the reply was stored, with the text it was stored as.
    pub fn record_persistence(&mut self, message: Option<PersistedMessage>) {
        self.message = message;
    }

    pub fn record_calibration(&mut self, report: CalibrationReport) {
        self.calibration = Some(report);
    }

    /// A failure after the generation itself ended (the reply could not be
    /// saved); the phase stays, the status and the feed say what went wrong.
    pub fn record_error(&mut self, code: impl Into<String>, message: impl Into<String>) {
        if self.phase.is_terminal() {
            self.error = Some(GenerationError { code: code.into(), message: message.into() });
        }
    }

    fn tool_call_mut(&mut self, index: usize) -> &mut ToolCall {
        let position = match self.tool_calls.iter().position(|call| call.index == index) {
            Some(position) => position,
            None => {
                self.tool_calls.push(ToolCall { index, ..ToolCall::default() });
                self.tool_calls.len() - 1
            }
        };
        &mut self.tool_calls[position]
    }

    fn append_text(&mut self, delta: &str) -> Vec<GenerationEvent> {
        if self.stopped || delta.is_empty() {
            return Vec::new();
        }
        self.raw.push_str(delta);
        let cut = self.options.stop_strings.cut(&self.raw).to_string();
        let delta = {
            let previous = strip_trailing_partial(&self.text, &self.options.stop_strings);
            let visible = strip_trailing_partial(&cut, &self.options.stop_strings);
            visible.strip_prefix(previous).filter(|added| !added.is_empty()).map(str::to_string)
        };
        self.text = cut;
        if self.options.stop_strings.complete(&self.raw) {
            self.stopped = true;
        }
        delta.map_or_else(Vec::new, |text| vec![GenerationEvent::Delta { text, reasoning: String::new() }])
    }
}

/// Adds the prompt, completion and cache counts of two rounds.
fn accumulate_usage(completed: Option<TokenUsage>, round: Option<TokenUsage>) -> Option<TokenUsage> {
    match (completed, round) {
        (None, None) => None,
        (Some(usage), None) | (None, Some(usage)) => Some(usage),
        (Some(left), Some(right)) => Some(TokenUsage {
            prompt_tokens: left.prompt_tokens.saturating_add(right.prompt_tokens),
            completion_tokens: left.completion_tokens.saturating_add(right.completion_tokens),
            cached_tokens: match (left.cached_tokens, right.cached_tokens) {
                (None, None) => None,
                (left, right) => Some(left.unwrap_or(0).saturating_add(right.unwrap_or(0))),
            },
        }),
    }
}

impl GenerationResult {
    /// SillyTavern's `gen_started` / `gen_finished`: a Date, serialised.
    pub fn gen_started(&self) -> String {
        self.started.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    }

    pub fn gen_finished(&self) -> String {
        self.finished.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    }

    /// The `send_date` of the reply, in SillyTavern's format.
    pub fn send_date(&self) -> String {
        message_date_format(self.finished)
    }
}

/// Renders at most one `html` frame per interval, plus the final one.
///
/// Chunks arrive at network pace; re-rendering a whole message per chunk is
/// wasted work nobody sees. The shell asks [`Self::due`] on every delta and
/// renders when it says so, and always renders once more at the end.
#[derive(Debug)]
pub struct HtmlThrottle {
    interval: std::time::Duration,
    last_render: Option<Instant>,
}

impl HtmlThrottle {
    pub fn new(interval: std::time::Duration) -> Self {
        Self { interval, last_render: None }
    }

    pub fn due(&self, now: Instant) -> bool {
        self.last_render.is_none_or(|last| now.duration_since(last) >= self.interval)
    }

    pub fn rendered(&mut self, now: Instant) {
        self.last_render = Some(now);
    }
}

/// The last render, so a tick whose text did not change reuses the HTML.
///
/// Streaming text only grows by appending, so the cached prefix is either
/// the whole text (a tick without new text) or no match at all.
#[derive(Debug, Default)]
pub struct RenderCache {
    text: String,
    html: String,
}

impl RenderCache {
    pub fn get(&self, text: &str) -> Option<&str> {
        (self.text == text).then_some(self.html.as_str())
    }

    pub fn put(&mut self, text: &str, html: String) {
        self.text = text.to_string();
        self.html = html;
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn started() -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339("2026-01-01T00:00:00.000Z").unwrap().into()
    }

    fn streaming(id: &str, operation: Operation, options: MachineOptions) -> GenerationMachine {
        let mut machine = GenerationMachine::new(id, operation, options, started());
        machine.begin();
        machine
    }

    fn text(delta: &str) -> StreamItem {
        StreamItem::Text(delta.to_string())
    }

    fn done_of(events: &[GenerationEvent]) -> &GenerationEvent {
        assert_eq!(events.len(), 1, "one event: {events:?}");
        &events[0]
    }

    #[test]
    fn begin_emits_started_once_and_streams() {
        let mut machine = GenerationMachine::new("g1", Operation::Normal, MachineOptions::default(), started());
        assert_eq!(machine.phase(), Phase::Starting);
        let events = machine.begin();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind(), "started");
        assert_eq!(machine.phase(), Phase::Streaming);
        assert!(machine.begin().is_empty(), "a second begin does nothing");
    }

    #[test]
    fn chunks_accumulate_and_each_emits_its_delta() {
        let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
        let events = machine.apply(text("Hello"));
        assert_eq!(events, vec![GenerationEvent::Delta { text: "Hello".into(), reasoning: String::new() }]);
        machine.apply(text(" there"));
        machine.apply(text("!"));
        assert_eq!(machine.text(), "Hello there!");
        assert_eq!(machine.display_text(), "Hello there!");
        assert!(machine.result().is_none(), "no result until finished");
    }

    #[test]
    fn finish_emits_the_tool_calls_then_done_after_the_shell_recorded_the_rest() {
        let mut machine = GenerationMachine::new(
            "g1",
            Operation::Normal,
            MachineOptions { api: "custom".into(), model: "gpt".into(), ..Default::default() },
            started(),
        );
        machine.begin();
        machine.apply(text("Hi"));
        machine.apply(StreamItem::Finish("stop".into()));
        machine.apply(StreamItem::End);
        assert!(machine.finish(started()).is_empty(), "no tool calls, no frames");
        assert_eq!(machine.phase(), Phase::Finished);
        assert!(machine.is_terminal());
        let events = [machine.done_event().expect("done")];
        let done = done_of(&events);
        let GenerationEvent::Done { status, text, persisted, message_index, swipe_id, calibration, .. } = done else {
            panic!("expected done, got {done:?}");
        };
        assert_eq!(*status, Phase::Finished);
        assert_eq!(text, "Hi");
        assert!(!persisted);
        assert_eq!((*message_index, *swipe_id), (None, None));
        assert!(calibration.is_none());
        let result = machine.result().expect("result after finish");
        assert_eq!(result.finish_reason.as_deref(), Some("stop"));
        assert_eq!((result.api.as_str(), result.model.as_str()), ("custom", "gpt"));
        machine.record_persistence(Some(PersistedMessage { index: 3, swipe_id: 0, text: "Hi".into() }));
        machine.record_calibration(CalibrationReport { applied: 1.0, updated: 1.2, samples: 1 });
        let GenerationEvent::Done { message_index, swipe_id, persisted, message_text, calibration, .. } = machine.done_event().unwrap() else {
            panic!("done");
        };
        assert_eq!((message_index, swipe_id, persisted), (Some(3), Some(0), true));
        assert_eq!(message_text.as_deref(), Some("Hi"));
        assert_eq!(calibration.unwrap(), CalibrationReport { applied: 1.0, updated: 1.2, samples: 1 });
        assert!(machine.finish(started()).is_empty(), "terminal phases emit nothing more");
    }

    #[test]
    fn an_error_mid_stream_fails_and_keeps_no_done() {
        let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
        machine.apply(text("part"));
        let events = machine.fail("upstream_failure", "connection reset");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind(), "error");
        assert_eq!(machine.phase(), Phase::Failed);
        assert_eq!(machine.error(), Some(&GenerationError { code: "upstream_failure".into(), message: "connection reset".into() }));
        assert!(machine.apply(text("more")).is_empty(), "nothing after a failure");
        assert!(machine.finish(started()).is_empty(), "a failed generation has no done");
        assert!(machine.done_event().is_none());
        assert!(machine.result().is_none(), "a failed generation has no result to persist");
        assert_eq!(machine.text(), "part", "the partial text stays readable for the status");
        assert_eq!(machine.snapshot().phase, Phase::Failed);
    }

    #[test]
    fn abort_keeps_the_text_and_finishes_as_aborted() {
        let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
        machine.apply(text("kept"));
        assert!(machine.abort());
        assert_eq!(machine.phase(), Phase::Aborted);
        assert!(machine.is_aborted());
        assert!(machine.apply(text("late")).is_empty(), "chunks after the stop are ignored");
        assert!(machine.finish(started()).is_empty());
        let events = [machine.done_event().unwrap()];
        let GenerationEvent::Done { status, text, .. } = done_of(&events) else {
            panic!("done");
        };
        assert_eq!(*status, Phase::Aborted);
        assert_eq!(text, "kept");
        assert_eq!(machine.result().expect("aborted keeps the result").text, "kept");
        assert!(!machine.abort(), "a terminal machine cannot be aborted again");
    }

    #[test]
    fn a_stopping_string_cuts_the_text_and_ends_the_collection() {
        let mut machine = streaming(
            "g1",
            Operation::Normal,
            MachineOptions { stop_strings: StoppingStrings::new(["<END>"]), collect_reasoning: false, ..Default::default() },
        );
        machine.apply(text("One two"));
        machine.apply(text(" three<END> four"));
        assert_eq!(machine.text(), "One two three");
        assert!(machine.is_stopped());
        machine.apply(text(" five"));
        assert_eq!(machine.text(), "One two three", "nothing after the stop");
        assert_eq!(machine.display_text(), "One two three");
    }

    #[test]
    fn a_trailing_fragment_of_a_stopping_string_is_hidden_until_it_completes() {
        let mut machine = streaming(
            "g1",
            Operation::Normal,
            MachineOptions { stop_strings: StoppingStrings::new(["<END>"]), collect_reasoning: false, ..Default::default() },
        );
        machine.apply(text("Hi <EN"));
        assert_eq!(machine.text(), "Hi <EN");
        assert_eq!(machine.display_text(), "Hi ");
        machine.apply(text("D>"));
        assert_eq!(machine.text(), "Hi ");
    }

    #[test]
    fn reasoning_is_collected_only_when_asked() {
        let mut machine = streaming("g1", Operation::Normal, MachineOptions { collect_reasoning: true, ..Default::default() });
        let events = machine.apply(StreamItem::Reasoning("thinking".into()));
        assert_eq!(events[0].kind(), "delta");
        let GenerationEvent::Delta { text, reasoning } = &events[0] else { panic!("delta") };
        assert!(text.is_empty());
        assert_eq!(reasoning, "thinking");
        assert_eq!(machine.reasoning(), "thinking");

        let mut quiet = streaming("g2", Operation::Normal, MachineOptions::default());
        assert!(quiet.apply(StreamItem::Reasoning("thinking".into())).is_empty());
        assert_eq!(quiet.reasoning(), "");
    }

    #[test]
    fn tool_calls_accumulate_by_index_and_come_out_complete() {
        let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
        machine.apply(StreamItem::ToolCallStart { index: 0, id: Some("call_1".into()), name: Some("roll".into()) });
        machine.apply(StreamItem::ToolCallArguments { index: 0, fragment: "{\"sides\":".into() });
        machine.apply(text("I roll."));
        machine.apply(StreamItem::ToolCallArguments { index: 0, fragment: "20}".into() });
        machine.apply(StreamItem::ToolCallStart { index: 1, id: Some("call_2".into()), name: Some("flip".into()) });
        let events = machine.finish(started());
        assert_eq!(events.len(), 2, "one tool_call per call");
        assert!(matches!(&events[0], GenerationEvent::ToolCall { call } if call.arguments == "{\"sides\":20}" && call.id.as_deref() == Some("call_1")));
        assert!(matches!(&events[1], GenerationEvent::ToolCall { call } if call.index == 1 && call.arguments.is_empty()));
        let GenerationEvent::Done { tool_calls, .. } = machine.done_event().unwrap() else { panic!("done") };
        assert_eq!(tool_calls.len(), 2);
    }

    #[test]
    fn usage_merges_the_parts_the_api_reports_in_pieces() {
        let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
        let events = machine.apply(StreamItem::Usage(TokenUsage { prompt_tokens: 120, ..Default::default() }));
        assert_eq!(events.len(), 1, "the first report is an event");
        let events = machine.apply(StreamItem::Usage(TokenUsage { prompt_tokens: 120, completion_tokens: 30, cached_tokens: Some(64) }));
        assert_eq!(events.len(), 1, "the completion count arriving is an event");
        assert_eq!(machine.usage(), Some(TokenUsage { prompt_tokens: 120, completion_tokens: 30, cached_tokens: Some(64) }));
        assert!(machine.apply(StreamItem::Usage(TokenUsage { prompt_tokens: 120, completion_tokens: 30, cached_tokens: Some(64) })).is_empty(), "a repeat is not");
        assert_eq!(TokenUsage { prompt_tokens: 2, completion_tokens: 3, cached_tokens: None }.total(), 5);
    }

    #[test]
    fn items_before_begin_are_ignored_and_a_recorded_error_keeps_the_phase() {
        let mut machine = GenerationMachine::new("g1", Operation::Normal, MachineOptions::default(), started());
        assert!(machine.apply(text("early")).is_empty());
        machine.begin();
        machine.apply(text("x"));
        machine.finish(started());
        machine.record_error("internal", "could not save");
        assert_eq!(machine.phase(), Phase::Finished, "the generation itself did end");
        assert_eq!(machine.snapshot().error.unwrap().code, "internal");
    }

    #[test]
    fn starting_the_next_round_accumulates_usage_and_clears_the_round() {
        let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
        machine.apply(text("first"));
        machine.apply(StreamItem::ToolCallStart { index: 0, id: Some("call_1".into()), name: Some("roll".into()) });
        machine.apply(StreamItem::Usage(TokenUsage { prompt_tokens: 100, completion_tokens: 10, cached_tokens: None }));
        machine.start_next_round();
        assert_eq!(machine.usage(), Some(TokenUsage { prompt_tokens: 100, completion_tokens: 10, cached_tokens: None }));
        assert_eq!(machine.text(), "");
        assert!(machine.tool_calls().is_empty());

        machine.apply(text("second"));
        machine.apply(StreamItem::Usage(TokenUsage { prompt_tokens: 150, completion_tokens: 5, cached_tokens: Some(20) }));
        assert_eq!(machine.text(), "second");
        assert_eq!(
            machine.usage(),
            Some(TokenUsage { prompt_tokens: 250, completion_tokens: 15, cached_tokens: Some(20) })
        );
        machine.finish(started());
        assert_eq!(
            machine.result().expect("result").usage,
            Some(TokenUsage { prompt_tokens: 250, completion_tokens: 15, cached_tokens: Some(20) })
        );
    }

    #[test]
    fn tool_loop_events_carry_their_wire_names_and_card_kind() {
        let request = GenerationEvent::ToolCallRequest {
            call_id: "call_1".into(),
            name: "roll_dice".into(),
            arguments: "{\"sides\":20}".into(),
            delegated: true,
        };
        assert_eq!(request.event_name(), "tool_call_request");
        assert_eq!(request.kind(), "tool_call_request");
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            json!({
                "type": "tool_call_request",
                "call_id": "call_1",
                "name": "roll_dice",
                "arguments": "{\"sides\":20}",
                "delegated": true
            })
        );

        let without_card = GenerationEvent::ToolResult {
            call_id: "call_1".into(),
            name: "roll_dice".into(),
            ok: false,
            content: "timed out".into(),
            data: Value::Null,
            card_kind: None,
        };
        assert_eq!(without_card.event_name(), "tool_result");
        assert_eq!(
            serde_json::to_value(&without_card).unwrap(),
            json!({
                "type": "tool_result",
                "call_id": "call_1",
                "name": "roll_dice",
                "ok": false,
                "content": "timed out",
                "data": null
            })
        );
        let with_card = GenerationEvent::ToolResult {
            call_id: "call_1".into(),
            name: "roll_dice".into(),
            ok: true,
            content: "15".into(),
            data: json!({ "total": 15 }),
            card_kind: Some("dice".into()),
        };
        assert_eq!(serde_json::to_value(&with_card).unwrap()["card_kind"], "dice");
    }

    #[test]
    fn the_wire_shapes_are_snake_case_with_a_type_tag() {
        let events = [
            GenerationEvent::Started { generation_id: "g".into(), operation: Operation::Swipe },
            GenerationEvent::Delta { text: "a".into(), reasoning: String::new() },
            GenerationEvent::Html { html: "<p>a</p>".into(), text: "a".into(), is_final: false },
            GenerationEvent::ToolCall { call: ToolCall { index: 0, id: Some("c".into()), name: None, arguments: "{}".into() } },
            GenerationEvent::Usage { usage: TokenUsage { prompt_tokens: 1, completion_tokens: 2, cached_tokens: None } },
            GenerationEvent::Error { code: "internal".into(), message: "x".into() },
        ];
        let values: Vec<serde_json::Value> = events.iter().map(serde_json::to_value).map(Result::unwrap).collect();
        assert_eq!(values[0], json!({ "type": "started", "generation_id": "g", "operation": "swipe" }));
        assert_eq!(values[1], json!({ "type": "delta", "text": "a" }));
        assert_eq!(values[2], json!({ "type": "html", "html": "<p>a</p>", "text": "a", "is_final": false }));
        assert_eq!(values[3], json!({ "type": "tool_call", "index": 0, "id": "c", "arguments": "{}" }));
        assert_eq!(values[4], json!({ "type": "usage", "prompt_tokens": 1, "completion_tokens": 2 }));
        assert_eq!(values[5], json!({ "type": "error", "code": "internal", "message": "x" }));
        assert_eq!(Phase::Aborted.as_str(), "aborted");
        assert_eq!(Operation::parse("SWIPE"), Some(Operation::Swipe));
        assert_eq!(Operation::parse(""), Some(Operation::Normal));
        assert_eq!(Operation::parse("nope"), None);
        assert_eq!(Operation::parse("quiet"), Some(Operation::Quiet));
        assert!(!Operation::Impersonate.persists() && Operation::Regenerate.persists());
        assert!(!Operation::Quiet.persists(), "quiet generations never write to the chat");
        assert_eq!(Operation::Regenerate.generation_type(), GenerationType::Normal);
        assert_eq!(Operation::Quiet.generation_type(), GenerationType::Normal);
    }

    #[test]
    fn the_throttle_renders_once_per_interval_and_the_cache_reuses_unchanged_text() {
        let mut throttle = HtmlThrottle::new(std::time::Duration::from_millis(200));
        let t0 = Instant::now();
        assert!(throttle.due(t0), "the first render is always due");
        throttle.rendered(t0);
        assert!(!throttle.due(t0 + std::time::Duration::from_millis(100)));
        assert!(throttle.due(t0 + std::time::Duration::from_millis(200)));

        let mut cache = RenderCache::default();
        assert_eq!(cache.get("a"), None);
        cache.put("a", "<p>a</p>".into());
        assert_eq!(cache.get("a"), Some("<p>a</p>"));
        assert_eq!(cache.get("ab"), None, "streamed text grows, so a prefix is not a hit");
        cache.put("ab", "<p>ab</p>".into());
        assert_eq!(cache.get("ab"), Some("<p>ab</p>"));
    }

    #[test]
    fn the_result_carries_the_legacy_timestamps() {
        let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
        machine.apply(text("x"));
        machine.finish(started());
        let result = machine.result().expect("result after finish");
        assert_eq!(result.gen_started(), "2026-01-01T00:00:00.000Z");
        assert_eq!(result.gen_finished(), "2026-01-01T00:00:00.000Z");
        assert!(result.send_date().contains("2026"), "{}", result.send_date());
    }
}
