//! Left column: the character library and the selected character's chats.

use egui::{Color32, Context, Sense, Stroke, vec2};

use crate::model::App;
use crate::theme::Theme;

use super::caption;

fn matches(filter: &str, name: &str, tags: &[String]) -> bool {
    let filter = filter.trim().to_lowercase();
    filter.is_empty()
        || name.to_lowercase().contains(&filter)
        || tags.iter().any(|tag| tag.to_lowercase().contains(&filter))
}

pub fn draw(app: &mut App, ctx: &Context, theme: &Theme) {
    egui::SidePanel::left("sidebar")
        .resizable(true)
        .default_width(280.0)
        .width_range(210.0..=400.0)
        .frame(
            egui::Frame::default()
                .fill(theme.panel)
                .inner_margin(egui::Margin::symmetric(10, 8)),
        )
        .show(ctx, |ui| {
            ui.add_space(10.0);
            ui.add(
                egui::TextEdit::singleline(&mut app.filter)
                    .hint_text("搜索角色")
                    .desired_width(f32::INFINITY)
                    .margin(vec2(10.0, 6.0)),
            );
            ui.horizontal(|ui| {
                caption(ui, theme, "角色");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(
                            egui::RichText::new("＋ 纯助手新话题").small(),
                        ))
                        .on_hover_text(
                            "POST /api/v1/assistant/ensure：内置「助手」角色 + 一个新话题",
                        )
                        .clicked()
                    {
                        app.new_assistant_topic();
                    }
                });
            });
            let filter = app.filter.clone();
            let mut pick = None;
            egui::ScrollArea::vertical()
                .id_salt("characters")
                .max_height(ui.available_height() * 0.55)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (index, character) in app.characters.iter().enumerate() {
                        if !matches(&filter, &character.name, &character.tags) {
                            continue;
                        }
                        let response = ui.add(egui::SelectableLabel::new(
                            app.selected == Some(index),
                            &character.name,
                        ));
                        if response.clicked() {
                            pick = Some(index);
                        }
                        let avatar = if character.avatar.is_empty() {
                            "无"
                        } else {
                            character.avatar.as_str()
                        };
                        response
                            .on_hover_text(format!("最近聊天：{}\n头像：{avatar}", character.chat));
                    }
                });
            if let Some(index) = pick {
                app.select_character(index);
            }

            ui.horizontal(|ui| {
                caption(ui, theme, "聊天");
                if ui
                    .add(egui::Button::new("＋ 新聊天").frame(false))
                    .on_hover_text("POST /api/v1/chats/{character}")
                    .clicked()
                {
                    app.new_chat();
                }
            });
            let current = app.chat_file.clone();
            let mut open = None;
            egui::ScrollArea::vertical()
                .id_salt("chats")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for chat in &app.chats {
                        chat_row(
                            ui,
                            theme,
                            chat,
                            current.as_deref() == Some(chat.file_name.as_str()),
                            &mut open,
                        );
                    }
                });
            if let Some(file) = open {
                app.open_chat(&file);
            }
        });
}

/// Two lines: the chat's name, then its size and first words.
fn chat_row(
    ui: &mut egui::Ui,
    theme: &Theme,
    chat: &crate::api::ChatSummary,
    current: bool,
    open: &mut Option<String>,
) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = match (current, response.hovered()) {
            (true, _) => theme.hover,
            (false, true) => theme.bg,
            (false, false) => Color32::TRANSPARENT,
        };
        ui.painter().rect(
            rect.shrink2(vec2(4.0, 2.0)),
            8.0,
            fill,
            Stroke::NONE,
            egui::StrokeKind::Inside,
        );
        let title = chat.file_name.trim_end_matches(".jsonl").to_string();
        let detail = format!("{} 条 · {}", chat.message_count, chat.preview.trim());
        let painter = ui.painter();
        let left = rect.left() + 10.0;
        painter.text(
            egui::pos2(left, rect.top() + 13.0),
            egui::Align2::LEFT_CENTER,
            title,
            theme.bold(theme.body * 0.92),
            if current { theme.accent } else { theme.text },
        );
        let detail = ellipsis(&detail, 26);
        painter.text(
            egui::pos2(left, rect.top() + 31.0),
            egui::Align2::LEFT_CENTER,
            detail,
            egui::FontId::proportional(theme.small),
            theme.muted,
        );
    }
    if response.clicked() {
        *open = Some(chat.file_name.clone());
    }
}

/// First `chars` characters of the first line, with `…` when cut.
fn ellipsis(text: &str, chars: usize) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    if line.chars().count() <= chars {
        line.to_string()
    } else {
        let cut: String = line.chars().take(chars).collect();
        format!("{cut}…")
    }
}
