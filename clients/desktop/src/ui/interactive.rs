//! Right-hand panel, opened from the top bar: the D&D / COC dice tray, the
//! open chat's interactive state with version rollback, and the tool-loop
//! toggle.

use gpui_kit::component::input::Input;
use gpui_kit::component::{
    ActiveTheme as _, Sizable, button::*, checkbox::Checkbox, h_flex, switch::Switch, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{Context, FontWeight, Hsla, div, px};
use serde_json::Value;

use super::AppView;
use crate::api::{DiceResult, WidgetStateCard};
use crate::model::{Die, QUICK_DICE, dice_groups};
use crate::theme::{Palette, palette};

/// Badge / row / action tone colour of a native widget card.
pub fn tone_color(tone: &str, p: &Palette) -> Hsla {
    match tone {
        "success" => p.ok,
        "warning" => p.gold,
        "danger" => p.error,
        "accent" => p.accent,
        _ => p.muted,
    }
}

/// One opaque dark structured widget card: title, coloured badges, stat
/// rows and clickable actions that post to `/api/v1/interactive/events`.
fn widget_card(card: &WidgetStateCard, p: &Palette, cx: &mut Context<AppView>) -> gpui_kit::AnyElement {
    let mut body = v_flex()
        .gap_2()
        .p_2()
        .rounded(px(8.))
        .bg(p.bg)
        .border_1()
        .border_color(p.border);

    let mut header = v_flex().w_full().gap_1().child(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(card.title.clone()),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(p.muted)
                    .child(format!("v{}", card.version)),
            ),
    );
    if let Some(subtitle) = card.subtitle.clone().filter(|text| !text.is_empty()) {
        header = header.child(
            div()
                .w_full()
                .min_w_0()
                .text_size(px(11.))
                .text_color(p.muted)
                .child(subtitle),
        );
    }
    body = body.child(header);

    if !card.badges.is_empty() {
        let badges: Vec<_> = card
            .badges
            .iter()
            .map(|badge| {
                let color = tone_color(&badge.tone, p);
                h_flex()
                    .gap_1()
                    .items_center()
                    .px_2()
                    .py_1()
                    .rounded(px(6.))
                    .bg(p.panel)
                    .border_1()
                    .border_color(color)
                    .child(div().text_size(px(10.5)).text_color(p.muted).child(badge.label.clone()))
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color)
                            .child(badge.value.clone()),
                    )
            })
            .collect();
        body = body.child(h_flex().flex_wrap().gap_1().children(badges));
    }

    if !card.rows.is_empty() {
        let rows: Vec<_> = card
            .rows
            .iter()
            .map(|row| {
                let color = row
                    .tone
                    .as_deref()
                    .map_or(p.text, |tone| tone_color(tone, p));
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_start()
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.muted)
                            .child(row.key.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .font_family("monospace")
                            .text_color(color)
                            .child(row.value.clone()),
                    )
            })
            .collect();
        body = body.child(v_flex().gap_1().children(rows));
    }

    if !card.actions.is_empty() {
        let actions: Vec<_> = card
            .actions
            .iter()
            .map(|action| {
                let action = action.clone();
                let label = action.label.clone();
                let tooltip = action.summary.clone();
                Button::new(format!("card-action-{}-{}", card.id, action.id))
                    .outline()
                    .xsmall()
                    .label(label)
                    .tooltip(tooltip)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.app.trigger_card_action(&action);
                        cx.notify();
                    }))
            })
            .collect();
        body = body.child(h_flex().flex_wrap().gap_1().children(actions));
    }

    body.into_any_element()
}

/// Colours of one die chip: `(fill, text)`. A natural 20 on a d20 and every
/// die of a critical success are gold; a natural 1 and every die of a fumble
/// crimson; a dropped die fades to its outline.
pub fn die_colors(die: Die, result: &DiceResult, p: &Palette) -> (Hsla, Hsla) {
    let hot = if result.is_critical_success || (die.sides == 20 && die.value == 20) {
        Some(p.gold)
    } else if result.is_critical_failure || (die.sides == 20 && die.value == 1) {
        Some(p.crimson)
    } else {
        None
    };
    match (die.kept, hot) {
        (true, Some(color)) => (color, p.bg),
        (true, None) => (p.hover, p.text),
        (false, Some(color)) => (p.panel, color),
        (false, None) => (p.panel, p.muted),
    }
}

/// One row per dice term, one chip per die.
pub fn dice_chips(result: &DiceResult, p: &Palette) -> impl gpui_kit::IntoElement {
    let groups: Vec<_> = dice_groups(result)
        .into_iter()
        .map(|group| {
            let chips: Vec<_> = group
                .into_iter()
                .map(|die| {
                    let (fill, text) = die_colors(die, result, p);
                    div()
                        .px_2()
                        .py_1()
                        .rounded(px(6.))
                        .border_1()
                        .border_color(p.border)
                        .bg(fill)
                        .text_color(text)
                        .child(die.value.to_string())
                })
                .collect();
            h_flex().gap_1().flex_wrap().children(chips)
        })
        .collect();
    v_flex().gap_1().children(groups)
}

fn show(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// The leaves of a state object: `(depth, key, value)`.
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

pub fn render(view: &mut AppView, cx: &mut Context<AppView>) -> impl gpui_kit::IntoElement {
    let p = *palette();
    let panel_bg = cx.theme().sidebar;
    let border = cx.theme().border;
    let muted = cx.theme().muted_foreground;

    let mut children: Vec<gpui_kit::AnyElement> = Vec::new();

    // Header
    children.push(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("互动面板"),
            )
            .child(
                Button::new("close-interactive")
                    .ghost()
                    .xsmall()
                    .label("×")
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.app.panel = false;
                        cx.notify();
                    })),
            )
            .into_any_element(),
    );

    // ---- Dice tray ----
    children.push(
        div()
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(muted)
            .child("骰子盘 · D&D / COC")
            .into_any_element(),
    );

    let quick: Vec<_> = QUICK_DICE
        .iter()
        .map(|(label, formula)| {
            Button::new(format!("quick-die-{formula}"))
                .outline()
                .xsmall()
                .label(*label)
                .tooltip(*formula)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.sync_tray_from_inputs(cx);
                    view.app.roll(formula);
                    cx.notify();
                }))
        })
        .collect();
    children.push(h_flex().flex_wrap().gap_1().children(quick).into_any_element());

    children.push(
        h_flex()
            .gap_2()
            .items_center()
            .child(Input::new(&view.tray_formula).small().flex_1())
            .child(
                Button::new("roll-custom")
                    .primary()
                    .small()
                    .label("掷")
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.sync_tray_from_inputs(cx);
                        view.app.roll("");
                        cx.notify();
                    })),
            )
            .into_any_element(),
    );

    children.push(
        h_flex()
            .gap_2()
            .items_center()
            .child(Input::new(&view.tray_label).small().w(px(112.)))
            .child(div().text_size(px(11.5)).text_color(muted).child("DC"))
            .child(Input::new(&view.tray_dc).small().w(px(54.)))
            .child(div().text_size(px(11.5)).text_color(muted).child("≤"))
            .child(Input::new(&view.tray_target).small().w(px(54.)))
            .into_any_element(),
    );

    children.push(
        Checkbox::new("record-event")
            .checked(view.app.tray.record_event)
            .label("记入互动事件")
            .on_change(cx.listener(|view, checked, _, cx| {
                view.app.tray.record_event = *checked;
                cx.notify();
            }))
            .into_any_element(),
    );

    if let Some(result) = view.app.tray.last.clone() {
        let verdict = if result.is_critical_success {
            Some(("大成功", p.gold))
        } else if result.is_critical_failure {
            Some(("大失败", p.crimson))
        } else {
            match result.success {
                Some(true) => Some(("成功", p.ok)),
                Some(false) => Some(("失败", p.error)),
                None => None,
            }
        };
        let mut outcome = h_flex()
            .flex_wrap()
            .gap_2()
            .items_center()
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .child(format!("总计 {}", result.total)),
            );
        if let Some((text, color)) = verdict {
            outcome = outcome.child(div().text_color(color).child(text));
        }
        if let Some(tier) = result.tier.clone().filter(|tier| !tier.is_empty()) {
            outcome = outcome.child(div().text_color(p.accent).child(tier));
        }
        let mut card = v_flex()
            .gap_1()
            .p_2()
            .rounded(px(8.))
            .bg(p.bg)
            .border_1()
            .border_color(border)
            .child(outcome)
            .child(dice_chips(&result, &p));
        if !result.summary.is_empty() {
            card = card.child(div().text_size(px(11.5)).text_color(muted).child(result.summary.clone()));
        }
        children.push(card.into_any_element());
    }

    // ---- Interactive state & rollback ----
    children.push(
        div()
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(muted)
            .child("实时状态")
            .into_any_element(),
    );

    match view.app.interactive.clone() {
        None => {
            children.push(
                div()
                    .text_size(px(12.))
                    .text_color(muted)
                    .child("打开一个聊天后显示它的互动状态")
                    .into_any_element(),
            );
        }
        Some(state) => {
            children.push(
                div()
                    .text_size(px(11.5))
                    .text_color(muted)
                    .child(format!(
                        "版本 v{} · {} 条历史",
                        state.version,
                        state.history.len()
                    ))
                    .into_any_element(),
            );
            let leaves = rows(&state.state);
            if leaves.is_empty() {
                children.push(
                    div()
                        .text_size(px(12.))
                        .text_color(muted)
                        .child("还没有状态：记入一次骰点，或让模型调用 update_state")
                        .into_any_element(),
                );
            } else {
                let value_rows: Vec<_> = leaves
                    .into_iter()
                    .map(|(depth, key, value)| {
                        let indent = "  ".repeat(depth);
                        h_flex()
                            .gap_2()
                            .items_start()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.accent)
                                    .child(format!("{indent}{key}")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.))
                                    .font_family("monospace")
                                    .child(value),
                            )
                    })
                    .collect();
                children.push(v_flex().gap_1().children(value_rows).into_any_element());
            }
            for snapshot in state.history.iter().rev() {
                let version = snapshot.version;
                children.push(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.5))
                                .text_color(muted)
                                .child(format!("回到 v{version} · {}", snapshot.reason)),
                        )
                        .child(
                            Button::new(format!("rollback-v{version}"))
                                .outline()
                                .xsmall()
                                .label("回滚")
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.app.rollback(version);
                                    cx.notify();
                                })),
                        )
                        .into_any_element(),
                );
            }
        }
    }

    // ---- Native structured widget cards (zero WebView) ----
    if let Some(cards) = view.app.cards.clone()
        && (!cards.cards.is_empty() || cards.pending_event_count > 0)
    {
        children.push(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(muted)
                        .child(format!("状态卡片 · v{}", cards.version)),
                )
                .when(cards.pending_event_count > 0, |this| {
                    this.child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.gold)
                            .child(format!("{} 条待处理", cards.pending_event_count)),
                    )
                })
                .into_any_element(),
        );
        for card in &cards.cards {
            children.push(widget_card(card, &p, cx));
        }
    }

    // ---- Tool loop toggle ----
    children.push(
        Switch::new("tools-loop-panel")
            .checked(view.app.enable_tools)
            .label("工具环")
            .tooltip("允许模型掷骰、读写互动状态（generation/start 的 enable_tools）")
            .on_change(cx.listener(|view, checked, _, cx| {
                view.app.enable_tools = *checked;
                cx.notify();
            }))
            .into_any_element(),
    );

    div()
        .id("interactive-panel")
        .w(px(330.))
        .h_full()
        .flex_none()
        .bg(panel_bg)
        .border_l_1()
        .border_color(border)
        .overflow_y_scroll()
        .child(
            v_flex()
                .w_full()
                .p_3()
                .gap_3()
                .children(children),
        )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::api::ReactionMode;

    use super::*;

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
}
