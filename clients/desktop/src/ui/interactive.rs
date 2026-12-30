//! Right-hand panel, opened from the top bar: the D&D / COC dice tray, the
//! open chat's interactive state with version rollback, and the tool-loop
//! toggle.

use gpui_kit::component::input::Input;
use gpui_kit::component::{
    ActiveTheme as _, Sizable, button::*, checkbox::Checkbox, h_flex, switch::Switch, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{Context, FontWeight, div, px};
use serde_json::Value;

use super::AppView;
use crate::model::QUICK_DICE;
use crate::theme::palette;

mod widgets;
#[cfg(test)]
mod tests;

pub use widgets::dice_chips;
#[cfg(test)]
pub use widgets::{die_colors, tone_color};
use widgets::widget_card;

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
