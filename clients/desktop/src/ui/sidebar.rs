//! Left column: server connection badge + quick server switcher, the
//! character library and the selected character's chat history.

use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{ActiveTheme as _, Sizable, button::*, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Context, FontWeight, div, px};

use super::AppView;
use crate::model::Link;
use crate::theme::palette;

fn matches(filter: &str, name: &str, tags: &[String]) -> bool {
    let filter = filter.trim().to_lowercase();
    filter.is_empty()
        || name.to_lowercase().contains(&filter)
        || tags.iter().any(|tag| tag.to_lowercase().contains(&filter))
}

pub fn render(view: &mut AppView, cx: &mut Context<AppView>) -> impl gpui_kit::IntoElement {
    let p = *palette();
    let sidebar_bg = cx.theme().sidebar;
    let border = cx.theme().border;
    let text = cx.theme().foreground;
    let muted = cx.theme().muted_foreground;

    let (link_color, link_text) = match &view.app.link {
        Link::Online => (p.ok, "已连接".to_string()),
        Link::Checking => (p.muted, "连接中…".to_string()),
        Link::Offline(error) => (p.error, format!("未连接：{}", super::ellipsis(error, 18))),
    };
    let current_url = view.app.connection.base_url.clone();
    let servers = view.app.servers.clone();
    let weak = cx.weak_entity();

    let switcher = Button::new("server-switcher")
        .ghost()
        .small()
        .label(super::ellipsis(
            current_url
                .trim_start_matches("http://")
                .trim_start_matches("https://")
                .trim_end_matches('/'),
            24,
        ))
        .tooltip("切换服务器（本机 / 手机 Termux 局域网 IP）")
        .dropdown_menu(move |menu, _window, _cx| {
            let mut menu = menu;
            for url in &servers {
                let url = url.clone();
                let target = url.clone();
                let weak = weak.clone();
                menu = menu.item(PopupMenuItem::new(url).on_click(move |_, _, cx| {
                    let target = target.clone();
                    let _ = weak.update(cx, |view, cx| {
                        view.app.switch_server(&target);
                        view.messages_scroll.scroll_to_bottom();
                        cx.notify();
                    });
                }));
            }
            let weak = weak.clone();
            menu.separator()
                .item(PopupMenuItem::new("编辑服务器地址…").on_click(move |_, window, cx| {
                    let _ = weak.update(cx, |view, cx| {
                        view.open_connection_modal(window, cx);
                    });
                }))
        });

    let filter_text = view.filter.read(cx).value().to_string();
    let selected = view.app.selected;
    let characters: Vec<(usize, String, Vec<String>, String, String)> = view
        .app
        .characters
        .iter()
        .enumerate()
        .filter(|(_, character)| matches(&filter_text, &character.name, &character.tags))
        .map(|(index, character)| {
            (
                index,
                character.name.clone(),
                character.tags.clone(),
                character.chat.clone(),
                character.avatar.clone(),
            )
        })
        .collect();

    let char_rows: Vec<_> = characters
        .into_iter()
        .map(|(index, name, _tags, last_chat, avatar)| {
            let active = selected == Some(index);
            let _ = (last_chat, avatar);
            div()
                .id(format!("char-row-{index}"))
                .w_full()
                .px(px(8.))
                .py(px(6.))
                .rounded(px(6.))
                .cursor_pointer()
                .when(active, |this| this.bg(p.accent_soft).text_color(p.accent))
                .when(!active, |this| this.hover(|s| s.bg(p.hover)))
                .child(div().text_size(px(13.)).child(name))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.app.select_character(index);
                    view.messages_scroll.scroll_to_bottom();
                    cx.notify();
                }))
        })
        .collect();

    let current_chat = view.app.chat_file.clone();
    let chat_rows: Vec<_> = view
        .app
        .chats
        .iter()
        .map(|chat| {
            let file = chat.file_name.clone();
            let active = current_chat.as_deref() == Some(file.as_str());
            let title = chat
                .file_name
                .trim_end_matches(".jsonl")
                .to_string();
            let detail = format!(
                "{} 条 · {}",
                chat.message_count,
                super::ellipsis(chat.preview.trim(), 22)
            );
            div()
                .id(format!("chat-row-{file}"))
                .w_full()
                .px(px(8.))
                .py(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .when(active, |this| this.bg(p.hover))
                .when(!active, |this| this.hover(|s| s.bg(p.hover)))
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if active { p.accent } else { text })
                                .child(title),
                        )
                        .child(div().text_size(px(11.)).text_color(muted).child(detail)),
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.app.open_chat(&file);
                    view.messages_scroll.scroll_to_bottom();
                    cx.notify();
                }))
        })
        .collect();

    v_flex()
        .w(px(276.))
        .h_full()
        .flex_none()
        .bg(sidebar_bg)
        .border_r_1()
        .border_color(border)
        .p(px(8.))
        .gap(px(8.))
        .child(
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(div().size(px(8.)).rounded_full().bg(link_color))
                        .child(div().text_size(px(11.5)).text_color(link_color).child(link_text))
                        .child(switcher),
                ),
        )
        .child(Input::new(&view.filter).small().w_full())
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(muted)
                        .child("角色"),
                )
                .child(
                    Button::new("new-assistant-topic")
                        .ghost()
                        .xsmall()
                        .label("＋ 纯助手新话题")
                        .tooltip("POST /api/v1/assistant/ensure：内置「助手」角色 + 一个新话题")
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.app.new_assistant_topic();
                            cx.notify();
                        })),
                ),
        )
        .child(
            div()
                .id("character-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(v_flex().w_full().gap_1().children(char_rows)),
        )
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(muted)
                        .child("聊天"),
                )
                .child(
                    Button::new("new-chat")
                        .ghost()
                        .xsmall()
                        .label("＋ 新建对话")
                        .tooltip("POST /api/v1/chats/{character}")
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.app.new_chat();
                            cx.notify();
                        })),
                ),
        )
        .child(
            div()
                .id("chat-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(v_flex().w_full().gap_1().children(chat_rows)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_matches_names_and_tags_case_insensitively() {
        let tags = vec!["Fantasy".to_string()];
        assert!(matches("", "Alice", &tags));
        assert!(matches("al", "Alice", &tags));
        assert!(matches("fant", "Alice", &tags));
        assert!(!matches("dragon", "Alice", &tags));
    }
}
