//! Structured chat interactive state and reactive widget event queue.
//!
//! State lives in `chat.chat_metadata.extensions.rusttavern.interactive`.
//! `write_interactive_state_value` preserves sibling keys under the
//! `rusttavern` namespace (for example `topic_title` and
//! `assistant_system_prompt`).

use std::collections::HashMap;

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

const RUSTTAVERN_EXTENSION_KEY: &str = "rusttavern";
const INTERACTIVE_STATE_KEY: &str = "interactive";
const MAX_HISTORY: usize = 20;
const MAX_WIDGET_EVENTS: usize = 50;
const MAX_STATE_PROMPT_CHARS: usize = 900;
const MAX_EVENTS_PROMPT_CHARS: usize = 700;
pub const MAX_STATE_PATCH_BYTES: usize = 64 * 1024;
pub const MAX_EVENT_SUMMARY_CHARS: usize = 1000;
pub const MAX_PATCH_REASON_CHARS: usize = 200;

/// How the chat should react to a widget event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ReactionMode {
    #[default]
    Queue,
    Auto,
    Silent,
}

/// Prior state captured before a patch is applied.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct StateSnapshot {
    pub version: u64,
    pub reason: String,
    pub source: String,
    pub timestamp: String,
    pub state: Map<String, Value>,
}

/// Event emitted by a reactive widget (button, dice card, status bar, ...).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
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

/// Complete interactive state stored with a chat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct ChatInteractiveState {
    pub state: Map<String, Value>,
    pub version: u64,
    pub reaction_mode: ReactionMode,
    pub history: Vec<StateSnapshot>,
    pub widget_events: Vec<WidgetEvent>,
}

impl Default for ChatInteractiveState {
    fn default() -> Self {
        Self {
            state: Map::new(),
            version: 0,
            reaction_mode: ReactionMode::Queue,
            history: Vec::new(),
            widget_events: Vec::new(),
        }
    }
}

/// Read the interactive state from `chat_metadata.extensions`, falling back to
/// the default empty state when absent or unreadable.
pub fn read_interactive_state(extensions: &HashMap<String, Value>) -> ChatInteractiveState {
    extensions
        .get(RUSTTAVERN_EXTENSION_KEY)
        .and_then(|value| value.get(INTERACTIVE_STATE_KEY))
        .and_then(|value| serde_json::from_value(value.clone()).ok())
        .unwrap_or_default()
}

/// Build the replacement `rusttavern` extension value, preserving sibling keys
/// from `existing_rusttavern`.
pub fn write_interactive_state_value(
    existing_rusttavern: Option<&Value>,
    interactive: &ChatInteractiveState,
) -> Value {
    let mut object = match existing_rusttavern {
        Some(Value::Object(existing)) => existing.clone(),
        _ => Map::new(),
    };
    let interactive_value = serde_json::to_value(interactive).unwrap_or(Value::Null);
    object.insert(INTERACTIVE_STATE_KEY.to_string(), interactive_value);
    Value::Object(object)
}

/// Apply an RFC 7396 JSON Merge Patch to a state object.
///
/// Nested objects merge recursively, `null` deletes a key, and scalars/arrays
/// replace the existing value. Non-object patches are ignored because state is
/// always a JSON object.
pub fn apply_merge_patch(target: &mut Map<String, Value>, patch: &Value) {
    let Value::Object(patch_map) = patch else {
        return;
    };
    for (key, value) in patch_map {
        match value {
            Value::Null => {
                target.remove(key);
            }
            Value::Object(_) => {
                if !matches!(target.get(key), Some(Value::Object(_))) {
                    target.insert(key.clone(), Value::Object(Map::new()));
                }
                if let Some(Value::Object(child)) = target.get_mut(key) {
                    apply_merge_patch(child, value);
                }
            }
            _ => {
                target.insert(key.clone(), value.clone());
            }
        }
    }
}

/// Whether a JSON patch fits within the accepted size budget.
pub fn validate_state_patch(patch: &Value) -> Result<(), String> {
    let size = serde_json::to_vec(patch)
        .map_err(|error| format!("invalid state patch JSON: {error}"))?
        .len();
    if size > MAX_STATE_PATCH_BYTES {
        return Err(format!(
            "state patch is {size} bytes, maximum is {MAX_STATE_PATCH_BYTES}"
        ));
    }
    Ok(())
}

/// Snapshot current state, apply `patch`, and bump the version.
///
/// History keeps the newest [`MAX_HISTORY`] prior snapshots. Non-object or
/// oversized patches are ignored without bumping the version.
pub fn apply_state_patch(
    interactive: &mut ChatInteractiveState,
    patch: &Value,
    reason: String,
    source: String,
) {
    if !patch.is_object() || validate_state_patch(patch).is_err() {
        return;
    }
    let snapshot = StateSnapshot {
        version: interactive.version,
        reason: truncate_chars(&reason, MAX_PATCH_REASON_CHARS),
        source,
        timestamp: now_timestamp(),
        state: interactive.state.clone(),
    };
    interactive.history.push(snapshot);
    if interactive.history.len() > MAX_HISTORY {
        let excess = interactive.history.len() - MAX_HISTORY;
        interactive.history.drain(..excess);
    }
    apply_merge_patch(&mut interactive.state, patch);
    interactive.version = interactive.version.saturating_add(1);
}

/// Restore state to a previously snapshotted version.
///
/// Rolling back discards snapshots at or newer than `target_version`, keeping
/// the remaining history as a clean monotonic timeline.
pub fn rollback_state(
    interactive: &mut ChatInteractiveState,
    target_version: u64,
) -> Result<(), String> {
    if target_version == interactive.version {
        return Ok(());
    }
    if target_version > interactive.version {
        return Err(format!(
            "target version {target_version} is ahead of current version {}",
            interactive.version
        ));
    }
    let snapshot = interactive
        .history
        .iter()
        .rev()
        .find(|snapshot| snapshot.version == target_version)
        .cloned()
        .ok_or_else(|| {
            format!("state snapshot for version {target_version} not found in history")
        })?;
    interactive.state = snapshot.state;
    interactive.version = target_version;
    interactive
        .history
        .retain(|snapshot| snapshot.version < target_version);
    Ok(())
}

/// Apply an optional `state_patch`, append the event (newest 50 kept), and
/// resolve the effective reaction mode.
pub fn push_widget_event(
    interactive: &mut ChatInteractiveState,
    mut event: WidgetEvent,
) -> (WidgetEvent, ReactionMode) {
    let reaction = event.reaction.unwrap_or(interactive.reaction_mode);
    if event.summary.chars().count() > MAX_EVENT_SUMMARY_CHARS {
        event.summary = truncate_chars(&event.summary, MAX_EVENT_SUMMARY_CHARS);
    }
    if event
        .state_patch
        .as_ref()
        .is_some_and(|patch| validate_state_patch(patch).is_err())
    {
        event.state_patch = None;
    }
    if let Some(patch) = event.state_patch.as_ref() {
        let reason = if event.summary.trim().is_empty() {
            format!("widget:{}", event.event)
        } else {
            event.summary.clone()
        };
        apply_state_patch(interactive, patch, reason, event.source.clone());
    }
    let returned = event.clone();
    interactive.widget_events.push(event);
    if interactive.widget_events.len() > MAX_WIDGET_EVENTS {
        let excess = interactive.widget_events.len() - MAX_WIDGET_EVENTS;
        interactive.widget_events.drain(..excess);
    }
    (returned, reaction)
}

/// Mark matching unconsumed events as consumed and return them.
///
/// `event_ids == None` consumes every unconsumed event.
pub fn consume_widget_events(
    interactive: &mut ChatInteractiveState,
    event_ids: Option<&[String]>,
) -> Vec<WidgetEvent> {
    let mut consumed = Vec::new();
    for event in &mut interactive.widget_events {
        if event.consumed {
            continue;
        }
        let matches = match event_ids {
            None => true,
            Some(ids) => ids.iter().any(|id| id == &event.id),
        };
        if matches {
            event.consumed = true;
            consumed.push(event.clone());
        }
    }
    consumed
}

/// Format a compact, token-efficient live-state block for the prompt.
///
/// Returns `None` when there is neither state nor unconsumed widget events.
pub fn format_live_state_for_prompt(interactive: &ChatInteractiveState) -> Option<String> {
    let unconsumed: Vec<&WidgetEvent> = interactive
        .widget_events
        .iter()
        .filter(|event| !event.consumed)
        .collect();
    if interactive.state.is_empty() && unconsumed.is_empty() {
        return None;
    }

    let mut sections = vec!["[实时状态与互动事件]".to_string()];
    if !interactive.state.is_empty() {
        let state_json =
            serde_json::to_string(&interactive.state).unwrap_or_else(|_| "{}".to_string());
        let state_line = format!("状态(v{}): {state_json}", interactive.version);
        sections.push(truncate_chars(&state_line, MAX_STATE_PROMPT_CHARS));
    }
    if !unconsumed.is_empty() {
        let mut event_lines = vec![format!("未消费互动事件({}):", unconsumed.len())];
        for event in unconsumed {
            let mut line = format!("- [{}] {}/{}", event.id, event.source, event.event);
            let summary = event.summary.trim();
            if !summary.is_empty() {
                line.push_str(": ");
                line.push_str(summary);
            }
            event_lines.push(line);
        }
        sections.push(truncate_chars(
            &event_lines.join("\n"),
            MAX_EVENTS_PROMPT_CHARS,
        ));
    }

    Some(sections.join("\n"))
}

fn now_timestamp() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests;
