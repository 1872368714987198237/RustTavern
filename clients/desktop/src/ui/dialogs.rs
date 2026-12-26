//! Opaque overlay modals: connection (server URL, Basic Auth, launch local
//! server), settings (model/preset, show_thoughts, local rusttavern launcher,
//! JSON merge patch), cold backups (list + create + one-click restore), and
//! Cherry Studio JSON import (dry-run preview + import).

use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::{
    ActiveTheme as _, Disableable, Sizable, button::*, h_flex, switch::Switch, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, IntoElement, Window, div, px};

use super::AppView;
use crate::model::{Link, Modal};
use crate::theme::{palette, palette as theme_palette};
use crate::{config, server_launcher};

fn modal_shell(
    title: &'static str,
    card: impl IntoElement + 'static,
    cx: &mut Context<AppView>,
) -> AnyElement {
    let panel = cx.theme().popover;
    let border = cx.theme().border;
    let backdrop: gpui_kit::Hsla = gpui_kit::rgba(0x000000a8).into();
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(backdrop)
        .child(
            v_flex()
                .w(px(640.))
                .max_h(px(700.))
                .bg(panel)
                .border_1()
                .border_color(border)
                .rounded(px(12.))
                .p_4()
                .gap_3()
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::BOLD)
                                .child(title),
                        )
                        .child(
                            Button::new("close-modal")
                                .ghost()
                                .small()
                                .label("×")
                                .on_click(cx.listener(|view, _, _, cx| view.close_modal(cx))),
                        ),
                )
                .child(
                    div()
                        .id("modal-scroll")
                        .max_h(px(590.))
                        .overflow_y_scroll()
                        .child(v_flex().gap_3().children(vec![card.into_any_element()])),
                ),
        )
        .into_any_element()
}

fn section_label(text: &'static str, cx: &Context<AppView>) -> impl IntoElement {
    div()
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().muted_foreground)
        .child(text)
}

impl AppView {
    pub(super) fn render_modal(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let _ = window;
        match self.app.modal {
            Modal::None => None,
            Modal::Connection => Some(self.connection_modal(cx)),
            Modal::Settings => Some(self.settings_modal(cx)),
            Modal::Backups => Some(self.backups_modal(cx)),
            Modal::CherryImport => Some(self.cherry_modal(cx)),
            Modal::EditMessage => Some(self.edit_modal(cx)),
        }
    }

    fn edit_modal(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let body = v_flex()
            .gap_2()
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(muted)
                    .child("编辑这条消息并保存（带 base_hash；其他设备改过会提示冲突）"),
            )
            .child(Textarea::new(&self.edit_input))
            .child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("cancel-edit-message")
                            .ghost()
                            .label("取消")
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.editing = None;
                                view.close_modal(cx);
                            })),
                    )
                    .child(
                        Button::new("save-edit-message")
                            .primary()
                            .label("保存")
                            .on_click(cx.listener(|view, _, _, cx| view.save_edit(cx))),
                    ),
            );
        modal_shell("编辑消息", body, cx)
    }

    fn connection_modal(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = *palette();
        let muted = cx.theme().muted_foreground;
        let (link_color, link_text) = match &self.app.link {
            Link::Online => (p.ok, "已连接".to_string()),
            Link::Checking => (p.muted, "连接中…".to_string()),
            Link::Offline(error) => (p.error, format!("未连接：{error}")),
        };
        let body = v_flex()
            .gap_2()
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(muted)
                    .child("rusttavern 的地址。本机默认 http://127.0.0.1:8000；手机客户端填电脑的局域网 IP。"),
            )
            .child(section_label("服务器地址", cx))
            .child(Input::new(&self.conn_url))
            .child(section_label("Basic Auth（authMode: basic 时）", cx))
            .child(
                h_flex()
                    .gap_2()
                    .child(Input::new(&self.conn_user).flex_1())
                    .child(Input::new(&self.conn_pass).flex_1()),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().size(px(8.)).rounded_full().bg(link_color))
                    .child(div().text_size(px(12.5)).text_color(link_color).child(link_text)),
            )
            .child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("cancel-connection")
                            .ghost()
                            .label("取消")
                            .on_click(cx.listener(|view, _, _, cx| view.close_modal(cx))),
                    )
                    .child(
                        Button::new("save-connection")
                            .primary()
                            .label("保存并连接")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.save_connection_from_inputs(window, cx);
                            })),
                    ),
            );
        modal_shell("连接 RustTavern 服务器", body, cx)
    }

    fn settings_modal(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let model = self.app.model().unwrap_or("未设置").to_string();
        let preset = self.app.preset().unwrap_or("未设置").to_string();
        let shown = self.app.show_thoughts().unwrap_or(false);
        let located = server_launcher::binary();
        let running = self.app.server.is_some();
        let launch_server = self.app.connection.launch_server;

        let server_text = if running {
            "rusttavern 已由本客户端启动，退出客户端时一并关闭。".to_string()
        } else {
            match &located {
                Some(path) => format!("已找到：{}", path.display()),
                None => format!(
                    "未找到 {}：把它放在 rusttavern-desktop 的旁边，或加入 PATH。",
                    server_launcher::BINARY
                ),
            }
        };
        let server_color = if running {
            palette().ok
        } else if located.is_some() {
            muted
        } else {
            palette().error
        };

        let body = v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(div().text_size(px(12.5)).child(format!("模型：{model}")))
                    .child(div().text_size(px(12.5)).child(format!("预设：{preset}"))),
            )
            .child(
                Switch::new("show-thoughts")
                    .checked(shown)
                    .label("收集并显示思考过程（show_thoughts）")
                    .on_change(cx.listener(|view, checked, _, cx| {
                        view.app.set_show_thoughts(*checked);
                        cx.notify();
                    })),
            )
            .child(section_label("服务器连接", cx))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.))
                            .text_color(muted)
                            .child(self.app.connection.base_url.clone()),
                    )
                    .child(
                        Button::new("edit-connection")
                            .outline()
                            .small()
                            .label("编辑连接 / 服务器地址")
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.open_connection_modal(window, cx);
                            })),
                    ),
            )
            .child(section_label("本地服务", cx))
            .child(div().text_size(px(12.)).text_color(server_color).child(server_text))
            .when(!running, |this| {
                this.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            Button::new("start-local-server")
                                .primary()
                                .small()
                                .label("本地启动 rusttavern 服务")
                                .disabled(located.is_none())
                                .tooltip("以 --no-open-browser 和「连接」里的端口启动，然后等待它就绪")
                                .on_click(cx.listener(|view, _, _, cx| {
                                    view.app.start_server();
                                    cx.notify();
                                })),
                        )
                        .child(
                            Switch::new("launch-server")
                                .checked(launch_server)
                                .label("随客户端一起启动本地服务")
                                .on_change(cx.listener(|view, checked, _, cx| {
                                    view.app.connection.launch_server = *checked;
                                    if let Err(message) = config::save(&view.app.connection) {
                                        view.app.notify(message, true);
                                    }
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(running, |this| {
                this.child(
                    Switch::new("launch-server-running")
                        .checked(launch_server)
                        .label("随客户端一起启动本地服务")
                        .on_change(cx.listener(|view, checked, _, cx| {
                            view.app.connection.launch_server = *checked;
                            if let Err(message) = config::save(&view.app.connection) {
                                view.app.notify(message, true);
                            }
                            cx.notify();
                        })),
                )
            })
            .child(section_label("Cherry Studio 导入", cx))
            .child(
                Button::new("open-cherry-import")
                    .outline()
                    .small()
                    .label("导入 Cherry Studio 聊天记录…")
                    .on_click(cx.listener(|view, _, window, cx| view.open_cherry_modal(window, cx))),
            )
            .child(section_label("设置文档 · JSON 合并补丁", cx))
            .child(
                div()
                    .text_size(px(11.5))
                    .text_color(muted)
                    .child("PATCH /api/v1/settings：对 sillytavern 设置做 merge patch"),
            )
            .child(
                div()
                    .p_2()
                    .rounded(px(8.))
                    .bg(theme_palette().code_bg)
                    .border_1()
                    .border_color(theme_palette().border)
                    .child(
                        Textarea::new(&self.settings_patch)
                            .appearance(false)
                            .bordered(false)
                            .w_full(),
                    ),
            )
            .child(
                h_flex().justify_end().child(
                    Button::new("apply-settings-patch")
                        .primary()
                        .small()
                        .label("应用 PATCH")
                        .on_click(cx.listener(|view, _, _, cx| view.apply_settings_patch(cx))),
                ),
            );
        modal_shell("设置", body, cx)
    }

    fn backups_modal(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let scope = match self.app.scope() {
            Some((character, chat)) => format!("{character} / {chat}"),
            None => "未打开聊天（显示全部）".to_string(),
        };
        let backups = self.app.backups.clone();
        let error = self.app.backups_error.clone();
        let p = *palette();

        let mut body = v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(12.)).text_color(muted).child(format!("范围：{scope}")))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("refresh-backups")
                                    .outline()
                                    .small()
                                    .label("刷新")
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.app.refresh_backups();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("create-backup")
                                    .primary()
                                    .small()
                                    .label("立即备份")
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.app.create_backup();
                                        cx.notify();
                                    })),
                            ),
                    ),
            );
        if let Some(error) = error {
            body = body.child(div().text_size(px(12.)).text_color(p.error).child(error));
        }
        if backups.is_empty() {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(muted)
                    .child("还没有冷备份；点「立即备份」创建一个。"),
            );
        }
        let rows: Vec<AnyElement> = backups
            .iter()
            .map(|backup| {
                let file_name = backup.file_name.clone();
                let title = if backup.created_at.is_empty() {
                    backup.file_name.clone()
                } else {
                    format!("{} · {}", backup.created_at, backup.file_name)
                };
                let detail = format!(
                    "{} · {} · {} · {} 条消息",
                    backup.character,
                    backup.chat_name,
                    super::human_bytes(backup.size_bytes),
                    backup.message_count.unwrap_or(0)
                );
                v_flex()
                    .gap_1()
                    .p_2()
                    .rounded(px(8.))
                    .bg(p.bg)
                    .border_1()
                    .border_color(p.border)
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(12.5))
                                    .child(super::ellipsis(&title, 54)),
                            )
                            .child(
                                Button::new(format!("restore-backup-{file_name}"))
                                    .danger()
                                    .xsmall()
                                    .label("回滚到此版本")
                                    .tooltip("先把当前聊天另存为安全备份，再恢复该快照")
                                    .on_click(cx.listener({
                                        let file_name = file_name.clone();
                                        move |view, _, _, cx| {
                                            view.app.restore_backup(&file_name);
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    .child(div().text_size(px(11.5)).text_color(muted).child(detail))
                    .when_some(backup.preview.clone(), |this, preview| {
                        this.child(
                            div()
                                .text_size(px(11.))
                                .text_color(muted)
                                .child(super::ellipsis(&preview, 90)),
                        )
                    })
                    .into_any_element()
            })
            .collect();
        body = body.child(v_flex().gap_2().children(rows));
        modal_shell("冷备份与一键回滚", body, cx)
    }

    fn cherry_modal(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let p = *palette();

        let mut body = v_flex()
            .gap_2()
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(muted)
                    .child("粘贴 Cherry Studio 备份 JSON（data.json / 话题导出 / 单对话），或填写本地文件路径后读取；先预览再导入。"),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(Input::new(&self.cherry_path).flex_1())
                    .child(
                        Button::new("load-cherry-file")
                            .outline()
                            .small()
                            .label("读取文件")
                            .on_click(cx.listener(|view, _, window, cx| view.load_cherry_file(window, cx))),
                    ),
            )
            .child(
                div()
                    .p_2()
                    .rounded(px(8.))
                    .bg(p.code_bg)
                    .border_1()
                    .border_color(p.border)
                    .child(
                        Textarea::new(&self.cherry_json)
                            .appearance(false)
                            .bordered(false)
                            .w_full(),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("cherry-dry-run")
                            .outline()
                            .small()
                            .label("预览 (dry run)")
                            .on_click(cx.listener(|view, _, _, cx| view.run_cherry_import(true, cx))),
                    )
                    .child(
                        Button::new("cherry-import")
                            .primary()
                            .small()
                            .label("确认导入")
                            .on_click(cx.listener(|view, _, _, cx| view.run_cherry_import(false, cx))),
                    ),
            );

        if let Some(summary) = self.app.cherry_preview.clone() {
            let header = if summary.dry_run {
                format!(
                    "预览：{} 个助手、{} 个话题、{} 条消息",
                    summary.assistants_imported, summary.topics_imported, summary.messages_imported
                )
            } else {
                format!(
                    "已导入：{} 个助手、{} 个话题、{} 条消息",
                    summary.assistants_imported, summary.topics_imported, summary.messages_imported
                )
            };
            let mut card = v_flex()
                .gap_1()
                .p_2()
                .rounded(px(8.))
                .bg(p.bg)
                .border_1()
                .border_color(p.border)
                .child(div().text_size(px(12.5)).child(header));
            for warning in &summary.warnings {
                card = card.child(div().text_size(px(11.5)).text_color(p.gold).child(warning.clone()));
            }
            for topic in &summary.topics {
                card = card.child(
                    div().text_size(px(11.5)).text_color(muted).child(format!(
                        "• {} — {} → {} ({} 条消息){}",
                        topic.title,
                        topic.assistant_name,
                        topic.character_name,
                        topic.message_count,
                        topic
                            .chat_file
                            .as_deref()
                            .map(|file| format!(" [{file}]"))
                            .unwrap_or_default()
                    )),
                );
            }
            body = body.child(card);
        }

        modal_shell("导入 Cherry Studio 聊天记录", body, cx)
    }
}
