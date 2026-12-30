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
