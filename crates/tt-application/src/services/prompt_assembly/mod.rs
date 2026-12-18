//! Server-side assembly of a chat-completion prompt: SillyTavern's prompt
//! order, token budget and injection rules, in Rust.
//!
//! The spec is the legacy `PromptManager` plus `openai.js`:
//! `preparePromptsForChatCompletion` → `populateChatCompletion` →
//! `populateChatHistory` / `populateDialogueExamples` → the control prompts.
//! Text-completion APIs (instruct and context templates) are not served.

pub mod budget;
pub mod build;
pub mod collection;
pub mod settings;

pub use budget::{BudgetExceeded, ChatCompletion, OutgoingMessage, TokenCounts, TokenCounter};
pub use build::{
    AssemblyError, AssembleRequest, AssembledPrompt, ExampleLine, ExtensionPrompt, PromptAssembler, PromptInputs, SourceMessage, SourceRole,
    parse_examples,
};
pub use collection::{InjectAt, Prompt, PromptCollection};
pub use settings::{ChatCompletionSettings, GenerationType, NamesBehavior, PromptDefinition, PromptOrderEntry, PromptOrderList};
