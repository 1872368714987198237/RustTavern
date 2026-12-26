//! Bottom capsule: Enter sends (Shift+Enter is a newline), `/` runs a slash
//! command, the button turns into Stop while a reply streams.

use egui::{Context, Key, Margin, vec2};

use crate::model::{App, operation_label};
use crate::theme::Theme;

pub fn draw(app: &mut App, ctx: &Context, theme: &Theme) {
    egui::TopBottomPanel::bottom("composer")
        .frame(
            egui::Frame::default()
                .fill(theme.bg)
                .inner_margin(Margin::symmetric(16, 10)),
        )
        .show(ctx, |ui| {
            if let Some((message, error)) = app.notice.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(if error { theme.error } else { theme.accent }, message);
                    if ui.small_button("×").clicked() {
                        app.notice = None;
                    }
                });
            }
            let live = app.live.is_some();
            let mut send = false;
            let mut stop = false;
            ui.horizontal(|ui| {
                ui.set_max_width(ui.available_width());
                if live {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("■ 停止").color(theme.error))
                                .corner_radius(18.0),
                        )
                        .on_hover_text("POST /api/v1/generation/abort")
                        .clicked()
                    {
                        stop = true;
                    }
                } else {
                    let label = match operation_label(app.operation) {
                        "发送" => "发送 ➤".to_string(),
                        other => format!("▶ {other}"),
                    };
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new(label).color(theme.bg))
                                .fill(theme.accent)
                                .stroke(egui::Stroke::NONE)
                                .corner_radius(18.0),
                        )
                        .on_hover_text("Enter 发送，Shift+Enter 换行；输入 / 调用斜杠命令")
                        .clicked()
                    {
                        send = true;
                    }
                }
                let response = egui::Frame::default()
                    .fill(theme.panel)
                    .stroke(egui::Stroke::new(1.0_f32, theme.border))
                    .corner_radius(20.0)
                    .inner_margin(Margin::symmetric(14, 6))
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut app.composer)
                                .desired_width(f32::INFINITY)
                                .desired_rows(1)
                                .frame(false)
                                .margin(vec2(2.0, 6.0))
                                .hint_text("说点什么…  （/ 触发斜杠命令）"),
                        )
                    })
                    .inner;
                // The editor took the Enter as a newline; `submit` trims it.
                if response.has_focus()
                    && ctx.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift)
                {
                    send = true;
                }
            });
            if send {
                app.submit();
            }
            if stop {
                app.abort();
            }
        });
}
