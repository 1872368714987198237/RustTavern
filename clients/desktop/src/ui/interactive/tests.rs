use serde_json::json;

use crate::api::{DiceResult, ReactionMode};
use crate::model::Die;
use crate::theme::palette;

use super::{die_colors, rows, tone_color};

#[test]
fn natural_twenty_and_one_are_gold_and_crimson_and_dropped_dice_fade() {
    let p = palette();
    let result: DiceResult = serde_json::from_value(json!({
        "formula": "2d20kh1", "total": 20, "terms": [],
        "is_critical_success": false, "is_critical_failure": false, "summary": ""
    }))
    .unwrap();
    let die = |value, kept| Die {
        value,
        kept,
        sides: 20,
    };
    assert_eq!(die_colors(die(20, true), &result, p), (p.gold, p.bg));
    assert_eq!(die_colors(die(1, true), &result, p), (p.crimson, p.bg));
    assert_eq!(die_colors(die(14, true), &result, p), (p.hover, p.text));
    assert_eq!(die_colors(die(20, false), &result, p), (p.panel, p.gold));
    assert_eq!(die_colors(die(4, false), &result, p), (p.panel, p.muted));
    let fumble = DiceResult {
        is_critical_failure: true,
        ..result.clone()
    };
    assert_eq!(die_colors(die(7, true), &fumble, p), (p.crimson, p.bg));
}

#[test]
fn state_objects_flatten_one_level_deep_per_nesting() {
    assert_eq!(
        rows(
            &json!({ "hp": 10, "hero": { "name": "Ada", "bag": { "gold": 3 } }, "tags": ["a"] })
        ),
        vec![
            (0, "hp".to_string(), "10".to_string()),
            (0, "hero".to_string(), String::new()),
            (1, "name".to_string(), "Ada".to_string()),
            (1, "bag".to_string(), String::new()),
            (2, "gold".to_string(), "3".to_string()),
            (0, "tags".to_string(), "[\"a\"]".to_string()),
        ]
    );
    assert!(rows(&json!({})).is_empty());
    assert!(rows(&json!(5)).is_empty());
    assert_eq!(ReactionMode::Auto.label(), "自动");
}

#[test]
fn card_tones_map_to_the_palette() {
    let p = palette();
    assert_eq!(tone_color("success", p), p.ok);
    assert_eq!(tone_color("warning", p), p.gold);
    assert_eq!(tone_color("danger", p), p.error);
    assert_eq!(tone_color("accent", p), p.accent);
    assert_eq!(tone_color("neutral", p), p.muted);
    assert_eq!(tone_color("unknown", p), p.muted);
}
