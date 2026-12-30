use std::collections::HashSet;

use super::sizing::{
    estimate_message, reasoning_toggle_key, text_lines, text_width_units,
};
use super::*;
use crate::api::Chat;
use crate::theme::palette;

#[test]
fn a_run_is_running_successful_or_failed() {
    let p = palette();
    let run = ToolRun::default();
    assert_eq!(status(&run, p), ("运行中", p.muted));
    assert_eq!(
        status(
            &ToolRun {
                ok: Some(true),
                ..run.clone()
            },
            p
        ),
        ("成功", p.ok)
    );
    assert_eq!(
        status(
            &ToolRun {
                ok: Some(false),
                ..run
            },
            p
        ),
        ("失败", p.error)
    );
}

#[test]
fn json_arguments_are_indented_and_other_text_is_kept() {
    assert_eq!(
        pretty(r#"{"dc":15,"formula":"1d20"}"#),
        "{\n  \"dc\": 15,\n  \"formula\": \"1d20\"\n}"
    );
    assert_eq!(pretty(""), "");
    assert_eq!(pretty("not json"), "not json");
}

#[test]
fn row_height_estimates_grow_with_content() {
    let short = Message {
        name: "A".to_string(),
        mes: "hi".to_string(),
        ..Message::default()
    };
    let long = Message {
        name: "A".to_string(),
        mes: "line\n".repeat(80),
        ..Message::default()
    };
    assert!(estimate_message(&long, 600.0, false) > estimate_message(&short, 600.0, false));
}

#[test]
fn stored_sizes_do_not_invalidate_when_only_live_text_grows() {
    let mut cache = SizeCache::default();
    let chat = Chat {
        file_name: "chat.jsonl".to_string(),
        character_name: "Alice".to_string(),
        messages: vec![Message {
            name: "Alice".to_string(),
            mes: "hello".to_string(),
            ..Message::default()
        }],
        ..Chat::default()
    };
    let mut live = Live {
        generation_id: "g".to_string(),
        estimated_prompt_tokens: 0,
        text: String::new(),
        reasoning: String::new(),
        runs: Vec::new(),
        retry: None,
        remote: false,
    };
    let toggled = HashSet::new();
    assert!(cache.sync(Some("chat.jsonl"), Some(&chat), Some(&live), 1200.0, &toggled));
    let stored_before = cache.stored_sizes.clone();
    let live_height = |cache: &SizeCache| {
        cache
            .item_sizes
            .last()
            .map_or(0.0, |size| size.height.as_f32())
    };
    let live_before = live_height(&cache);
    live.text = "streaming more tokens ".repeat(10);
    let recomputed = cache.sync(Some("chat.jsonl"), Some(&chat), Some(&live), 1200.0, &toggled);
    assert!(
        !recomputed,
        "live text growth must not recompute stored message heights"
    );
    assert_eq!(cache.stored_sizes, stored_before);
    assert!(live_height(&cache) > live_before);
}

#[test]
fn toggling_stored_reasoning_open_recomputes_and_grows_height() {
    let mut cache = SizeCache::default();
    let chat = Chat {
        file_name: "chat.jsonl".to_string(),
        character_name: "Alice".to_string(),
        messages: vec![Message {
            name: "Alice".to_string(),
            mes: "answer".to_string(),
            extra: Some(crate::api::MessageExtra {
                reasoning: Some("line\n".repeat(40)),
                ..Default::default()
            }),
            ..Message::default()
        }],
        ..Chat::default()
    };
    let mut toggled = HashSet::new();
    cache.sync(Some("chat.jsonl"), Some(&chat), None, 1200.0, &toggled);
    let closed = cache.stored_sizes[0].as_f32();
    toggled.insert(reasoning_toggle_key(0));
    assert!(cache.sync(Some("chat.jsonl"), Some(&chat), None, 1200.0, &toggled));
    let open = cache.stored_sizes[0].as_f32();
    assert!(open > closed);
    assert!(
        estimate_message(&chat.messages[0], 600.0, true)
            > estimate_message(&chat.messages[0], 600.0, false)
    );
}

#[test]
fn cjk_characters_weigh_more_than_ascii_in_line_estimates() {
    assert!((text_width_units("中文") - 2.0).abs() < f32::EPSILON);
    assert!((text_width_units("abcd") - 2.2).abs() < 1e-4);
    let cjk = "中".repeat(60);
    let ascii = "a".repeat(60);
    assert!(text_lines(&cjk, 40.0) > text_lines(&ascii, 40.0));
    let cjk_msg = Message {
        name: "A".to_string(),
        mes: cjk,
        ..Message::default()
    };
    let ascii_msg = Message {
        name: "A".to_string(),
        mes: ascii,
        ..Message::default()
    };
    assert!(
        estimate_message(&cjk_msg, 600.0, false)
            > estimate_message(&ascii_msg, 600.0, false)
    );
}
