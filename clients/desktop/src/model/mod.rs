//! Client state and the one background worker that talks to the server.
//!
//! The UI thread never blocks on the network: it posts [`Job`]s and applies
//! the [`Effect`]s that come back on the next frame.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};

use serde_json::Value;

use crate::api::{
    BackupItem, Character, Chat, ChatSummary, CherryImportSummary, Connection, Connections,
    InteractiveState, PromptAssemble, QuickSwitch, WidgetCardsResponse,
};
use types::EffectSender;

pub mod chat_ops;
pub mod sync;
#[cfg(test)]
mod tests;
pub mod types;
pub mod worker;

pub use types::{
    Choice, ChatConflictState, Die, Drain, EFFORTS, Effect, Job, JobKind, Link, Live, Modal,
    OPERATIONS, PromptTab, QUICK_DICE, Tray, dice_groups, models, operation_label,
};
#[cfg(test)]
pub use types::RetryNotice;

#[derive(Debug)]
pub struct App {
    pub connection: Connection,
    pub link: Link,
    pub characters: Vec<Character>,
    pub chats: Vec<ChatSummary>,
    pub presets: Vec<String>,
    pub settings: Option<Value>,
    pub settings_patch: String,
    /// Index into `characters`.
    pub selected: Option<usize>,
    pub chat_file: Option<String>,
    pub chat: Option<Chat>,
    pub live: Option<Live>,
    pub composer: String,
    pub operation: &'static str,
    pub modal: Modal,
    /// `GET /api/v1/connections`.
    pub connections: Option<Connections>,
    /// The interactive state of the open chat.
    pub interactive: Option<InteractiveState>,
    /// Native structured widget cards (`GET /api/v1/interactive/cards`).
    pub cards: Option<WidgetCardsResponse>,
    /// Whether the right-hand interactive panel is shown.
    pub panel: bool,
    /// Whether the right-hand prompt & payload inspector is shown.
    pub prompt_panel: bool,
    /// Last assembled prompt (`POST /api/v1/prompt/assemble`).
    pub prompt: Option<PromptAssemble>,
    pub prompt_tab: PromptTab,
    /// Pending 409 save conflict for the open chat.
    pub conflict: Option<ChatConflictState>,
    /// Last `/api/v1/events` revision seen; sent on reconnect.
    pub last_revision: u64,
    revision: Arc<std::sync::atomic::AtomicU64>,
    pub tray: Tray,
    /// Sent as `enable_tools` with every generation.
    pub enable_tools: bool,
    /// The server this app started, stopped when it exits; see `server_launcher`.
    pub server: Option<crate::server_launcher::Server>,
    /// The assistant topic to open once the character list has arrived.
    assistant_target: Option<(String, Option<String>)>,
    pub notice: Option<(String, bool)>,
    /// Known server URLs for the sidebar quick switcher.
    pub servers: Vec<String>,
    /// Cold backups (for the open chat, or all when no chat is open).
    pub backups: Vec<BackupItem>,
    pub backups_error: Option<String>,
    /// Last Cherry Studio dry-run / import summary.
    pub cherry_preview: Option<CherryImportSummary>,
    event_cancel: Option<Arc<AtomicBool>>,
    event_connection: Option<String>,
    /// The user message shown before the server confirms it was appended.
    optimistic: Option<usize>,
    tx: Sender<Job>,
    effect_tx: EffectSender,
    rx: Receiver<Effect>,
    pending: usize,
}

impl Drop for App {
    fn drop(&mut self) {
        self.stop_events_listener();
    }
}

impl App {
    #[cfg(test)]
    pub fn new() -> Self {
        Self::new_inner(None)
    }

    /// Creates the app with an async wake channel fired whenever the worker,
    /// a stream reader, or the events listener queues an effect. The GPUI
    /// view awaits this channel instead of polling.
    pub fn new_with_wake(wake: async_channel::Sender<()>) -> Self {
        Self::new_inner(Some(wake))
    }

    fn new_inner(wake: Option<async_channel::Sender<()>>) -> Self {
        let (tx, rx) = mpsc::channel();
        let (effects, effect_rx) = mpsc::channel::<Effect>();
        let effect_tx = EffectSender { tx: effects, wake };
        let worker_tx = effect_tx.clone();
        std::thread::Builder::new()
            .name("rusttavern-api".to_string())
            .spawn(move || worker::worker(rx, worker_tx))
            .expect("spawn the api worker");
        let mut app = Self {
            connection: Connection::local(),
            link: Link::Offline("未连接".to_string()),
            characters: Vec::new(),
            chats: Vec::new(),
            presets: Vec::new(),
            settings: None,
            settings_patch: "{\n  \"oai_settings\": {}\n}".to_string(),
            selected: None,
            chat_file: None,
            chat: None,
            live: None,
            composer: String::new(),
            operation: "normal",
            modal: Modal::None,
            connections: None,
            interactive: None,
            cards: None,
            panel: false,
            prompt_panel: false,
            prompt: None,
            prompt_tab: PromptTab::default(),
            conflict: None,
            last_revision: 0,
            revision: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            tray: Tray {
                record_event: true,
                ..Tray::default()
            },
            enable_tools: true,
            server: None,
            assistant_target: None,
            notice: None,
            servers: vec![Connection::local().base_url],
            backups: Vec::new(),
            backups_error: None,
            cherry_preview: None,
            event_cancel: None,
            event_connection: None,
            optimistic: None,
            tx,
            effect_tx,
            rx: effect_rx,
            pending: 0,
        };
        match crate::config::load() {
            Ok(connection) => app.connection = connection,
            Err(message) => app.notify(message, true),
        }
        let current = app.connection.base_url.clone();
        app.remember_server(&current);
        app.server = crate::server_launcher::auto_start(&app.connection);
        app.connect();
        app
    }

    /// The connection in use, from the server's overview.
    pub fn active(&self) -> crate::api::ActiveConnection {
        self.connections
            .as_ref()
            .map(|connections| connections.active.clone())
            .unwrap_or_default()
    }

    /// `POST /api/v1/connections/quick-switch`: unset fields keep their value.
    pub fn quick_switch(&mut self, switch: QuickSwitch) {
        self.post(JobKind::QuickSwitch(switch));
    }

    /// The quick-switch of one pick of the connection menu; the other
    /// fields keep their values.
    pub fn switch_for(choice: Choice) -> QuickSwitch {
        match choice {
            Choice::Profile(id) => QuickSwitch {
                profile_id: Some(id),
                ..QuickSwitch::default()
            },
            Choice::Model(model) => QuickSwitch {
                model: Some(model),
                ..QuickSwitch::default()
            },
            Choice::Effort(effort) => QuickSwitch {
                reasoning_effort: Some(effort.to_string()),
                ..QuickSwitch::default()
            },
            Choice::Thoughts(shown) => QuickSwitch {
                show_thoughts: Some(shown),
                ..QuickSwitch::default()
            },
        }
    }

    /// Applies a pick of the connection menu.
    pub fn choose(&mut self, choice: Choice) {
        self.quick_switch(Self::switch_for(choice));
    }

    pub fn new_assistant_topic(&mut self) {
        self.post(JobKind::EnsureAssistant);
    }

    pub fn toggle_panel(&mut self) {
        self.panel = !self.panel;
        if self.panel {
            self.prompt_panel = false;
        }
    }

    /// Opens or closes the right-hand prompt & payload inspector.
    pub fn toggle_prompt_panel(&mut self) {
        if self.prompt_panel {
            self.prompt_panel = false;
        } else {
            self.prompt_panel = true;
            self.panel = false;
            self.refresh_prompt();
        }
    }

    pub fn set_prompt_tab(&mut self, tab: PromptTab) {
        self.prompt_tab = tab;
    }

    /// Character and chat of the open conversation, when both are known.
    pub fn scope(&self) -> Option<(String, String)> {
        let character = self.character().map(|character| character.name.clone())?;
        let chat = self.chat_file.clone()?;
        Some((character, chat))
    }

    pub fn notify(&mut self, message: impl Into<String>, error: bool) {
        self.notice = Some((message.into(), error));
    }

    /// The URL opened by the "浏览器 WebUI" button: the server's web root.
    pub fn webui_url(&self) -> String {
        let base = self.connection.base_url.trim().trim_end_matches('/');
        format!("{base}/")
    }

    fn remember_server(&mut self, url: &str) {
        let url = url.trim().trim_end_matches('/').to_string();
        if !url.is_empty() && !self.servers.contains(&url) {
            self.servers.push(url);
        }
    }

    /// Switches the active server (e.g. local PC ↔ phone Termux LAN IP) and
    /// reconnects with the saved credentials.
    pub fn switch_server(&mut self, url: &str) {
        if self.connection.base_url.trim_end_matches('/') == url.trim_end_matches('/') {
            return;
        }
        let mut connection = self.connection.clone();
        connection.base_url = url.trim().trim_end_matches('/').to_string();
        self.apply_connection(connection);
    }

    pub fn character(&self) -> Option<&Character> {
        self.characters.get(self.selected?)
    }

    /// Applies every effect that arrived since the last wake-up.
    pub fn drain(&mut self) -> Drain {
        let mut out = Drain::default();
        while let Ok(effect) = self.rx.try_recv() {
            if !matches!(effect, Effect::Stream(_)) {
                self.pending = self.pending.saturating_sub(1);
            }
            if matches!(effect, Effect::Stream(_)) {
                out.stream = true;
            }
            self.apply(effect);
            out.any = true;
        }
        out.active = self.live.is_some() || self.pending > 0;
        out
    }

    pub fn post(&mut self, kind: JobKind) {
        self.pending += 1;
        let job = Job {
            connection: self.connection.clone(),
            kind,
        };
        if self.tx.send(job).is_err() {
            self.pending = self.pending.saturating_sub(1);
            self.notify("后台线程已退出，请重启客户端", true);
        }
    }

    /// Saves the connection and reaches for the server with it.
    pub fn connect(&mut self) {
        if let Err(message) = crate::config::save(&self.connection) {
            self.notify(message, true);
        }
        self.link = Link::Checking;
        self.post(if self.server.is_some() {
            JobKind::WaitServer
        } else {
            JobKind::Health
        });
    }

    /// Starts a local `rusttavern` on the connection's port and waits for it.
    pub fn start_server(&mut self) {
        if self.server.is_some() {
            return;
        }
        match crate::server_launcher::start(&self.connection) {
            Ok(server) => {
                self.server = Some(server);
                self.notify("本地 rusttavern 已启动，等待就绪…", false);
                self.connect();
            }
            Err(error) => self.notify(error, true),
        }
    }

    /// Reconnects with the edited fields of the connection modal.
    pub fn apply_connection(&mut self, connection: Connection) {
        self.stop_events_listener();
        self.connection = connection;
        let current = self.connection.base_url.clone();
        self.remember_server(&current);
        self.modal = Modal::None;
        self.chat = None;
        self.interactive = None;
        self.cards = None;
        self.prompt = None;
        self.conflict = None;
        self.chats.clear();
        self.characters.clear();
        self.selected = None;
        self.chat_file = None;
        self.live = None;
        self.backups.clear();
        self.backups_error = None;
        self.last_revision = 0;
        self.revision
            .store(0, std::sync::atomic::Ordering::Relaxed);
        self.connect();
    }

    pub fn open_modal(&mut self, modal: Modal) {
        self.modal = modal;
    }

    /// `show_thoughts`: the connection overview knows it once loaded; else
    /// it is read where the settings document keeps it (top level in old
    /// files, under `oai_settings` in new ones).
    pub fn show_thoughts(&self) -> Option<bool> {
        if let Some(shown) = self
            .connections
            .as_ref()
            .and_then(|c| c.active.show_thoughts)
        {
            return Some(shown);
        }
        let document = self.settings.as_ref()?.get("sillytavern")?;
        [&document["oai_settings"], document]
            .into_iter()
            .find_map(|value| value.get("show_thoughts"))
            .and_then(Value::as_bool)
    }

    pub fn set_show_thoughts(&mut self, value: bool) {
        if self.connections.is_some() {
            self.quick_switch(QuickSwitch {
                show_thoughts: Some(value),
                ..QuickSwitch::default()
            });
            return;
        }
        let Some(document) = self.settings.as_ref().map(|s| &s["sillytavern"]) else {
            return;
        };
        let patch = if document.get("show_thoughts").is_some() {
            serde_json::json!({ "show_thoughts": value })
        } else {
            serde_json::json!({ "oai_settings": { "show_thoughts": value } })
        };
        self.post(JobKind::PatchSettings(patch));
    }

    pub fn apply_patch(&mut self) {
        match serde_json::from_str::<Value>(&self.settings_patch) {
            Ok(patch) if patch.is_object() => self.post(JobKind::PatchSettings(patch)),
            Ok(_) => self.notify("PATCH 必须是一个 JSON 对象", true),
            Err(error) => self.notify(format!("PATCH 不是合法 JSON：{error}"), true),
        }
    }

    /// With a connection overview the switch goes through quick-switch; the
    /// settings patch is the way without one.
    pub fn choose_preset(&mut self, preset: &str) {
        if self.connections.is_some() {
            self.quick_switch(QuickSwitch {
                preset: Some(preset.to_string()),
                ..QuickSwitch::default()
            });
            return;
        }
        let patch = serde_json::json!({ "oai_settings": { "preset_settings_openai": preset } });
        self.post(JobKind::PatchSettings(patch));
    }

    /// The model in use: the connection overview's, else the settings'.
    pub fn model(&self) -> Option<&str> {
        self.connections
            .as_ref()
            .map(|c| c.active.model.as_str())
            .filter(|model| !model.is_empty())
            .or_else(|| self.oai("custom_model"))
    }

    /// The preset in use: the connection overview's, else the settings'.
    pub fn preset(&self) -> Option<&str> {
        self.connections
            .as_ref()
            .and_then(|c| c.active.preset.as_deref())
            .filter(|preset| !preset.is_empty())
            .or_else(|| self.oai("preset_settings_openai"))
    }

    fn oai(&self, key: &str) -> Option<&str> {
        let settings = self.settings.as_ref()?;
        let oai = settings.get("sillytavern")?.get("oai_settings")?;
        oai.get(key)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
    }
}
