use std::collections::HashSet;
use std::path::Path;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tt_domain::errors::DomainError;

fn has_illegal_filename_chars(value: &str) -> bool {
    value.chars().any(|ch| {
        matches!(ch, '/' | '\\' | '\0' | ':' | '<' | '>' | '|' | '?' | '*') || ch.is_control()
    })
}

fn is_windows_reserved_stem(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    let stem = lower.split('.').next().unwrap_or(lower.as_str());
    matches!(stem, "con" | "prn" | "aux" | "nul")
        || stem
            .strip_prefix("com")
            .is_some_and(|suffix| suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_digit())
        || stem
            .strip_prefix("lpt")
            .is_some_and(|suffix| suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_digit())
}

/// Validates a backup id: single path component, no traversal, known prefix.
pub fn validate_backup_id(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Backup id is required");
    }
    if has_illegal_filename_chars(trimmed) || trimmed.contains("..") {
        return Err("Invalid backup id: path traversal or illegal filename characters are not allowed");
    }
    if is_windows_reserved_stem(trimmed) {
        return Err("Invalid backup id: reserved device name is not allowed");
    }
    let path = Path::new(trimmed);
    if path.components().count() != 1 || path.file_name().and_then(|name| name.to_str()) != Some(trimmed)
    {
        return Err("Invalid backup id");
    }
    if !(trimmed.starts_with("chat_")
        || trimmed.starts_with("character_")
        || trimmed.starts_with("settings_"))
    {
        return Err("Invalid backup id prefix");
    }
    Ok(trimmed.to_string())
}

/// Validates a single plain file name (no separators or traversal segments).
pub fn validate_file_name_component(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("File name is required");
    }
    if has_illegal_filename_chars(trimmed) || trimmed.contains("..") {
        return Err("Invalid file name: path traversal or illegal filename characters are not allowed");
    }
    if is_windows_reserved_stem(trimmed) {
        return Err("Invalid file name: reserved device name is not allowed");
    }
    let path = Path::new(trimmed);
    if path.components().count() != 1 || path.file_name().and_then(|name| name.to_str()) != Some(trimmed)
    {
        return Err("Invalid file name");
    }
    Ok(trimmed.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupMetaRecord {
    pub id: String,
    pub scope: String,
    pub target: String,
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub chat_file: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupFileEntry {
    pub file_name: String,
    pub size_bytes: u64,
    pub modified_rfc3339: String,
    pub meta: Option<BackupMetaRecord>,
}

/// Outbound storage port for cold backup snapshots (chat, character card, settings).
#[async_trait]
pub trait BackupStore: Send + Sync {
    async fn ensure_backups_dir(&self) -> Result<(), DomainError>;
    async fn list_entries(&self) -> Result<Vec<BackupFileEntry>, DomainError>;
    async fn list_physical_names(&self) -> Result<HashSet<String>, DomainError>;
    async fn backup_exists(&self, id: &str) -> bool;
    async fn meta_exists(&self, id: &str) -> bool;
    async fn read_backup_bytes(&self, id: &str) -> Result<Vec<u8>, DomainError>;
    /// Reads a temporary file materialized outside the backups directory (e.g. decoded `.zst`).
    async fn read_materialized_file(&self, path: &str) -> Result<Vec<u8>, DomainError>;
    async fn read_meta(&self, id: &str) -> Option<BackupMetaRecord>;
    async fn write_backup_bytes(&self, id: &str, bytes: &[u8]) -> Result<(), DomainError>;
    async fn write_meta(&self, meta: &BackupMetaRecord) -> Result<(), DomainError>;
    async fn delete_backup(&self, id: &str) -> Result<bool, DomainError>;
    async fn backup_file_stat(&self, id: &str) -> Result<(u64, String), DomainError>;
    async fn read_character_file(&self, character_file: &str) -> Result<Vec<u8>, DomainError>;
    async fn write_character_file_atomic(
        &self,
        character_file: &str,
        bytes: &[u8],
    ) -> Result<(), DomainError>;
    async fn read_settings_file(&self) -> Result<Vec<u8>, DomainError>;
    async fn write_settings_file_atomic(&self, bytes: &[u8]) -> Result<(), DomainError>;
    async fn write_settings_target_atomic(
        &self,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<(), DomainError>;
}
