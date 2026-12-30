//! Row-height estimation and the virtualized list's size cache.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::{Size, px};

use crate::api::{Chat, Message};
use crate::markdown;
use crate::model::Live;

/// Display width in em units: CJK/wide characters weigh 1.0, ASCII 0.55.
/// Keeps mixed Chinese/English wrapped heights accurate on DX11.
pub(super) fn text_width_units(text: &str) -> f32 {
    text.chars()
        .map(|ch| if ch.is_ascii() { 0.55 } else { 1.0 })
        .sum()
}

pub(super) fn text_lines(text: &str, chars_per_line: f32) -> f32 {
    (text_width_units(text) / chars_per_line).ceil().max(1.0)
}

pub(super) fn reasoning_toggle_key(row: usize) -> u64 {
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

pub(super) fn estimate_message(message: &Message, content_width: f32, reasoning_open: bool) -> f32 {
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
    pub(super) stored_sizes: Vec<gpui_kit::Pixels>,
    live_key: Option<(usize, usize, usize)>,
    pub(super) item_sizes: Rc<Vec<Size<gpui_kit::Pixels>>>,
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
