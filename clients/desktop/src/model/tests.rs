use std::time::Duration;

use serde_json::{Value, json};

use crate::api::{
    ApiError, Character, Chat, CheckpointResponse, Connections, DiceResult, Message,
    ResourceChanged, Rolled, StreamFrame, ToolRun, WidgetCardAction,
};

use super::types::sides;
use super::worker::*;
use super::*;

/// `/trigger` answers with the generation it started.
#[test]
fn a_slash_result_names_its_generation_once() {
    let response = json!({
        "result": {
            "pipe": "",
            "is_error": false,
            "warnings": [],
            "effects": [ { "Hide": { "message": 2, "hidden": true } },
                         { "Generation": { "id": "g-7", "generation_type": "normal", "text": "" } } ]
        }
    });
    assert_eq!(started_generation(&response["result"]), Some("g-7"));
    assert_eq!(
        started_generation(&json!({"effects": [{"Hide": {"message": 2}}]})),
        None
    );
    assert_eq!(started_generation(&json!({})), None);
}

#[test]
fn dice_groups_keep_the_kept_faces_and_skip_constants() {
    let rolled: Rolled = serde_json::from_value(json!({
        "result": { "formula": "2d20kh1+5", "total": 19,
            "terms": [
                { "kind": "dice", "expression": "2d20kh1", "rolls": [4, 14], "kept_indices": [1], "subtotal": 14 },
                { "kind": "constant", "expression": "5", "rolls": [], "kept_indices": [], "subtotal": 5 },
                { "kind": "dice", "expression": "1d6", "rolls": [3], "kept_indices": [], "subtotal": 3 }
            ] }
    }))
    .unwrap();
    assert_eq!(
        dice_groups(&rolled.result),
        vec![
            vec![
                Die {
                    value: 4,
                    kept: false,
                    sides: 20
                },
                Die {
                    value: 14,
                    kept: true,
                    sides: 20
                },
            ],
            vec![Die {
                value: 3,
                kept: true,
                sides: 6
            }],
        ]
    );
    assert!(dice_groups(&DiceResult::default()).is_empty());
    assert_eq!(sides("1D8r<3"), 8);
    assert_eq!(sides("bonus"), 0);
}

#[test]
fn every_menu_pick_is_a_quick_switch_of_that_one_field() {
    let only = |choice: Choice| serde_json::to_value(App::switch_for(choice)).unwrap();
    assert_eq!(
        only(Choice::Profile("p1".to_string())),
        json!({ "profile_id": "p1" })
    );
    assert_eq!(
        only(Choice::Model("m".to_string())),
        json!({ "model": "m" })
    );
    assert_eq!(
        only(Choice::Effort("high")),
        json!({ "reasoning_effort": "high" })
    );
    assert_eq!(only(Choice::Effort("")), json!({ "reasoning_effort": "" }));
    assert_eq!(
        only(Choice::Thoughts(false)),
        json!({ "show_thoughts": false })
    );
}

#[test]
fn the_model_menu_lists_the_active_profiles_cache_else_the_model_in_use() {
    assert!(models(None).is_empty());
    let overview = |cache: Vec<&str>| -> Connections {
        serde_json::from_value(json!({
            "active_profile_id": "p1",
            "active": { "model": "b" },
            "profiles": [{ "id": "p1", "name": "P", "format": "openai_compat", "url": "", "model": "b", "models_cache": cache }]
        }))
        .unwrap()
    };
    assert_eq!(models(Some(&overview(vec!["a", "b"]))), ["a", "b"]);
    assert_eq!(models(Some(&overview(vec![]))), ["b"]);
}

#[test]
fn a_tool_result_completes_its_request_and_an_orphan_result_is_kept() {
    let mut app = App::new();
    app.live = Some(Live {
        generation_id: "g".to_string(),
        estimated_prompt_tokens: 0,
        text: String::new(),
        reasoning: String::new(),
        retry: None,
        remote: false,
        runs: vec![ToolRun {
            call_id: "c1".to_string(),
            name: "roll_dice".to_string(),
            arguments: "{}".to_string(),
            ..ToolRun::default()
        }],
    });
    let result = |call_id: &str, name: &str, ok: bool| StreamFrame::ToolResult {
        call_id: call_id.to_string(),
        name: name.to_string(),
        ok,
        content: String::new(),
        data: json!({ "total": 17 }),
        card_kind: Some("dice".to_string()),
    };
    app.apply(Effect::Stream(result("c1", "roll_dice", true)));
    app.apply(Effect::Stream(result("c9", "update_state", false)));
    let runs = &app.live.as_ref().unwrap().runs;
    assert_eq!(runs.len(), 2);
    assert_eq!(
        (
            runs[0].ok,
            runs[0].arguments.as_str(),
            runs[0].card_kind.as_deref()
        ),
        (Some(true), "{}", Some("dice"))
    );
    assert_eq!(runs[0].data["total"], 17);
    assert_eq!(
        (runs[1].name.as_str(), runs[1].ok),
        ("update_state", Some(false))
    );
}
#[test]
fn operation_labels_round_trip() {
    assert_eq!(operation_label("swipe"), "重摇 Swipe");
    assert_eq!(operation_label("nope"), "发送");
}

#[test]
fn a_retry_notice_is_set_and_cleared_by_the_next_delta() {
    let mut app = App::new();
    app.live = Some(Live {
        generation_id: "g".to_string(),
        estimated_prompt_tokens: 0,
        text: String::new(),
        reasoning: String::new(),
        runs: Vec::new(),
        retry: None,
        remote: false,
    });
    app.apply(Effect::Stream(StreamFrame::RetryScheduled {
        attempt: 1,
        max_retries: 3,
        delay_ms: 1500,
        reason: "输出为空".to_string(),
        observed_tokens: None,
    }));
    let retry = app.live.as_ref().and_then(|live| live.retry.clone());
    assert_eq!(
        retry,
        Some(RetryNotice {
            attempt: 1,
            max_retries: 3,
            delay_ms: 1500,
            reason: "输出为空".to_string(),
        })
    );
    app.apply(Effect::Stream(StreamFrame::Delta {
        text: "好".to_string(),
        reasoning: String::new(),
    }));
    assert!(app.live.as_ref().is_some_and(|live| live.retry.is_none()));
}

#[test]
fn remote_resource_changes_ignore_self_and_refresh_the_affected_slice() {
    let mut app = App::new();
    let before = app.pending;
    app.apply(Effect::Remote(ResourceChanged {
        resource: "settings".to_string(),
        action: "updated".to_string(),
        target: Some("user".to_string()),
        origin_client_id: Some(crate::api::client_id().to_string()),
        generation_id: None,
        timestamp: "t".to_string(),
        revision: Some(1),
    }));
    assert_eq!(app.pending, before, "own echo must not trigger a refresh");

    app.apply(Effect::Remote(ResourceChanged {
        resource: "settings".to_string(),
        action: "updated".to_string(),
        target: None,
        origin_client_id: Some("phone-1".to_string()),
        generation_id: None,
        timestamp: "t".to_string(),
        revision: Some(2),
    }));
    assert!(app.pending > before);

    app.apply(Effect::Remote(ResourceChanged {
        resource: "preset".to_string(),
        action: "updated".to_string(),
        target: Some("Default".to_string()),
        origin_client_id: Some("phone-1".to_string()),
        generation_id: None,
        timestamp: "t".to_string(),
        revision: None,
    }));
    assert!(app.pending >= before + 2);
}

#[test]
fn remote_chat_targets_match_the_open_character_and_file() {
    assert!(chat_target_touches_open(
        Some("Alice/chat.jsonl"),
        Some("Alice"),
        Some("chat.jsonl"),
    ));
    assert!(!chat_target_touches_open(
        Some("Alice/other.jsonl"),
        Some("Alice"),
        Some("chat.jsonl"),
    ));
    assert!(!chat_target_touches_open(
        Some("Bob/chat.jsonl"),
        Some("Alice"),
        Some("chat.jsonl"),
    ));
    assert!(chat_target_touches_open(
        None,
        Some("Alice"),
        Some("chat.jsonl")
    ));
    assert!(chat_target_touches_open(
        Some("Alice"),
        Some("Alice"),
        Some("chat.jsonl")
    ));
    assert_eq!(
        chat_target_character("Bob/chat.jsonl", Some("Alice")),
        Some("Bob")
    );
    assert_eq!(
        chat_target_character("chat.jsonl", Some("Alice")),
        Some("Alice")
    );
    assert_eq!(backoff_delay(0), Duration::from_secs(1));
    assert_eq!(backoff_delay(1), Duration::from_secs(2));
    assert_eq!(backoff_delay(2), Duration::from_secs(4));
    assert_eq!(backoff_delay(5), Duration::from_secs(30));
    assert_eq!(backoff_delay(50), Duration::from_secs(30));
}

#[test]
fn the_webui_url_is_the_server_root() {
    let mut app = App::new();
    app.connection.base_url = "http://192.168.1.8:8000/".to_string();
    assert_eq!(app.webui_url(), "http://192.168.1.8:8000/");
}

#[test]
fn a_streamed_reply_lands_at_its_index() {
    let mut history = Chat {
        file_name: "c.jsonl".to_string(),
        character_name: "Alice".to_string(),
        user_name: "Bob".to_string(),
        messages: vec![Message::default(), Message::default()],
        ..Chat::default()
    };
    land(&mut history, 1, "重摇后".to_string(), None);
    assert_eq!(history.messages.len(), 2);
    assert_eq!(history.messages[1].mes, "重摇后");
    land(
        &mut history,
        2,
        "新回复".to_string(),
        Some("想了想".to_string()),
    );
    assert_eq!(history.messages.len(), 3);
    assert_eq!(history.messages[2].name, "Alice");
    assert_eq!(
        history.messages[2]
            .extra
            .as_ref()
            .and_then(|extra| extra.reasoning.as_deref()),
        Some("想了想")
    );
}

fn remote_event(resource: &str, action: &str, target: Option<&str>) -> ResourceChanged {
    ResourceChanged {
        resource: resource.to_string(),
        action: action.to_string(),
        target: target.map(str::to_string),
        origin_client_id: Some("phone-1".to_string()),
        generation_id: None,
        timestamp: "t".to_string(),
        revision: Some(7),
    }
}

#[test]
fn a_remote_generation_started_follows_the_open_chat_when_idle() {
    let mut app = App::new();
    app.connection.base_url = "http://127.0.0.1:1".to_string();
    app.characters = vec![Character {
        name: "Alice".to_string(),
        ..Character::default()
    }];
    app.selected = Some(0);
    app.chat_file = Some("story.jsonl".to_string());
    let mut started = remote_event("chat", "generation_started", Some("Alice/story.jsonl"));
    started.generation_id = Some("gen-phone".to_string());
    app.apply(Effect::Remote(started));
    let live = app.live.as_ref().expect("remote follow started");
    assert_eq!(live.generation_id, "gen-phone");
    assert!(live.remote);
    assert_eq!(app.last_revision, 7);

    // While a local generation is already live, a remote start is ignored.
    let mut second = remote_event("chat", "generation_started", Some("Alice/story.jsonl"));
    second.generation_id = Some("gen-other".to_string());
    app.apply(Effect::Remote(second));
    assert_eq!(
        app.live.as_ref().map(|live| live.generation_id.as_str()),
        Some("gen-phone")
    );
}

#[test]
fn a_remote_generation_for_another_chat_is_not_followed() {
    let mut app = App::new();
    app.connection.base_url = "http://127.0.0.1:1".to_string();
    app.characters = vec![Character {
        name: "Alice".to_string(),
        ..Character::default()
    }];
    app.selected = Some(0);
    app.chat_file = Some("story.jsonl".to_string());
    let mut started = remote_event("chat", "generation_started", Some("Alice/other.jsonl"));
    started.generation_id = Some("gen-other".to_string());
    app.apply(Effect::Remote(started));
    assert!(app.live.is_none());
}

#[test]
fn a_409_conflict_is_parsed_and_offered_three_resolutions() {
    let mut app = App::new();
    app.characters = vec![Character {
        name: "Alice".to_string(),
        ..Character::default()
    }];
    app.selected = Some(0);
    app.chat_file = Some("story.jsonl".to_string());
    let error = ApiError {
        status: Some(409),
        code: "conflict".to_string(),
        message: "Chat was modified on another device".to_string(),
        details: Some(Box::new(json!({
            "current_hash": "hash-2",
            "latest_metadata": { "chat_id": 4 },
            "latest_messages": [{ "name": "Alice", "mes": "latest" }]
        }))),
    };
    assert!(error.conflict().is_some());
    let local = vec![Message {
        name: "Alice".to_string(),
        mes: "local".to_string(),
        ..Message::default()
    }];
    app.apply(Effect::MessageSaved {
        file: "story.jsonl".to_string(),
        result: Err(error),
        local_messages: local.clone(),
    });
    let conflict = app.conflict.as_ref().expect("conflict stored");
    assert_eq!(conflict.current_hash, "hash-2");
    assert_eq!(conflict.latest_messages[0].mes, "latest");
    assert_eq!(conflict.local_messages[0].mes, "local");

    let before = app.pending;
    app.resolve_conflict_latest();
    assert!(app.conflict.is_none());
    assert!(app.pending > before);

    app.conflict = Some(ChatConflictState {
        file: "story.jsonl".to_string(),
        current_hash: "hash-2".to_string(),
        latest_metadata: json!({}),
        latest_messages: Vec::new(),
        local_messages: local,
    });
    let before = app.pending;
    app.resolve_conflict_overwrite();
    app.resolve_conflict_branch();
    assert_eq!(app.pending, before + 2);
    assert!(branch_file_name("story.jsonl").starts_with("story-branch-"));
    assert!(branch_file_name("story.jsonl").ends_with(".jsonl"));
}

#[test]
fn card_actions_merge_the_chat_locator_into_their_payload() {
    let action = WidgetCardAction {
        id: "attack".to_string(),
        label: "攻击".to_string(),
        event_type: "interactive_event".to_string(),
        summary: "挥剑".to_string(),
        payload: json!({ "source": "native_cards", "event": "attack", "summary": "挥剑" }),
        tone: None,
    };
    assert_eq!(
        card_event_body(&action, "Alice", "story.jsonl"),
        json!({
            "source": "native_cards",
            "event": "attack",
            "summary": "挥剑",
            "character": "Alice",
            "chat": "story.jsonl"
        })
    );
    let empty = WidgetCardAction {
        payload: Value::Null,
        ..action
    };
    assert_eq!(
        card_event_body(&empty, "Alice", "story.jsonl")["character"],
        "Alice"
    );
    assert_eq!(PromptTab::ALL.len(), 5);
    assert_eq!(PromptTab::Raw.label(), "原始载荷");
}

#[test]
fn checkpoint_and_save_results_update_hash_and_follow_up_operation() {
    let mut app = App::new();
    app.characters = vec![Character {
        name: "Alice".to_string(),
        ..Character::default()
    }];
    app.selected = Some(0);
    app.chat_file = Some("story.jsonl".to_string());
    app.chat = Some(Chat {
        file_name: "story.jsonl".to_string(),
        chat_hash: "hash-1".to_string(),
        ..Chat::default()
    });
    app.apply(Effect::Checkpoint {
        file: "story.jsonl".to_string(),
        result: Ok(CheckpointResponse {
            restored: true,
            character: "Alice".to_string(),
            chat_file: "story.jsonl".to_string(),
            remaining_messages: 3,
            chat_hash: "hash-3".to_string(),
            branch_file: Some("story-branch.jsonl".to_string()),
        }),
        follow_up: Some("continue".to_string()),
    });
    assert_eq!(
        app.chat.as_ref().map(|chat| chat.chat_hash.as_str()),
        Some("hash-3")
    );
    assert!(app.pending >= 3, "refresh + follow-up queued");
}
