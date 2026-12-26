//! Top bar: connection state, who is being talked to, and the pills that
//! switch preset / model and pick the chat operation.

use egui::Context;

use crate::model::{App, Link, Modal, operation_label};
use crate::theme::Theme;

use super::pill;

pub fn draw(app: &mut App, ctx: &Context, theme: &Theme) {
    egui::TopBottomPanel::top("topbar")
        .frame(
            egui::Frame::default()
                .fill(theme.panel)
                .inner_margin(egui::Margin::symmetric(14, 8)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                // A panel centres its children; the bar claims the full width.
                ui.set_min_size(egui::vec2(
                    ui.available_width(),
                    ui.spacing().interact_size.y,
                ));
                ui.vertical_centered(|ui| link_dot(ui, &app.link, theme));
                ui.label(egui::RichText::new("RustTavern").strong());
                ui.separator();
                match app.character() {
                    Some(character) => {
                        ui.label(
                            egui::RichText::new(&character.name)
                                .strong()
                                .size(theme.body * 1.1)
                                .color(theme.accent),
                        );
                        if let Some(file) = &app.chat_file {
                            ui.label(
                                egui::RichText::new(file.trim_end_matches(".jsonl"))
                                    .small()
                                    .color(theme.muted),
                            );
                        }
                    }
                    None => {
                        ui.label(egui::RichText::new("未选择角色").color(theme.muted));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button("连接")
                        .on_hover_text("服务器地址与登录")
                        .clicked()
                    {
                        app.open_modal(Modal::Connection);
                    }
                    if ui.button("设置").clicked() {
                        app.open_modal(Modal::Settings);
                    }
                    ui.separator();
                    operation_menu(app, ui, theme);
                    preset_menu(app, ui, theme);
                    model_pill(app, ui, theme);
                    if ui
                        .add(egui::Button::new("＋").corner_radius(14.0))
                        .on_hover_text("新聊天")
                        .clicked()
                    {
                        app.new_chat();
                    }
                });
            });
        });
}

fn link_dot(ui: &mut egui::Ui, link: &Link, theme: &Theme) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    let color = match link {
        Link::Online => theme.ok,
        Link::Checking => theme.muted,
        Link::Offline(_) => theme.error,
    };
    ui.painter().circle_filled(rect.center(), 4.5, color);
    let text = match link {
        Link::Online => "已连接".to_string(),
        Link::Checking => "连接中…".to_string(),
        Link::Offline(error) => format!("未连接：{error}"),
    };
    response.on_hover_text(text);
}

fn model_pill(app: &App, ui: &mut egui::Ui, theme: &Theme) {
    let label = app
        .model()
        .map_or("未设置模型".to_string(), ToString::to_string);
    pill(ui, theme, &format!("◈ {label}"), true)
        .on_hover_text("sillytavern.oai_settings.custom_model，在「设置」里修改");
}

fn preset_menu(app: &mut App, ui: &mut egui::Ui, theme: &Theme) {
    let current = app.preset().unwrap_or("预设").to_string();
    let presets = app.presets.clone();
    let mut pick = None;
    egui::menu::menu_custom_button(
        ui,
        egui::Button::new(
            egui::RichText::new(format!("{} ▾", current))
                .size(theme.small)
                .color(theme.accent),
        )
        .fill(theme.accent_soft)
        .stroke(egui::Stroke::NONE)
        .corner_radius(14.0),
        |ui| {
            ui.set_max_width(260.0);
            if presets.is_empty() {
                ui.label(egui::RichText::new("没有 chat_completion 预设").color(theme.muted));
            }
            for preset in &presets {
                let selected = Some(preset.as_str()) == app.preset();
                let response = ui.add(egui::SelectableLabel::new(selected, preset));
                if response.clicked() {
                    pick = Some(preset.clone());
                    ui.close_menu();
                }
            }
        },
    )
    .response
    .on_hover_text("聊天补全预设（PATCH /api/v1/settings）");
    if let Some(preset) = pick {
        app.choose_preset(&preset);
    }
}

fn operation_menu(app: &mut App, ui: &mut egui::Ui, theme: &Theme) {
    let mut pick = None;
    egui::menu::menu_custom_button(
        ui,
        egui::Button::new(egui::RichText::new(operation_label(app.operation)).size(theme.small)),
        |ui| {
            ui.set_max_width(200.0);
            for (id, label) in crate::model::OPERATIONS {
                let response = ui.add(egui::SelectableLabel::new(app.operation == id, label));
                if response.clicked() {
                    pick = Some(id);
                    ui.close_menu();
                }
            }
        },
    )
    .response
    .on_hover_text("下一次生成做什么");
    if let Some(id) = pick {
        app.operation = id;
    }
}
