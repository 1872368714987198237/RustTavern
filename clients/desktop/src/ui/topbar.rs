//! Top bar: connection state, who is being talked to, and the pills that
//! switch connection profile / model / reasoning effort / thoughts, pick the
//! preset and the chat operation, and open the interactive panel.

use egui::Context;

use crate::model::{App, Choice, EFFORTS, Link, Modal, models, operation_label};
use crate::theme::Theme;

use super::caption;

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
                    if ui
                        .add(egui::SelectableLabel::new(app.panel, "互动"))
                        .on_hover_text("骰子盘与实时状态")
                        .clicked()
                    {
                        app.toggle_panel();
                    }
                    operation_menu(app, ui, theme);
                    preset_menu(app, ui, theme);
                    connection_menu(app, ui, theme);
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

/// The profile and model pill: `name · model (effort)`.
fn pill_label(profile: Option<&str>, model: &str, effort: Option<&str>) -> String {
    let mut label = String::new();
    if let Some(profile) = profile.filter(|profile| !profile.is_empty()) {
        label.push_str(profile);
        label.push_str(" · ");
    }
    label.push_str(if model.is_empty() {
        "未设置模型"
    } else {
        model
    });
    if let Some(effort) = effort.filter(|effort| !effort.is_empty()) {
        label.push_str(&format!(" ({effort})"));
    }
    label
}

/// One popup for connection profile, model, reasoning effort and thoughts;
/// every pick is one `POST /api/v1/connections/quick-switch`.
fn connection_menu(app: &mut App, ui: &mut egui::Ui, theme: &Theme) {
    let active = app.active();
    let profile = app
        .connections
        .as_ref()
        .and_then(|connections| connections.active_profile())
        .map(|profile| profile.name.clone());
    let effort = active.reasoning_effort.clone().unwrap_or_default();
    let mut pick = None;
    egui::menu::menu_custom_button(
        ui,
        pill_button(
            theme,
            &pill_label(profile.as_deref(), &active.model, Some(&effort)),
            true,
        ),
        |ui| {
            ui.set_min_width(250.0);
            caption(ui, theme, "连接档案");
            match &app.connections {
                Some(connections) if !connections.profiles.is_empty() => {
                    for profile in &connections.profiles {
                        let current =
                            connections.active_profile_id.as_deref() == Some(profile.id.as_str());
                        if ui
                            .add(egui::SelectableLabel::new(current, &profile.name))
                            .on_hover_text(format!(
                                "{} · {}",
                                profile.format,
                                profile.reasoning_effort.as_deref().unwrap_or("auto")
                            ))
                            .clicked()
                        {
                            pick = Some(Choice::Profile(profile.id.clone()));
                            ui.close_menu();
                        }
                    }
                }
                _ => {
                    ui.label(
                        egui::RichText::new("没有连接档案")
                            .small()
                            .color(theme.muted),
                    );
                }
            }
            ui.separator();
            caption(ui, theme, "模型");
            for model in models(app.connections.as_ref()) {
                let current = model == active.model;
                if ui
                    .add(egui::SelectableLabel::new(current, model))
                    .on_hover_text("模型列表来自所选档案的 models_cache")
                    .clicked()
                {
                    pick = Some(Choice::Model(model.to_string()));
                    ui.close_menu();
                }
            }
            ui.separator();
            caption(ui, theme, "推理强度");
            for candidate in EFFORTS {
                let current = candidate == effort;
                let label = if candidate.is_empty() {
                    "自动"
                } else {
                    candidate
                };
                if ui.add(egui::SelectableLabel::new(current, label)).clicked() {
                    pick = Some(Choice::Effort(candidate));
                    ui.close_menu();
                }
            }
            ui.separator();
            let shown = app.show_thoughts().unwrap_or(false);
            if ui
                .add(egui::SelectableLabel::new(
                    shown,
                    if shown {
                        "显示思考过程：开"
                    } else {
                        "显示思考过程：关"
                    },
                ))
                .on_hover_text("show_thoughts")
                .clicked()
            {
                pick = Some(Choice::Thoughts(!shown));
                ui.close_menu();
            }
        },
    )
    .response
    .on_hover_text(
        "切换连接档案 / 模型 / 推理强度 / 思考过程（POST /api/v1/connections/quick-switch）",
    );
    if let Some(choice) = pick {
        app.choose(choice);
    }
}

fn pill_button(theme: &Theme, text: &str, accent: bool) -> egui::Button<'static> {
    let (fill, color) = if accent {
        (theme.accent_soft, theme.accent)
    } else {
        (theme.hover, theme.text)
    };
    egui::Button::new(egui::RichText::new(text).size(theme.small).color(color))
        .fill(fill)
        .stroke(egui::Stroke::NONE)
        .corner_radius(14.0)
}

fn preset_menu(app: &mut App, ui: &mut egui::Ui, theme: &Theme) {
    let current = app.preset().unwrap_or("预设").to_string();
    let presets = app.presets.clone();
    let mut pick = None;
    egui::menu::menu_custom_button(
        ui,
        pill_button(theme, &format!("{} ▾", current), false),
        |ui| {
            ui.set_min_width(220.0);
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
    .on_hover_text("聊天补全预设");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pill_names_the_profile_the_model_and_the_effort_when_set() {
        assert_eq!(
            pill_label(Some("Claude"), "glm-5", Some("high")),
            "Claude · glm-5 (high)"
        );
        assert_eq!(pill_label(None, "m", Some("")), "m");
        assert_eq!(pill_label(Some(""), "", None), "未设置模型");
    }
}
