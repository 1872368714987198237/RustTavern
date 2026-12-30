//! Core chat, character, connection, assistant, backup, checkpoint, and
//! Cherry Studio import DTOs.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Character {
    pub name: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub chat: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatSummary {
    pub file_name: String,
    pub message_count: usize,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub date: i64,
}

/// One tool call of a reply, live from the stream or stored in `extra.tool_runs`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct ToolRun {
    #[serde(default)]
    pub call_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub arguments: String,
    /// Unset while the call is still running.
    #[serde(default)]
    pub ok: Option<bool>,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub data: Value,
    #[serde(default)]
    pub card_kind: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct MessageExtra {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_runs: Vec<ToolRun>,
    /// Unknown `extra` fields are kept so a save round-trips them intact.
    #[serde(flatten)]
    pub rest: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Message {
    pub name: String,
    #[serde(default)]
    pub is_user: bool,
    #[serde(default)]
    pub is_system: bool,
    #[serde(default)]
    pub send_date: String,
    #[serde(default)]
    pub mes: String,
    #[serde(default)]
    pub extra: Option<MessageExtra>,
    #[serde(default)]
    pub message_id: String,
    #[serde(default)]
    pub additional: serde_json::Map<String, Value>,
}

impl Message {
    /// Stable message id from any of the places the backend exposes it.
    pub fn message_id(&self) -> String {
        if !self.message_id.is_empty() {
            return self.message_id.clone();
        }
        if let Some(id) = self.additional.get("message_id").and_then(Value::as_str) {
            return id.to_string();
        }
        if let Some(extra) = &self.extra {
            if let Some(id) = extra
                .rest
                .get("additional")
                .and_then(|value| value.get("message_id"))
                .and_then(Value::as_str)
            {
                return id.to_string();
            }
            if let Some(id) = extra.rest.get("message_id").and_then(Value::as_str) {
                return id.to_string();
            }
        }
        String::new()
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Chat {
    pub file_name: String,
    #[serde(default)]
    pub character_name: String,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub messages: Vec<Message>,
    /// Hash of the full chat, sent as `base_hash` on `PUT /api/v1/chats/...`.
    #[serde(default)]
    pub chat_hash: String,
    /// Total messages on the server (before tail pagination).
    #[serde(default)]
    pub total_messages: usize,
    /// Index of the first message in `messages` when a tail window was read.
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub chat_metadata: Value,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Started {
    pub generation_id: String,
    #[serde(default)]
    pub estimated_prompt_tokens: usize,
}

/// A saved connection of `GET /api/v1/connections`.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub format: String,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub models_cache: Vec<String>,
}

/// What the server is using right now.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ActiveConnection {
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub show_thoughts: Option<bool>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Connections {
    #[serde(default)]
    pub active_profile_id: Option<String>,
    #[serde(default)]
    pub active: ActiveConnection,
    #[serde(default)]
    pub profiles: Vec<Profile>,
}

impl Connections {
    /// The active profile, by id or (no id set) the one that is the only candidate.
    pub fn active_profile(&self) -> Option<&Profile> {
        let id = self.active_profile_id.as_deref()?;
        self.profiles.iter().find(|profile| profile.id == id)
    }
}

/// `POST /api/v1/connections/quick-switch`: every field left `None` keeps
/// its current value.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct QuickSwitch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// An empty string is the server's "auto".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_thoughts: Option<bool>,
}

/// `POST /api/v1/assistant/ensure`: the built-in assistant card's name and
/// the topic chat that was created, when `create_chat` was asked for.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Assistant {
    pub character: AssistantName,
    #[serde(default)]
    pub chat: Option<String>,
}

/// The one field of the card this client needs.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AssistantName {
    pub name: String,
}


/// One cold backup entry of `GET /api/v1/backups`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct BackupItem {
    #[serde(alias = "id")]
    pub file_name: String,
    pub character: String,
    #[serde(alias = "chat")]
    pub chat_name: String,
    pub created_at: String,
    #[serde(alias = "size")]
    pub size_bytes: u64,
    pub message_count: Option<usize>,
    pub preview: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct BackupsList {
    pub backups: Vec<BackupItem>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct BackupCreated {
    pub created: bool,
    pub backup: Option<BackupItem>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct BackupRestored {
    pub restored: bool,
    pub character: String,
    pub chat: String,
    pub message_count: usize,
    pub safety_backup: Option<String>,
}

/// Serializes messages into the `PUT /api/v1/chats/...` request body.
pub fn save_chat_body(
    messages: &[Message],
    base_hash: Option<&str>,
    user_name: Option<&str>,
    chat_metadata: Option<&Value>,
) -> Value {
    let messages: Vec<Value> = messages
        .iter()
        .map(|message| {
            let mut additional = message.additional.clone();
            let message_id = message.message_id();
            if !message_id.is_empty() {
                additional.insert("message_id".to_string(), Value::String(message_id));
            }
            let mut value = serde_json::json!({
                "name": message.name,
                "is_user": message.is_user,
                "is_system": message.is_system,
                "send_date": message.send_date,
                "mes": message.mes,
                "additional": additional,
            });
            if let Some(extra) = &message.extra
                && let Ok(extra) = serde_json::to_value(extra)
            {
                value["extra"] = extra;
            }
            value
        })
        .collect();
    let mut body = serde_json::json!({ "messages": messages });
    if let Some(base_hash) = base_hash.filter(|hash| !hash.is_empty()) {
        body["base_hash"] = Value::String(base_hash.to_string());
    }
    if let Some(user_name) = user_name.filter(|name| !name.is_empty()) {
        body["user_name"] = Value::String(user_name.to_string());
    }
    if let Some(metadata) = chat_metadata.filter(|metadata| !metadata.is_null()) {
        body["chat_metadata"] = metadata.clone();
    }
    body
}

/// `PUT /api/v1/chats/{character}/{file}` answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct SavedChat {
    pub saved: bool,
    pub file_name: String,
    pub chat_hash: String,
}

/// `error.details` of an HTTP 409 conflict on `PUT /api/v1/chats/...`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct ChatConflict {
    pub current_hash: String,
    pub latest_metadata: Value,
    pub latest_messages: Vec<Message>,
}

/// `POST /api/v1/chats/checkpoint` request body.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CheckpointRequest {
    pub character: String,
    pub chat_file: String,
    pub keep_until_index: usize,
    pub save_branch: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_label: Option<String>,
}

/// `POST /api/v1/chats/checkpoint` answer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CheckpointResponse {
    pub restored: bool,
    pub character: String,
    pub chat_file: String,
    pub remaining_messages: usize,
    pub chat_hash: String,
    pub branch_file: Option<String>,
}

/// One topic of a Cherry Studio import preview/result.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CherryTopicSummary {
    pub topic_id: String,
    pub title: String,
    pub assistant_name: String,
    pub character_name: String,
    pub chat_file: Option<String>,
    pub message_count: usize,
}

/// `POST /api/v1/import/cherry-studio` (`dry_run: true` previews).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CherryImportSummary {
    pub dry_run: bool,
    pub assistants_imported: usize,
    pub topics_imported: usize,
    pub messages_imported: usize,
    pub warnings: Vec<String>,
    pub topics: Vec<CherryTopicSummary>,
}
