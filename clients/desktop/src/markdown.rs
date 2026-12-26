//! Chat text as native GPUI elements. A small block parser (headings,
//! paragraphs, fenced code, quotes, lists, tables, `<think>` blocks) feeds
//! `StyledText` spans with inline bold / italic / strike / code / math. The
//! server stays the owner of regex rules and HTML (`POST /api/v1/render`);
//! this only lays out the text it is given.

use std::ops::Range;

use gpui_kit::component::{ActiveTheme as _, Sizable, button::*, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClipboardItem, FontStyle, FontWeight, HighlightStyle, StyledText, div, px,
};

use crate::theme::Palette;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Think(String),
    Heading(u8, String),
    Paragraph(String),
    Code { lang: String, code: String },
    Quote(String),
    List(Vec<String>),
    Table(Vec<Vec<String>>),
    Rule,
}

fn is_rule(line: &str) -> bool {
    let t = line.trim();
    (t.len() >= 3 && (t.starts_with("---") || t.starts_with("***") || t.starts_with("___")))
        && t.chars().all(|c| c == '-' || c == '*' || c == '_')
}

fn is_list_item(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") || {
        let digits = t.chars().take_while(char::is_ascii_digit).count();
        digits > 0 && t[digits..].starts_with(". ")
    }
}

fn strip_item(line: &str) -> String {
    let t = line.trim_start();
    // `- item`, `* item`, `+ item`, `12. item`: one marker, then a space.
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    let marker = if digits > 0 { digits + 1 } else { 1 };
    t[marker..].trim_start().to_string()
}

fn split_table_row(line: &str) -> Vec<String> {
    let t = line.trim();
    let inner = t.strip_prefix('|').unwrap_or(t);
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    inner
        .split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

fn is_table_rule(line: &str) -> bool {
    let cells = split_table_row(line);
    !cells.is_empty()
        && cells
            .iter()
            .all(|cell| !cell.is_empty() && cell.chars().all(|c| c == '-' || c == ':'))
}

/// Text with its `<think>…</think>` parts lifted out, in order.
pub fn split_think(text: &str) -> Vec<(bool, String)> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find("<think>") {
        let (before, after) = rest.split_at(open);
        if !before.is_empty() {
            out.push((false, before.to_string()));
        }
        let inner = &after["<think>".len()..];
        match inner.find("</think>") {
            Some(close) => {
                out.push((true, inner[..close].trim().to_string()));
                rest = &inner[close + "</think>".len()..];
            }
            // Still streaming: the rest is the reasoning so far.
            None => {
                out.push((true, inner.trim().to_string()));
                rest = "";
            }
        }
    }
    if !rest.is_empty() {
        out.push((false, rest.to_string()));
    }
    out
}

pub fn parse(text: &str) -> Vec<Block> {
    let lines: Vec<&str> = text.lines().collect();
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            let fence = &t[..3];
            let lang = t[3..].trim().to_string();
            let mut code = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with(fence) {
                code.push(lines[i]);
                i += 1;
            }
            i += 1;
            blocks.push(Block::Code {
                lang,
                code: code.join("\n"),
            });
            continue;
        }
        if t.starts_with('#') {
            let level = t.chars().take_while(|c| *c == '#').count() as u8;
            let rest = t[level as usize..].trim_start();
            if level <= 6 && !rest.is_empty() {
                blocks.push(Block::Heading(level, rest.to_string()));
                i += 1;
                continue;
            }
        }
        if is_rule(line) {
            blocks.push(Block::Rule);
            i += 1;
            continue;
        }
        if t.starts_with('>') {
            let mut quote = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                quote.push(lines[i].trim_start()[1..].trim_start());
                i += 1;
            }
            // Lazy continuation: a plain line after the quote belongs to it.
            while i < lines.len()
                && !lines[i].trim().is_empty()
                && !lines[i]
                    .trim_start()
                    .starts_with(['#', '>', '`', '-', '*', '+', '|'])
            {
                quote.push(lines[i].trim_end());
                i += 1;
            }
            blocks.push(Block::Quote(quote.join("\n")));
            continue;
        }
        if is_list_item(line) {
            let mut items = Vec::new();
            while i < lines.len() && (is_list_item(lines[i]) || lines[i].starts_with("  ")) {
                if is_list_item(lines[i]) {
                    items.push(strip_item(lines[i]));
                }
                i += 1;
            }
            blocks.push(Block::List(items));
            continue;
        }
        if line.contains('|') && i + 1 < lines.len() && is_table_rule(lines[i + 1]) {
            let mut rows = vec![split_table_row(line)];
            i += 2;
            while i < lines.len() && lines[i].contains('|') {
                rows.push(split_table_row(lines[i]));
                i += 1;
            }
            blocks.push(Block::Table(rows));
            continue;
        }
        if t.is_empty() {
            i += 1;
            continue;
        }
        let mut para = Vec::new();
        while i < lines.len()
            && !lines[i].trim().is_empty()
            && !lines[i].trim_start().starts_with("```")
            && !lines[i].trim_start().starts_with('#')
            && !is_rule(lines[i])
            && !is_list_item(lines[i])
            && !lines[i].trim_start().starts_with('>')
        {
            para.push(lines[i].trim_end());
            i += 1;
        }
        blocks.push(Block::Paragraph(para.join("\n")));
    }
    blocks
}

/// Parses `text` with `<think>` blocks kept as their own block.
pub fn parse_message(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    for (is_think, part) in split_think(text) {
        if is_think {
            out.push(Block::Think(part));
        } else {
            out.extend(parse(&part));
        }
    }
    out
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub math: bool,
}

impl InlineStyle {
    fn is_plain(self) -> bool {
        self == Self::default()
    }
}

/// Inline formatting: `**bold**`, `*italic*`, `~~strike~~`, `` `code` ``,
/// `$math$` (shown as the formula's source until native math layout lands).
/// Returns the marker-stripped plain text and the styled byte ranges into it.
pub fn inline_runs(text: &str) -> (String, Vec<(Range<usize>, InlineStyle)>) {
    let mut plain = String::with_capacity(text.len());
    let mut ranges = Vec::new();
    let mut state = InlineStyle::default();
    let mut plain_start = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    let flush = |plain: &mut String,
                     ranges: &mut Vec<(Range<usize>, InlineStyle)>,
                     from: usize,
                     to: usize,
                     state: InlineStyle| {
        if from < to {
            let start = plain.len();
            plain.push_str(&text[from..to]);
            if !state.is_plain() {
                ranges.push((start..plain.len(), state));
            }
        }
    };
    while i < bytes.len() {
        let pair = bytes[i..].starts_with(b"**") || bytes[i..].starts_with(b"~~");
        let single = bytes[i] == b'*' || bytes[i] == b'`' || bytes[i] == b'$';
        if pair || single {
            flush(&mut plain, &mut ranges, plain_start, i, state);
            match &bytes[i..] {
                b if b.starts_with(b"**") => state.bold = !state.bold,
                b if b.starts_with(b"~~") => state.strike = !state.strike,
                b if b.starts_with(b"*") => state.italic = !state.italic,
                b if b.starts_with(b"`") => state.code = !state.code,
                b if b.starts_with(b"$") => state.math = !state.math,
                _ => unreachable!(),
            }
            i += if pair { 2 } else { 1 };
            plain_start = i;
        } else {
            i += 1;
        }
    }
    flush(&mut plain, &mut ranges, plain_start, bytes.len(), state);
    (plain, ranges)
}

/// A `StyledText` for a run of inline markdown, applying bold / italic /
/// strike / inline-code / math colours. The parent element owns text colour
/// and size.
pub fn inline_el(text: &str, p: &Palette) -> StyledText {
    let (plain, ranges) = inline_runs(text);
    let highlights = ranges.into_iter().map(|(range, style)| {
        let mut hl = HighlightStyle::default();
        if style.bold {
            hl.font_weight = Some(FontWeight::BOLD);
        }
        if style.italic || style.math {
            hl.font_style = Some(FontStyle::Italic);
        }
        if style.strike {
            hl.strikethrough = Some(Default::default());
        }
        if style.code {
            hl.background_color = Some(p.code_bg);
            hl.color = Some(p.code_text);
        }
        if style.math {
            hl.color = Some(p.math);
        }
        (range, hl)
    });
    StyledText::new(plain).with_highlights(highlights)
}

/// Renders the blocks of a chat text as native GPUI elements.
pub fn render(text: &str, cx: &App, p: &Palette) -> AnyElement {
    let mono = cx.theme().mono_font_family.clone();
    let mut children: Vec<AnyElement> = Vec::new();
    for (n, block) in parse_message(text).into_iter().enumerate() {
        match block {
            Block::Think(body) => {
                children.push(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(px(8.))
                        .bg(p.reasoning_bg)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .text_size(px(11.5))
                                .text_color(p.reasoning)
                                .child("思考过程"),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(p.reasoning)
                                .child(inline_el(&body, p)),
                        )
                        .into_any_element(),
                );
            }
            Block::Heading(level, text) => {
                let size = match level {
                    1 => 21.0,
                    2 => 18.5,
                    _ => 16.5,
                };
                children.push(
                    div()
                        .text_size(px(size))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.text)
                        .child(inline_el(&text, p))
                        .into_any_element(),
                );
            }
            Block::Paragraph(text) => {
                children.push(
                    div()
                        .text_size(px(15.))
                        .text_color(p.text)
                        .child(inline_el(&text, p))
                        .into_any_element(),
                );
            }
            Block::Code { lang, code } => {
                let code_for_copy = code.clone();
                let body: AnyElement = match crate::highlight::styled(&lang, &code, &mono, p) {
                    Some(styled) => div()
                        .text_size(px(13.))
                        .text_color(p.code_text)
                        .font_family(mono.clone())
                        .child(styled)
                        .into_any_element(),
                    None => div()
                        .text_size(px(13.))
                        .text_color(p.code_text)
                        .font_family(mono.clone())
                        .child(code.clone())
                        .into_any_element(),
                };
                children.push(
                    v_flex()
                        .gap_1()
                        .w_full()
                        .p_2()
                        .rounded(px(10.))
                        .bg(p.code_bg)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(p.muted)
                                        .child(lang.clone()),
                                )
                                .child(
                                    Button::new(("copy-code", n))
                                        .ghost()
                                        .xsmall()
                                        .label("复制")
                                        .tooltip("复制代码")
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                code_for_copy.clone(),
                                            ));
                                        }),
                                ),
                        )
                        .child(body)
                        .into_any_element(),
                );
            }
            Block::Quote(text) => {
                children.push(
                    div()
                        .pl_2()
                        .py_1()
                        .border_l_2()
                        .border_color(p.accent)
                        .bg(p.quote_bg)
                        .rounded(px(6.))
                        .text_size(px(14.5))
                        .text_color(p.text)
                        .child(inline_el(&text, p))
                        .into_any_element(),
                );
            }
            Block::List(items) => {
                let rows: Vec<AnyElement> = items
                    .into_iter()
                    .map(|item| {
                        h_flex()
                            .gap_2()
                            .items_start()
                            .child(div().text_color(p.accent).child("•"))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(15.))
                                    .text_color(p.text)
                                    .child(inline_el(&item, p)),
                            )
                            .into_any_element()
                    })
                    .collect();
                children.push(v_flex().gap_1().children(rows).into_any_element());
            }
            Block::Table(rows) => {
                let rendered: Vec<AnyElement> = rows
                    .into_iter()
                    .map(|row| {
                        let cells: Vec<AnyElement> = row
                            .into_iter()
                            .map(|cell| {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.5))
                                    .text_color(p.text)
                                    .child(inline_el(&cell, p))
                                    .into_any_element()
                            })
                            .collect();
                        h_flex().gap_2().children(cells).into_any_element()
                    })
                    .collect();
                children.push(
                    v_flex()
                        .gap_1()
                        .p_2()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(p.border)
                        .children(rendered)
                        .into_any_element(),
                );
            }
            Block::Rule => {
                children.push(div().h(px(1.)).w_full().bg(p.border).into_any_element());
            }
        }
    }
    v_flex()
        .gap_2()
        .w_full()
        .min_w_0()
        .children(children)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fenced_code_headings_quotes_lists_and_tables_split() {
        let blocks = parse(
            "# 标题\n\n段落 **粗**\n第二行\n\n```rust\nfn main() {}\n```\n\n> 引用\n继续\n\n- 一\n- 二\n\n| a | b |\n|---|:-:|\n| 1 | 2 |\n\n---\n",
        );
        assert_eq!(
            blocks,
            vec![
                Block::Heading(1, "标题".to_string()),
                Block::Paragraph("段落 **粗**\n第二行".to_string()),
                Block::Code {
                    lang: "rust".to_string(),
                    code: "fn main() {}".to_string()
                },
                Block::Quote("引用\n继续".to_string()),
                Block::List(vec!["一".to_string(), "二".to_string()]),
                Block::Table(vec![
                    vec!["a".to_string(), "b".to_string()],
                    vec!["1".to_string(), "2".to_string()]
                ]),
                Block::Rule,
            ]
        );
    }

    #[test]
    fn think_blocks_are_lifted_out_even_while_streaming() {
        assert_eq!(
            parse_message("<think>嗯</think>你好\n世界"),
            vec![
                Block::Think("嗯".to_string()),
                Block::Paragraph("你好\n世界".to_string())
            ]
        );
        assert_eq!(
            parse_message("前文<think>还没"),
            vec![
                Block::Paragraph("前文".to_string()),
                Block::Think("还没".to_string())
            ]
        );
        assert!(parse_message("").is_empty());
    }

    #[test]
    fn an_unclosed_fence_keeps_the_rest_as_code() {
        assert_eq!(
            parse("```\na\nb"),
            vec![Block::Code {
                lang: String::new(),
                code: "a\nb".to_string()
            }]
        );
    }

    #[test]
    fn inline_markers_split_into_formatted_sections() {
        let (plain, runs) = inline_runs("a **b** `c` $x$ *i* ~~d~~");
        assert_eq!(plain, "a b c x i d");
        let style_of = |needle: &str| {
            let start = plain.find(needle).expect("needle in plain text");
            runs.iter()
                .find(|(range, _)| range.start <= start && start < range.end)
                .map(|(_, style)| *style)
                .unwrap_or_default()
        };
        assert!(style_of("b").bold);
        let code = style_of("c");
        assert!(code.code);
        assert!(style_of("x").math);
        assert!(style_of("i").italic);
        assert!(style_of("d").strike);
        assert_eq!(style_of("a"), InlineStyle::default());
    }

    #[test]
    fn list_markers_are_stripped_and_cjk_text_is_not_split() {
        assert_eq!(strip_item("- 一"), "一");
        assert_eq!(strip_item("  12. 二"), "二");
        let (plain, runs) = inline_runs("中文**加粗**，标点。");
        assert_eq!(plain, "中文加粗，标点。");
        assert_eq!(runs.len(), 1);
        let (range, style) = &runs[0];
        assert_eq!(&plain[range.clone()], "加粗");
        assert!(style.bold);
    }
}
