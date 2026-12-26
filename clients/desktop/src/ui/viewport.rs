//! The message list: only the bubbles in view are laid out.

use egui::{Align, Layout, Margin, Stroke, Ui};

use crate::api::Message;
use crate::markdown;
use crate::model::{App, Live};
use crate::theme::Theme;

/// Rough height before a row was ever drawn: characters per line at the
/// bubble width, times the line height, plus the bubble's own margins.
fn estimate(row: usize, messages: &[Message]) -> f32 {
    // The streaming bubble is the row past the history.
    let chars = messages
        .get(row)
        .map_or(400.0, |message| message.mes.chars().count() as f32);
    let lines = (chars / 34.0).ceil().max(1.0);
    lines * 25.0 + 70.0
}

pub fn draw(app: &mut App, ui: &mut Ui, theme: &Theme) {
    let live = app.live.as_ref();
    let messages = app
        .chat
        .as_ref()
        .map_or(&[][..], |chat| chat.messages.as_slice());
    let count = messages.len() + usize::from(live.is_some());
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            ui.add_space(14.0);
            app.rows.show(
                ui,
                count,
                |row| estimate(row, messages),
                |ui, row| {
                    ui.add_space(6.0);
                    if let Some(message) = messages.get(row) {
                        stored(ui, theme, message, row);
                    } else if let Some(live) = live {
                        let name = app
                            .chat
                            .as_ref()
                            .map_or("", |chat| chat.character_name.as_str());
                        streaming(ui, theme, name, live);
                    }
                },
            );
            ui.add_space(10.0);
        });
}

fn stored(ui: &mut Ui, theme: &Theme, message: &Message, row: usize) {
    if message.is_system {
        ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
            ui.add_space(ui.available_width() * 0.2);
            let mut job = markdown::inline(&message.mes, theme.small, theme);
            job.wrap.max_width = ui.available_width() * 0.6;
            ui.label(job);
        });
        return;
    }
    let extra = message.extra.as_ref();
    let tokens = extra
        .and_then(|extra| extra.token_count)
        .map(|tokens| format!("{tokens} tok"));
    bubble(
        ui,
        theme,
        &message.name,
        message.is_user,
        &[
            extra
                .and_then(|extra| extra.model.as_deref())
                .map(str::to_string),
            tokens,
            (!message.send_date.is_empty()).then(|| message.send_date.clone()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · "),
        extra.and_then(|extra| extra.reasoning.as_deref()),
        row,
        false,
        &message.mes,
    );
}

fn streaming(ui: &mut Ui, theme: &Theme, name: &str, live: &Live) {
    bubble(
        ui,
        theme,
        name,
        false,
        &if live.estimated_prompt_tokens > 0 {
            format!("生成中 · 提示词约 {} tok", live.estimated_prompt_tokens)
        } else {
            "生成中".to_string()
        },
        Some(live.reasoning.as_str()),
        usize::MAX,
        true,
        &live.text,
    );
}

#[allow(clippy::too_many_arguments)]
fn bubble(
    ui: &mut Ui,
    theme: &Theme,
    name: &str,
    is_user: bool,
    meta: &str,
    reasoning: Option<&str>,
    id: usize,
    streaming: bool,
    text: &str,
) {
    let layout = if is_user {
        Layout::right_to_left(Align::Min)
    } else {
        Layout::left_to_right(Align::Min)
    };
    // The alignment wrapper holds one vertical block, so the bubble hugs
    // its text on the user's side and stacks header / body / footer.
    ui.with_layout(layout, |ui| {
        ui.set_max_width((ui.available_width() * 0.86).min(840.0));
        bubble_body(
            ui, theme, name, is_user, meta, reasoning, id, streaming, text,
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn bubble_body(
    ui: &mut Ui,
    theme: &Theme,
    name: &str,
    is_user: bool,
    meta: &str,
    reasoning: Option<&str>,
    id: usize,
    streaming: bool,
    text: &str,
) {
    let fill = if is_user {
        theme.bubble_user
    } else {
        theme.bubble_ai
    };
    let stroke = if is_user {
        Stroke::new(1.0_f32, theme.accent.linear_multiply(0.5))
    } else {
        Stroke::new(1.0_f32, theme.border)
    };
    egui::Frame::default()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(16.0)
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(name)
                            .size(theme.small)
                            .strong()
                            .color(if is_user { theme.text } else { theme.accent }),
                    );
                    if !meta.is_empty() {
                        ui.label(
                            egui::RichText::new(meta)
                                .size(theme.small)
                                .color(theme.muted),
                        );
                    }
                });
                if let Some(reasoning) = reasoning.filter(|reasoning| !reasoning.trim().is_empty())
                {
                    egui::CollapsingHeader::new(
                        egui::RichText::new("思考过程")
                            .size(theme.small)
                            .color(theme.reasoning),
                    )
                    .id_salt(("reasoning", id))
                    .default_open(streaming)
                    .show_unindented(ui, |ui| {
                        let mut job = markdown::inline(reasoning, theme.small, theme);
                        job.wrap.max_width = ui.available_width().max(1.0);
                        ui.label(job);
                    });
                    ui.add_space(4.0);
                }
                markdown::draw(ui, text, theme);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if streaming {
                        ui.label(
                            egui::RichText::new(format!("{} 字 · 生成中", text.chars().count()))
                                .size(theme.small)
                                .color(theme.muted),
                        );
                    }
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("复制").size(theme.small))
                                .frame(false),
                        )
                        .on_hover_text("复制这条消息")
                        .clicked()
                    {
                        ui.ctx().copy_text(text.to_string());
                    }
                });
            })
        });
}
