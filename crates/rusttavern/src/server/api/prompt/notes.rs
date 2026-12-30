//! Prompt-assembly helpers: author's notes, quick-assistant overrides,
//! message attachments and error/role mapping.

use serde_json::Value;
use tt_application::services::prompt_assembly::{
    AttachmentKind, ChatAttachment, format_text_attachment, validate_attachments,
};
use tt_domain::models::world_info_entry::EntryRole;

use crate::server::api::ApiError;

/// The `assistant_system_prompt` of a quick-assistant topic, when set.
pub(crate) fn assistant_system_prompt_override(chat: Option<&tt_application::dto::chat_dto::ChatDto>) -> Option<String> {
    chat
        .and_then(|chat| chat.chat_metadata.pointer("/extensions/rusttavern/assistant_system_prompt"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// Decodes and validates the attachments persisted on a chat message.
pub(crate) fn message_attachments(value: Option<&Value>) -> Result<Vec<ChatAttachment>, ApiError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let attachments: Vec<ChatAttachment> = serde_json::from_value(value.clone())
        .map_err(|error| ApiError::bad_request(format!("Invalid message attachments: {error}")))?;
    validate_attachments(&attachments).map_err(ApiError::from)?;
    Ok(attachments)
}

/// Folds text attachments into the message text in order and returns the
/// images to preserve in the outgoing message.
pub(crate) fn fold_attachments(content: &mut String, attachments: Vec<ChatAttachment>) -> Vec<ChatAttachment> {
    let mut images = Vec::new();
    for attachment in attachments {
        match attachment.kind {
            AttachmentKind::Text => {
                if let Some(formatted) = format_text_attachment(&attachment) {
                    content.push_str(&formatted);
                }
            }
            AttachmentKind::Image => images.push(attachment),
        }
    }
    images
}

pub(crate) fn to_application_error(
    error: tt_application::services::prompt_assembly::AssemblyError,
) -> tt_application::errors::ApplicationError {
    tt_application::errors::ApplicationError::InternalError(error.to_string())
}

pub(crate) fn role_code(role: &EntryRole) -> i64 {
    match role {
        EntryRole::User => 1,
        EntryRole::Assistant => 2,
        EntryRole::System => 0,
    }
}

pub(crate) struct Note {
    pub(crate) value: String,
    pub(crate) position: i64,
    pub(crate) depth: Option<u32>,
    pub(crate) role: i64,
}

/// A chat-level author's note: `chat_metadata.extensions.rusttavern.author_note`
/// (`{ prompt, depth?, interval? }`). A non-empty prompt overrides the legacy
/// note and is injected in-chat; `interval` repeats it every N user messages
/// (omitted or `<= 1` means every message).
fn chat_author_note(metadata: &Value, user_messages: usize) -> Option<Note> {
    let custom = metadata.pointer("/extensions/rusttavern/author_note")?;
    let prompt = custom.get("prompt").and_then(Value::as_str).map(str::trim).unwrap_or_default();
    if prompt.is_empty() {
        return None;
    }
    let interval = custom.get("interval").and_then(Value::as_i64);
    let due = match interval {
        Some(interval) if interval > 1 => {
            user_messages > 0 && user_messages.is_multiple_of(interval as usize)
        }
        _ => true,
    };
    let depth = custom
        .get("depth")
        .and_then(Value::as_u64)
        .or_else(|| metadata.get("note_depth").and_then(Value::as_u64))
        .unwrap_or(4) as u32;
    Some(Note {
        value: if due { prompt.to_string() } else { String::new() },
        position: 1,
        depth: Some(depth),
        role: metadata.get("note_role").and_then(Value::as_i64).unwrap_or(0),
    })
}

/// `setFloatingPrompt`: the note is due every `interval` user messages.
pub(crate) fn author_note(metadata: Option<&Value>, user_messages: usize) -> Option<Note> {
    let metadata = metadata?;
    if let Some(note) = chat_author_note(metadata, user_messages) {
        return Some(note);
    }
    let interval = metadata.get("note_interval").and_then(Value::as_i64).unwrap_or(0);
    let last = if interval == 1 { 1 } else { user_messages as i64 };
    if last <= 0 || interval <= 0 {
        return Some(Note { value: String::new(), position: 0, depth: None, role: 0 });
    }
    let due = last % interval == 0;
    let value = if due { metadata.get("note_prompt").and_then(Value::as_str).unwrap_or_default().to_string() } else { String::new() };
    Some(Note {
        value,
        position: metadata.get("note_position").and_then(Value::as_i64).unwrap_or(0),
        depth: metadata.get("note_depth").and_then(Value::as_u64).map(|depth| depth as u32),
        role: metadata.get("note_role").and_then(Value::as_i64).unwrap_or(0),
    })
}
