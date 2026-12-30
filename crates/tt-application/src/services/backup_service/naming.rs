//! Pure backup naming, classification and parsing helpers.

use chrono::{Local, NaiveDateTime, SecondsFormat, TimeZone, Utc};
use serde_json::Value;
use tt_domain::models::chat::{Chat, ChatMessage};

use crate::errors::ApplicationError;

#[derive(Debug, Clone)]
pub struct ChatBackupName {
    pub character_hint: String,
    pub created_at: String,
    pub sort_key: i64,
}

pub fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

pub fn logical_chat_name(file_name: &str) -> String {
    file_name
        .strip_suffix(".zst")
        .unwrap_or(file_name)
        .to_string()
}

pub fn is_chat_backup_file(file_name: &str) -> bool {
    let logical = logical_chat_name(file_name);
    logical.starts_with("chat_") && logical.ends_with(".jsonl")
}

pub fn parse_chat_backup_name(file_name: &str) -> Option<ChatBackupName> {
    if !is_chat_backup_file(file_name) {
        return None;
    }
    let logical = logical_chat_name(file_name);
    let stem = logical.strip_prefix("chat_")?.strip_suffix(".jsonl")?;
    let (character_part, timestamp) = stem.rsplit_once('_')?;
    let naive = NaiveDateTime::parse_from_str(timestamp, "%Y%m%d-%H%M%S").ok()?;
    let local = Local.from_local_datetime(&naive).single();
    let (created_at, sort_key) = match local {
        Some(date) => (
            date.to_rfc3339_opts(SecondsFormat::Secs, false),
            date.timestamp_millis(),
        ),
        None => (
            format!("{}Z", naive.format("%Y-%m-%dT%H:%M:%S")),
            Utc.from_utc_datetime(&naive).timestamp_millis(),
        ),
    };
    Some(ChatBackupName {
        character_hint: character_part.to_string(),
        created_at,
        sort_key,
    })
}

pub fn classify_backup_file(file_name: &str) -> Option<&'static str> {
    if is_chat_backup_file(file_name) {
        Some("chat")
    } else if file_name.starts_with("character_") && file_name.ends_with(".png") {
        Some("character")
    } else if file_name.starts_with("settings_") && file_name.ends_with(".json") {
        Some("settings")
    } else {
        None
    }
}

pub fn sanitize_backup_component(input: &str) -> String {
    let sanitized: String = input
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = sanitized.trim_matches('_');
    let fallback = if trimmed.is_empty() { "backup" } else { trimmed };
    fallback.chars().take(64).collect()
}

pub fn validate_settings_target(target: &str) -> Result<String, ApplicationError> {
    let trimmed = target.trim();
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return Err(ApplicationError::ValidationError(
            "Invalid settings backup target".to_string(),
        ));
    }
    if trimmed.is_empty() || trimmed == "settings" {
        return Ok("settings.json".to_string());
    }
    if trimmed.starts_with("settings") && trimmed.ends_with(".json") {
        return Ok(trimmed.to_string());
    }
    Err(ApplicationError::ValidationError(format!(
        "Unsupported settings backup target: {target}"
    )))
}

pub fn parse_chat_backup_bytes(bytes: &[u8], file_name: &str) -> Result<Chat, ApplicationError> {
    let text = std::str::from_utf8(bytes).map_err(|error| {
        ApplicationError::ValidationError(format!("Chat backup is not valid UTF-8: {error}"))
    })?;
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let Some(header_line) = lines.next() else {
        return Err(ApplicationError::ValidationError(format!(
            "Chat backup {file_name} is empty"
        )));
    };
    let header: Value = serde_json::from_str(header_line).map_err(|error| {
        ApplicationError::ValidationError(format!("Chat backup header is invalid JSON: {error}"))
    })?;
    if !header.is_object() {
        return Err(ApplicationError::ValidationError(
            "Chat backup header must be a JSON object".to_string(),
        ));
    }
    let mut chat: Chat = serde_json::from_value(header).map_err(|error| {
        ApplicationError::ValidationError(format!("Chat backup header is invalid: {error}"))
    })?;
    chat.messages.clear();
    for (index, line) in lines.enumerate() {
        let message: ChatMessage = serde_json::from_str(line).map_err(|error| {
            ApplicationError::ValidationError(format!(
                "Chat backup message at line {} is invalid: {error}",
                index + 2
            ))
        })?;
        chat.messages.push(message);
    }
    Ok(chat)
}
