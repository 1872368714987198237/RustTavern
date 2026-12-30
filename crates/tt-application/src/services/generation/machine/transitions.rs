//! State transitions of [`GenerationMachine`]: what each upstream item does,
//! how a retry resets, and how a generation reaches a terminal phase.

use super::*;

impl GenerationMachine {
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
