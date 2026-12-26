//! Two modals: the server connection, and the settings document (with the
//! local server launcher).

use egui::{Context, RichText};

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
    let mut start_server = false;
    let mut launch_server: Option<bool> = None;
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
                    .on_hover_text("POST /api/v1/connections/quick-switch 的 show_thoughts")
                    .changed()
                {
                    thoughts = Some(shown);
                }
                ui.separator();
                ui.label("本地服务");
                let located = crate::server_launcher::binary();
                if app.server.is_some() {
                    ui.colored_label(
                        theme.ok,
                        "rusttavern 已由本客户端启动，退出客户端时一并关闭。",
                    );
                } else {
                    ui.label(
                        RichText::new(match &located {
                            Some(path) => format!("已找到：{}", path.display()),
                            None => format!(
                                "未找到 {}：把它放在 rusttavern-desktop 的旁边，或加入 PATH。",
                                crate::server_launcher::BINARY
                            ),
                        })
                        .small()
                        .color(if located.is_some() { theme.muted } else { theme.error }),
                    );
                    if ui
                        .add_enabled(
                            located.is_some(),
                            egui::Button::new("本地启动 rusttavern 服务"),
                        )
                        .on_hover_text("以 --no-open-browser 和「连接」里的端口启动，然后等待它就绪")
                        .clicked()
                    {
                        start_server = true;
                    }
                }
                let mut launch = app.connection.launch_server;
                if ui
                    .checkbox(&mut launch, "随客户端一起启动本地服务")
                    .on_hover_text("写入连接配置；找不到 rusttavern 时照常连接已有服务器")
                    .changed()
                {
                    launch_server = Some(launch);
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
    if start_server {
        app.start_server();
    }
    if let Some(launch) = launch_server {
        app.connection.launch_server = launch;
        if let Err(message) = crate::config::save(&app.connection) {
            app.notify(message, true);
        }
    }
}
