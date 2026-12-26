//! Right-hand prompt & payload inspector: five tabs over
//! `POST /api/v1/prompt/assemble` — 时间线 / 预设条目 / 世界书 / 宏与正则 / 原始载荷.

use gpui_kit::component::{ActiveTheme as _, Sizable, button::*, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, Hsla, div, px};

use super::AppView;
use crate::model::PromptTab;
use crate::theme::{Palette, palette};

fn line(text: String, size: f32, color: Hsla) -> AnyElement {
    div()
        .w_full()
        .min_w_0()
        .text_size(px(size))
        .text_color(color)
        .child(text)
        .into_any_element()
}

fn preview_card(title: String, meta: String, lines: Vec<String>, p: &Palette) -> AnyElement {
    let mut card = v_flex()
        .w_full()
        .gap_1()
        .p_2()
        .rounded(px(8.))
        .bg(p.bg)
        .border_1()
        .border_color(p.border)
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .child(line(title, 12.0, p.text))
                .child(line(meta, 10.5, p.muted)),
        );
    for text in lines {
        card = card.child(line(text, 11.0, p.muted));
    }
    card.into_any_element()
}

pub fn render(view: &mut AppView, cx: &mut Context<AppView>) -> impl gpui_kit::IntoElement {
    let p = *palette();
    let panel_bg = cx.theme().sidebar;
    let border = cx.theme().border;
    let muted = cx.theme().muted_foreground;

    let mut children: Vec<AnyElement> = Vec::new();

    children.push(
        h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("提示词检查器"),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        Button::new("refresh-prompt")
                            .ghost()
                            .xsmall()
                            .label("刷新")
                            .tooltip("POST /api/v1/prompt/assemble")
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.app.refresh_prompt();
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("close-prompt")
                            .ghost()
                            .xsmall()
                            .label("×")
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.app.prompt_panel = false;
                                cx.notify();
                            })),
                    ),
            )
            .into_any_element(),
    );

    let tabs: Vec<_> = PromptTab::ALL
        .iter()
        .enumerate()
        .map(|(index, tab)| {
            let tab = *tab;
            let button = Button::new(format!("prompt-tab-{index}"))
                .small()
                .label(tab.label())
                .tooltip("切换提示词检查器标签页");
            let button = if view.app.prompt_tab == tab {
                button.primary()
            } else {
                button.ghost()
            };
            button.on_click(cx.listener(move |view, _, _, cx| {
                view.app.set_prompt_tab(tab);
                cx.notify();
            }))
        })
        .collect();
    children.push(
        h_flex()
            .w_full()
            .flex_wrap()
            .gap_1()
            .children(tabs)
            .into_any_element(),
    );

    let Some(prompt) = view.app.prompt.clone() else {
        children.push(line(
            "打开聊天后点「刷新」组装提示词（POST /api/v1/prompt/assemble）".to_string(),
            12.0,
            muted,
        ));
        return panel(panel_bg, border, children);
    };

    children.push(line(
        format!(
            "总 token：{} / 上下文 {} · {} 条消息",
            prompt.total_tokens,
            prompt.max_context,
            prompt.messages.len()
        ),
        11.5,
        muted,
    ));

    match view.app.prompt_tab {
        PromptTab::Timeline => {
            for (index, message) in prompt.messages.iter().enumerate() {
                let name = message
                    .name
                    .as_deref()
                    .filter(|name| !name.is_empty())
                    .map_or(String::new(), |name| format!(" · {name}"));
                children.push(preview_card(
                    format!("#{} {}{name}", index + 1, message.role),
                    format!("{} 字", message.content.chars().count()),
                    vec![message.content.clone()],
                    &p,
                ));
            }
            if prompt.messages.is_empty() {
                children.push(line("时间线为空".to_string(), 12.0, muted));
            }
        }
        PromptTab::Preset => {
            for entry in &prompt.preset_entries {
                let state = if !entry.enabled {
                    "已禁用".to_string()
                } else if entry.activated {
                    "已激活".to_string()
                } else {
                    entry
                        .skip_reason
                        .clone()
                        .unwrap_or_else(|| "未激活".to_string())
                };
                let mut lines = vec![format!(
                    "role {} · pos {} depth {} · {} tok",
                    entry.role, entry.injection_position, entry.injection_depth, entry.token_count
                )];
                if !entry.content_preview.is_empty() {
                    lines.push(entry.content_preview.clone());
                }
                children.push(preview_card(
                    format!("{} ({})", entry.name, entry.identifier),
                    state,
                    lines,
                    &p,
                ));
            }
            if prompt.preset_entries.is_empty() {
                children.push(line("没有预设条目".to_string(), 12.0, muted));
            }
        }
        PromptTab::WorldInfo => {
            for entry in &prompt.world_info_entries {
                let state = if entry.activated {
                    "已激活".to_string()
                } else {
                    entry
                        .skip_reason
                        .clone()
                        .unwrap_or_else(|| "未激活".to_string())
                };
                let mut lines = vec![format!(
                    "keys: {} · pos {} depth {} · {} tok",
                    entry.keys.join(", "),
                    entry.position,
                    entry.depth,
                    entry.token_count
                )];
                if !entry.content_preview.is_empty() {
                    lines.push(entry.content_preview.clone());
                }
                let title = if entry.comment.is_empty() {
                    format!("uid {}", entry.uid)
                } else {
                    format!("{} (uid {})", entry.comment, entry.uid)
                };
                children.push(preview_card(title, state, lines, &p));
            }
            if prompt.world_info_entries.is_empty() {
                children.push(line("没有世界书条目".to_string(), 12.0, muted));
            }
        }
        PromptTab::MacroRegex => {
            children.push(line(
                format!(
                    "宏展开 {} 处 · 正则命中 {} 条",
                    prompt.macro_effects.len(),
                    prompt.regex_effects.len()
                ),
                11.0,
                muted,
            ));
            for effect in &prompt.macro_effects {
                children.push(preview_card(
                    format!("{{{}}} → {}", effect.macro_name, effect.resolved),
                    if effect.changed {
                        "已改变".to_string()
                    } else {
                        "未改变".to_string()
                    },
                    vec![effect.raw.clone()],
                    &p,
                ));
            }
            for effect in &prompt.regex_effects {
                children.push(preview_card(
                    format!("{} · {}", effect.script_name, effect.placement),
                    if effect.matched {
                        "命中".to_string()
                    } else {
                        "未命中".to_string()
                    },
                    vec![
                        format!("前：{}", effect.before_preview),
                        format!("后：{}", effect.after_preview),
                    ],
                    &p,
                ));
            }
            if prompt.macro_effects.is_empty() && prompt.regex_effects.is_empty() {
                children.push(line("没有宏或正则效果".to_string(), 12.0, muted));
            }
        }
        PromptTab::Raw => {
            let raw = serde_json::to_string_pretty(&prompt.wire_payload_preview)
                .unwrap_or_else(|_| prompt.wire_payload_preview.to_string());
            children.push(
                div()
                    .w_full()
                    .min_w_0()
                    .p_2()
                    .rounded(px(8.))
                    .bg(p.code_bg)
                    .border_1()
                    .border_color(p.border)
                    .text_size(px(11.))
                    .font_family("monospace")
                    .text_color(p.code_text)
                    .child(raw)
                    .into_any_element(),
            );
        }
    }

    panel(panel_bg, border, children)
}

fn panel(bg: Hsla, border: Hsla, children: Vec<AnyElement>) -> impl gpui_kit::IntoElement {
    div()
        .id("prompt-panel")
        .w(px(400.))
        .h_full()
        .flex_none()
        .bg(bg)
        .border_l_1()
        .border_color(border)
        .overflow_y_scroll()
        .child(v_flex().w_full().p_3().gap_2().children(children))
}
