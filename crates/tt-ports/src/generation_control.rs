//! Starting and stopping a generation from outside the generation step.
//!
//! Slash commands (`/trigger`, `/impersonate`, `/stop`) need to start a
//! generation and let go, or stop the one that is running. The generation
//! state machine is assembled by the host; the slash commands only see this
//! port, so they compile and test before the machine exists.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tt_domain::errors::DomainError;

/// The kinds of generation a slash command can ask for, named as the legacy
/// `Generate` calls did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerationKind {
    Normal,
    Impersonate,
    Continue,
    Swipe,
    Regenerate,
}

impl GenerationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Impersonate => "impersonate",
            Self::Continue => "continue",
            Self::Swipe => "swipe",
            Self::Regenerate => "regenerate",
        }
    }
}

/// The chat a generation runs in, as every `/api/v1` request names it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerationScope {
    /// The character the chat belongs to.
    pub character: String,
    /// The chat's file name.
    pub chat: String,
    /// The user; fills `{{user}}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_name: Option<String>,
    /// The selected chat-completion preset, by file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
}

/// One generation to run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerationRequest {
    pub scope: GenerationScope,
    pub kind: GenerationKind,
    /// The user message added to the chat before the model is asked. Empty
    /// for none: `/trigger`, swipes and regeneration send nothing first.
    pub text: String,
    /// `/impersonate`: what the model is told to write as the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_prompt: Option<String>,
}

impl GenerationRequest {
    pub fn new(scope: GenerationScope, kind: GenerationKind, text: impl Into<String>) -> Self {
        Self {
            scope,
            kind,
            text: text.into(),
            quiet_prompt: None,
        }
    }
}

/// The handle the slash commands have on the generation step.
#[async_trait]
pub trait GenerationControl: Send + Sync {
    /// Starts a generation and returns its id — the `stream/{id}` handle.
    async fn start(&self, request: GenerationRequest) -> Result<String, DomainError>;

    /// Stops a generation; `None` for the one that is running. Returns
    /// whether something was running and got stopped.
    async fn abort(&self, id: Option<&str>) -> Result<bool, DomainError>;

    /// Waits for a started generation to finish and returns the text it
    /// produced.
    async fn wait(&self, id: &str) -> Result<String, DomainError>;
}
