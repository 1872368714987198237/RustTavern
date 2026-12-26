//! Chat text as native widgets. A small block parser (headings, paragraphs,
//! fenced code, quotes, lists, tables, `<think>` blocks) feeds egui
//! `LayoutJob`s with inline bold / italic / strike / code / math. The server
//! stays the owner of regex rules and HTML (`POST /api/v1/render`); this
//! only lays out the text it is given.

use egui::text::LayoutJob;
use egui::{FontFamily, FontId, Label, RichText, Stroke, TextFormat, TextWrapMode, Ui};

use crate::theme::Theme;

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

#[derive(Debug, Clone, Copy, Default)]
struct Inline {
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    math: bool,
}

fn format_of(state: Inline, size: f32, theme: &Theme) -> TextFormat {
    let mut format = TextFormat {
        font_id: FontId::new(size, FontFamily::Proportional),
        color: theme.text,
        ..Default::default()
    };
    if state.bold {
        format.font_id.family = FontFamily::Name(theme.bold_family().into());
    }
    if state.code {
        format.font_id.family = FontFamily::Monospace;
        format.background = theme.code_bg;
    }
    if state.italic || state.math {
        format.italics = true;
    }
    if state.math {
        format.color = theme.math;
    }
    if state.strike {
        format.strikethrough = Stroke::new(1.0_f32, theme.muted);
    }
    format
}

/// Inline formatting into one job: `**bold**`, `*italic*`, `~~strike~~`,
/// `` `code` ``, `$math$` (shown as the formula's source until native math
/// layout lands; see `docs/plan/native-clients.md`).
pub fn inline(text: &str, size: f32, theme: &Theme) -> LayoutJob {
    let mut job = LayoutJob::default();
    let mut state = Inline::default();
    let mut plain_start = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    let flush = |job: &mut LayoutJob, from: usize, to: usize, state: Inline| {
        if from < to {
            job.append(&text[from..to], 0.0, format_of(state, size, theme));
        }
    };
    while i < bytes.len() {
        let pair = bytes[i..].starts_with(b"**") || bytes[i..].starts_with(b"~~");
        let single = bytes[i] == b'*' || bytes[i] == b'`' || bytes[i] == b'$';
        if pair || single {
            flush(&mut job, plain_start, i, state);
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
    flush(&mut job, plain_start, bytes.len(), state);
    job
}

/// Wrapped rich text at the available width.
pub fn paragraph(ui: &mut Ui, text: &str, theme: &Theme) {
    let mut job = inline(text, theme.body, theme);
    job.wrap.max_width = ui.available_width().max(1.0);
    ui.label(job);
}

fn code_block(ui: &mut Ui, lang: &str, code: &str, theme: &Theme) {
    let frame = egui::Frame::default()
        .fill(theme.code_bg)
        .stroke(Stroke::new(1.0_f32, theme.border))
        .corner_radius(10.0)
        .inner_margin(8.0);
    frame.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(lang).monospace().small().color(theme.muted));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(RichText::new("复制").small()).frame(false))
                    .on_hover_text("复制代码")
                    .clicked()
                {
                    ui.ctx().copy_text(code.to_string());
                }
            });
        });
        let size = theme.body * 0.9;
        egui::ScrollArea::horizontal().show(ui, |ui| {
            // A known language is coloured span by span; anything else is
            // drawn as it is.
            let text = crate::highlight::job(lang, code, size, theme)
                .map(Label::new)
                .unwrap_or_else(|| {
                    Label::new(
                        RichText::new(code)
                            .monospace()
                            .color(theme.code_text)
                            .size(size),
                    )
                });
            ui.add(text.wrap_mode(TextWrapMode::Extend));
        });
    });
}

/// Draws the blocks of a chat text.
pub fn draw(ui: &mut Ui, text: &str, theme: &Theme) {
    for (n, block) in parse_message(text).iter().enumerate() {
        match block {
            Block::Think(body) => {
                let frame = egui::Frame::default()
                    .fill(theme.reasoning_bg)
                    .stroke(Stroke::new(1.0_f32, theme.border))
                    .corner_radius(10.0)
                    .inner_margin(8.0);
                frame.show(ui, |ui| {
                    egui::CollapsingHeader::new(
                        RichText::new("思考过程").small().color(theme.reasoning),
                    )
                    .id_salt(("think", n))
                    .default_open(false)
                    .show_unindented(ui, |ui| {
                        ui.add_space(4.0);
                        let mut job = inline(body, theme.small, theme);
                        job.wrap.max_width = ui.available_width().max(1.0);
                        ui.label(job);
                    });
                });
            }
            Block::Heading(level, text) => {
                let size = theme.body
                    * match level {
                        1 => 1.5,
                        2 => 1.3,
                        _ => 1.15,
                    };
                let mut job = inline(text, size, theme);
                job.wrap.max_width = ui.available_width().max(1.0);
                ui.add_space(theme.body * 0.3);
                ui.label(job);
            }
            Block::Paragraph(text) => paragraph(ui, text, theme),
            Block::Code { lang, code } => code_block(ui, lang, code, theme),
            Block::Quote(text) => {
                let frame = egui::Frame::default()
                    .fill(theme.quote_bg)
                    .stroke(Stroke::new(2.0_f32, theme.accent))
                    .corner_radius(6.0)
                    .inner_margin(8.0);
                frame.show(ui, |ui| paragraph(ui, text, theme));
            }
            Block::List(items) => {
                for item in items {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("•").color(theme.accent).strong());
                        let width = ui.available_width();
                        ui.scope(|ui| {
                            ui.set_max_width(width);
                            paragraph(ui, item, theme)
                        });
                    });
                }
            }
            Block::Table(rows) => {
                egui::Grid::new(("md_table", n))
                    .striped(true)
                    .spacing([12.0, 4.0])
                    .show(ui, |ui| {
                        for row in rows {
                            for cell in row {
                                let job = inline(cell, theme.small, theme);
                                ui.label(job);
                            }
                            ui.end_row();
                        }
                    });
            }
            Block::Rule => {
                ui.add_space(4.0);
                ui.separator();
            }
        }
        ui.add_space(theme.body * 0.25);
    }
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
        let theme = crate::theme::get();
        let job = inline("a **b** `c` $x$ *i* ~~d~~", 14.0, theme);
        let marked: Vec<(String, TextFormat)> = job
            .sections
            .iter()
            .filter(|section| !section.byte_range.is_empty())
            .map(|section| {
                (
                    job.text[section.byte_range.clone()].trim().to_string(),
                    section.format.clone(),
                )
            })
            .filter(|(text, _)| !text.is_empty())
            .collect();
        let parts: Vec<&str> = marked.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(parts, vec!["a", "b", "c", "x", "i", "d"]);
        let family = |n: usize| marked[n].1.font_id.family.clone();
        assert_eq!(family(1), FontFamily::Name(theme.bold_family().into()));
        assert_eq!(family(2), FontFamily::Monospace);
        assert_eq!(family(0), FontFamily::Proportional);
        assert_eq!(marked[3].1.color, theme.math);
        assert!(marked[4].1.italics);
        assert!(marked[5].1.strikethrough != Stroke::NONE);
        assert!(!marked[0].1.italics);
    }

    #[test]
    fn list_markers_are_stripped_and_cjk_text_is_not_split() {
        assert_eq!(strip_item("- 一"), "一");
        assert_eq!(strip_item("  12. 二"), "二");
        let job = inline("中文**加粗**，标点。", 14.0, crate::theme::get());
        let text = job.text.clone();
        assert_eq!(text, "中文加粗，标点。");
    }
}
