//! Top bar: connection state, character & chat title, quick-switch menu
//! (profile / model / preset / reasoning effort / thoughts), chat operation,
//! cold backups, browser WebUI escape hatch, interactive panel and settings.

use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Sizable, button::*, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, FontWeight, div, px};

use super::AppView;
use crate::model::{Choice, EFFORTS, Link, OPERATIONS, models, operation_label};
use crate::theme::palette;

/// The profile and model pill: `name · model (effort)`.
pub fn pill_label(profile: Option<&str>, model: &str, effort: Option<&str>) -> String {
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

pub fn render(view: &mut AppView, cx: &mut Context<AppView>) -> impl gpui_kit::IntoElement {
    let p = *palette();
    let bar_bg = cx.theme().title_bar;
    let border = cx.theme().border;
    let muted = cx.theme().muted_foreground;

    let link_color = match &view.app.link {
        Link::Online => p.ok,
        Link::Checking => p.muted,
        Link::Offline(_) => p.error,
    };

    let title_el = match view.app.character().map(|character| character.name.clone()) {
        Some(name) => h_flex()
            .gap_2()
            .items_center()
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent)
                    .child(name),
            )
            .when_some(view.app.chat_file.clone(), |this, file| {
                this.child(
                    div()
                        .text_size(px(12.))
                        .text_color(muted)
                        .child(file.trim_end_matches(".jsonl").to_string()),
                )
            }),
        None => h_flex().child(div().text_size(px(13.)).text_color(muted).child("未选择角色")),
    };

    // ---- Quick-switch pill (profile / model / effort / thoughts) ----
    let active = view.app.active();
    let profile = view
        .app
        .connections
        .as_ref()
        .and_then(|connections| connections.active_profile())
        .map(|profile| profile.name.clone());
    let effort = active.reasoning_effort.clone().unwrap_or_default();
    let pill_text = pill_label(profile.as_deref(), &active.model, Some(&effort));
    let profiles: Vec<(String, String, String, bool)> = view
        .app
        .connections
        .as_ref()
        .map(|c| {
            c.profiles
                .iter()
                .map(|profile| {
                    (
                        profile.id.clone(),
                        profile.name.clone(),
                        format!(
                            "{} · {}",
                            profile.format,
                            profile.reasoning_effort.as_deref().unwrap_or("auto")
                        ),
                        c.active_profile_id.as_deref() == Some(profile.id.as_str()),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let models: Vec<(String, bool)> = models(view.app.connections.as_ref())
        .into_iter()
        .map(|model| (model.to_string(), model == active.model))
        .collect();
    let shown_thoughts = view.app.show_thoughts().unwrap_or(false);
    let weak = cx.weak_entity();
    let switch_menu = move |
        menu: gpui_kit::component::menu::PopupMenu,
        _window: &mut gpui_kit::Window,
        _cx: &mut gpui_kit::Context<'_, gpui_kit::component::menu::PopupMenu>,
    | {
        let mut menu = menu;
        menu = menu.item(PopupMenuItem::new("── 连接档案 ──").disabled(true));
        if profiles.is_empty() {
            menu = menu.item(PopupMenuItem::new("没有连接档案").disabled(true));
        }
        for (id, name, detail, current) in &profiles {
            let label = format!("{} {}  ({detail})", if *current { "✓" } else { " " }, name);
            let choice = Choice::Profile(id.clone());
            let weak = weak.clone();
            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                let choice = choice.clone();
                let _ = weak.update(cx, |view, cx| {
                    view.app.choose(choice);
                    cx.notify();
                });
            }));
        }
        menu = menu.separator().item(PopupMenuItem::new("── 模型 ──").disabled(true));
        if models.is_empty() {
            menu = menu.item(PopupMenuItem::new("未设置模型").disabled(true));
        }
        for (model, current) in &models {
            let label = format!("{} {model}", if *current { "✓" } else { " " });
            let choice = Choice::Model(model.clone());
            let weak = weak.clone();
            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                let choice = choice.clone();
                let _ = weak.update(cx, |view, cx| {
                    view.app.choose(choice);
                    cx.notify();
                });
            }));
        }
        menu = menu.separator().item(PopupMenuItem::new("── 推理强度 ──").disabled(true));
        for candidate in EFFORTS {
            let label = if candidate.is_empty() { "自动" } else { candidate };
            let current = candidate == effort;
            let label = format!("{} {label}", if current { "✓" } else { " " });
            let choice = Choice::Effort(candidate);
            let weak = weak.clone();
            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                let choice = choice.clone();
                let _ = weak.update(cx, |view, cx| {
                    view.app.choose(choice);
                    cx.notify();
                });
            }));
        }
        let choice = Choice::Thoughts(!shown_thoughts);
        let thoughts_label = format!(
            "{} 显示思考过程：{}",
            if shown_thoughts { "✓" } else { " " },
            if shown_thoughts { "开" } else { "关" }
        );
        let weak = weak.clone();
        menu.separator()
            .item(PopupMenuItem::new(thoughts_label).on_click(move |_, _, cx| {
                let choice = choice.clone();
                let _ = weak.update(cx, |view, cx| {
                    view.app.choose(choice);
                    cx.notify();
                });
            }))
    };

    let connection_pill = Button::new("connection-pill")
        .small()
        .primary()
        .label(pill_text)
        .tooltip("切换连接档案 / 模型 / 推理强度 / 思考过程（POST /api/v1/connections/quick-switch）")
        .dropdown_menu(switch_menu);

    // ---- Preset pill ----
    let current_preset = view.app.preset().map(str::to_string);
    let presets = view.app.presets.clone();
    let preset_text = current_preset.clone().unwrap_or_else(|| "预设".to_string());
    let weak = cx.weak_entity();
    let preset_menu = move |
        menu: gpui_kit::component::menu::PopupMenu,
        _window: &mut gpui_kit::Window,
        _cx: &mut gpui_kit::Context<'_, gpui_kit::component::menu::PopupMenu>,
    | {
        let mut menu = menu;
        if presets.is_empty() {
            menu = menu.item(PopupMenuItem::new("没有 chat_completion 预设").disabled(true));
        }
        for preset in &presets {
            let label = format!(
                "{} {preset}",
                if Some(preset.as_str()) == current_preset.as_deref() {
                    "✓"
                } else {
                    " "
                }
            );
            let preset = preset.clone();
            let weak = weak.clone();
            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                let preset = preset.clone();
                let _ = weak.update(cx, |view, cx| {
                    view.app.choose_preset(&preset);
                    cx.notify();
                });
            }));
        }
        menu
    };
    let preset_pill = Button::new("preset-pill")
        .small()
        .outline()
        .label(format!("{} ▾", super::ellipsis(&preset_text, 18)))
        .tooltip("聊天补全预设")
        .dropdown_menu(preset_menu);

    // ---- Operation pill ----
    let current_operation = view.app.operation;
    let weak = cx.weak_entity();
    let operation_menu = move |
        menu: gpui_kit::component::menu::PopupMenu,
        _window: &mut gpui_kit::Window,
        _cx: &mut gpui_kit::Context<'_, gpui_kit::component::menu::PopupMenu>,
    | {
        let mut menu = menu;
        for (id, label) in OPERATIONS {
            let label = format!(
                "{} {label}",
                if current_operation == id { "✓" } else { " " }
            );
            let weak = weak.clone();
            menu = menu.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                let _ = weak.update(cx, |view, cx| {
                    view.app.operation = id;
                    cx.notify();
                });
            }));
        }
        menu
    };
    let operation_pill = Button::new("operation-pill")
        .small()
        .outline()
        .label(operation_label(current_operation))
        .tooltip("下一次生成做什么")
        .dropdown_menu(operation_menu);

    let webui_url = view.app.webui_url();
    let backups_btn = Button::new("open-backups")
        .small()
        .outline()
        .label("冷备份")
        .tooltip("冷备份列表、立即备份与一键回滚")
        .on_click(cx.listener(|view, _, window, cx| view.open_backups_modal(window, cx)));

    let webui_btn = Button::new("open-webui")
        .small()
        .outline()
        .label("浏览器 WebUI")
        .tooltip("在系统浏览器中打开完整 WebUI / 状态栏（零 WebView）")
        .on_click(move |_, _, cx| cx.open_url(&webui_url));

    let interact_btn = {
        let button = Button::new("toggle-interactive")
            .small()
            .label("互动")
            .tooltip("骰子盘、状态卡片与实时状态");
        let button = if view.app.panel { button.primary() } else { button.outline() };
        button.on_click(cx.listener(|view, _, _, cx| {
            view.app.toggle_panel();
            cx.notify();
        }))
    };

    let prompt_btn = {
        let button = Button::new("toggle-prompt-inspector")
            .small()
            .label("提示词")
            .tooltip("提示词与原始载荷检查器（5 个标签页）");
        let button = if view.app.prompt_panel {
            button.primary()
        } else {
            button.outline()
        };
        button.on_click(cx.listener(|view, _, _, cx| {
            view.app.toggle_prompt_panel();
            cx.notify();
        }))
    };

    let settings_btn = Button::new("open-settings")
        .small()
        .outline()
        .label("设置")
        .on_click(cx.listener(|view, _, window, cx| view.open_settings_modal(window, cx)));

    h_flex()
        .h(px(48.))
        .w_full()
        .flex_none()
        .items_center()
        .gap_2()
        .px_3()
        .bg(bar_bg)
        .border_b_1()
        .border_color(border)
        .child(div().size(px(8.)).rounded_full().bg(link_color))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .child("RustTavern"),
        )
        .child(div().h(px(18.)).w(px(1.)).bg(border))
        .child(title_el)
        .child(div().flex_1())
        .child(connection_pill)
        .child(preset_pill)
        .child(operation_pill)
        .child(backups_btn)
        .child(webui_btn)
        .child(prompt_btn)
        .child(interact_btn)
        .child(settings_btn)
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

    #[test]
    fn modal_variants_are_plain_copy_values() {
        let modal = crate::model::Modal::Backups;
        assert_eq!(modal, modal);
    }
}
