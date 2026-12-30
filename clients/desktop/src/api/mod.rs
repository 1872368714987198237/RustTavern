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
pub use connection::{client_id, ApiError, Connection};
#[cfg(test)]
pub use connection::enc;
pub use interactive_types::{
    DiceResult, DiceRoll, InteractiveState, PromptAssemble, ReactionMode, Rolled, WidgetCardAction,
    WidgetCardsResponse, WidgetStateCard,
};
pub use sse::{GlobalEvent, ResourceChanged, StreamFrame};
pub use types::{
    ActiveConnection, Assistant, BackupCreated, BackupItem, BackupRestored, BackupsList, Character,
    Chat, ChatSummary, CheckpointRequest, CheckpointResponse, CherryImportSummary, Connections,
    Message, MessageExtra, QuickSwitch, SavedChat, Started, ToolRun,
};
#[cfg(test)]
pub use types::save_chat_body;
