use std::collections::HashSet;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tt_domain::errors::DomainError;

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
    async fn list_entries(&self) -> Result<Vec<BackupFileEntry>, DomainError>;
    async fn list_physical_names(&self) -> Result<HashSet<String>, DomainError>;
    async fn backup_exists(&self, id: &str) -> bool;
    async fn meta_exists(&self, id: &str) -> bool;
    async fn read_backup_bytes(&self, id: &str) -> Result<Vec<u8>, DomainError>;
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
}
