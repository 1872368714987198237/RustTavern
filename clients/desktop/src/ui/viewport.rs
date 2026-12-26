//! The virtualized message list. Only the bubbles in view are built and laid
//! out (`v_virtual_list`), so a 500+ message chat stays cheap. Tool calls are
//! rendered as collapsible cards above the reply; a `card_kind: "dice"` result
//! gets the D&D dice-chip layout (NAT 20 gold, NAT 1 crimson).

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::component::{Sizable, button::*, h_flex, v_flex, v_virtual_list};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, ClipboardItem, Context, FontWeight, Size, Window, div, px};

use super::AppView;
use crate::api::{Chat, DiceResult, Message, ToolRun};
use crate::markdown;
use crate::model::Live;
use crate::theme::palette;

/// Display width in em units: CJK/wide characters weigh 1.0, ASCII 0.55.
/// Keeps mixed Chinese/English wrapped heights accurate on DX11.
fn text_width_units(text: &str) -> f32 {
    text.chars()
        .map(|ch| if ch.is_ascii() { 0.55 } else { 1.0 })
        .sum()
}

fn text_lines(text: &str, chars_per_line: f32) -> f32 {
    (text_width_units(text) / chars_per_line).ceil().max(1.0)
}

fn reasoning_toggle_key(row: usize) -> u64 {
    ((row as u64) << 8) | 1
}

/// Order-independent hash of the collapsible-panel toggle set; HashSet
/// iteration order is arbitrary.
fn toggled_hash(toggled: &HashSet<u64>) -> u64 {
    toggled.iter().fold(0u64, |hash, key| {
        hash ^ key.wrapping_mul(0x9e37_79b9_7f4a_7c15)
    })
}

fn markdown_height(text: &str, content_width: f32, reasoning_open: bool) -> f32 {
    let cpl = (content_width / 11.0).max(16.0);
    let mut height = 0.0;
    for block in markdown::parse_message(text) {
        height += match block {
            markdown::Block::Think(body) => {
                if reasoning_open {
                    34.0 + text_lines(&body, cpl) * 21.0
                } else {
                    30.0
                }
            }
            markdown::Block::Heading(level, text) => {
                12.0 + match level {
                    1 => 30.0,
                    2 => 26.0,
                    _ => 23.0,
                } + text_lines(&text, cpl) * 22.0
            }
            markdown::Block::Paragraph(text) => 6.0 + text_lines(&text, cpl) * 22.0,
            markdown::Block::Code { code, .. } => {
                42.0 + code.lines().count().max(1) as f32 * 18.0
            }
            markdown::Block::Quote(text) => 18.0 + text_lines(&text, cpl) * 22.0,
            markdown::Block::List(items) => items
                .iter()
                .map(|item| 8.0 + text_lines(item, cpl) * 22.0)
                .sum(),
            markdown::Block::Table(rows) => rows.len() as f32 * 28.0 + 10.0,
            markdown::Block::Rule => 14.0,
        };
    }
    height.max(24.0)
}

fn estimate_message(message: &Message, content_width: f32, reasoning_open: bool) -> f32 {
    let extra = message.extra.as_ref();
    let runs = extra.map_or(0, |extra| extra.tool_runs.len());
    let reasoning = extra.and_then(|extra| extra.reasoning.as_deref());
    let reasoning_h = match reasoning.filter(|reasoning| !reasoning.trim().is_empty()) {
        Some(reasoning) if reasoning_open => {
            markdown_height(reasoning, content_width, true) + 36.0
        }
        Some(_) => 32.0,
        None => 0.0,
    };
    let tools_h = runs as f32 * 30.0;
    // Non-system bubbles include the compact per-message action row.
    let header = if message.is_system { 0.0 } else { 92.0 };
    header
        + reasoning_h
        + tools_h
        + markdown_height(&message.mes, content_width, false)
        + 14.0
}

fn estimate_live(live: &Live, content_width: f32) -> f32 {
    let reasoning = if live.reasoning.is_empty() {
        ""
    } else {
        live.reasoning.as_str()
    };
    let reasoning_h = if reasoning.is_empty() {
        0.0
    } else {
        markdown_height(reasoning, content_width, true) + 36.0
    };
    let tools_h = live.runs.len() as f32 * 34.0;
    64.0 + reasoning_h + tools_h + markdown_height(&live.text, content_width, true) + 20.0
}

/// Row-height cache for the virtualized list. Stored message heights are
/// recomputed only when the chat, message count, viewport width or a
/// collapsible panel changes; the live streaming row is measured on its own
/// in O(1) on each coalesced flush.
#[derive(Debug, Default)]
pub(crate) struct SizeCache {
    /// (chat file, stored message count, width px, toggled hash)
    stored_key: Option<(String, usize, u32, u64)>,
    stored_sizes: Vec<gpui_kit::Pixels>,
    live_key: Option<(usize, usize, usize)>,
    item_sizes: Rc<Vec<Size<gpui_kit::Pixels>>>,
}

impl SizeCache {
    pub(super) fn item_sizes(&self) -> Rc<Vec<Size<gpui_kit::Pixels>>> {
        self.item_sizes.clone()
    }

    /// Refreshes the cached heights. Returns `true` when the stored message
    /// heights were recomputed.
    pub(super) fn sync(
        &mut self,
        chat_file: Option<&str>,
        chat: Option<&Chat>,
        live: Option<&Live>,
        width: f32,
        toggled: &HashSet<u64>,
    ) -> bool {
        let messages = chat.map_or(0, |chat| chat.messages.len());
        let key = (
            chat_file.unwrap_or_default().to_string(),
            messages,
            width.round() as u32,
            toggled_hash(toggled),
        );
        let stored_changed = self.stored_key.as_ref() != Some(&key);
        let content_width = (width * 0.62).clamp(320.0, 760.0);
        if stored_changed {
            self.stored_key = Some(key);
            let mut heights = Vec::with_capacity(messages);
            if let Some(chat) = chat {
                for (row, message) in chat.messages.iter().enumerate() {
                    let height = if message.is_system {
                        markdown_height(&message.mes, content_width * 0.6, false) + 20.0
                    } else {
                        let reasoning_open = toggled.contains(&reasoning_toggle_key(row));
                        estimate_message(message, content_width, reasoning_open)
                    };
                    heights.push(px(height.max(44.0)));
                }
            }
            self.stored_sizes = heights;
        }
        let live_key = live.map(|live| (live.text.len(), live.reasoning.len(), live.runs.len()));
        if !stored_changed && self.live_key == live_key {
            return false;
        }
        self.live_key = live_key;
        let mut sizes =
            Vec::with_capacity(self.stored_sizes.len() + usize::from(live.is_some()));
        for &height in &self.stored_sizes {
            sizes.push(Size {
                width: px(width),
                height,
            });
        }
        if let Some(live) = live {
            sizes.push(Size {
                width: px(width),
                height: px(estimate_live(live, content_width).max(64.0)),
            });
        }
        self.item_sizes = Rc::new(sizes);
        stored_changed
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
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
}
