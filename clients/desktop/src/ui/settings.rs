//! Two modals: the server connection, and the settings document.

use egui::Context;

use crate::model::{App, Link, Modal};
use crate::theme::Theme;

pub fn draw(app: &mut App, ctx: &Context, theme: &Theme) {
    if app.modal == Modal::None {
        return;
    }
    let mut open = true;
    let title = match app.modal {
        Modal::Connection => "连接 RustTavern 服务器",
        Modal::Settings => "设置",
        Modal::None => return,
    };
    let mut save = false;
    let mut apply = false;
    let mut thoughts: Option<bool> = None;
    egui::Window::new(title)
        .open(&mut open)
        .collapsible(false)
        .default_width(600.0)
        .resizable(true)
        .show(ctx, |ui| match app.modal {
            Modal::Connection => {
                ui.label(
                    egui::RichText::new(
                        "rusttavern 的地址。本机默认 http://127.0.0.1:8000；手机客户端填电脑的局域网 IP。",
                    )
                    .small()
                    .color(theme.muted),
                );
                ui.add_space(6.0);
                ui.label("服务器地址");
                ui.text_edit_singleline(&mut app.draft.base_url);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label("用户名（authMode: basic 时）");
                        ui.text_edit_singleline(&mut app.draft.username);
                    });
                    ui.vertical(|ui| {
                        ui.label("密码");
                        ui.add(egui::TextEdit::singleline(&mut app.draft.password).password(true));
                    });
                });
                ui.add_space(6.0);
                let (color, text) = match &app.link {
                    Link::Online => (theme.ok, "已连接".to_string()),
                    Link::Checking => (theme.muted, "连接中…".to_string()),
                    Link::Offline(error) => (theme.error, format!("未连接：{error}")),
                };
                ui.colored_label(color, text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button("保存并连接").clicked() {
                        save = true;
                    }
                });
            }
            Modal::Settings => {
                ui.horizontal(|ui| {
                    ui.label("模型");
                    ui.monospace(app.model().unwrap_or("未设置"));
                    ui.separator();
                    ui.label("预设");
                    ui.monospace(app.preset().unwrap_or("未设置"));
                });
                let mut shown = app.show_thoughts().unwrap_or(false);
                if ui
                    .checkbox(&mut shown, "收集并显示思考过程（show_thoughts）")
                    .changed()
                {
                    thoughts = Some(!shown);
                }
                ui.separator();
                ui.label("设置文档 · JSON 合并补丁");
                ui.label(
                    egui::RichText::new("PATCH /api/v1/settings：对 sillytavern 设置做 merge patch")
                        .small()
                        .color(theme.muted),
                );
                ui.add(
                    egui::TextEdit::multiline(&mut app.settings_patch)
                        .code_editor()
                        .desired_rows(10)
                        .desired_width(f32::INFINITY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button("应用 PATCH").clicked() {
                        apply = true;
                    }
                });
            }
            Modal::None => {}
        });
    if !open {
        app.modal = Modal::None;
    }
    if save {
        let draft = app.draft.clone();
        app.apply_connection(draft);
    }
    if apply {
        app.apply_patch();
    }
    if let Some(value) = thoughts {
        app.set_show_thoughts(value);
    }
}
