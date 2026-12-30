//! Shared state types, job/effect protocol, and pure presentation helpers.

use std::sync::mpsc::Sender;

use serde_json::Value;

use crate::api::{
    ApiError, Assistant, BackupCreated, BackupRestored, BackupsList, Character, Chat, ChatSummary,
    CheckpointResponse, CherryImportSummary, Connection, Connections, DiceResult, DiceRoll,
    InteractiveState, Message, PromptAssemble, QuickSwitch, ReactionMode, ResourceChanged, Rolled,
    SavedChat, Started, StreamFrame, ToolRun, WidgetCardsResponse,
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
pub(super) fn sides(expression: &str) -> i64 {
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
pub(super) fn optional(text: &str) -> Option<String> {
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
pub(super) struct EffectSender {
    pub(super) tx: Sender<Effect>,
    pub(super) wake: Option<async_channel::Sender<()>>,
}

impl EffectSender {
    pub(super) fn send(&self, effect: Effect) -> bool {
        let sent = self.tx.send(effect).is_ok();
        if sent && let Some(wake) = &self.wake {
            let _ = wake.try_send(());
        }
        sent
    }
}

/// Outcome of draining the effect queue.
#[derive(Debug, Clone, Copy, Default)]
pub struct Drain {
    pub any: bool,
    pub stream: bool,
    pub active: bool,
}
