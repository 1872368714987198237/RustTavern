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
mod tests {
    use serde_json::json;

    use super::*;

    fn event(id: &str, reaction: Option<ReactionMode>, patch: Option<Value>) -> WidgetEvent {
        WidgetEvent {
            id: id.to_string(),
            source: "widget".to_string(),
            event: "click".to_string(),
            summary: format!("summary-{id}"),
            state_patch: patch,
            reaction,
            created_at: "2026-01-01T00:00:00.000Z".to_string(),
            consumed: false,
        }
    }

    #[test]
    fn read_missing_state_returns_default() {
        let state = read_interactive_state(&HashMap::new());
        assert_eq!(state, ChatInteractiveState::default());
        assert!(state.state.is_empty());
        assert_eq!(state.version, 0);
        assert_eq!(state.reaction_mode, ReactionMode::Queue);
        assert!(state.history.is_empty());
        assert!(state.widget_events.is_empty());
    }

    #[test]
    fn write_preserves_sibling_extension_keys_and_round_trips() {
        let sibling = json!({
            "topic_title": "酒馆之夜",
            "assistant_system_prompt": "你是说书人。",
            "other": { "keep": true }
        });

        let mut interactive = ChatInteractiveState::default();
        apply_state_patch(
            &mut interactive,
            &json!({ "hp": 12, "location": "黑森林" }),
            "初始化".to_string(),
            "system".to_string(),
        );

        let written = write_interactive_state_value(Some(&sibling), &interactive);
        assert_eq!(written["topic_title"], json!("酒馆之夜"));
        assert_eq!(written["assistant_system_prompt"], json!("你是说书人。"));
        assert_eq!(written["other"], json!({ "keep": true }));
        assert_eq!(written["interactive"]["version"], json!(1));
        assert_eq!(written["interactive"]["state"]["hp"], json!(12));

        let mut extensions = HashMap::new();
        extensions.insert("rusttavern".to_string(), written);
        let read = read_interactive_state(&extensions);
        assert_eq!(read, interactive);
    }

    #[test]
    fn merge_patch_follows_rfc_7396() {
        let mut target = serde_json::Map::new();
        target.insert("a".to_string(), json!(1));
        target.insert("b".to_string(), json!({ "c": 2, "d": 3 }));
        target.insert("arr".to_string(), json!([1, 2, 3]));

        apply_merge_patch(
            &mut target,
            &json!({
                "a": null,
                "b": { "c": null, "e": { "f": 1 } },
                "arr": [9],
                "scalar": "value",
                "new_obj": { "x": true }
            }),
        );

        assert!(!target.contains_key("a"));
        assert_eq!(
            target.get("b"),
            Some(&json!({ "d": 3, "e": { "f": 1 } }))
        );
        assert_eq!(target.get("arr"), Some(&json!([9])));
        assert_eq!(target.get("scalar"), Some(&json!("value")));
        assert_eq!(target.get("new_obj"), Some(&json!({ "x": true })));

        // Nested null deletes inside an existing object.
        apply_merge_patch(&mut target, &json!({ "b": { "d": null } }));
        assert_eq!(target.get("b"), Some(&json!({ "e": { "f": 1 } })));

        // Non-object patches are ignored.
        let before = target.clone();
        apply_merge_patch(&mut target, &json!("not-an-object"));
        apply_merge_patch(&mut target, &json!(null));
        assert_eq!(target, before);
    }

    #[test]
    fn apply_state_patch_snapshots_prior_state_and_bumps_version() {
        let mut interactive = ChatInteractiveState::default();
        apply_state_patch(
            &mut interactive,
            &json!({ "hp": 10, "inventory": { "gold": 5, "potion": 2 } }),
            "初始化".to_string(),
            "system".to_string(),
        );
        assert_eq!(interactive.version, 1);
        assert_eq!(interactive.history.len(), 1);
        assert_eq!(interactive.history[0].version, 0);
        assert!(interactive.history[0].state.is_empty());
        assert_eq!(interactive.history[0].reason, "初始化");
        assert_eq!(interactive.history[0].source, "system");
        assert!(!interactive.history[0].timestamp.is_empty());

        apply_state_patch(
            &mut interactive,
            &json!({ "inventory": { "gold": null, "sword": true } }),
            "拾取武器".to_string(),
            "widget".to_string(),
        );
        assert_eq!(interactive.version, 2);
        assert_eq!(interactive.state["hp"], json!(10));
        assert_eq!(
            interactive.state["inventory"],
            json!({ "potion": 2, "sword": true })
        );
        assert_eq!(interactive.history.len(), 2);
        assert_eq!(interactive.history[1].version, 1);
        assert_eq!(
            interactive.history[1].state["inventory"],
            json!({ "gold": 5, "potion": 2 })
        );
    }

    #[test]
    fn history_is_capped_at_twenty_snapshots() {
        let mut interactive = ChatInteractiveState::default();
        for step in 0..25 {
            apply_state_patch(
                &mut interactive,
                &json!({ "step": step }),
                format!("step-{step}"),
                "test".to_string(),
            );
        }
        assert_eq!(interactive.version, 25);
        assert_eq!(interactive.history.len(), MAX_HISTORY);
        assert_eq!(interactive.history.first().map(|s| s.version), Some(5));
        assert_eq!(interactive.history.last().map(|s| s.version), Some(24));
        assert!(rollback_state(&mut interactive, 4).is_err());
    }

    #[test]
    fn rollback_restores_state_and_truncates_newer_snapshots() {
        let mut interactive = ChatInteractiveState::default();
        apply_state_patch(
            &mut interactive,
            &json!({ "hp": 10 }),
            "start".into(),
            "test".into(),
        );
        apply_state_patch(
            &mut interactive,
            &json!({ "hp": 7 }),
            "damage".into(),
            "test".into(),
        );
        apply_state_patch(
            &mut interactive,
            &json!({ "hp": 4 }),
            "damage".into(),
            "test".into(),
        );
        assert_eq!(interactive.version, 3);

        rollback_state(&mut interactive, 1).expect("rollback to v1");
        assert_eq!(interactive.version, 1);
        assert_eq!(interactive.state["hp"], json!(10));
        assert_eq!(interactive.history.len(), 1);
        assert_eq!(interactive.history[0].version, 0);

        rollback_state(&mut interactive, 1).expect("same version is a no-op");
        assert_eq!(interactive.version, 1);

        rollback_state(&mut interactive, 0).expect("rollback to initial");
        assert_eq!(interactive.version, 0);
        assert!(interactive.state.is_empty());
        assert!(interactive.history.is_empty());

        assert!(rollback_state(&mut interactive, 2).is_err());
        assert!(rollback_state(&mut interactive, 99).is_err());

        apply_state_patch(
            &mut interactive,
            &json!({ "hp": 99 }),
            "reset".into(),
            "test".into(),
        );
        assert_eq!(interactive.version, 1);
        assert!(rollback_state(&mut interactive, 5).is_err());

        interactive.history.clear();
        assert!(rollback_state(&mut interactive, 0).is_err());
    }

    #[test]
    fn push_widget_event_applies_patch_and_resolves_reaction() {
        let mut interactive = ChatInteractiveState {
            reaction_mode: ReactionMode::Silent,
            ..Default::default()
        };
        let (returned, reaction) = push_widget_event(
            &mut interactive,
            event(
                "evt-1",
                Some(ReactionMode::Auto),
                Some(json!({ "hp": 8, "nested": { "a": 1 } })),
            ),
        );
        assert_eq!(returned.id, "evt-1");
        assert_eq!(reaction, ReactionMode::Auto);
        assert_eq!(interactive.version, 1);
        assert_eq!(interactive.state["hp"], json!(8));
        assert_eq!(interactive.history[0].reason, "summary-evt-1");
        assert_eq!(interactive.history[0].source, "widget");
        assert_eq!(interactive.widget_events.len(), 1);

        let (_, default_reaction) =
            push_widget_event(&mut interactive, event("evt-2", None, None));
        assert_eq!(default_reaction, ReactionMode::Silent);
        assert_eq!(interactive.version, 1);
        assert_eq!(interactive.widget_events.len(), 2);
    }

    #[test]
    fn widget_events_are_capped_at_fifty() {
        let mut interactive = ChatInteractiveState::default();
        for index in 0..55 {
            push_widget_event(
                &mut interactive,
                event(&format!("evt-{index}"), None, None),
            );
        }
        assert_eq!(interactive.widget_events.len(), MAX_WIDGET_EVENTS);
        assert_eq!(interactive.widget_events.first().map(|e| e.id.as_str()), Some("evt-5"));
        assert_eq!(interactive.widget_events.last().map(|e| e.id.as_str()), Some("evt-54"));
    }

    #[test]
    fn consume_widget_events_marks_and_returns_selected_events() {
        let mut interactive = ChatInteractiveState::default();
        push_widget_event(&mut interactive, event("e1", None, None));
        let mut pre_consumed = event("e2", None, None);
        pre_consumed.consumed = true;
        push_widget_event(&mut interactive, pre_consumed);
        push_widget_event(&mut interactive, event("e3", None, None));

        let consumed = consume_widget_events(&mut interactive, None);
        let ids: Vec<&str> = consumed.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, vec!["e1", "e3"]);
        assert!(consumed.iter().all(|e| e.consumed));
        assert!(interactive.widget_events.iter().all(|e| e.consumed));

        assert!(consume_widget_events(&mut interactive, None).is_empty());

        push_widget_event(&mut interactive, event("e4", None, None));
        push_widget_event(&mut interactive, event("e5", None, None));
        let selected = consume_widget_events(&mut interactive, Some(&["e4".to_string()]));
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].id, "e4");
        assert_eq!(
            interactive
                .widget_events
                .iter()
                .find(|e| e.id == "e5")
                .map(|e| e.consumed),
            Some(false)
        );

        let unknown = consume_widget_events(&mut interactive, Some(&["missing".to_string()]));
        assert!(unknown.is_empty());
    }

    #[test]
    fn prompt_state_block_handles_empty_state_and_events() {
        let mut interactive = ChatInteractiveState::default();
        assert!(format_live_state_for_prompt(&interactive).is_none());

        let mut consumed = event("old", None, None);
        consumed.consumed = true;
        interactive.widget_events.push(consumed);
        assert!(format_live_state_for_prompt(&interactive).is_none());

        interactive.widget_events.push(event("pending", None, None));
        let block = format_live_state_for_prompt(&interactive).expect("block");
        assert!(block.starts_with("[实时状态与互动事件]"));
        assert!(block.contains("[pending] widget/click: summary-pending"));
        assert!(!block.contains("[old]"));

        interactive.state.insert("hp".to_string(), json!(12));
        let block = format_live_state_for_prompt(&interactive).expect("block");
        assert!(block.contains("状态(v0): {\"hp\":12}"));
        assert!(block.contains("未消费互动事件(1):"));
    }

    #[test]
    fn prompt_state_and_events_have_independent_budgets() {
        let mut interactive = ChatInteractiveState::default();
        interactive
            .state
            .insert("blob".to_string(), json!("甲".repeat(5000)));
        push_widget_event(&mut interactive, event("blackjack-hit", None, None));
        let block = format_live_state_for_prompt(&interactive).expect("block");
        let lines: Vec<&str> = block.lines().collect();
        assert_eq!(lines.len(), 4, "{block}");
        assert!(lines[1].chars().count() <= MAX_STATE_PROMPT_CHARS);
        assert!(lines[1].ends_with('…'));
        assert!(
            block.contains("[blackjack-hit] widget/click: summary-blackjack-hit"),
            "a huge state object must not truncate pending events: {block}"
        );

        interactive.state.clear();
        for index in 0..30 {
            push_widget_event(
                &mut interactive,
                event(&format!("event-{index}"), None, None),
            );
        }
        let block = format_live_state_for_prompt(&interactive).expect("block");
        let event_section = block
            .strip_prefix("[实时状态与互动事件]\n")
            .expect("header line");
        assert!(event_section.chars().count() <= MAX_EVENTS_PROMPT_CHARS);
        assert!(event_section.ends_with('…'));
    }

    #[test]
    fn size_bounds_truncate_text_and_reject_oversized_patches() {
        let mut interactive = ChatInteractiveState::default();
        let mut long_summary = event("big-summary", None, Some(json!({ "hp": 1 })));
        long_summary.summary = "s".repeat(MAX_EVENT_SUMMARY_CHARS + 500);
        let (returned, _) = push_widget_event(&mut interactive, long_summary);
        assert_eq!(returned.summary.chars().count(), MAX_EVENT_SUMMARY_CHARS);
        assert!(returned.summary.ends_with('…'));
        assert_eq!(
            interactive.history[0].reason.chars().count(),
            MAX_PATCH_REASON_CHARS
        );

        let long_reason = "r".repeat(MAX_PATCH_REASON_CHARS + 50);
        apply_state_patch(
            &mut interactive,
            &json!({ "hp": 2 }),
            long_reason,
            "test".to_string(),
        );
        assert_eq!(
            interactive.history.last().expect("snapshot").reason.chars().count(),
            MAX_PATCH_REASON_CHARS
        );

        let version = interactive.version;
        let history_len = interactive.history.len();
        let oversized = json!({ "blob": "x".repeat(MAX_STATE_PATCH_BYTES) });
        assert!(validate_state_patch(&oversized).is_err());
        apply_state_patch(
            &mut interactive,
            &oversized,
            "big".to_string(),
            "test".to_string(),
        );
        assert_eq!(interactive.version, version);
        assert_eq!(interactive.history.len(), history_len);
        assert!(interactive.state.get("blob").is_none());

        let mut oversized_event = event("big-patch", None, Some(oversized));
        oversized_event.summary = "big".to_string();
        let (returned, _) = push_widget_event(&mut interactive, oversized_event);
        assert!(returned.state_patch.is_none());
        assert_eq!(interactive.version, version);
        assert!(interactive.state.get("blob").is_none());
    }

    #[test]
    fn reaction_mode_serializes_snake_case() {
        assert_eq!(
            serde_json::to_value(ReactionMode::Queue).expect("serialize"),
            json!("queue")
        );
        assert_eq!(
            serde_json::to_value(ReactionMode::Auto).expect("serialize"),
            json!("auto")
        );
        assert_eq!(
            serde_json::to_value(ReactionMode::Silent).expect("serialize"),
            json!("silent")
        );
        let parsed: ReactionMode = serde_json::from_value(json!("auto")).expect("deserialize");
        assert_eq!(parsed, ReactionMode::Auto);
    }
}
