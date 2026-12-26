//! Bottom dock: pending widget-event queue bar, auto-retry notice, notice
//! line, native multi-line `Textarea` composer (DirectWrite Chinese + IME)
//! with Enter to send / Shift+Enter for a newline, and the 发送 / 停止 button.

use gpui_kit::component::input::Textarea;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Sizable, button::*, h_flex, switch::Switch, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px};

use super::AppView;
use crate::api::{InteractiveState, ReactionMode};
use crate::model::operation_label;
use crate::theme::{SMALL_SIZE, palette};

/// The pending events' one-line summaries, blank ones left out.
pub fn summaries(state: Option<&InteractiveState>) -> Vec<String> {
    state
        .into_iter()
        .flat_map(|state| state.pending())
        .map(|event| event.summary.trim().to_string())
        .filter(|summary| !summary.is_empty())
        .collect()
}

pub fn render(
    view: &mut AppView,
    _window: &mut Window,
    cx: &mut Context<AppView>,
) -> impl gpui_kit::IntoElement {
    let p = *palette();
    let bg = cx.theme().background;
    let border = cx.theme().border;

    let mut rows: Vec<AnyElement> = Vec::new();

    if let Some((message, error)) = view.app.notice.clone() {
        let color = if error { p.error } else { p.accent };
        rows.push(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(color)
                        .child(message),
                )
                .child(
                    Button::new("dismiss-notice")
                        .ghost()
                        .xsmall()
                        .label("×")
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.app.notice = None;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        );
    }

    if let Some(retry) = view.app.live.as_ref().and_then(|live| live.retry.clone()) {
        rows.push(
            h_flex()
                .gap_2()
                .items_center()
                .px_3()
                .py_1()
                .rounded(px(8.))
                .bg(p.reasoning_bg)
                .border_1()
                .border_color(p.gold)
                .child(div().size(px(8.)).rounded_full().bg(p.gold))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(p.gold)
                        .child(format!(
                            "{} · {:.1}s 后自动第 {}/{} 次重试…",
                            retry.reason,
                            retry.delay_ms as f32 / 1000.0,
                            retry.attempt,
                            retry.max_retries
                        )),
                )
                .child(
                    Button::new("cancel-retry")
                        .ghost()
                        .xsmall()
                        .label("取消")
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.app.abort();
                            cx.notify();
                        })),
                )
                .into_any_element(),
        );
    }

    let pending = summaries(view.app.interactive.as_ref());
    let mode = view
        .app
        .interactive
        .as_ref()
        .map_or(ReactionMode::default(), |state| state.reaction_mode);

    // Pending widget events bar (only when something is queued).
    if !pending.is_empty() {
        let filtered: Vec<String> = pending
            .iter()
            .map(|summary| summary.trim().to_string())
            .filter(|summary| !summary.is_empty())
            .collect();
        let text = super::ellipsis(&filtered.join("；"), 48);
        let count = pending.len();
        let weak = cx.weak_entity();
        let mode_menu = Button::new("reaction-mode")
            .ghost()
            .xsmall()
            .label(format!("反应：{} ▾", mode.label()))
            .tooltip("PATCH /api/v1/interactive/state 的 reaction_mode")
            .dropdown_menu(move |menu, _window, _cx| {
                let mut menu = menu;
                for candidate in [ReactionMode::Queue, ReactionMode::Auto, ReactionMode::Silent] {
                    let label = format!(
                        "{} {}",
                        if candidate == mode { "✓" } else { " " },
                        candidate.label()
                    );
                    let weak = weak.clone();
                    menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            view.app.set_reaction_mode(candidate);
                            cx.notify();
                        });
                    }));
                }
                menu
            });
        rows.push(
            v_flex()
                .gap_1()
                .px_3()
                .py_2()
                .rounded(px(10.))
                .bg(p.accent_soft)
                .border_1()
                .border_color(p.accent)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.accent)
                                .child(format!("互动事件 ×{count}")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .text_color(p.text)
                                .child(text),
                        )
                        .child(
                            Button::new("clear-events")
                                .ghost()
                                .xsmall()
                                .label("清空")
                                .tooltip("POST /api/v1/interactive/events/consume")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.app.consume();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("react-events")
                                .primary()
                                .xsmall()
                                .label("让 TA 回应")
                                .tooltip("把这些事件告诉模型，请它回应")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.app.react();
                                    cx.notify();
                                })),
                        )
                        .child(mode_menu)
                        .child(
                            Switch::new("tools-loop")
                                .checked(view.app.enable_tools)
                                .label("工具环")
                                .on_change(cx.listener(|view, checked, _, cx| {
                                    view.app.enable_tools = *checked;
                                    cx.notify();
                                })),
                        ),
                )
                .into_any_element(),
        );
    }

    let live = view.app.live.is_some();
    let action_button: AnyElement = if live {
        Button::new("stop-generation")
            .danger()
            .label("■ 停止")
            .tooltip("POST /api/v1/generation/abort")
            .on_click(cx.listener(|view, _, _, cx| {
                view.app.abort();
                cx.notify();
            }))
            .into_any_element()
    } else {
        let label = match operation_label(view.app.operation) {
            "发送" => "发送 ➤".to_string(),
            other => format!("▶ {other}"),
        };
        Button::new("send-message")
            .primary()
            .label(label)
            .tooltip("Enter 发送，Shift+Enter 换行；输入 / 调用斜杠命令")
            .on_click(cx.listener(|view, _, window, cx| view.submit_composer(window, cx)))
            .into_any_element()
    };

    let input_frame = div()
        .flex_1()
        .min_w_0()
        .px_3()
        .py_1()
        .rounded(px(14.))
        .bg(p.panel)
        .border_1()
        .border_color(border)
        .child(
            Textarea::new(&view.composer)
                .appearance(false)
                .bordered(false)
                .w_full(),
        );

    rows.push(
        h_flex()
            .w_full()
            .items_end()
            .gap_2()
            .child(input_frame)
            .child(action_button)
            .into_any_element(),
    );

    let _ = SMALL_SIZE;
    v_flex()
        .w_full()
        .flex_none()
        .gap_2()
        .px_4()
        .py_2()
        .bg(bg)
        .border_t_1()
        .border_color(border)
        .children(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_event_lists_are_cut_after_whole_characters() {
        assert_eq!(super::super::ellipsis("短", 48), "短");
        let long = "骰".repeat(60);
        assert_eq!(
            super::super::ellipsis(&long, 48),
            format!("{}…", "骰".repeat(48))
        );
    }

    /// A chat with two pending, one consumed and one blank event.
    fn state() -> InteractiveState {
        serde_json::from_value(serde_json::json!({
            "version": 1,
            "widget_events": [
                { "id": "e1", "event": "dice_rolled", "summary": " 18 ", "consumed": false },
                { "id": "e2", "event": "dice_rolled", "summary": "4", "consumed": true },
                { "id": "e3", "event": "dice_rolled", "summary": "  ", "consumed": false },
                { "id": "e4", "event": "dice_rolled", "summary": "4", "consumed": false }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn the_bar_lists_the_pending_events_trimmed_and_skips_the_rest() {
        let state = state();
        assert_eq!(summaries(Some(&state)), ["18", "4"]);
        assert!(summaries(None).is_empty());
    }
}
