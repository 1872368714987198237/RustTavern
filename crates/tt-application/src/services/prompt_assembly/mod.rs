//! Server-side assembly of a chat-completion prompt: SillyTavern's prompt
//! order, token budget and injection rules, in Rust.
//!
//! The spec is the legacy `PromptManager` plus `openai.js`:
//! `preparePromptsForChatCompletion` → `populateChatCompletion` →
//! `populateChatHistory` / `populateDialogueExamples` → the control prompts.
//! Text-completion APIs (instruct and context templates) are not served.

pub mod attachment;
pub mod breakdown;
pub mod budget;
pub mod build;
pub mod collection;
pub mod inspect;
pub mod settings;

pub use attachment::{
    AttachmentKind, ChatAttachment, IMAGE_TOKEN_ESTIMATE, MAX_ATTACHMENTS_PER_MESSAGE, MAX_IMAGE_DATA_URL_BYTES, MAX_TEXT_ATTACHMENT_BYTES,
    format_text_attachment, image_token_estimate, is_valid_image_data_url, validate_attachments,
};
pub use budget::{BudgetExceeded, ChatCompletion, OutgoingMessage, TokenCounts, TokenCounter};
pub use build::{
    AssemblyError, AssembleRequest, AssembledPrompt, ExampleLine, ExtensionPrompt, PromptAssembler, PromptInputs, SourceMessage, SourceRole,
    parse_examples,
};
pub use collection::{InjectAt, Prompt, PromptCollection};
pub use settings::{ChatCompletionSettings, GenerationType, NamesBehavior, PromptDefinition, PromptOrderEntry, PromptOrderList};
