//! Dice, widget/interactive cards, and prompt-inspection DTOs.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `POST /api/v1/dice/roll`; `character` and `chat` are needed to record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DiceRoll {
    pub formula: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dc: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_under: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub record_event: Option<bool>,
}

/// One `2d20kh1`-style group of a formula: its dice and which were kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct DiceTerm {
    /// `dice` or `constant`.
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub expression: String,
    #[serde(default)]
    pub negative: bool,
    #[serde(default)]
    pub rolls: Vec<i64>,
    #[serde(default)]
    pub kept_indices: Vec<usize>,
    #[serde(default)]
    pub subtotal: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct DiceResult {
    #[serde(default)]
    pub formula: String,
    #[serde(default)]
    pub label: Option<String>,
    pub total: i64,
    #[serde(default)]
    pub terms: Vec<DiceTerm>,
    #[serde(default)]
    pub is_critical_success: bool,
    #[serde(default)]
    pub is_critical_failure: bool,
    #[serde(default)]
    pub dc: Option<i64>,
    #[serde(default)]
    pub target_under: Option<i64>,
    #[serde(default)]
    pub success: Option<bool>,
    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default)]
    pub summary: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Rolled {
    pub result: DiceResult,
    #[serde(default)]
    pub widget_event: Option<WidgetEvent>,
}

/// How a chat reacts to widget events (`snake_case` on the wire).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReactionMode {
    #[default]
    Queue,
    Auto,
    Silent,
}

impl ReactionMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queue => "队列",
            Self::Auto => "自动",
            Self::Silent => "静默",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WidgetEvent {
    pub id: String,
    pub source: String,
    pub event: String,
    pub summary: String,
    pub state_patch: Option<Value>,
    pub reaction: Option<ReactionMode>,
    pub created_at: String,
    pub consumed: bool,
}

/// The state before one patch, kept so the chat can be rolled back to it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct StateSnapshot {
    pub version: u64,
    pub reason: String,
    pub source: String,
    pub timestamp: String,
    pub state: Value,
}

/// `GET /api/v1/interactive/state` of one chat.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct InteractiveState {
    pub state: Value,
    pub version: u64,
    pub reaction_mode: ReactionMode,
    pub history: Vec<StateSnapshot>,
    pub widget_events: Vec<WidgetEvent>,
}

impl InteractiveState {
    pub fn pending(&self) -> impl Iterator<Item = &WidgetEvent> {
        self.widget_events.iter().filter(|event| !event.consumed)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Consumed {
    #[serde(default)]
    pub consumed: Vec<WidgetEvent>,
    #[serde(default)]
    pub remaining_pending: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WidgetCardBadge {
    pub label: String,
    pub value: String,
    /// `neutral`, `accent`, `success`, `warning`, or `danger`.
    pub tone: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WidgetCardRow {
    pub key: String,
    pub value: String,
    pub tone: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct WidgetCardAction {
    pub id: String,
    pub label: String,
    /// `interactive_event` for `POST /api/v1/interactive/events`, or
    /// `dice_roll` for `POST /api/v1/dice/roll`.
    pub event_type: String,
    pub summary: String,
    pub payload: Value,
    pub tone: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct WidgetStateCard {
    pub id: String,
    /// `cards`, `stats`, or `status`.
    pub kind: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub version: u64,
    pub badges: Vec<WidgetCardBadge>,
    pub rows: Vec<WidgetCardRow>,
    pub actions: Vec<WidgetCardAction>,
}

/// `GET /api/v1/interactive/cards?character=&chat=`
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct WidgetCardsResponse {
    pub version: u64,
    pub pending_event_count: usize,
    pub cards: Vec<WidgetStateCard>,
}

/// One outgoing message of `POST /api/v1/prompt/assemble`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct AssembledMessage {
    pub role: String,
    pub content: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PromptPart {
    pub messages: Vec<AssembledMessage>,
    pub total_tokens: usize,
    pub max_context: usize,
}

/// Token breakdown of `POST /api/v1/prompt/assemble` (carries `max_context`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PromptBreakdown {
    pub system: usize,
    pub character: usize,
    pub world_info: usize,
    pub history: usize,
    pub other: usize,
    pub total: usize,
    pub max_context: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct PresetEntryInspector {
    pub identifier: String,
    pub name: String,
    pub role: String,
    pub enabled: bool,
    pub activated: bool,
    pub skip_reason: Option<String>,
    pub injection_position: i64,
    pub injection_depth: u32,
    pub token_count: usize,
    pub content_preview: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct WorldInfoEntryInspector {
    pub uid: u64,
    pub comment: String,
    pub keys: Vec<String>,
    pub activated: bool,
    pub skip_reason: Option<String>,
    pub position: String,
    pub depth: u32,
    pub token_count: usize,
    pub content_preview: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct MacroEffectInspect {
    pub macro_name: String,
    pub raw: String,
    pub resolved: String,
    pub changed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RegexEffectInspect {
    pub script_name: String,
    pub placement: String,
    pub matched: bool,
    pub before_preview: String,
    pub after_preview: String,
}

/// `POST /api/v1/prompt/assemble` answer.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct PromptAssemble {
    #[serde(default)]
    pub messages: Vec<AssembledMessage>,
    #[serde(default)]
    pub total_tokens: usize,
    #[serde(default)]
    pub max_context: usize,
    #[serde(default)]
    pub preset_entries: Vec<PresetEntryInspector>,
    #[serde(default)]
    pub world_info_entries: Vec<WorldInfoEntryInspector>,
    #[serde(default)]
    pub macro_effects: Vec<MacroEffectInspect>,
    #[serde(default)]
    pub regex_effects: Vec<RegexEffectInspect>,
    #[serde(default)]
    pub wire_payload_preview: Value,
    /// Older server shape nests the prompt under `prompt`.
    #[serde(default)]
    pub prompt: Option<PromptPart>,
    /// Token breakdown (the server puts `max_context` here).
    #[serde(default)]
    pub breakdown: Option<PromptBreakdown>,
}

impl PromptAssemble {
    /// Normalizes nested `prompt` / `breakdown` fields into the top-level view.
    pub fn normalized(mut self) -> Self {
        if let Some(part) = self.prompt.take() {
            if self.messages.is_empty() {
                self.messages = part.messages;
            }
            if self.total_tokens == 0 {
                self.total_tokens = part.total_tokens;
            }
            if self.max_context == 0 {
                self.max_context = part.max_context;
            }
        }
        if self.max_context == 0
            && let Some(breakdown) = self.breakdown.take()
        {
            self.max_context = breakdown.max_context;
        }
        self
    }
}
