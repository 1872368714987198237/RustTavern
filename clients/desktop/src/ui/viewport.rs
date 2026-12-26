//! The message list: only the bubbles in view are laid out. Tool calls are
//! drawn as collapsible cards above the reply, live from the stream or
//! stored in `extra.tool_runs`.

use egui::{Align, Layout, Margin, RichText, Stroke, Ui};

use crate::api::{DiceResult, Message, ToolRun};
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
        extra.map_or(&[][..], |extra| extra.tool_runs.as_slice()),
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
        (!live.reasoning.is_empty()).then_some(live.reasoning.as_str()),
        &live.runs,
        usize::MAX,
        true,
        &live.text,
    );
}

/// The arguments as the model sent them, indented when they are JSON.
fn pretty(arguments: &str) -> String {
    serde_json::from_str::<serde_json::Value>(arguments)
        .ok()
        .and_then(|value| serde_json::to_string_pretty(&value).ok())
        .unwrap_or_else(|| arguments.to_string())
}

/// (title mark, colour) of a run's state.
fn status(run: &ToolRun, theme: &Theme) -> (&'static str, egui::Color32) {
    match run.ok {
        Some(true) => ("成功", theme.ok),
        Some(false) => ("失败", theme.error),
        None => ("运行中", theme.muted),
    }
}

/// One collapsible card per tool call. A dice result (`card_kind: "dice"`)
/// is laid out as dice chips; anything else shows its arguments and output.
fn tool_cards(ui: &mut Ui, theme: &Theme, runs: &[ToolRun], id: usize) {
    for (n, run) in runs.iter().enumerate() {
        let dice = (run.card_kind.as_deref() == Some("dice"))
            .then(|| serde_json::from_value::<DiceResult>(run.data.clone()).ok())
            .flatten();
        let (mark, color) = status(run, theme);
        let title = RichText::new(format!(
            "{} {} · {mark}",
            if dice.is_some() { "骰" } else { "工具" },
            run.name
        ))
        .size(theme.small)
        .color(color);
        egui::CollapsingHeader::new(title)
            .id_salt(("tool", id, n))
            // A running call and a dice result are what the reader wants now.
            .default_open(run.ok.is_none() || dice.is_some())
            .show_unindented(ui, |ui| {
                if let Some(result) = &dice {
                    super::interactive::dice_chips(ui, theme, result);
                    ui.label(RichText::new(&result.summary).small().color(theme.muted));
                }
                if !run.arguments.is_empty() {
                    ui.add(
                        egui::Label::new(RichText::new(pretty(&run.arguments)).small().monospace())
                            .wrap(),
                    );
                }
                if !run.content.is_empty() && dice.is_none() {
                    ui.add(
                        egui::Label::new(RichText::new(&run.content).small().color(theme.muted))
                            .wrap(),
                    );
                }
            });
        ui.add_space(2.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn bubble(
    ui: &mut Ui,
    theme: &Theme,
    name: &str,
    is_user: bool,
    meta: &str,
    reasoning: Option<&str>,
    runs: &[ToolRun],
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
            ui, theme, name, is_user, meta, reasoning, runs, id, streaming, text,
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
    runs: &[ToolRun],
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
                        RichText::new(name)
                            .size(theme.small)
                            .strong()
                            .color(if is_user { theme.text } else { theme.accent }),
                    );
                    if !meta.is_empty() {
                        ui.label(RichText::new(meta).size(theme.small).color(theme.muted));
                    }
                });
                if let Some(reasoning) = reasoning.filter(|reasoning| !reasoning.trim().is_empty())
                {
                    egui::CollapsingHeader::new(
                        RichText::new("思考过程")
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
                if !runs.is_empty() {
                    tool_cards(ui, theme, runs, id);
                }
                markdown::draw(ui, text, theme);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if streaming {
                        ui.label(
                            RichText::new(format!("{} 字 · 生成中", text.chars().count()))
                                .size(theme.small)
                                .color(theme.muted),
                        );
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("复制").size(theme.small)).frame(false),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_running_successful_or_failed() {
        let theme = crate::theme::get();
        let run = ToolRun::default();
        assert_eq!(status(&run, theme), ("运行中", theme.muted));
        assert_eq!(
            status(
                &ToolRun {
                    ok: Some(true),
                    ..run.clone()
                },
                theme
            ),
            ("成功", theme.ok)
        );
        assert_eq!(
            status(
                &ToolRun {
                    ok: Some(false),
                    ..run
                },
                theme
            ),
            ("失败", theme.error)
        );
    }

    #[test]
    fn json_arguments_are_indented_and_other_text_is_kept() {
        assert_eq!(
            pretty(r#"{"dc":15,"formula":"1d20"}"#),
            "{\n  \"dc\": 15,\n  \"formula\": \"1d20\"\n}"
        );
        assert_eq!(pretty(""), "");
        assert_eq!(pretty("not json"), "not json");
    }
}
