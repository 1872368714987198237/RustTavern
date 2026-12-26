//! Right-hand panel, opened from the top bar: the D&D / COC dice tray and
//! the open chat's interactive state with its version history.

use egui::{Color32, Context, RichText, Sense, Stroke, Ui};

use serde_json::Value;

use crate::api::DiceResult;
use crate::model::{App, Die, QUICK_DICE, dice_groups};
use crate::theme::Theme;

use super::{caption, pill};

/// Colours of one die chip: (fill, text). A natural 20 on a d20 and every
/// die of a critical success are gold, a natural 1 and every die of a fumble
/// crimson; a dropped die fades to its outline.
pub fn die_colors(die: Die, result: &DiceResult, theme: &Theme) -> (Color32, Color32) {
    let hot = if result.is_critical_success || (die.sides == 20 && die.value == 20) {
        Some(theme.gold)
    } else if result.is_critical_failure || (die.sides == 20 && die.value == 1) {
        Some(theme.crimson)
    } else {
        None
    };
    match (die.kept, hot) {
        (true, Some(color)) => (color, theme.bg),
        (true, None) => (theme.hover, theme.text),
        (false, Some(color)) => (theme.panel, color),
        (false, None) => (theme.panel, theme.muted),
    }
}

/// One row per dice term, one chip per die.
pub fn dice_chips(ui: &mut Ui, theme: &Theme, result: &DiceResult) {
    for group in dice_groups(result) {
        ui.horizontal(|ui| {
            for die in group {
                let (fill, text) = die_colors(die, result, theme);
                ui.add(
                    egui::Button::new(
                        RichText::new(die.value.to_string())
                            .monospace()
                            .size(theme.small)
                            .color(text),
                    )
                    .fill(fill)
                    .stroke(Stroke::new(1.0_f32, theme.border))
                    .corner_radius(8.0)
                    .sense(Sense::hover()),
                )
                .on_hover_text(if die.kept { "计入" } else { "舍弃" });
            }
        });
    }
}

/// `成功` / `失败`, the tier, and the critical lines, coloured.
fn outcome(ui: &mut Ui, theme: &Theme, result: &DiceResult) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("总计 {}", result.total))
                .strong()
                .size(theme.body * 1.25),
        );
        let verdict = if result.is_critical_success {
            Some(("大成功", theme.gold))
        } else if result.is_critical_failure {
            Some(("大失败", theme.crimson))
        } else {
            match result.success {
                Some(true) => Some(("成功", theme.ok)),
                Some(false) => Some(("失败", theme.error)),
                None => None,
            }
        };
        if let Some((text, color)) = verdict {
            ui.colored_label(color, text);
        }
        if let Some(tier) = &result.tier
            && !tier.is_empty()
        {
            ui.colored_label(theme.accent, tier);
        }
    });
    dice_chips(ui, theme, result);
    if !result.summary.is_empty() {
        ui.label(RichText::new(&result.summary).small().color(theme.muted));
    }
}

fn dice(app: &mut App, ui: &mut Ui, theme: &Theme) {
    caption(ui, theme, "骰子盘 · D&D / COC");
    let mut roll = None;
    ui.horizontal_wrapped(|ui| {
        for (label, formula) in QUICK_DICE {
            if pill(ui, theme, label, false)
                .on_hover_text(formula)
                .clicked()
            {
                roll = Some(formula);
            }
        }
    });
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.tray.formula)
                .hint_text("自定义公式")
                .desired_width(96.0),
        );
        if ui.small_button("掷").clicked() {
            roll = Some("");
        }
    });
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut app.tray.label)
                .hint_text("名称（可选）")
                .desired_width(96.0),
        );
        ui.label("DC");
        ui.add(egui::TextEdit::singleline(&mut app.tray.dc).desired_width(40.0));
        ui.label("≤");
        ui.add(egui::TextEdit::singleline(&mut app.tray.target_under).desired_width(40.0));
    })
    .response
    .on_hover_text("DC：总计 ≥ DC 为成功；≤：COC 式检定，总计 ≤ 目标为成功");
    ui.checkbox(&mut app.tray.record_event, "记入互动事件");
    if let Some(formula) = roll {
        app.roll(formula);
    }
    if let Some(result) = &app.tray.last {
        ui.add_space(6.0);
        outcome(ui, theme, result);
    }
}

/// A value as shown in the state table: strings bare, the rest as JSON.
fn show(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The leaves of a state object: (depth, key, value). A nested object gets
/// a row of its own and its children below, one level deeper.
pub fn rows(value: &Value) -> Vec<(usize, String, String)> {
    fn walk(value: &Value, depth: usize, out: &mut Vec<(usize, String, String)>) {
        let Value::Object(fields) = value else {
            return;
        };
        for (key, field) in fields {
            match field {
                Value::Object(inner) if !inner.is_empty() => {
                    out.push((depth, key.clone(), String::new()));
                    walk(field, depth + 1, out);
                }
                _ => out.push((depth, key.clone(), show(field))),
            }
        }
    }
    let mut out = Vec::new();
    walk(value, 0, &mut out);
    out
}

fn state(app: &mut App, ui: &mut Ui, theme: &Theme) {
    caption(ui, theme, "实时状态");
    let Some(state) = &app.interactive else {
        ui.label(
            RichText::new("打开一个聊天后显示它的互动状态")
                .small()
                .color(theme.muted),
        );
        return;
    };
    ui.label(
        RichText::new(format!(
            "版本 v{} · {} 条历史",
            state.version,
            state.history.len()
        ))
        .small()
        .color(theme.muted),
    );
    let leaves = rows(&state.state);
    if leaves.is_empty() {
        ui.label(
            RichText::new("还没有状态：记入一次骰点，或让模型调用 update_state")
                .small()
                .color(theme.muted),
        );
    } else {
        egui::Grid::new("interactive_state")
            .num_columns(2)
            .spacing([12.0, 3.0])
            .striped(true)
            .show(ui, |ui| {
                for (depth, key, value) in &leaves {
                    let indent = "  ".repeat(*depth);
                    ui.label(
                        RichText::new(format!("{indent}{key}"))
                            .small()
                            .color(theme.accent),
                    );
                    ui.add(egui::Label::new(RichText::new(value).small().monospace()).wrap());
                    ui.end_row();
                }
            });
    }
    let mut back_to = None;
    ui.add_space(4.0);
    // Newest first: the first row undoes the latest change.
    for snapshot in state.history.iter().rev() {
        ui.horizontal(|ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(format!("回到 v{} · {}", snapshot.version, snapshot.reason))
                        .small()
                        .color(theme.muted),
                )
                .truncate(),
            )
            .on_hover_text(format!(
                "{} · {}",
                snapshot.source,
                snapshot.timestamp.as_str()
            ));
            if ui.small_button("回滚").clicked() {
                back_to = Some(snapshot.version);
            }
        });
    }
    if let Some(version) = back_to {
        app.rollback(version);
    }
}

pub fn draw(app: &mut App, ctx: &Context, theme: &Theme) {
    egui::SidePanel::right("interactive")
        .resizable(true)
        .default_width(340.0)
        .width_range(280.0..=560.0)
        .frame(
            egui::Frame::default()
                .fill(theme.panel)
                .inner_margin(egui::Margin::symmetric(12, 10)),
        )
        .show(ctx, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    dice(app, ui, theme);
                    state(app, ui, theme);
                });
        });
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::api::ReactionMode;

    use super::*;

    #[test]
    fn natural_twenty_and_one_are_gold_and_crimson_and_dropped_dice_fade() {
        let theme = crate::theme::get();
        let result: DiceResult = serde_json::from_value(json!({
            "formula": "2d20kh1", "normalized": "2d20kh1", "label": null, "secret": false,
            "total": 20, "terms": [], "is_critical_success": false, "is_critical_failure": false,
            "dc": null, "target_under": null, "success": null, "tier": null, "summary": ""
        }))
        .unwrap();
        let die = |value, kept| Die {
            value,
            kept,
            sides: 20,
        };
        assert_eq!(
            die_colors(die(20, true), &result, theme),
            (theme.gold, theme.bg)
        );
        assert_eq!(
            die_colors(die(1, true), &result, theme),
            (theme.crimson, theme.bg)
        );
        assert_eq!(
            die_colors(die(14, true), &result, theme),
            (theme.hover, theme.text)
        );
        // A dropped die keeps a hint of what it would have been.
        assert_eq!(
            die_colors(die(20, false), &result, theme),
            (theme.panel, theme.gold)
        );
        assert_eq!(
            die_colors(die(4, false), &result, theme),
            (theme.panel, theme.muted)
        );
        // A fumble colours every die, whatever its face.
        let fumble = DiceResult {
            is_critical_failure: true,
            ..result.clone()
        };
        assert_eq!(
            die_colors(die(7, true), &fumble, theme),
            (theme.crimson, theme.bg)
        );
    }

    #[test]
    fn state_objects_flatten_one_level_deep_per_nesting() {
        assert_eq!(
            rows(
                &json!({ "hp": 10, "hero": { "name": "Ada", "bag": { "gold": 3 } }, "tags": ["a"] })
            ),
            // Keys come out sorted: JSON objects are maps.
            vec![
                (0, "hero".to_string(), String::new()),
                (1, "bag".to_string(), String::new()),
                (2, "gold".to_string(), "3".to_string()),
                (1, "name".to_string(), "Ada".to_string()),
                (0, "hp".to_string(), "10".to_string()),
                (0, "tags".to_string(), "[\"a\"]".to_string()),
            ]
        );
        assert!(rows(&json!({})).is_empty());
        assert!(rows(&json!(5)).is_empty());
        assert_eq!(ReactionMode::Auto.label(), "自动");
    }
}
