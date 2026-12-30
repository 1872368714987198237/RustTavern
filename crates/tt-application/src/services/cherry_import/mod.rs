//! Cherry Studio export parser & chat builder.
//!
//! Pure, deterministic parsing and SillyTavern chat construction shared by the
//! HTTP import adapter. Accepts the real-world Cherry Studio export shapes:
//! - v1.x full backups (`indexedDB.topics` + `indexedDB.message_blocks` +
//!   `localStorage["persist:cherry-studio"]` assistants),
//! - v0.x / direct topic lists (`{ topics: [...] }`),
//! - single-conversation exports (`{ messages: [...] }`) and
//!   `{ format: "markdown", title, content }` wrappers.

mod importer;
mod parser;
#[cfg(test)]
mod tests;

pub use importer::{BuiltinAssistantSpec, CherryImportOutcome, execute_cherry_import};

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

use tt_domain::models::chat::{Chat, ChatMessage, MessageExtra};

use crate::errors::ApplicationError;
use crate::services::prompt_assembly::ChatAttachment;

use parser::{
    is_markdown_wrapper, parse_format_a, parse_format_b, parse_format_c, parse_markdown_wrapper,
};

pub const DEFAULT_TOPIC_TITLE: &str = "Cherry Studio 对话";
pub(crate) const DEFAULT_ASSISTANT_NAME: &str = "助手";

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct CherryImportRequest {
    /// Parsed Cherry Studio export object (or a JSON string containing one).
    pub data: Value,
    /// Parse and count without writing characters or chats to disk.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub dry_run: Option<bool>,
    /// Optional override: map every imported topic under this character.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub target_character: Option<String>,
    /// Optional filter: import only these Cherry Studio topic ids/titles.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub topic_ids: Option<Vec<String>>,
    /// What to do when a topic id already exists under the character:
    /// `skip` (default), `overwrite`, or `duplicate`.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub duplicate_policy: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CherryImportItem {
    pub assistant_name: String,
    pub character_name: String,
    pub chat_file: String,
    pub message_count: usize,
    /// `imported`, `skipped`, or `updated`.
    #[serde(default)]
    pub action: String,
}

#[derive(Debug, Serialize, TS)]
pub struct CherryImportResponse {
    pub dry_run: bool,
    pub assistants_imported: usize,
    pub chats_imported: usize,
    #[serde(default)]
    pub skipped_chats: usize,
    #[serde(default)]
    pub updated_chats: usize,
    pub messages_imported: usize,
    pub warnings: Vec<String>,
    pub items: Vec<CherryImportItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplicatePolicy {
    Skip,
    Overwrite,
    Duplicate,
}

impl DuplicatePolicy {
    pub fn parse(value: Option<&str>) -> Result<Self, ApplicationError> {
        let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            return Ok(Self::Skip);
        };
        match raw.to_ascii_lowercase().as_str() {
            "skip" => Ok(Self::Skip),
            "overwrite" => Ok(Self::Overwrite),
            "duplicate" => Ok(Self::Duplicate),
            _ => Err(ApplicationError::ValidationError(format!(
                "invalid duplicate_policy \"{raw}\": expected skip, overwrite, or duplicate"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone)]
pub struct ParsedMessage {
    pub role: Role,
    pub content: String,
    pub reasoning: Option<String>,
    pub model: Option<String>,
    pub send_date: String,
    pub attachments: Vec<ChatAttachment>,
}

#[derive(Debug, Clone)]
pub struct ParsedTopic {
    pub topic_id: String,
    pub title: String,
    pub assistant_name: String,
    pub assistant_prompt: Option<String>,
    pub system_prompt: Option<String>,
    pub messages: Vec<ParsedMessage>,
}

#[derive(Debug, Default)]
pub struct ParsedExport {
    pub topics: Vec<ParsedTopic>,
    pub warnings: Vec<String>,
}

pub fn decode_request_data(data: &Value) -> Result<Cow<'_, Value>, ApplicationError> {
    match data {
        Value::Object(_) => Ok(Cow::Borrowed(data)),
        Value::String(text) => {
            let parsed: Value = serde_json::from_str(text.trim()).map_err(|error| {
                ApplicationError::ValidationError(format!(
                    "Invalid Cherry Studio JSON data: {error}"
                ))
            })?;
            if !parsed.is_object() {
                return Err(ApplicationError::ValidationError(
                    "Cherry Studio data must be a JSON object".to_string(),
                ));
            }
            Ok(Cow::Owned(parsed))
        }
        _ => Err(ApplicationError::ValidationError(
            "Cherry Studio data must be a JSON object".to_string(),
        )),
    }
}

pub fn parse_export(root: &Value) -> Result<ParsedExport, ApplicationError> {
    let Some(object) = root.as_object() else {
        return Err(ApplicationError::ValidationError(
            "Cherry Studio export must be a JSON object".to_string(),
        ));
    };
    if let Some(nested) = object.get("data").filter(|value| value.is_object())
        && !object.contains_key("indexedDB")
        && !object.contains_key("topics")
        && !object.contains_key("messages")
        && !is_markdown_wrapper(root)
    {
        return parse_export(nested);
    }
    if is_markdown_wrapper(root) {
        return parse_markdown_wrapper(root).map_err(ApplicationError::ValidationError);
    }
    if let Some(indexed_db) = object.get("indexedDB") {
        return parse_format_a(root, indexed_db).map_err(ApplicationError::ValidationError);
    }
    if let Some(topics) = object.get("topics") {
        return parse_format_b(topics, root).map_err(ApplicationError::ValidationError);
    }
    if object.get("messages").is_some() {
        return parse_format_c(root).map_err(ApplicationError::ValidationError);
    }
    Err(ApplicationError::ValidationError(
        "Unsupported Cherry Studio export format: expected indexedDB topics, topics, or messages"
            .to_string(),
    ))
}

pub fn filter_topics(parsed: &mut ParsedExport, filter: &[String]) {
    let wanted: HashSet<&str> = filter
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .collect();
    if wanted.is_empty() {
        return;
    }
    let before = parsed.topics.len();
    parsed.topics.retain(|topic| {
        wanted.contains(topic.topic_id.as_str()) || wanted.contains(topic.title.as_str())
    });
    if parsed.topics.is_empty() && before > 0 {
        parsed
            .warnings
            .push("No Cherry Studio topics matched the requested topic_ids".to_string());
    }
}

pub fn topic_base_name(topic: &ParsedTopic) -> String {
    let title = topic.title.trim();
    if !title.is_empty() {
        return title.to_string();
    }
    let id = topic.topic_id.trim();
    if !id.is_empty() {
        return id.to_string();
    }
    DEFAULT_TOPIC_TITLE.to_string()
}

pub fn build_chat(
    topic: &ParsedTopic,
    user_name: &str,
    character_name: &str,
    file_name: &str,
) -> Result<Chat, ApplicationError> {
    let mut chat = Chat::new(user_name, character_name);
    chat.file_name = Some(file_name.to_string());
    chat.messages = topic
        .messages
        .iter()
        .map(|message| build_message(message, user_name, character_name))
        .collect::<Result<Vec<_>, _>>()?;

    let prompt = combine_prompts([
        topic.assistant_prompt.as_deref(),
        topic.system_prompt.as_deref(),
    ]);
    let mut rusttavern = Map::new();
    let topic_id = topic.topic_id.trim();
    if !topic_id.is_empty() {
        rusttavern.insert("topic_id".to_string(), Value::String(topic_id.to_string()));
    }
    let title = topic.title.trim();
    if !title.is_empty() {
        rusttavern.insert("topic_title".to_string(), Value::String(title.to_string()));
    } else if !topic.topic_id.trim().is_empty() {
        rusttavern.insert(
            "topic_title".to_string(),
            Value::String(topic.topic_id.trim().to_string()),
        );
    }
    if let Some(prompt) = prompt {
        rusttavern.insert(
            "assistant_system_prompt".to_string(),
            Value::String(prompt),
        );
    }
    if !rusttavern.is_empty() {
        let mut extensions = chat.chat_metadata.extensions.take().unwrap_or_default();
        extensions.insert("rusttavern".to_string(), Value::Object(rusttavern));
        chat.chat_metadata.extensions = Some(extensions);
    }
    Ok(chat)
}

pub fn build_message(
    message: &ParsedMessage,
    user_name: &str,
    character_name: &str,
) -> Result<ChatMessage, ApplicationError> {
    let mut extra = MessageExtra {
        model: message.model.clone(),
        reasoning: message.reasoning.clone(),
        ..Default::default()
    };
    extra.api = None;
    let mut additional = HashMap::new();
    if !message.attachments.is_empty() {
        let value = serde_json::to_value(&message.attachments).map_err(|error| {
            ApplicationError::InternalError(format!(
                "Failed to serialize imported attachments: {error}"
            ))
        })?;
        additional.insert("attachments".to_string(), value);
    }
    Ok(ChatMessage {
        name: if message.role == Role::User {
            user_name.to_string()
        } else {
            character_name.to_string()
        },
        is_user: message.role == Role::User,
        is_system: false,
        send_date: message.send_date.clone(),
        mes: message.content.clone(),
        extra,
        additional,
    })
}

pub fn combine_prompts<const N: usize>(parts: [Option<&str>; N]) -> Option<String> {
    let mut seen = HashSet::new();
    let mut merged = Vec::new();
    for part in parts.into_iter().flatten() {
        let trimmed = part.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            merged.push(trimmed.to_string());
        }
    }
    (!merged.is_empty()).then(|| merged.join("\n\n"))
}
