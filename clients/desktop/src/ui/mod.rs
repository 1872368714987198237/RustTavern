//! Window layout: sidebar, top bar, virtualized message viewport, composer,
//! interactive side panel, and the settings / backups / import modals.

pub mod composer;
pub mod dialogs;
pub mod interactive;
pub mod prompt;
pub mod sidebar;
pub mod topbar;
pub mod viewport;

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::component::{ActiveTheme as _, VirtualListScrollHandle};
use gpui_kit::component::input::InputEvent;
use gpui_kit::{AnyElement, App, Context, Entity, Render, Task, Window, div, prelude::*, px};

use crate::coalesce::{Coalesce, StreamCoalescer};
use crate::model::{App as ClientState, Modal};

/// The single window view. Owns the pure client model (`App`), the native text
/// input entities (so Chinese IME works everywhere), virtual-list geometry and
/// the coalesced streaming flush timer.
pub struct AppView {
    pub(super) app: ClientState,
    pub(super) composer: Entity<TextareaState>,
    pub(super) filter: Entity<InputState>,
    pub(super) tray_formula: Entity<InputState>,
    pub(super) tray_label: Entity<InputState>,
    pub(super) tray_dc: Entity<InputState>,
    pub(super) tray_target: Entity<InputState>,
    pub(super) conn_url: Entity<InputState>,
    pub(super) conn_user: Entity<InputState>,
    pub(super) conn_pass: Entity<InputState>,
    pub(super) settings_patch: Entity<TextareaState>,
    pub(super) cherry_path: Entity<InputState>,
    pub(super) cherry_json: Entity<TextareaState>,
    pub(super) edit_input: Entity<TextareaState>,
    /// Absolute index of the message being edited.
    pub(super) editing: Option<usize>,
    pub(super) messages_scroll: VirtualListScrollHandle,
    /// Cached conservative row sizes: stored messages + the live streaming row.
    pub(super) sizes: viewport::SizeCache,
    /// Explicitly toggled collapsible panels (reasoning / tool cards).
    pub(super) toggled: HashSet<u64>,
    pub(super) coalescer: StreamCoalescer,
    pub(super) flush_task: Option<Task<()>>,
    pub(super) pending_composer: Option<String>,
    pub(super) _subscriptions: Vec<gpui_kit::Subscription>,
}

impl AppView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (wake_tx, wake_rx) = async_channel::unbounded::<()>();
        let app = ClientState::new_with_wake(wake_tx);

        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 6)
                .placeholder("说点什么…  （Enter 发送，Shift+Enter 换行；/ 触发斜杠命令）")
        });
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("搜索角色"));
        let tray_formula = cx.new(|cx| InputState::new(window, cx).placeholder("自定义公式"));
        let tray_label = cx.new(|cx| InputState::new(window, cx).placeholder("名称（可选）"));
        let tray_dc = cx.new(|cx| InputState::new(window, cx).placeholder("DC"));
        let tray_target = cx.new(|cx| InputState::new(window, cx).placeholder("≤"));
        let conn_url = cx.new(|cx| InputState::new(window, cx).placeholder("http://127.0.0.1:8000"));
        let conn_user = cx.new(|cx| InputState::new(window, cx).placeholder("用户名"));
        let conn_pass = cx.new(|cx| InputState::new(window, cx).masked(true));
        let settings_patch = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 12));
        let cherry_path = cx.new(|cx| InputState::new(window, cx).placeholder("备份 JSON 文件路径"));
        let cherry_json = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 12));
        let edit_input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 12));

        let mut subscriptions = Vec::new();
        // Enter sends, Shift+Enter inserts a newline (native multi-line IME).
        subscriptions.push(cx.subscribe_in(
            &composer,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { shift: false, .. } = event {
                    this.submit_composer(window, cx);
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &filter,
            window,
            |_, _, _: &InputEvent, _, cx| cx.notify(),
        ));

        // Drain effects only when the worker / stream / event listener wakes
        // us: no idle ticks, no always-on timer.
        cx.spawn(async move |this, cx| {
            while wake_rx.recv().await.is_ok() {
                if this
                    .update(cx, |view, cx| view.drain_effects(cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        Self {
            app,
            composer,
            filter,
            tray_formula,
            tray_label,
            tray_dc,
            tray_target,
            conn_url,
            conn_user,
            conn_pass,
            settings_patch,
            cherry_path,
            cherry_json,
            edit_input,
            editing: None,
            messages_scroll: VirtualListScrollHandle::new(),
            sizes: viewport::SizeCache::default(),
            toggled: HashSet::new(),
            coalescer: StreamCoalescer::new(),
            flush_task: None,
            pending_composer: None,
            _subscriptions: subscriptions,
        }
    }

    /// Applies all effects that arrived since the last wake-up. Streaming
    /// frames are coalesced to at most one `cx.notify()` per 33 ms; terminal /
    /// non-stream effects notify immediately.
    pub fn drain_effects(&mut self, cx: &mut Context<Self>) {
        let drain = self.app.drain();
        if !drain.any {
            return;
        }
        if !drain.active || self.app.live.is_none() {
            self.coalescer.stop();
            self.flush_task = None;
            self.sync_inputs_from_model(cx);
            cx.notify();
            return;
        }
        if drain.stream {
            match self.coalescer.on_frame(now_ms()) {
                Coalesce::NotifyNow => {
                    self.flush_task = None;
                    cx.notify();
                }
                Coalesce::Wait { due_ms } => self.arm_flush(due_ms, cx),
                Coalesce::Idle => self.flush_task = None,
            }
        } else {
            self.sync_inputs_from_model(cx);
            cx.notify();
        }
    }

    fn sync_inputs_from_model(&mut self, _cx: &mut Context<Self>) {
        // Impersonate puts the draft reply into the composer; the input
        // entity is updated at the start of the next render with the window.
        let draft = std::mem::take(&mut self.app.composer);
        if !draft.is_empty() {
            self.pending_composer = Some(draft);
        }
    }

    fn arm_flush(&mut self, due_ms: u64, cx: &mut Context<Self>) {
        if self.flush_task.is_some() {
            return;
        }
        let wait = due_ms.saturating_sub(now_ms()).max(1);
        self.flush_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(wait))
                .await;
            let _ = this.update(cx, |view, cx| {
                view.flush_task = None;
                if view.app.live.is_none() {
                    view.coalescer.stop();
                    return;
                }
                match view.coalescer.on_timer(now_ms()) {
                    Coalesce::NotifyNow => cx.notify(),
                    Coalesce::Wait { due_ms } => view.arm_flush(due_ms, cx),
                    Coalesce::Idle => view.coalescer.stop(),
                }
            });
        }));
    }

    /// Reads the composer, clears it, and hands the text to the model.
    pub(super) fn submit_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).value().to_string();
        self.app.composer = text;
        self.app.submit();
        self.composer
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.messages_scroll.scroll_to_bottom();
        cx.notify();
    }

    pub(super) fn sync_tray_from_inputs(&mut self, cx: &App) {
        self.app.tray.formula = self.tray_formula.read(cx).value().to_string();
        self.app.tray.label = self.tray_label.read(cx).value().to_string();
        self.app.tray.dc = self.tray_dc.read(cx).value().to_string();
        self.app.tray.target_under = self.tray_target.read(cx).value().to_string();
    }

    pub(super) fn open_connection_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.app.open_modal(Modal::Connection);
        let conn = self.app.connection.clone();
        self.conn_url
            .update(cx, |s, cx| s.set_value(conn.base_url, window, cx));
        self.conn_user
            .update(cx, |s, cx| s.set_value(conn.username, window, cx));
        self.conn_pass
            .update(cx, |s, cx| s.set_value(conn.password, window, cx));
        cx.notify();
    }

    pub(super) fn save_connection_from_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut conn = self.app.connection.clone();
        conn.base_url = self.conn_url.read(cx).value().to_string();
        conn.username = self.conn_user.read(cx).value().to_string();
        conn.password = self.conn_pass.read(cx).value().to_string();
        conn.launch_server = self.app.connection.launch_server;
        let _ = window;
        self.app.apply_connection(conn);
        self.app.modal = Modal::None;
        cx.notify();
    }

    pub(super) fn open_settings_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.app.open_modal(Modal::Settings);
        let patch = self.app.settings_patch.clone();
        self.settings_patch
            .update(cx, |s, cx| s.set_value(patch, window, cx));
        cx.notify();
    }

    pub(super) fn open_backups_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        self.app.open_modal(Modal::Backups);
        self.app.refresh_backups();
        cx.notify();
    }

    pub(super) fn open_cherry_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        self.app.open_modal(Modal::CherryImport);
        self.app.cherry_preview = None;
        cx.notify();
    }

    pub(super) fn close_modal(&mut self, cx: &mut Context<Self>) {
        self.app.modal = Modal::None;
        cx.notify();
    }

    pub(super) fn apply_settings_patch(&mut self, cx: &mut Context<Self>) {
        self.app.settings_patch = self.settings_patch.read(cx).value().to_string();
        self.app.apply_patch();
        cx.notify();
    }

    pub(super) fn load_cherry_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let path = self.cherry_path.read(cx).value().to_string();
        if path.trim().is_empty() {
            self.app.notify("先填写 Cherry Studio 备份 JSON 的路径", true);
            cx.notify();
            return;
        }
        match std::fs::read_to_string(path.trim()) {
            Ok(text) => {
                self.cherry_json
                    .update(cx, |s, cx| s.set_value(text, window, cx));
                self.app.notify("已读取文件，先点「预览」检查内容", false);
            }
            Err(error) => self.app.notify(format!("读取失败：{error}"), true),
        }
        cx.notify();
    }

    pub(super) fn run_cherry_import(&mut self, dry_run: bool, cx: &mut Context<Self>) {
        let text = self.cherry_json.read(cx).value().to_string();
        match serde_json::from_str::<serde_json::Value>(&text) {
            Ok(value) if value.is_object() => self.app.import_cherry(value, dry_run),
            Ok(_) => self.app.notify("Cherry Studio 数据必须是 JSON 对象", true),
            Err(error) => self.app.notify(format!("不是合法 JSON：{error}"), true),
        }
        cx.notify();
    }

    /// Opens the edit dialog for a stored message (absolute index).
    pub(super) fn open_edit_modal(
        &mut self,
        window: &mut Window,
        index: usize,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        self.editing = Some(index);
        self.app.modal = Modal::EditMessage;
        self.edit_input
            .update(cx, |state, cx| state.set_value(text, window, cx));
        cx.notify();
    }

    /// Saves the edit dialog's text through `PUT /api/v1/chats/...` with
    /// `base_hash`.
    pub(super) fn save_edit(&mut self, cx: &mut Context<Self>) {
        let text = self.edit_input.read(cx).value().to_string();
        if let Some(index) = self.editing.take() {
            self.app.edit_message(index, text);
        }
        self.app.modal = Modal::None;
        cx.notify();
    }
}

impl Render for AppView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(draft) = self.pending_composer.take() {
            self.composer
                .update(cx, |state, cx| state.set_value(draft, window, cx));
        }
        viewport::ensure_sizes(self, window, cx);

        let mut body = gpui_kit::component::h_flex()
            .flex_1()
            .min_h_0()
            .items_stretch()
            .child(sidebar::render(self, cx))
            .child(viewport::render(self, window, cx));
        if self.app.prompt_panel {
            body = body.child(prompt::render(self, cx));
        } else if self.app.panel {
            body = body.child(interactive::render(self, cx));
        }

        let overlay: Option<AnyElement> = self.render_modal(window, cx);

        div()
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(topbar::render(self, cx))
                    .child(body)
                    .child(composer::render(self, window, cx)),
            )
            .when_some(overlay, |this, modal| this.child(modal))
    }
}

/// Monotonic milliseconds since process start, used by the stream coalescer.
pub(super) fn now_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Shared helper: caps text to `chars` characters with an ellipsis.
pub(super) fn ellipsis(text: &str, chars: usize) -> String {
    if text.chars().count() <= chars {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(chars).collect::<String>())
    }
}

/// Shared helper: readable byte size.
pub(super) fn human_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Keeps the unused-import checker honest about our shared helpers.
#[allow(dead_code)]
fn _unused(_: Arc<AtomicBool>, _: Ordering, _: &str) {
    let _ = px(0.);
}
