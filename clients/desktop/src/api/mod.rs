//! The `/api/v1` client: request shapes, the `x-tt-invoke` header, the
//! `{"error": {"code", "message"}}` contract, and the generation stream.

mod client;
mod connection;
mod interactive_types;
mod sse;
#[cfg(test)]
mod tests;
mod types;

pub use client::Client;
pub use connection::{enc, client_id, ApiError, Connection};
pub use interactive_types::{
    AssembledMessage, Consumed, DiceResult, DiceRoll, DiceTerm, InteractiveState,
    MacroEffectInspect, PresetEntryInspector, PromptAssemble, PromptBreakdown, PromptPart,
    ReactionMode, RegexEffectInspect, Rolled, StateSnapshot, WidgetCardAction, WidgetCardBadge,
    WidgetCardRow, WidgetCardsResponse, WidgetEvent, WidgetStateCard, WorldInfoEntryInspector,
};
pub use sse::{GlobalEvent, ResourceChanged, StreamFrame};
pub use types::{
    save_chat_body, ActiveConnection, Assistant, AssistantName, BackupCreated, BackupItem,
    BackupRestored, BackupsList, Character, Chat, ChatConflict, ChatSummary, CheckpointRequest,
    CheckpointResponse, CherryImportSummary, CherryTopicSummary, Connections, Message, MessageExtra,
    Profile, QuickSwitch, SavedChat, Started, ToolRun,
};
