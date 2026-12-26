//! Bottom capsule: Enter sends (Shift+Enter is a newline), `/` runs a slash
//! command, the button turns into Stop while a reply streams. Above it, the
//! widget-event bar: the chat's pending events, the reaction mode and the
//! tools switch.

use egui::{Context, Key, Margin, RichText, vec2};

use crate::api::{InteractiveState, ReactionMode};
use crate::model::{App, operation_label};
use crate::theme::Theme;

/// The pending events' one-line summaries, blank ones left out.
fn summaries(state: Option<&InteractiveState>) -> Vec<String> {
    state
        .into_iter()
        .flat_map(|state| state.pending())
        .map(|event| event.summary.trim().to_string())
        .filter(|summary| !summary.is_empty())
        .collect()
}

/// First `chars` characters with `…` when cut.
fn ellipsis(text: &str, chars: usize) -> String {
    if text.chars().count() <= chars {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(chars).collect::<String>())
    }
}

/// Pending widget events of the chat, with 「让 TA 回应」 and 「清空」; then
/// the reaction mode and the tools switch, whatever is pending.
fn bar(app: &mut App, ui: &mut egui::Ui, theme: &Theme) {
    let pending = summaries(app.interactive.as_ref());
    if !pending.is_empty() {
        let (mut react, mut clear) = (false, false);
        egui::Frame::default()
            .fill(theme.accent_soft)
            .corner_radius(14.0)
            .inner_margin(Margin::symmetric(12, 5))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("互动事件 ×{}", pending.len()))
                            .small()
                            .color(theme.accent),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(ellipsis(&pending.join("；"), 48))
                                .small()
                                .color(theme.text),
                        )
                        .truncate(),
                    )
                    .on_hover_text(pending.join("\n"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("清空")
                            .on_hover_text("POST /api/v1/interactive/events/consume")
                            .clicked()
                        {
                            clear = true;
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("让 TA 回应").small())
                                    .fill(theme.accent)
                                    .corner_radius(12.0),
                            )
                            .on_hover_text("把这些事件告诉模型，请它回应")
                            .clicked()
                        {
                            react = true;
                        }
                    });
                });
            });
        if clear {
            app.consume();
        }
        if react {
            app.react();
        }
    }
    let mode = app
        .interactive
        .as_ref()
        .map_or(ReactionMode::default(), |state| state.reaction_mode);
    let mut pick = None;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.checkbox(&mut app.enable_tools, "工具环").on_hover_text(
            "POST /api/v1/generation/start 的 enable_tools：允许模型掷骰、读写互动状态",
        );
        egui::menu::menu_custom_button(
            ui,
            egui::Button::new(RichText::new(format!("反应：{}", mode.label())).small()),
            |ui| {
                ui.set_min_width(160.0);
                for candidate in [
                    ReactionMode::Queue,
                    ReactionMode::Auto,
                    ReactionMode::Silent,
                ] {
                    if ui
                        .add(egui::SelectableLabel::new(
                            candidate == mode,
                            candidate.label(),
                        ))
                        .clicked()
                    {
                        pick = Some(candidate);
                        ui.close_menu();
                    }
                }
            },
        )
        .response
        .on_hover_text("PATCH /api/v1/interactive/state 的 reaction_mode");
    });
    if let Some(mode) = pick {
        app.set_reaction_mode(mode);
    }
}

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
            bar(app, ui, theme);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_event_lists_are_cut_after_whole_characters() {
        assert_eq!(ellipsis("短", 48), "短");
        let long = "骰".repeat(60);
        assert_eq!(ellipsis(&long, 48), format!("{}…", "骰".repeat(48)));
    }

    /// A chat with two pending, one consumed and one blank event.
    fn state() -> InteractiveState {
        serde_json::from_value(serde_json::json!({
            "version": 1,
            "widget_events": [
                { "id": "e1", "event": "dice_rolled", "summary": " 18 ", "consumed": false },
                { "id": "e2", "event": "dice_rolled", "summary": "4", "consumed": true },
                { "id": "e3", "event": "dice_rolled", "summary": "  ", "consumed": false },
                { "id": "e4", "event": "dice_rolled", "summary": "4", "consumed": false }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn the_bar_lists_the_pending_events_trimmed_and_skips_the_rest() {
        let state = state();
        assert_eq!(summaries(Some(&state)), ["18", "4"]);
        assert!(summaries(None).is_empty());
    }
}
