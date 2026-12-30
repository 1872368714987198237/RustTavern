//! The virtualized message list. Only the bubbles in view are built and laid
//! out (`v_virtual_list`), so a 500+ message chat stays cheap. Tool calls are
//! rendered as collapsible cards above the reply; a `card_kind: "dice"` result
//! gets the D&D dice-chip layout (NAT 20 gold, NAT 1 crimson).

use gpui_kit::component::{Sizable, button::*, h_flex, v_flex, v_virtual_list};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, ClipboardItem, Context, FontWeight, Window, div, px};

use super::AppView;
use crate::api::{DiceResult, Message, ToolRun};
use crate::markdown;
use crate::model::Live;
use crate::theme::palette;

mod sizing;
#[cfg(test)]
mod tests;

pub(crate) use sizing::SizeCache;
use sizing::reasoning_toggle_key;

/// Refreshes row heights only when the chat, stored messages, viewport
/// width, panel toggles or live streaming content changed.
pub(super) fn ensure_sizes(view: &mut AppView, window: &mut Window, _cx: &mut Context<AppView>) {
    let width = window.viewport_size().width.as_f32();
    let chat_file = view.app.chat_file.as_deref();
    let chat = view.app.chat.as_ref();
    let live = view.app.live.as_ref();
    let toggled = &view.toggled;
    let _ = view.sizes.sync(chat_file, chat, live, width, toggled);
}

pub fn render(
    view: &mut AppView,
    window: &mut Window,
    cx: &mut Context<AppView>,
) -> impl gpui_kit::IntoElement {
    let _ = window;
    let p = *palette();
    let item_sizes = view.sizes.item_sizes();
    let count = item_sizes.len();
    let empty = count == 0;
    let scroll = view.messages_scroll.clone();
    let list = v_virtual_list(
        cx.entity(),
        "messages",
        item_sizes,
        |view, range, window, cx| view.render_messages(range, window, cx),
    )
    .track_scroll(&scroll);

    let mut container = v_flex().flex_1().min_w_0().min_h_0().bg(p.bg);
    if let Some(conflict) = view.app.conflict.clone() {
        container = container.child(conflict_bar(&conflict, &p, cx));
    }
    if view.app.chat.as_ref().is_some_and(|chat| chat.has_more) {
        container = container.child(
            h_flex().w_full().flex_none().justify_center().py_1().child(
                Button::new("load-earlier-messages")
                    .outline()
                    .xsmall()
                    .label("加载更早消息")
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.app.load_earlier();
                        cx.notify();
                    })),
            ),
        );
    }
    if empty {
        container = container.items_center().justify_center().child(
            div()
                .text_size(px(13.))
                .text_color(p.muted)
                .child("选择左侧角色开始聊天，或点「＋ 纯助手新话题」"),
        );
    } else {
        container = container.child(div().flex_1().min_h_0().child(list));
    }
    container
}

/// Calm inline conflict bar with the three resolutions for a 409 save.
fn conflict_bar(
    conflict: &crate::model::ChatConflictState,
    p: &crate::theme::Palette,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let chat_id = conflict
        .latest_metadata
        .get("chat_id")
        .and_then(|value| value.as_u64())
        .map(|id| format!(" · chat #{id}"))
        .unwrap_or_default();
    h_flex()
        .w_full()
        .flex_none()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .bg(p.reasoning_bg)
        .border_b_1()
        .border_color(p.gold)
        .child(div().size(px(8.)).rounded_full().bg(p.gold))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .text_color(p.text)
                .child(format!(
                    "冲突：{} 已在其他设备更新（最新 {} 条 · 本地 {} 条{chat_id}）",
                    conflict.file,
                    conflict.latest_messages.len(),
                    conflict.local_messages.len()
                )),
        )
        .child(
            Button::new("conflict-load-latest")
                .outline()
                .xsmall()
                .label("加载最新")
                .on_click(cx.listener(|view, _, _, cx| {
                    view.app.resolve_conflict_latest();
                    cx.notify();
                })),
        )
        .child(
            Button::new("conflict-overwrite")
                .outline()
                .xsmall()
                .label("保留本地覆盖")
                .on_click(cx.listener(|view, _, _, cx| {
                    view.app.resolve_conflict_overwrite();
                    cx.notify();
                })),
        )
        .child(
            Button::new("conflict-branch")
                .outline()
                .xsmall()
                .label("另存分支")
                .on_click(cx.listener(|view, _, _, cx| {
                    view.app.resolve_conflict_branch();
                    cx.notify();
                })),
        )
        .into_any_element()
}

impl AppView {
    /// Renders the visible range of the virtualized chat list.
    pub(super) fn render_messages(
        &mut self,
        range: std::ops::Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::with_capacity(range.len());
        for row in range {
            out.push(self.render_row(row, cx));
        }
        out
    }

    fn render_row(&mut self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let stored = self
            .app
            .chat
            .as_ref()
            .and_then(|chat| chat.messages.get(row).cloned());
        if let Some(message) = stored {
            return self.stored_bubble(row, message, cx);
        }
        let live = self.app.live.clone();
        let name = self
            .app
            .chat
            .as_ref()
            .map(|chat| chat.character_name.clone())
            .unwrap_or_default();
        match live {
            Some(live) => self.live_bubble(row, &name, &live, cx),
            None => div()
                .w_full()
                .h(px(40.))
                .child(div().text_size(px(12.)).text_color(palette().muted).child(""))
                .into_any_element(),
        }
    }

    fn stored_bubble(
        &mut self,
        row: usize,
        message: Message,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = *palette();
        if message.is_system {
            return h_flex()
                .w_full()
                .justify_center()
                .px_6()
                .py_2()
                .child(
                    div()
                        .max_w(px(520.))
                        .text_size(px(12.))
                        .text_color(p.muted)
                        .child(markdown::inline_el(&message.mes, &p)),
                )
                .into_any_element();
        }
        let extra = message.extra.as_ref();
        let meta = [
            extra.and_then(|extra| extra.model.clone()),
            extra
                .and_then(|extra| extra.token_count)
                .map(|tokens| format!("{tokens} tok")),
            (!message.send_date.is_empty()).then(|| message.send_date.clone()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        let reasoning = extra.and_then(|extra| extra.reasoning.clone());
        let runs = extra.map(|extra| extra.tool_runs.clone()).unwrap_or_default();
        let stored_index = self
            .app
            .chat
            .as_ref()
            .map_or(row, |chat| chat.offset + row);
        self.bubble(
            row,
            &message.name,
            message.is_user,
            &meta,
            reasoning.as_deref(),
            &runs,
            false,
            &message.mes,
            Some(stored_index),
            cx,
        )
    }

    fn live_bubble(&mut self, row: usize, name: &str, live: &Live, cx: &mut Context<Self>) -> AnyElement {
        let meta = if live.remote {
            "另一设备生成中（只读跟随）".to_string()
        } else if live.estimated_prompt_tokens > 0 {
            format!("生成中 · 提示词约 {} tok", live.estimated_prompt_tokens)
        } else {
            "生成中".to_string()
        };
        let reasoning = (!live.reasoning.is_empty()).then_some(live.reasoning.as_str());
        self.bubble(
            row,
            name,
            false,
            &meta,
            reasoning,
            &live.runs,
            true,
            &live.text,
            None,
            cx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn bubble(
        &mut self,
        row: usize,
        name: &str,
        is_user: bool,
        meta: &str,
        reasoning: Option<&str>,
        runs: &[ToolRun],
        streaming: bool,
        text: &str,
        stored: Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = *palette();
        let bubble_bg = if is_user { p.bubble_user } else { p.bubble_ai };
        let bubble_border = if is_user {
            p.accent
        } else {
            p.border
        };

        let mut blocks: Vec<AnyElement> = Vec::new();
        blocks.push(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if is_user { p.text } else { p.accent })
                        .child(name.to_string()),
                )
                .when(!meta.is_empty(), |this| {
                    this.child(div().text_size(px(11.)).text_color(p.muted).child(meta.to_string()))
                })
                .into_any_element(),
        );

        if let Some(reasoning) = reasoning.filter(|r| !r.trim().is_empty()) {
            let key = reasoning_toggle_key(row);
            let default_open = streaming;
            let open = default_open ^ self.toggled.contains(&key);
            let header = div()
                .id(format!("reasoning-hdr-{row}"))
                .w_full()
                .flex()
                .items_center()
                .gap_1()
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(p.reasoning)
                .child(format!("{} 思考过程", if open { "▾" } else { "▸" }))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if !view.toggled.insert(key) {
                        view.toggled.remove(&key);
                    }
                    cx.notify();
                }));
            let mut card = v_flex()
                .gap_1()
                .p_2()
                .rounded(px(8.))
                .bg(p.reasoning_bg)
                .border_1()
                .border_color(p.border)
                .child(header);
            if open {
                card = card.child(
                    div()
                        .text_size(px(12.5))
                        .text_color(p.reasoning)
                        .child(markdown::inline_el(reasoning, &p)),
                );
            }
            blocks.push(card.into_any_element());
        }

        if !runs.is_empty() {
            for (n, run) in runs.iter().enumerate() {
                let key = ((row as u64) << 8) | (2 + n as u64);
                let dice = (run.card_kind.as_deref() == Some("dice"))
                    .then(|| serde_json::from_value::<DiceResult>(run.data.clone()).ok())
                    .flatten();
                let default_open = run.ok.is_none() || dice.is_some();
                let open = default_open ^ self.toggled.contains(&key);
                let (mark, color) = status(run, &p);
                let title = format!(
                    "{} {} · {mark}",
                    if dice.is_some() { "骰" } else { "工具" },
                    run.name
                );
                let header = div()
                    .id(format!("tool-hdr-{row}-{n}"))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(color)
                    .child(format!("{} {title}", if open { "▾" } else { "▸" }))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if !view.toggled.insert(key) {
                            view.toggled.remove(&key);
                        }
                        cx.notify();
                    }));
                let mut card = v_flex()
                    .gap_1()
                    .p_2()
                    .rounded(px(8.))
                    .bg(p.bg)
                    .border_1()
                    .border_color(p.border)
                    .child(header);
                if open {
                    if let Some(result) = &dice {
                        card = card.child(super::interactive::dice_chips(result, &p));
                        if !result.summary.is_empty() {
                            card = card.child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(p.muted)
                                    .child(result.summary.clone()),
                            );
                        }
                    }
                    if !run.arguments.is_empty() {
                        card = card.child(
                            div()
                                .text_size(px(11.5))
                                .font_family("monospace")
                                .text_color(p.muted)
                                .child(pretty(&run.arguments)),
                        );
                    }
                    if !run.content.is_empty() && dice.is_none() {
                        card = card.child(
                            div()
                                .text_size(px(11.5))
                                .text_color(p.muted)
                                .child(run.content.clone()),
                        );
                    }
                }
                blocks.push(card.into_any_element());
            }
        }

        blocks.push(markdown::render(text, cx, &p));

        let mut footer = h_flex().items_center().flex_wrap().gap_2();
        if streaming {
            footer = footer.child(
                div()
                    .text_size(px(11.5))
                    .text_color(p.muted)
                    .child(format!("{} 字 · 生成中", text.chars().count())),
            );
        }
        if !text.is_empty() {
            let copy_text = text.to_string();
            footer = footer.child(
                Button::new(format!("copy-msg-{row}"))
                    .ghost()
                    .xsmall()
                    .label("复制")
                    .tooltip("复制这条消息")
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()));
                    }),
            );
        }
        if let Some(abs) = stored {
            let edit_text = text.to_string();
            footer = footer
                .child(
                    Button::new(format!("edit-msg-{abs}"))
                        .ghost()
                        .xsmall()
                        .label("编辑")
                        .tooltip("编辑并带 base_hash 保存")
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.open_edit_modal(window, abs, &edit_text, cx);
                        })),
                )
                .child(
                    Button::new(format!("delete-msg-{abs}"))
                        .ghost()
                        .xsmall()
                        .label("删除")
                        .tooltip("删除这条消息并保存")
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.app.delete_message(abs);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new(format!("reroll-msg-{abs}"))
                        .ghost()
                        .xsmall()
                        .label("重骰")
                        .tooltip("回档到此消息并重摇 / 重新生成")
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.app.reroll_message(abs, is_user);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new(format!("continue-msg-{abs}"))
                        .ghost()
                        .xsmall()
                        .label("续写")
                        .tooltip("回档到此消息并继续生成")
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.app.continue_from(abs);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new(format!("checkpoint-msg-{abs}"))
                        .ghost()
                        .xsmall()
                        .label("回档到此")
                        .tooltip("回档到此消息并存分支")
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.app.checkpoint_to(abs);
                            cx.notify();
                        })),
                );
        }
        blocks.push(footer.into_any_element());

        let bubble = v_flex()
            .max_w(px(780.))
            .p_3()
            .gap_2()
            .rounded(px(14.))
            .bg(bubble_bg)
            .border_1()
            .border_color(bubble_border)
            .children(blocks);

        let wrapper = if is_user {
            h_flex().w_full().justify_end().px_4().py_1()
        } else {
            h_flex().w_full().justify_start().px_4().py_1()
        };
        wrapper.child(bubble).into_any_element()
    }
}

fn pretty(arguments: &str) -> String {
    serde_json::from_str::<serde_json::Value>(arguments)
        .ok()
        .and_then(|value| serde_json::to_string_pretty(&value).ok())
        .unwrap_or_else(|| arguments.to_string())
}

/// `(status label, colour)` of one tool run.
pub fn status(run: &ToolRun, p: &crate::theme::Palette) -> (&'static str, gpui_kit::Hsla) {
    match run.ok {
        Some(true) => ("成功", p.ok),
        Some(false) => ("失败", p.error),
        None => ("运行中", p.muted),
    }
}
