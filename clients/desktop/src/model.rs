//! Client state and the one background worker that talks to the server.
//!
//! The UI thread never blocks on the network: it posts [`Job`]s and applies
//! the [`Effect`]s that come back on the next frame.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::api::{
    ApiError, Assistant, BackupCreated, BackupItem, BackupRestored, BackupsList, Character, Chat,
    ChatSummary, CheckpointRequest, CheckpointResponse, CherryImportSummary, Client, Connection,
    Connections, DiceResult, DiceRoll, GlobalEvent, InteractiveState, Message, MessageExtra,
    PromptAssemble, QuickSwitch, ReactionMode, ResourceChanged, Rolled, SavedChat, Started,
    StreamFrame, ToolRun, WidgetCardAction, WidgetCardsResponse,
};

/// Reasoning efforts offered in the quick-switch menu; `""` is the server's
/// "auto" (no effort sent).
pub const EFFORTS: [&str; 4] = ["", "low", "medium", "high"];

/// One quick dice button of the interactive panel: label, formula.
pub const QUICK_DICE: [(&str, &str); 9] = [
    ("d4", "1d4"),
    ("d6", "1d6"),
    ("d8", "1d8"),
    ("d10", "1d10"),
    ("d12", "1d12"),
    ("d20", "1d20"),
    ("d100", "1d100"),
    ("优势 2d20kh1", "2d20kh1"),
    ("劣势 2d20kl1", "2d20kl1"),
];

/// The models the quick-switch menu lists: the active profile's cache, or
/// only the model in use until a cache was fetched.
pub fn models(connections: Option<&Connections>) -> Vec<&str> {
    let Some(connections) = connections else {
        return Vec::new();
    };
    let cached = connections
        .active_profile()
        .map_or(&[][..], |profile| profile.models_cache.as_slice());
    if !cached.is_empty() {
        return cached.iter().map(String::as_str).collect();
    }
    match connections.active.model.as_str() {
        "" => Vec::new(),
        model => vec![model],
    }
}

/// One chip of a dice result: a die's face, kept or dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Die {
    pub value: i64,
    pub kept: bool,
    /// Faces of its die, read from the term (`2d20kh1` → 20); 0 when unknown.
    pub sides: i64,
}

/// The die size of a term's expression: the number after the `d`.
fn sides(expression: &str) -> i64 {
    expression.split_once(['d', 'D']).map_or(0, |(_, after)| {
        after
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .unwrap_or(0)
    })
}

/// The dice groups of a result, one per dice term; constants are left out.
/// A term without `kept_indices` keeps every die.
pub fn dice_groups(result: &DiceResult) -> Vec<Vec<Die>> {
    result
        .terms
        .iter()
        .filter(|term| term.kind == "dice" && !term.rolls.is_empty())
        .map(|term| {
            let sides = sides(&term.expression);
            term.rolls
                .iter()
                .enumerate()
                .map(|(index, value)| Die {
                    value: *value,
                    kept: term.kept_indices.is_empty() || term.kept_indices.contains(&index),
                    sides,
                })
                .collect()
        })
        .collect()
}

/// One entry picked in the top bar's connection menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Profile(String),
    Model(String),
    /// `""` is the server's "auto".
    Effort(&'static str),
    Thoughts(bool),
}

/// `Some(text)` unless blank.
fn optional(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Chat operations of `POST /api/v1/generation/start`.
pub const OPERATIONS: [(&str, &str); 5] = [
    ("normal", "发送"),
    ("swipe", "重摇 Swipe"),
    ("regenerate", "重新生成"),
    ("continue", "继续"),
    ("impersonate", "代写 Impersonate"),
];

pub fn operation_label(operation: &str) -> &'static str {
    OPERATIONS
        .iter()
        .find(|(id, _)| *id == operation)
        .map_or("发送", |(_, label)| label)
}

#[derive(Debug)]
pub enum JobKind {
    Health,
    /// Health, retried for a server this client has just started.
    WaitServer,
    Characters,
    Chats(String),
    OpenChat {
        character: String,
        file: String,
        tail: usize,
    },
    /// Loads the window before `before` (`GET /api/v1/chats/...?tail=&before=`).
    LoadEarlier {
        character: String,
        file: String,
        before: usize,
    },
    /// Full-chat read, local edit, then `PUT` with `base_hash`.
    EditMessage {
        character: String,
        file: String,
        index: usize,
        text: String,
        base_hash: String,
    },
    /// Full-chat read, local delete, then `PUT` with `base_hash`.
    DeleteMessage {
        character: String,
        file: String,
        index: usize,
        base_hash: String,
    },
    /// `PUT /api/v1/chats/{character}/{file}` with explicit messages.
    SaveChat {
        character: String,
        file: String,
        messages: Vec<Message>,
        base_hash: Option<String>,
        user_name: Option<String>,
        chat_metadata: Option<Value>,
    },
    Checkpoint {
        character: String,
        chat_file: String,
        keep_until_index: usize,
        save_branch: bool,
        branch_label: Option<String>,
        follow_up: Option<String>,
    },
    Cards {
        character: String,
        chat: String,
    },
    WidgetEvent {
        body: Value,
    },
    PromptAssemble {
        character: String,
        chat: String,
        preset: Option<String>,
        generation_type: String,
    },
    NewChat(String),
    Start {
        character: String,
        chat: String,
        operation: String,
        text: Option<String>,
        /// `enable_tools` of the start request.
        tools: bool,
    },
    Abort(Option<String>),
    Slash {
        character: String,
        chat: String,
        command: String,
    },
    Settings,
    PatchSettings(Value),
    Presets,
    Connections,
    QuickSwitch(QuickSwitch),
    EnsureAssistant,
    RollDice(DiceRoll),
    State {
        character: String,
        chat: String,
    },
    /// The merge patch, the reaction mode, or both.
    PatchState {
        character: String,
        chat: String,
        patch: Option<Value>,
        reaction_mode: Option<ReactionMode>,
    },
    Rollback {
        character: String,
        chat: String,
        target_version: u64,
    },
    Consume {
        character: String,
        chat: String,
    },
    Backups {
        character: Option<String>,
        chat: Option<String>,
    },
    CreateBackup {
        character: String,
        chat: String,
    },
    RestoreBackup {
        file_name: String,
        character: String,
        chat: String,
    },
    ImportCherry {
        data: Value,
        dry_run: bool,
    },
}

#[derive(Debug)]
pub struct Job {
    pub connection: Connection,
    pub kind: JobKind,
}

#[derive(Debug)]
pub enum Effect {
    Health(Result<(), ApiError>),
    Characters(Result<Vec<Character>, ApiError>),
    Chats {
        character: String,
        result: Result<Vec<ChatSummary>, ApiError>,
    },
    Chat {
        file: String,
        result: Result<Chat, ApiError>,
    },
    Earlier {
        file: String,
        result: Result<Chat, ApiError>,
    },
    MessageSaved {
        file: String,
        result: Result<SavedChat, ApiError>,
        local_messages: Vec<Message>,
    },
    Saved {
        file: String,
        result: Result<SavedChat, ApiError>,
        local_messages: Vec<Message>,
    },
    Checkpoint {
        file: String,
        result: Result<CheckpointResponse, ApiError>,
        follow_up: Option<String>,
    },
    Cards {
        file: String,
        result: Result<WidgetCardsResponse, ApiError>,
    },
    WidgetEvent(Result<Value, ApiError>),
    Prompt(Result<PromptAssemble, ApiError>),
    NewChat(Result<Chat, ApiError>),
    Started(Result<Started, ApiError>),
    Stream(StreamFrame),
    Abort(Result<bool, ApiError>),
    Slash(Result<Value, ApiError>),
    Settings(Result<Value, ApiError>),
    Patched(Result<Value, ApiError>),
    Presets(Result<Vec<String>, ApiError>),
    Connections(Result<Connections, ApiError>),
    /// The overview after `POST /api/v1/connections/quick-switch`.
    Switched(Result<Connections, ApiError>),
    Assistant(Result<Assistant, ApiError>),
    Dice(Result<Rolled, ApiError>),
    State {
        file: String,
        result: Result<InteractiveState, ApiError>,
    },
    /// The state after a patch or a rollback.
    StateWritten(Result<InteractiveState, ApiError>),
    Consumed(Result<(), ApiError>),
    Backups(Result<BackupsList, ApiError>),
    BackupCreated(Result<BackupCreated, ApiError>),
    BackupRestored(Result<BackupRestored, ApiError>),
    CherryImported(Result<CherryImportSummary, ApiError>),
    /// A `resource_changed` frame from another device on `/api/v1/events`.
    Remote(ResourceChanged),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    Checking,
    Online,
    Offline(String),
}

/// An automatic retry scheduled by the generation engine (`retry_scheduled`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryNotice {
    pub attempt: u32,
    pub max_retries: u32,
    pub delay_ms: u64,
    pub reason: String,
}

/// The reply being streamed, drawn as the last bubble.
#[derive(Debug, Clone)]
pub struct Live {
    pub generation_id: String,
    /// The server's prompt estimate for this request.
    pub estimated_prompt_tokens: usize,
    pub text: String,
    pub reasoning: String,
    /// Tool calls as they arrive; a run is complete once `ok` is set.
    pub runs: Vec<ToolRun>,
    /// Set while an auto-retry countdown is pending; cleared on the next delta.
    pub retry: Option<RetryNotice>,
    /// True when another device started this generation and we follow it
    /// read-only (stopping still aborts it on the server).
    pub remote: bool,
}

/// A 409 conflict on save: the server's latest chat plus the local messages
/// that failed to save, kept until the user picks a resolution.
#[derive(Debug, Clone)]
pub struct ChatConflictState {
    pub file: String,
    pub current_hash: String,
    pub latest_metadata: Value,
    pub latest_messages: Vec<Message>,
    pub local_messages: Vec<Message>,
}

/// Tabs of the right-hand prompt & payload inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PromptTab {
    #[default]
    Timeline,
    Preset,
    WorldInfo,
    MacroRegex,
    Raw,
}

impl PromptTab {
    pub const ALL: [PromptTab; 5] = [
        PromptTab::Timeline,
        PromptTab::Preset,
        PromptTab::WorldInfo,
        PromptTab::MacroRegex,
        PromptTab::Raw,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Timeline => "时间线",
            Self::Preset => "预设条目",
            Self::WorldInfo => "世界书",
            Self::MacroRegex => "宏与正则",
            Self::Raw => "原始载荷",
        }
    }
}

/// The dice tray of the interactive panel.
#[derive(Debug, Clone, Default)]
pub struct Tray {
    pub formula: String,
    pub label: String,
    pub dc: String,
    pub target_under: String,
    /// 「记入互动事件」: the roll is queued as a `dice_rolled` event.
    pub record_event: bool,
    /// The last roll, drawn as chips until the next one.
    pub last: Option<DiceResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modal {
    None,
    Connection,
    Settings,
    Backups,
    CherryImport,
    EditMessage,
}

/// Sends an effect to the view and wakes it through the async channel. Only
/// called from the API worker / stream / events threads; never mutates GPUI
/// state directly.
#[derive(Debug, Clone)]
struct EffectSender {
    tx: Sender<Effect>,
    wake: Option<async_channel::Sender<()>>,
}

impl EffectSender {
    fn send(&self, effect: Effect) -> bool {
        let sent = self.tx.send(effect).is_ok();
        if sent && let Some(wake) = &self.wake {
            let _ = wake.try_send(());
        }
        sent
    }
}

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

/// Outcome of draining the effect queue.
#[derive(Debug, Clone, Copy, Default)]
pub struct Drain {
    pub any: bool,
    pub stream: bool,
    pub active: bool,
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
            .spawn(move || worker(rx, worker_tx))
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

    /// `POST /api/v1/prompt/assemble` for the open chat.
    pub fn refresh_prompt(&mut self) {
        let Some((character, chat)) = self.scope() else {
            self.notify("先打开一个聊天再查看提示词", true);
            return;
        };
        self.post(JobKind::PromptAssemble {
            character,
            chat,
            preset: self.preset().map(str::to_string),
            generation_type: "normal".to_string(),
        });
    }

    /// Character and chat of the open conversation, when both are known.
    pub fn scope(&self) -> Option<(String, String)> {
        let character = self.character().map(|character| character.name.clone())?;
        let chat = self.chat_file.clone()?;
        Some((character, chat))
    }

    /// Rolls `formula`, or the tray's own when empty. Label, DC and the
    /// target are sent when filled in; recording needs an open chat.
    pub fn roll(&mut self, formula: &str) {
        let Some(formula) = optional(formula).or_else(|| optional(&self.tray.formula)) else {
            self.notify("先输入骰子公式，例如 1d20+3", true);
            return;
        };
        let number = |text: &str| optional(text).map(|text| text.parse::<i64>());
        let (dc, target) = (number(&self.tray.dc), number(&self.tray.target_under));
        if matches!(dc, Some(Err(_))) || matches!(target, Some(Err(_))) {
            self.notify("DC 与目标必须是整数", true);
            return;
        }
        let (character, chat) = self.scope().unzip();
        self.post(JobKind::RollDice(DiceRoll {
            formula,
            label: optional(&self.tray.label),
            dc: dc.and_then(|number| number.ok()),
            target_under: target.and_then(|number| number.ok()),
            character,
            chat,
            record_event: Some(self.tray.record_event),
        }));
    }

    /// Reads the interactive state and native cards of the open chat again.
    pub fn refresh_state(&mut self) {
        if let Some((character, chat)) = self.scope() {
            self.post(JobKind::State {
                character: character.clone(),
                chat: chat.clone(),
            });
            self.post(JobKind::Cards { character, chat });
        }
    }

    pub fn set_reaction_mode(&mut self, mode: ReactionMode) {
        if let Some((character, chat)) = self.scope() {
            self.post(JobKind::PatchState {
                character,
                chat,
                patch: None,
                reaction_mode: Some(mode),
            });
        }
    }

    pub fn rollback(&mut self, target_version: u64) {
        if let Some((character, chat)) = self.scope() {
            self.post(JobKind::Rollback {
                character,
                chat,
                target_version,
            });
        }
    }

    /// Marks every pending event consumed (「清空」).
    pub fn consume(&mut self) {
        if let Some((character, chat)) = self.scope() {
            self.post(JobKind::Consume { character, chat });
        }
    }

    /// 「让 TA 回应」: the pending events are cleared and a reply is asked
    /// for them in one go.
    pub fn react(&mut self) {
        if self.live.is_some() {
            self.notify("生成进行中，先按停止", true);
            return;
        }
        let summaries: Vec<String> = self
            .interactive
            .iter()
            .flat_map(|state| state.pending())
            .filter_map(|event| optional(&event.summary))
            .collect();
        let text = if summaries.is_empty() {
            "请对这些互动事件做出回应。".to_string()
        } else {
            format!("（互动事件：{}）请对此做出回应。", summaries.join("；"))
        };
        self.consume();
        self.start(Some(text));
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

    /// Fetches cold backups for the open chat (or all when none is open).
    pub fn refresh_backups(&mut self) {
        let (character, chat) = self.scope().unzip();
        self.post(JobKind::Backups { character, chat });
    }

    /// Creates an explicit cold backup of the open chat.
    pub fn create_backup(&mut self) {
        let Some((character, chat)) = self.scope() else {
            self.notify("先打开一个聊天再创建冷备份", true);
            return;
        };
        self.post(JobKind::CreateBackup { character, chat });
    }

    /// Restores one cold backup into the open chat; the server first saves a
    /// safety backup of the live chat.
    pub fn restore_backup(&mut self, file_name: &str) {
        let Some((character, chat)) = self.scope() else {
            self.notify("先打开一个聊天再回滚冷备份", true);
            return;
        };
        self.post(JobKind::RestoreBackup {
            file_name: file_name.to_string(),
            character,
            chat,
        });
    }

    /// Sends a Cherry Studio JSON document for a dry-run preview or a real
    /// import (`POST /api/v1/import/cherry-studio`).
    pub fn import_cherry(&mut self, data: Value, dry_run: bool) {
        self.post(JobKind::ImportCherry { data, dry_run });
    }

    fn ensure_events_listener(&mut self) {
        let identity = self.connection.base_url.clone();
        if self.event_cancel.is_some() && self.event_connection.as_deref() == Some(identity.as_str())
        {
            return;
        }
        self.stop_events_listener();
        let cancel = Arc::new(AtomicBool::new(false));
        self.event_cancel = Some(cancel.clone());
        self.event_connection = Some(identity);
        let connection = self.connection.clone();
        let tx = self.effect_tx.clone();
        let revision = self.revision.clone();
        let spawned = std::thread::Builder::new()
            .name("rusttavern-events".to_string())
            .spawn(move || {
                let mut attempt: u32 = 0;
                while !cancel.load(Ordering::Relaxed) {
                    let connected_tx = tx.clone();
                    let reconnecting = attempt > 0;
                    let mut connected_now = false;
                    let since = revision.load(Ordering::Relaxed);
                    let since = (since > 0).then_some(since);
                    let result = Client::new(&connection).stream_events(
                        since,
                        &cancel,
                        |event| match event {
                            GlobalEvent::ResourceChanged(changed) => {
                                if let Some(rev) = changed.revision {
                                    revision.fetch_max(rev, Ordering::Relaxed);
                                }
                                tx.send(Effect::Remote(changed));
                            }
                            GlobalEvent::Resync { current_revision } => {
                                if let Some(rev) = current_revision {
                                    revision.fetch_max(rev, Ordering::Relaxed);
                                }
                                tx.send(Effect::Remote(resync_event()));
                            }
                            GlobalEvent::Other { .. } => {}
                        },
                        || {
                            connected_now = true;
                            if reconnecting {
                                connected_tx.send(Effect::Remote(resync_event()));
                            }
                        },
                    );
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    // Clean EOF (server restart) and transport errors both
                    // back off; otherwise a restarted server would spin.
                    let _ = result;
                    if connected_now {
                        attempt = 0;
                    }
                    sleep_interruptibly(&cancel, backoff_delay(attempt));
                    attempt = attempt.saturating_add(1);
                }
            });
        if spawned.is_err() {
            self.event_cancel = None;
            self.event_connection = None;
        }
    }

    fn stop_events_listener(&mut self) {
        if let Some(cancel) = self.event_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.event_connection = None;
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

    pub fn select_character(&mut self, index: usize) {
        if self.selected == Some(index) || index >= self.characters.len() {
            return;
        }
        self.selected = Some(index);
        self.chat = None;
        self.interactive = None;
        self.cards = None;
        self.prompt = None;
        self.conflict = None;
        self.chat_file = None;
        self.live = None;
        self.optimistic = None;
        let name = self.characters[index].name.clone();
        self.post(JobKind::Chats(name));
    }

    pub fn open_chat(&mut self, file: &str) {
        let Some(character) = self.character().map(|character| character.name.clone()) else {
            return;
        };
        self.chat_file = Some(file.to_string());
        self.chat = None;
        self.interactive = None;
        self.cards = None;
        self.prompt = None;
        self.conflict = None;
        self.live = None;
        self.optimistic = None;
        self.post(JobKind::OpenChat {
            character,
            file: file.to_string(),
            tail: 80,
        });
    }

    /// Loads the page before the current tail window (`?tail=80&before=`).
    pub fn load_earlier(&mut self) {
        let Some((character, file)) = self.scope() else {
            return;
        };
        let Some(chat) = &self.chat else {
            return;
        };
        if !chat.has_more || chat.offset == 0 {
            return;
        }
        self.post(JobKind::LoadEarlier {
            character,
            file,
            before: chat.offset,
        });
    }

    /// Opens the inline edit dialog for a stored message (absolute index).
    pub fn edit_message(&mut self, index: usize, text: String) {
        let Some((character, file)) = self.scope() else {
            return;
        };
        let Some(chat) = &self.chat else {
            return;
        };
        self.post(JobKind::EditMessage {
            character,
            file,
            index,
            text,
            base_hash: chat.chat_hash.clone(),
        });
    }

    /// Deletes a stored message (absolute index) and saves with `base_hash`.
    pub fn delete_message(&mut self, index: usize) {
        let Some((character, file)) = self.scope() else {
            return;
        };
        let Some(chat) = &self.chat else {
            return;
        };
        self.post(JobKind::DeleteMessage {
            character,
            file,
            index,
            base_hash: chat.chat_hash.clone(),
        });
    }

    /// Swipes an assistant message or regenerates after a user message.
    pub fn reroll_message(&mut self, index: usize, is_user: bool) {
        self.checkpoint_then(index, false, if is_user { "regenerate" } else { "swipe" });
    }

    /// Continues the conversation from a stored message.
    pub fn continue_from(&mut self, index: usize) {
        self.checkpoint_then(index, false, "continue");
    }

    /// 「回档到此并存分支」: truncate through `index` and save a branch file.
    pub fn checkpoint_to(&mut self, index: usize) {
        self.checkpoint_then(index, true, "");
    }

    fn checkpoint_then(&mut self, index: usize, save_branch: bool, follow_up: &str) {
        if self.live.is_some() {
            self.notify("生成进行中，先按停止", true);
            return;
        }
        let Some((character, chat_file)) = self.scope() else {
            return;
        };
        self.post(JobKind::Checkpoint {
            character,
            chat_file,
            keep_until_index: index,
            save_branch,
            branch_label: None,
            follow_up: (!follow_up.is_empty()).then(|| follow_up.to_string()),
        });
    }

    /// Conflict action 「加载最新」: drop the conflict and re-read the chat.
    pub fn resolve_conflict_latest(&mut self) {
        self.conflict = None;
        self.refresh_chat();
    }

    /// Conflict action 「保留本地覆盖」: PUT local messages with `current_hash`.
    pub fn resolve_conflict_overwrite(&mut self) {
        let Some(conflict) = self.conflict.clone() else {
            return;
        };
        let Some((character, file)) = self.scope() else {
            return;
        };
        let (user_name, chat_metadata) = self
            .chat
            .as_ref()
            .map(|chat| (Some(chat.user_name.clone()), Some(chat.chat_metadata.clone())))
            .unwrap_or((None, None));
        self.post(JobKind::SaveChat {
            character,
            file,
            messages: conflict.local_messages,
            base_hash: Some(conflict.current_hash),
            user_name,
            chat_metadata,
        });
    }

    /// Conflict action 「另存分支」: write the local version to a new chat file.
    pub fn resolve_conflict_branch(&mut self) {
        let Some(conflict) = self.conflict.clone() else {
            return;
        };
        let Some((character, file)) = self.scope() else {
            return;
        };
        let branch = branch_file_name(&file);
        let (user_name, chat_metadata) = self
            .chat
            .as_ref()
            .map(|chat| (Some(chat.user_name.clone()), Some(chat.chat_metadata.clone())))
            .unwrap_or((None, None));
        self.post(JobKind::SaveChat {
            character,
            file: branch,
            messages: conflict.local_messages,
            base_hash: None,
            user_name,
            chat_metadata,
        });
    }

    /// Runs a native widget card action (`POST /api/v1/interactive/events`).
    pub fn trigger_card_action(&mut self, action: &WidgetCardAction) {
        let Some((character, chat)) = self.scope() else {
            return;
        };
        let body = card_event_body(action, &character, &chat);
        self.post(JobKind::WidgetEvent { body });
    }

    pub fn new_chat(&mut self) {
        let Some(character) = self.character() else {
            return;
        };
        self.post(JobKind::NewChat(character.name.clone()));
    }

    /// The composer's text: a `/command` goes to the slash executor, anything
    /// else starts a generation.
    pub fn submit(&mut self) {
        let text = std::mem::take(&mut self.composer);
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let Some(character) = self.character() else {
            self.notify("先在左侧选择角色", true);
            return;
        };
        let Some(chat) = self.chat_file.clone() else {
            self.notify("这个角色还没有聊天", true);
            return;
        };
        if text.starts_with('/') && !text.starts_with("//") {
            self.post(JobKind::Slash {
                character: character.name.clone(),
                chat,
                command: text.to_string(),
            });
        } else {
            self.start(Some(text.to_string()));
        }
    }

    /// Starts a generation; `text` is the user message of a `normal` send.
    pub fn start(&mut self, text: Option<String>) {
        self.start_operation(self.operation, text);
    }

    /// Starts a generation with an explicit operation (message actions use
    /// `swipe`, `regenerate` and `continue` directly).
    fn start_operation(&mut self, operation: &str, text: Option<String>) {
        if self.live.is_some() {
            self.notify("生成进行中，先按停止", true);
            return;
        }
        let Some(character) = self.character().map(|character| character.name.clone()) else {
            return;
        };
        let Some(chat) = self.chat_file.clone() else {
            self.notify("这个角色还没有聊天", true);
            return;
        };
        if let (Some(text), Some(history)) = (text.clone(), self.chat.as_mut())
            && operation == "normal"
        {
            history.messages.push(Message {
                name: if history.user_name.is_empty() {
                    "User".to_string()
                } else {
                    history.user_name.clone()
                },
                is_user: true,
                mes: text.clone(),
                ..Default::default()
            });
            self.optimistic = Some(history.messages.len() - 1);
        }
        let text = text.filter(|_| operation == "normal");
        self.post(JobKind::Start {
            character,
            chat,
            operation: operation.to_string(),
            text,
            tools: self.enable_tools,
        });
    }

    pub fn abort(&mut self) {
        let Some(id) = self.live.as_ref().map(|live| live.generation_id.clone()) else {
            return;
        };
        self.post(JobKind::Abort(Some(id)));
    }

    /// Reads a generation's stream on its own thread, so aborts and other
    /// requests keep flowing while it runs.
    fn follow(&mut self, started: Started) {
        let Started {
            generation_id,
            estimated_prompt_tokens,
        } = started;
        self.follow_stream(generation_id, estimated_prompt_tokens, false);
    }

    /// Follows another device's live generation read-only, so this desktop
    /// watches the phone's reply through the same 33 ms coalescer.
    fn follow_remote(&mut self, generation_id: &str) {
        if self.live.is_some() {
            return;
        }
        self.follow_stream(generation_id.to_string(), 0, true);
    }

    fn follow_stream(
        &mut self,
        generation_id: String,
        estimated_prompt_tokens: usize,
        remote: bool,
    ) {
        let connection = self.connection.clone();
        let tx = self.effect_tx.clone();
        self.live = Some(Live {
            generation_id: generation_id.clone(),
            estimated_prompt_tokens,
            text: String::new(),
            reasoning: String::new(),
            runs: Vec::new(),
            retry: None,
            remote,
        });
        std::thread::Builder::new()
            .name("rusttavern-stream".to_string())
            .spawn(move || {
                let result = Client::new(&connection).stream(
                    &generation_id,
                    &AtomicBool::new(false),
                    |frame| {
                        let _ = tx.send(Effect::Stream(frame));
                    },
                );
                if let Err(error) = result {
                    let _ = tx.send(Effect::Stream(StreamFrame::Error {
                        code: "stream".to_string(),
                        message: error.to_string(),
                    }));
                }
            })
            .expect("spawn a stream reader");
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

    fn apply(&mut self, effect: Effect) {
        match effect {
            Effect::Health(Ok(())) => {
                self.link = Link::Online;
                self.ensure_events_listener();
                self.post(JobKind::Characters);
                self.post(JobKind::Presets);
                self.post(JobKind::Settings);
                self.post(JobKind::Connections);
            }
            Effect::Health(Err(error)) => self.link = Link::Offline(error.to_string()),
            Effect::Characters(Ok(characters)) => {
                self.characters = characters;
                // A just-created assistant topic: select its card, open that chat.
                if let Some((name, file)) = self.assistant_target.take() {
                    if let Some(index) = self.characters.iter().position(|c| c.name == name) {
                        self.select_character(index);
                        if let Some(file) = file {
                            self.open_chat(&file);
                        }
                    }
                    return;
                }
                if self.selected.is_none() && !self.characters.is_empty() {
                    let index = self.characters.len() - 1;
                    self.selected = Some(index);
                    let name = self.characters[index].name.clone();
                    self.post(JobKind::Chats(name));
                }
            }
            Effect::Characters(Err(error)) => self.notify(error.to_string(), true),
            Effect::Chats { character, result } => match result {
                Ok(chats) => {
                    // A list for a character that is no longer selected is stale.
                    if self.character().map(|c| c.name.as_str()) == Some(character.as_str()) {
                        self.chats = chats;
                        let known = self
                            .chat_file
                            .as_deref()
                            .is_some_and(|file| self.chats.iter().any(|chat| chat.file_name == file));
                        // The most recent chat opens first, as in every chat app.
                        if !known
                            && let Some(next) = self.chats.iter().max_by_key(|chat| chat.date)
                        {
                            self.open_chat(&next.file_name.clone());
                        }
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Chat { file, result } => match result {
                Ok(chat) => {
                    if self.chat_file.as_deref() == Some(file.as_str()) {
                        self.chat = Some(chat);
                        self.optimistic = None;
                        // Dice, tools and patches may have changed it since.
                        self.refresh_state();
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Earlier { file, result } => match result {
                Ok(page) => {
                    if self.chat_file.as_deref() == Some(file.as_str())
                        && let Some(chat) = &mut self.chat
                    {
                        let mut messages = page.messages;
                        messages.append(&mut chat.messages);
                        chat.messages = messages;
                        chat.offset = page.offset;
                        chat.has_more = page.has_more;
                        chat.total_messages = page.total_messages;
                        if !page.chat_hash.is_empty() {
                            chat.chat_hash = page.chat_hash;
                        }
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::MessageSaved {
                file,
                result,
                local_messages,
            }
            | Effect::Saved {
                file,
                result,
                local_messages,
            } => self.apply_saved(file, result, local_messages),
            Effect::Checkpoint {
                file,
                result,
                follow_up,
            } => match result {
                Ok(response) => {
                    if let Some(branch) = &response.branch_file {
                        self.notify(format!("已回档并存分支：{branch}"), false);
                        if let Some(character) = self.character().map(|c| c.name.clone()) {
                            self.post(JobKind::Chats(character));
                        }
                    } else {
                        self.notify(
                            format!("已回档，保留 {} 条消息", response.remaining_messages),
                            false,
                        );
                    }
                    if self.chat_file.as_deref() == Some(file.as_str())
                        && let Some(chat) = &mut self.chat
                    {
                        chat.chat_hash = response.chat_hash;
                    }
                    self.refresh_chat();
                    self.refresh_state();
                    if let Some(operation) = follow_up {
                        self.start_operation(&operation, None);
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Cards { file, result } => match result {
                Ok(cards) => {
                    if self.chat_file.as_deref() == Some(file.as_str()) {
                        self.cards = Some(cards);
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::WidgetEvent(result) => match result {
                Ok(_) => self.refresh_state(),
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Prompt(result) => match result {
                Ok(prompt) => self.prompt = Some(prompt),
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Dice(Ok(rolled)) => {
                self.tray.last = Some(rolled.result);
                if rolled.widget_event.is_some() {
                    self.refresh_state();
                }
            }
            Effect::Dice(Err(error)) => self.notify(error.to_string(), true),
            Effect::State { file, result } => match result {
                Ok(state) => {
                    // The answer for a chat that was left meanwhile is dropped.
                    if self.chat_file.as_deref() == Some(file.as_str()) {
                        self.interactive = Some(state);
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::StateWritten(Ok(state)) => self.interactive = Some(state),
            Effect::StateWritten(Err(error)) => self.notify(error.to_string(), true),
            // Consuming flips no more than the flags; the server's word is
            // taken for those until the state is read back.
            Effect::Consumed(result) => match result {
                Ok(()) => {
                    if let Some(state) = &mut self.interactive {
                        for event in &mut state.widget_events {
                            event.consumed = true;
                        }
                    }
                    self.refresh_state();
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Connections(Ok(connections)) => self.connections = Some(connections),
            Effect::Switched(Ok(connections)) => {
                self.connections = Some(connections);
                self.post(JobKind::Settings);
                self.post(JobKind::Presets);
            }
            Effect::Connections(Err(error)) | Effect::Switched(Err(error)) => {
                self.notify(error.to_string(), true)
            }
            Effect::Assistant(Ok(assistant)) => {
                self.assistant_target = Some((assistant.character.name, assistant.chat));
                self.post(JobKind::Characters);
            }
            Effect::Assistant(Err(error)) => self.notify(error.to_string(), true),
            Effect::Started(Ok(started)) => self.follow(started),
            Effect::NewChat(Ok(chat)) => {
                let file = chat.file_name.clone();
                if let Some(character) = self.character() {
                    let name = character.name.clone();
                    self.post(JobKind::Chats(name));
                }
                if !file.is_empty() {
                    self.open_chat(&file);
                }
            }
            Effect::NewChat(Err(error)) => self.notify(error.to_string(), true),
            Effect::Started(Err(error)) => {
                self.withdraw_optimistic();
                self.notify(error.to_string(), true);
            }
            Effect::Abort(result) => match result {
                Ok(true) => {}
                Ok(false) => self.notify("没有正在进行的生成", false),
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Stream(StreamFrame::Started) => {}
            Effect::Stream(StreamFrame::Delta { text, reasoning }) => {
                if let Some(live) = &mut self.live {
                    live.retry = None;
                    live.text.push_str(&text);
                    live.reasoning.push_str(&reasoning);
                }
            }
            Effect::Stream(StreamFrame::RetryScheduled {
                attempt,
                max_retries,
                delay_ms,
                reason,
                ..
            }) => {
                if let Some(live) = &mut self.live {
                    live.retry = Some(RetryNotice {
                        attempt,
                        max_retries,
                        delay_ms,
                        reason,
                    });
                }
            }
            Effect::Stream(StreamFrame::Done {
                text,
                message_index,
            }) => {
                let Some(live) = self.live.take() else {
                    return;
                };
                self.optimistic = None;
                match message_index {
                    // Impersonate persists nothing: the draft goes to the composer.
                    None => self.composer = text,
                    Some(index) => {
                        let reasoning = (!live.reasoning.is_empty()).then_some(live.reasoning);
                        if let Some(history) = &mut self.chat
                            && index >= history.offset
                        {
                            land(history, index - history.offset, text, reasoning);
                        }
                    }
                }
                // The stored message carries model, tokens, swipes and tool
                // runs; tools may also have patched the interactive state.
                self.refresh_chat();
                self.refresh_state();
            }
            Effect::Stream(StreamFrame::ToolCallRequest {
                call_id,
                name,
                arguments,
                ..
            }) => {
                if let Some(live) = &mut self.live {
                    live.runs.push(ToolRun {
                        call_id,
                        name,
                        arguments,
                        ..ToolRun::default()
                    });
                }
            }
            Effect::Stream(StreamFrame::ToolResult {
                call_id,
                name,
                ok,
                content,
                data,
                card_kind,
            }) => {
                let Some(live) = &mut self.live else {
                    return;
                };
                match live.runs.iter_mut().find(|run| run.call_id == call_id) {
                    Some(run) => {
                        run.ok = Some(ok);
                        run.content = content;
                        run.data = data;
                        run.card_kind = card_kind;
                    }
                    // The result of a call whose request this client never saw.
                    None => live.runs.push(ToolRun {
                        call_id,
                        name,
                        ok: Some(ok),
                        content,
                        data,
                        card_kind,
                        arguments: String::new(),
                    }),
                }
            }
            Effect::Stream(StreamFrame::Error { .. }) => {
                // Sent by the stream thread when the socket itself failed.
                self.live = None;
                self.withdraw_optimistic();
            }
            Effect::Slash(Ok(response)) => self.slash_done(response),
            Effect::Slash(Err(error)) => self.notify(error.to_string(), true),
            Effect::Settings(Ok(settings)) | Effect::Patched(Ok(settings)) => {
                self.settings = Some(settings);
            }
            Effect::Settings(Err(error)) | Effect::Patched(Err(error)) => {
                self.notify(error.to_string(), true)
            }
            Effect::Presets(Ok(presets)) => self.presets = presets,
            Effect::Presets(Err(error)) => self.notify(error.to_string(), true),
            Effect::Backups(Ok(list)) => {
                self.backups = list.backups;
                self.backups_error = None;
            }
            Effect::Backups(Err(error)) => self.backups_error = Some(error.to_string()),
            Effect::BackupCreated(Ok(created)) => {
                if created.created {
                    self.notify("已创建冷备份", false);
                } else {
                    self.notify(format!("创建冷备份失败：{}", "server reported no backup"), true);
                }
                self.refresh_backups();
            }
            Effect::BackupCreated(Err(error)) => self.notify(error.to_string(), true),
            Effect::BackupRestored(Ok(restored)) => {
                if restored.restored {
                    self.notify(
                        format!(
                            "已回滚 {} / {}（{} 条消息）",
                            restored.character, restored.chat, restored.message_count
                        ),
                        false,
                    );
                } else {
                    self.notify("回滚没有生效", true);
                }
                self.refresh_backups();
                self.refresh_chat();
                self.refresh_state();
            }
            Effect::BackupRestored(Err(error)) => self.notify(error.to_string(), true),
            Effect::CherryImported(Ok(summary)) => {
                if !summary.dry_run {
                    self.notify(
                        format!(
                            "Cherry Studio 导入完成：{} 个助手、{} 个话题、{} 条消息",
                            summary.assistants_imported,
                            summary.topics_imported,
                            summary.messages_imported
                        ),
                        false,
                    );
                    self.post(JobKind::Characters);
                    if let Some(character) = self.character().map(|c| c.name.clone()) {
                        self.post(JobKind::Chats(character));
                    }
                }
                self.cherry_preview = Some(summary);
            }
            Effect::CherryImported(Err(error)) => self.notify(error.to_string(), true),
            Effect::Remote(changed) => self.apply_remote_change(changed),
        }
    }

    /// Refreshes the affected slice when another device edits data, skipping
    /// our own echo. Zero polling: only arrives on real `resource_changed`.
    fn apply_remote_change(&mut self, changed: ResourceChanged) {
        if let Some(revision) = changed.revision {
            self.last_revision = self.last_revision.max(revision);
        }
        if changed.origin_client_id.as_deref() == Some(crate::api::client_id()) {
            return;
        }
        if changed.resource == "resync" || changed.action == "resync" {
            self.resync();
            return;
        }
        match changed.resource.as_str() {
            "settings" => self.post(JobKind::Settings),
            "connections" => self.post(JobKind::Connections),
            "preset" | "presets" => self.post(JobKind::Presets),
            "character" => {
                self.post(JobKind::Characters);
                if let Some(character) = self.character().map(|c| c.name.clone()) {
                    self.post(JobKind::Chats(character));
                }
            }
            "chat" => {
                let current_character = self.character().map(|c| c.name.clone());
                let current_file = self.chat_file.clone();
                let target_character = changed.target.as_deref().and_then(|target| {
                    chat_target_character(target, current_character.as_deref())
                });
                if let Some(character) = target_character {
                    self.post(JobKind::Chats(character.to_string()));
                }
                let touches_open = chat_target_touches_open(
                    changed.target.as_deref(),
                    current_character.as_deref(),
                    current_file.as_deref(),
                );
                if changed.action == "generation_started" {
                    // Another device started a reply in the open chat: follow
                    // its stream read-only so this desktop watches it live.
                    if touches_open
                        && let Some(generation_id) = changed
                            .generation_id
                            .as_deref()
                            .filter(|id| !id.is_empty())
                    {
                        self.follow_remote(generation_id);
                    }
                    return;
                }
                if touches_open {
                    self.refresh_chat();
                    self.refresh_state();
                }
            }
            "backup" => {
                if self.modal == Modal::Backups {
                    self.refresh_backups();
                }
            }
            "interactive" | "state" | "cards" => self.refresh_state(),
            "worldinfo" | "group" | "groups" | "variables" | "quick_replies" | "extensions" => {
                self.refresh_active();
                if self.prompt_panel {
                    self.refresh_prompt();
                }
            }
            // personas / regex and future resources are not modelled by this
            // client; refresh the visible slices safely.
            _ => self.refresh_active(),
        }
    }

    /// Applies the answer of a `PUT /api/v1/chats/...`: a save or a 409
    /// conflict that the inline conflict bar resolves.
    fn apply_saved(
        &mut self,
        file: String,
        result: Result<SavedChat, ApiError>,
        local_messages: Vec<Message>,
    ) {
        match result {
            Ok(saved) => {
                let is_branch = saved.file_name != file;
                self.conflict = None;
                if is_branch {
                    self.notify(format!("已另存分支：{}", saved.file_name), false);
                    if let Some(character) = self.character().map(|c| c.name.clone()) {
                        self.post(JobKind::Chats(character));
                    }
                    return;
                }
                if let Some(chat) = &mut self.chat
                    && self.chat_file.as_deref() == Some(file.as_str())
                {
                    chat.chat_hash = saved.chat_hash;
                }
                self.notify("已保存", false);
                self.refresh_chat();
                self.refresh_state();
            }
            Err(error) => {
                if let Some(conflict) = error.conflict()
                    && self.chat_file.as_deref() == Some(file.as_str())
                {
                    self.conflict = Some(ChatConflictState {
                        file,
                        current_hash: conflict.current_hash,
                        latest_metadata: conflict.latest_metadata,
                        latest_messages: conflict.latest_messages,
                        local_messages,
                    });
                    self.notify("检测到冲突：聊天已在其他设备更新", true);
                    return;
                }
                self.notify(error.to_string(), true);
            }
        }
    }

    /// Refreshes the character and chat lists plus the open chat.
    fn refresh_active(&mut self) {
        self.post(JobKind::Characters);
        if let Some(character) = self.character().map(|c| c.name.clone()) {
            self.post(JobKind::Chats(character));
        }
        self.refresh_chat();
        self.refresh_state();
    }

    /// Re-reads every slice after a reconnect or an explicit resync.
    fn resync(&mut self) {
        self.post(JobKind::Presets);
        self.post(JobKind::Settings);
        self.post(JobKind::Connections);
        self.refresh_active();
    }

    /// `POST /api/v1/slash/execute`'s outcome: the chat when it changed, the
    /// generation `/trigger` and friends started, and what went wrong.
    fn slash_done(&mut self, response: Value) {
        let result = &response["result"];
        if let Some(chat) = response.get("chat")
            && let Ok(chat) = serde_json::from_value::<Chat>(chat.clone())
            && self.chat_file.as_deref() == Some(chat.file_name.as_str())
        {
            self.chat = Some(chat);
        }
        if result["is_error"].as_bool() == Some(true) {
            let message = result["error_message"].as_str().unwrap_or_default();
            self.notify(format!("命令失败：{message}"), true);
            return;
        }
        for warning in result["warnings"].as_array().into_iter().flatten() {
            if let Some(warning) = warning.as_str() {
                self.notify(warning.to_string(), true);
            }
        }
        // `Effect` is externally tagged: `{"Generation": {"id": ..}}`.
        if let Some(id) = started_generation(result) {
            // A slash command gives the id only; there is no token estimate.
            self.follow(Started {
                generation_id: id.to_string(),
                estimated_prompt_tokens: 0,
            });
        }
    }

    fn withdraw_optimistic(&mut self) {
        if let (Some(index), Some(history)) = (self.optimistic, self.chat.as_mut())
            && index < history.messages.len()
        {
            history.messages.truncate(index);
        }
        self.optimistic = None;
    }

    fn refresh_chat(&mut self) {
        if let (Some(character), Some(file)) = (self.character(), self.chat_file.clone()) {
            let tail = self
                .chat
                .as_ref()
                .map_or(80, |chat| (chat.offset + chat.messages.len()).max(80));
            self.post(JobKind::OpenChat {
                character: character.name.clone(),
                file,
                tail,
            });
        }
    }
}

/// Synthetic change sent after the event stream reconnects: events missed
/// while disconnected are recovered by refreshing every visible slice.
fn resync_event() -> ResourceChanged {
    ResourceChanged {
        resource: "resync".to_string(),
        action: "reconnected".to_string(),
        target: None,
        origin_client_id: None,
        generation_id: None,
        timestamp: String::new(),
        revision: None,
    }
}

/// Branch chat file next to `file`: `<stem>-branch-<unix_secs>.jsonl`.
fn branch_file_name(file: &str) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let stem = file.strip_suffix(".jsonl").unwrap_or(file);
    format!("{stem}-branch-{secs}.jsonl")
}

/// Request body of `POST /api/v1/interactive/events` for a card action:
/// the action's payload plus the character/chat locator.
fn card_event_body(action: &WidgetCardAction, character: &str, chat: &str) -> Value {
    match &action.payload {
        Value::Object(map) => {
            let mut body = map.clone();
            body.insert("character".to_string(), Value::String(character.to_string()));
            body.insert("chat".to_string(), Value::String(chat.to_string()));
            if !body.contains_key("event") {
                body.insert("event".to_string(), Value::String(action.id.clone()));
            }
            if !body.contains_key("summary") {
                body.insert(
                    "summary".to_string(),
                    Value::String(action.summary.clone()),
                );
            }
            if !body.contains_key("source") {
                body.insert(
                    "source".to_string(),
                    Value::String("native_cards".to_string()),
                );
            }
            Value::Object(body)
        }
        _ => serde_json::json!({
            "character": character,
            "chat": chat,
            "source": "native_cards",
            "event": action.id,
            "summary": action.summary,
        }),
    }
}

/// Exponential reconnect backoff: 1s, 2s, 4s, 8s, 16s, then 30s.
fn backoff_delay(attempt: u32) -> Duration {
    Duration::from_secs((1u64 << attempt.min(5)).min(30))
}

/// Sleeps for `delay`, waking early when the listener is cancelled.
fn sleep_interruptibly(cancel: &AtomicBool, delay: Duration) {
    let deadline = Instant::now() + delay;
    while !cancel.load(Ordering::Relaxed) {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        std::thread::sleep((deadline - now).min(Duration::from_millis(100)));
    }
}

/// Character named by a backend chat target (`"{character}/{file_name}"`);
/// a bare target keeps the selected character.
fn chat_target_character<'a>(target: &'a str, fallback: Option<&'a str>) -> Option<&'a str> {
    target
        .split_once('/')
        .map_or(fallback, |(character, _)| Some(character))
}

/// Whether a backend chat target names the open conversation. A bare target
/// matches either side for legacy payloads without a character prefix.
fn chat_target_touches_open(
    target: Option<&str>,
    character: Option<&str>,
    file: Option<&str>,
) -> bool {
    let Some(target) = target else {
        return true;
    };
    match target.split_once('/') {
        Some((target_character, target_file)) => {
            (Some(target_character), Some(target_file)) == (character, file)
        }
        None => Some(target) == character || Some(target) == file,
    }
}

/// The id of the generation a slash command started, if it started one.
fn started_generation(result: &Value) -> Option<&str> {
    result["effects"]
        .as_array()?
        .iter()
        .filter_map(|effect| effect.get("Generation"))
        .find_map(|generation| generation.get("id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

/// Puts a finished reply where the server stored it: `index` inside the
/// history replaces that message (swipe, regenerate, continue), one past
/// the end appends the new reply.
fn land(history: &mut Chat, index: usize, text: String, reasoning: Option<String>) {
    if index < history.messages.len() {
        history.messages[index].mes = text;
        history.messages[index].extra = None;
    } else {
        history.messages.push(Message {
            name: history.character_name.clone(),
            mes: text,
            extra: Some(MessageExtra {
                reasoning,
                ..Default::default()
            }),
            ..Default::default()
        });
    }
}

/// Runs every job to completion, one at a time, in the order posted. The
/// server is local; requests take milliseconds, and a slow one only delays
/// the ones behind it, never the UI.
fn worker(rx: Receiver<Job>, tx: EffectSender) {
    for Job { connection, kind } in rx {
        let client = Client::new(&connection);
        let effect = match kind {
            JobKind::Health => Effect::Health(client.health()),
            JobKind::WaitServer => {
                Effect::Health(client.wait_health(std::time::Duration::from_secs(30)))
            }
            JobKind::Characters => Effect::Characters(client.characters()),
            JobKind::Chats(name) => Effect::Chats {
                result: client.chats(&name),
                character: name,
            },
            JobKind::OpenChat {
                character,
                file,
                tail,
            } => Effect::Chat {
                file: file.clone(),
                result: client.chat_page(&character, &file, Some(tail), None),
            },
            JobKind::LoadEarlier {
                character,
                file,
                before,
            } => Effect::Earlier {
                file: file.clone(),
                result: client.chat_page(&character, &file, Some(80), Some(before)),
            },
            JobKind::EditMessage {
                character,
                file,
                index,
                text,
                base_hash,
            } => {
                let mut local_messages = Vec::new();
                let result = match client.chat(&character, &file) {
                    Ok(mut full) => {
                        if index < full.messages.len() {
                            full.messages[index].mes = text;
                        }
                        local_messages = full.messages.clone();
                        client.save_chat(
                            &character,
                            &file,
                            &full.messages,
                            Some(&base_hash),
                            Some(&full.user_name),
                            Some(&full.chat_metadata),
                        )
                    }
                    Err(error) => Err(error),
                };
                Effect::MessageSaved {
                    file,
                    result,
                    local_messages,
                }
            }
            JobKind::DeleteMessage {
                character,
                file,
                index,
                base_hash,
            } => {
                let mut local_messages = Vec::new();
                let result = match client.chat(&character, &file) {
                    Ok(mut full) => {
                        if index < full.messages.len() {
                            full.messages.remove(index);
                        }
                        local_messages = full.messages.clone();
                        client.save_chat(
                            &character,
                            &file,
                            &full.messages,
                            Some(&base_hash),
                            Some(&full.user_name),
                            Some(&full.chat_metadata),
                        )
                    }
                    Err(error) => Err(error),
                };
                Effect::MessageSaved {
                    file,
                    result,
                    local_messages,
                }
            }
            JobKind::SaveChat {
                character,
                file,
                messages,
                base_hash,
                user_name,
                chat_metadata,
            } => {
                let result = client.save_chat(
                    &character,
                    &file,
                    &messages,
                    base_hash.as_deref(),
                    user_name.as_deref(),
                    chat_metadata.as_ref(),
                );
                Effect::Saved {
                    file,
                    result,
                    local_messages: messages,
                }
            }
            JobKind::Checkpoint {
                character,
                chat_file,
                keep_until_index,
                save_branch,
                branch_label,
                follow_up,
            } => Effect::Checkpoint {
                file: chat_file.clone(),
                result: client.checkpoint(&CheckpointRequest {
                    character,
                    chat_file,
                    keep_until_index,
                    save_branch,
                    branch_label,
                }),
                follow_up,
            },
            JobKind::Cards { character, chat } => Effect::Cards {
                file: chat.clone(),
                result: client.cards(&character, &chat),
            },
            JobKind::WidgetEvent { body } => Effect::WidgetEvent(client.post_interactive_event(&body)),
            JobKind::PromptAssemble {
                character,
                chat,
                preset,
                generation_type,
            } => {
                let body = serde_json::json!({
                    "character": character,
                    "chat": chat,
                    "preset": preset,
                    "generation_type": generation_type,
                });
                Effect::Prompt(client.assemble_prompt(&body))
            }
            JobKind::NewChat(name) => Effect::NewChat(client.create_chat(&name)),
            JobKind::Start {
                character,
                chat,
                operation,
                text,
                tools,
            } => Effect::Started(client.start(
                &character,
                &chat,
                &operation,
                text.as_deref(),
                Some(tools),
            )),
            JobKind::Connections => Effect::Connections(client.connections()),
            JobKind::QuickSwitch(switch) => Effect::Switched(client.quick_switch(&switch)),
            JobKind::EnsureAssistant => Effect::Assistant(client.ensure_assistant(true)),
            JobKind::RollDice(roll) => Effect::Dice(client.roll_dice(&roll)),
            JobKind::State { character, chat } => Effect::State {
                file: chat.clone(),
                result: client.interactive_state(&character, &chat),
            },
            JobKind::PatchState {
                character,
                chat,
                patch,
                reaction_mode,
            } => Effect::StateWritten(client.patch_interactive_state(
                &character,
                &chat,
                patch.as_ref(),
                reaction_mode,
            )),
            JobKind::Rollback {
                character,
                chat,
                target_version,
            } => Effect::StateWritten(client.rollback_interactive_state(
                &character,
                &chat,
                target_version,
            )),
            JobKind::Consume { character, chat } => Effect::Consumed(
                client
                    .consume_widget_events(&character, &chat, None)
                    .map(|_| ()),
            ),
            JobKind::Abort(id) => Effect::Abort(client.abort(id.as_deref())),
            JobKind::Slash {
                character,
                chat,
                command,
            } => Effect::Slash(client.slash(&character, &chat, &command)),
            JobKind::Settings => Effect::Settings(client.settings()),
            JobKind::PatchSettings(patch) => Effect::Patched(client.patch_settings(patch)),
            JobKind::Presets => Effect::Presets(client.presets()),
            JobKind::Backups { character, chat } => {
                Effect::Backups(client.backups(character.as_deref(), chat.as_deref()))
            }
            JobKind::CreateBackup { character, chat } => {
                Effect::BackupCreated(client.create_backup(&character, &chat))
            }
            JobKind::RestoreBackup {
                file_name,
                character,
                chat,
            } => Effect::BackupRestored(client.restore_backup(&file_name, &character, &chat)),
            JobKind::ImportCherry { data, dry_run } => {
                Effect::CherryImported(client.import_cherry_studio(&data, dry_run))
            }
        };
        if !tx.send(effect) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `/trigger` answers with the generation it started.
    #[test]
    fn a_slash_result_names_its_generation_once() {
        let response = json!({
            "result": {
                "pipe": "",
                "is_error": false,
                "warnings": [],
                "effects": [ { "Hide": { "message": 2, "hidden": true } },
                             { "Generation": { "id": "g-7", "generation_type": "normal", "text": "" } } ]
            }
        });
        assert_eq!(started_generation(&response["result"]), Some("g-7"));
        assert_eq!(
            started_generation(&json!({"effects": [{"Hide": {"message": 2}}]})),
            None
        );
        assert_eq!(started_generation(&json!({})), None);
    }

    #[test]
    fn dice_groups_keep_the_kept_faces_and_skip_constants() {
        let rolled: Rolled = serde_json::from_value(json!({
            "result": { "formula": "2d20kh1+5", "total": 19,
                "terms": [
                    { "kind": "dice", "expression": "2d20kh1", "rolls": [4, 14], "kept_indices": [1], "subtotal": 14 },
                    { "kind": "constant", "expression": "5", "rolls": [], "kept_indices": [], "subtotal": 5 },
                    { "kind": "dice", "expression": "1d6", "rolls": [3], "kept_indices": [], "subtotal": 3 }
                ] }
        }))
        .unwrap();
        assert_eq!(
            dice_groups(&rolled.result),
            vec![
                vec![
                    Die {
                        value: 4,
                        kept: false,
                        sides: 20
                    },
                    Die {
                        value: 14,
                        kept: true,
                        sides: 20
                    },
                ],
                vec![Die {
                    value: 3,
                    kept: true,
                    sides: 6
                }],
            ]
        );
        assert!(dice_groups(&DiceResult::default()).is_empty());
        assert_eq!(sides("1D8r<3"), 8);
        assert_eq!(sides("bonus"), 0);
    }

    #[test]
    fn every_menu_pick_is_a_quick_switch_of_that_one_field() {
        let only = |choice: Choice| serde_json::to_value(App::switch_for(choice)).unwrap();
        assert_eq!(
            only(Choice::Profile("p1".to_string())),
            json!({ "profile_id": "p1" })
        );
        assert_eq!(
            only(Choice::Model("m".to_string())),
            json!({ "model": "m" })
        );
        assert_eq!(
            only(Choice::Effort("high")),
            json!({ "reasoning_effort": "high" })
        );
        assert_eq!(only(Choice::Effort("")), json!({ "reasoning_effort": "" }));
        assert_eq!(
            only(Choice::Thoughts(false)),
            json!({ "show_thoughts": false })
        );
    }

    #[test]
    fn the_model_menu_lists_the_active_profiles_cache_else_the_model_in_use() {
        assert!(models(None).is_empty());
        let overview = |cache: Vec<&str>| -> Connections {
            serde_json::from_value(json!({
                "active_profile_id": "p1",
                "active": { "model": "b" },
                "profiles": [{ "id": "p1", "name": "P", "format": "openai_compat", "url": "", "model": "b", "models_cache": cache }]
            }))
            .unwrap()
        };
        assert_eq!(models(Some(&overview(vec!["a", "b"]))), ["a", "b"]);
        assert_eq!(models(Some(&overview(vec![]))), ["b"]);
    }

    #[test]
    fn a_tool_result_completes_its_request_and_an_orphan_result_is_kept() {
        let mut app = App::new();
        app.live = Some(Live {
            generation_id: "g".to_string(),
            estimated_prompt_tokens: 0,
            text: String::new(),
            reasoning: String::new(),
            retry: None,
            remote: false,
            runs: vec![ToolRun {
                call_id: "c1".to_string(),
                name: "roll_dice".to_string(),
                arguments: "{}".to_string(),
                ..ToolRun::default()
            }],
        });
        let result = |call_id: &str, name: &str, ok: bool| StreamFrame::ToolResult {
            call_id: call_id.to_string(),
            name: name.to_string(),
            ok,
            content: String::new(),
            data: json!({ "total": 17 }),
            card_kind: Some("dice".to_string()),
        };
        app.apply(Effect::Stream(result("c1", "roll_dice", true)));
        app.apply(Effect::Stream(result("c9", "update_state", false)));
        let runs = &app.live.as_ref().unwrap().runs;
        assert_eq!(runs.len(), 2);
        assert_eq!(
            (
                runs[0].ok,
                runs[0].arguments.as_str(),
                runs[0].card_kind.as_deref()
            ),
            (Some(true), "{}", Some("dice"))
        );
        assert_eq!(runs[0].data["total"], 17);
        assert_eq!(
            (runs[1].name.as_str(), runs[1].ok),
            ("update_state", Some(false))
        );
    }
    #[test]
    fn operation_labels_round_trip() {
        assert_eq!(operation_label("swipe"), "重摇 Swipe");
        assert_eq!(operation_label("nope"), "发送");
    }

    #[test]
    fn a_retry_notice_is_set_and_cleared_by_the_next_delta() {
        let mut app = App::new();
        app.live = Some(Live {
            generation_id: "g".to_string(),
            estimated_prompt_tokens: 0,
            text: String::new(),
            reasoning: String::new(),
            runs: Vec::new(),
            retry: None,
            remote: false,
        });
        app.apply(Effect::Stream(StreamFrame::RetryScheduled {
            attempt: 1,
            max_retries: 3,
            delay_ms: 1500,
            reason: "输出为空".to_string(),
            observed_tokens: None,
        }));
        let retry = app.live.as_ref().and_then(|live| live.retry.clone());
        assert_eq!(
            retry,
            Some(RetryNotice {
                attempt: 1,
                max_retries: 3,
                delay_ms: 1500,
                reason: "输出为空".to_string(),
            })
        );
        app.apply(Effect::Stream(StreamFrame::Delta {
            text: "好".to_string(),
            reasoning: String::new(),
        }));
        assert!(app.live.as_ref().is_some_and(|live| live.retry.is_none()));
    }

    #[test]
    fn remote_resource_changes_ignore_self_and_refresh_the_affected_slice() {
        let mut app = App::new();
        let before = app.pending;
        app.apply(Effect::Remote(ResourceChanged {
            resource: "settings".to_string(),
            action: "updated".to_string(),
            target: Some("user".to_string()),
            origin_client_id: Some(crate::api::client_id().to_string()),
            generation_id: None,
            timestamp: "t".to_string(),
            revision: Some(1),
        }));
        assert_eq!(app.pending, before, "own echo must not trigger a refresh");

        app.apply(Effect::Remote(ResourceChanged {
            resource: "settings".to_string(),
            action: "updated".to_string(),
            target: None,
            origin_client_id: Some("phone-1".to_string()),
            generation_id: None,
            timestamp: "t".to_string(),
            revision: Some(2),
        }));
        assert!(app.pending > before);

        app.apply(Effect::Remote(ResourceChanged {
            resource: "preset".to_string(),
            action: "updated".to_string(),
            target: Some("Default".to_string()),
            origin_client_id: Some("phone-1".to_string()),
            generation_id: None,
            timestamp: "t".to_string(),
            revision: None,
        }));
        assert!(app.pending >= before + 2);
    }

    #[test]
    fn remote_chat_targets_match_the_open_character_and_file() {
        assert!(chat_target_touches_open(
            Some("Alice/chat.jsonl"),
            Some("Alice"),
            Some("chat.jsonl"),
        ));
        assert!(!chat_target_touches_open(
            Some("Alice/other.jsonl"),
            Some("Alice"),
            Some("chat.jsonl"),
        ));
        assert!(!chat_target_touches_open(
            Some("Bob/chat.jsonl"),
            Some("Alice"),
            Some("chat.jsonl"),
        ));
        assert!(chat_target_touches_open(
            None,
            Some("Alice"),
            Some("chat.jsonl")
        ));
        assert!(chat_target_touches_open(
            Some("Alice"),
            Some("Alice"),
            Some("chat.jsonl")
        ));
        assert_eq!(
            chat_target_character("Bob/chat.jsonl", Some("Alice")),
            Some("Bob")
        );
        assert_eq!(
            chat_target_character("chat.jsonl", Some("Alice")),
            Some("Alice")
        );
        assert_eq!(backoff_delay(0), Duration::from_secs(1));
        assert_eq!(backoff_delay(1), Duration::from_secs(2));
        assert_eq!(backoff_delay(2), Duration::from_secs(4));
        assert_eq!(backoff_delay(5), Duration::from_secs(30));
        assert_eq!(backoff_delay(50), Duration::from_secs(30));
    }

    #[test]
    fn the_webui_url_is_the_server_root() {
        let mut app = App::new();
        app.connection.base_url = "http://192.168.1.8:8000/".to_string();
        assert_eq!(app.webui_url(), "http://192.168.1.8:8000/");
    }

    #[test]
    fn a_streamed_reply_lands_at_its_index() {
        let mut history = Chat {
            file_name: "c.jsonl".to_string(),
            character_name: "Alice".to_string(),
            user_name: "Bob".to_string(),
            messages: vec![Message::default(), Message::default()],
            ..Chat::default()
        };
        land(&mut history, 1, "重摇后".to_string(), None);
        assert_eq!(history.messages.len(), 2);
        assert_eq!(history.messages[1].mes, "重摇后");
        land(
            &mut history,
            2,
            "新回复".to_string(),
            Some("想了想".to_string()),
        );
        assert_eq!(history.messages.len(), 3);
        assert_eq!(history.messages[2].name, "Alice");
        assert_eq!(
            history.messages[2]
                .extra
                .as_ref()
                .and_then(|extra| extra.reasoning.as_deref()),
            Some("想了想")
        );
    }

    fn remote_event(resource: &str, action: &str, target: Option<&str>) -> ResourceChanged {
        ResourceChanged {
            resource: resource.to_string(),
            action: action.to_string(),
            target: target.map(str::to_string),
            origin_client_id: Some("phone-1".to_string()),
            generation_id: None,
            timestamp: "t".to_string(),
            revision: Some(7),
        }
    }

    #[test]
    fn a_remote_generation_started_follows_the_open_chat_when_idle() {
        let mut app = App::new();
        app.connection.base_url = "http://127.0.0.1:1".to_string();
        app.characters = vec![Character {
            name: "Alice".to_string(),
            ..Character::default()
        }];
        app.selected = Some(0);
        app.chat_file = Some("story.jsonl".to_string());
        let mut started = remote_event("chat", "generation_started", Some("Alice/story.jsonl"));
        started.generation_id = Some("gen-phone".to_string());
        app.apply(Effect::Remote(started));
        let live = app.live.as_ref().expect("remote follow started");
        assert_eq!(live.generation_id, "gen-phone");
        assert!(live.remote);
        assert_eq!(app.last_revision, 7);

        // While a local generation is already live, a remote start is ignored.
        let mut second = remote_event("chat", "generation_started", Some("Alice/story.jsonl"));
        second.generation_id = Some("gen-other".to_string());
        app.apply(Effect::Remote(second));
        assert_eq!(
            app.live.as_ref().map(|live| live.generation_id.as_str()),
            Some("gen-phone")
        );
    }

    #[test]
    fn a_remote_generation_for_another_chat_is_not_followed() {
        let mut app = App::new();
        app.connection.base_url = "http://127.0.0.1:1".to_string();
        app.characters = vec![Character {
            name: "Alice".to_string(),
            ..Character::default()
        }];
        app.selected = Some(0);
        app.chat_file = Some("story.jsonl".to_string());
        let mut started = remote_event("chat", "generation_started", Some("Alice/other.jsonl"));
        started.generation_id = Some("gen-other".to_string());
        app.apply(Effect::Remote(started));
        assert!(app.live.is_none());
    }

    #[test]
    fn a_409_conflict_is_parsed_and_offered_three_resolutions() {
        let mut app = App::new();
        app.characters = vec![Character {
            name: "Alice".to_string(),
            ..Character::default()
        }];
        app.selected = Some(0);
        app.chat_file = Some("story.jsonl".to_string());
        let error = ApiError {
            status: Some(409),
            code: "conflict".to_string(),
            message: "Chat was modified on another device".to_string(),
            details: Some(Box::new(json!({
                "current_hash": "hash-2",
                "latest_metadata": { "chat_id": 4 },
                "latest_messages": [{ "name": "Alice", "mes": "latest" }]
            }))),
        };
        assert!(error.conflict().is_some());
        let local = vec![Message {
            name: "Alice".to_string(),
            mes: "local".to_string(),
            ..Message::default()
        }];
        app.apply(Effect::MessageSaved {
            file: "story.jsonl".to_string(),
            result: Err(error),
            local_messages: local.clone(),
        });
        let conflict = app.conflict.as_ref().expect("conflict stored");
        assert_eq!(conflict.current_hash, "hash-2");
        assert_eq!(conflict.latest_messages[0].mes, "latest");
        assert_eq!(conflict.local_messages[0].mes, "local");

        let before = app.pending;
        app.resolve_conflict_latest();
        assert!(app.conflict.is_none());
        assert!(app.pending > before);

        app.conflict = Some(ChatConflictState {
            file: "story.jsonl".to_string(),
            current_hash: "hash-2".to_string(),
            latest_metadata: json!({}),
            latest_messages: Vec::new(),
            local_messages: local,
        });
        let before = app.pending;
        app.resolve_conflict_overwrite();
        app.resolve_conflict_branch();
        assert_eq!(app.pending, before + 2);
        assert!(branch_file_name("story.jsonl").starts_with("story-branch-"));
        assert!(branch_file_name("story.jsonl").ends_with(".jsonl"));
    }

    #[test]
    fn card_actions_merge_the_chat_locator_into_their_payload() {
        let action = WidgetCardAction {
            id: "attack".to_string(),
            label: "攻击".to_string(),
            event_type: "interactive_event".to_string(),
            summary: "挥剑".to_string(),
            payload: json!({ "source": "native_cards", "event": "attack", "summary": "挥剑" }),
            tone: None,
        };
        assert_eq!(
            card_event_body(&action, "Alice", "story.jsonl"),
            json!({
                "source": "native_cards",
                "event": "attack",
                "summary": "挥剑",
                "character": "Alice",
                "chat": "story.jsonl"
            })
        );
        let empty = WidgetCardAction {
            payload: Value::Null,
            ..action
        };
        assert_eq!(
            card_event_body(&empty, "Alice", "story.jsonl")["character"],
            "Alice"
        );
        assert_eq!(PromptTab::ALL.len(), 5);
        assert_eq!(PromptTab::Raw.label(), "原始载荷");
    }

    #[test]
    fn checkpoint_and_save_results_update_hash_and_follow_up_operation() {
        let mut app = App::new();
        app.characters = vec![Character {
            name: "Alice".to_string(),
            ..Character::default()
        }];
        app.selected = Some(0);
        app.chat_file = Some("story.jsonl".to_string());
        app.chat = Some(Chat {
            file_name: "story.jsonl".to_string(),
            chat_hash: "hash-1".to_string(),
            ..Chat::default()
        });
        app.apply(Effect::Checkpoint {
            file: "story.jsonl".to_string(),
            result: Ok(CheckpointResponse {
                restored: true,
                character: "Alice".to_string(),
                chat_file: "story.jsonl".to_string(),
                remaining_messages: 3,
                chat_hash: "hash-3".to_string(),
                branch_file: Some("story-branch.jsonl".to_string()),
            }),
            follow_up: Some("continue".to_string()),
        });
        assert_eq!(
            app.chat.as_ref().map(|chat| chat.chat_hash.as_str()),
            Some("hash-3")
        );
        assert!(app.pending >= 3, "refresh + follow-up queued");
    }
}
