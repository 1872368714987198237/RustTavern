use std::collections::HashSet;
use std::path::PathBuf;

use async_trait::async_trait;
use tt_domain::errors::DomainError;
use tt_ports::backup_store::{BackupFileEntry, BackupMetaRecord, BackupStore};

/// Filesystem implementation of [`BackupStore`] rooted at `<data_root>/default-user`.
pub struct FileBackupStore {
    default_user_dir: PathBuf,
}

impl FileBackupStore {
    pub fn new(default_user_dir: PathBuf) -> Self {
        Self { default_user_dir }
    }

    #[allow(dead_code)]
    pub fn default_user_dir(&self) -> &PathBuf {
        &self.default_user_dir
    }
}

#[async_trait]
impl BackupStore for FileBackupStore {
    async fn list_entries(&self) -> Result<Vec<BackupFileEntry>, DomainError> {
        todo!("TODO(swarm): implement FileBackupStore::list_entries")
    }
    async fn list_physical_names(&self) -> Result<HashSet<String>, DomainError> {
        todo!("TODO(swarm): implement FileBackupStore::list_physical_names")
    }
    async fn backup_exists(&self, _id: &str) -> bool {
        todo!("TODO(swarm): implement FileBackupStore::backup_exists")
    }
    async fn meta_exists(&self, _id: &str) -> bool {
        todo!("TODO(swarm): implement FileBackupStore::meta_exists")
    }
    async fn read_backup_bytes(&self, _id: &str) -> Result<Vec<u8>, DomainError> {
        todo!("TODO(swarm): implement FileBackupStore::read_backup_bytes")
    }
    async fn read_meta(&self, _id: &str) -> Option<BackupMetaRecord> {
        todo!("TODO(swarm): implement FileBackupStore::read_meta")
    }
    async fn write_backup_bytes(&self, _id: &str, _bytes: &[u8]) -> Result<(), DomainError> {
        todo!("TODO(swarm): implement FileBackupStore::write_backup_bytes")
    }
    async fn write_meta(&self, _meta: &BackupMetaRecord) -> Result<(), DomainError> {
        todo!("TODO(swarm): implement FileBackupStore::write_meta")
    }
    async fn delete_backup(&self, _id: &str) -> Result<bool, DomainError> {
        todo!("TODO(swarm): implement FileBackupStore::delete_backup")
    }
    async fn backup_file_stat(&self, _id: &str) -> Result<(u64, String), DomainError> {
        todo!("TODO(swarm): implement FileBackupStore::backup_file_stat")
    }
    async fn read_character_file(&self, _character_file: &str) -> Result<Vec<u8>, DomainError> {
        todo!("TODO(swarm): implement FileBackupStore::read_character_file")
    }
    async fn write_character_file_atomic(
        &self,
        _character_file: &str,
        _bytes: &[u8],
    ) -> Result<(), DomainError> {
        todo!("TODO(swarm): implement FileBackupStore::write_character_file_atomic")
    }
    async fn read_settings_file(&self) -> Result<Vec<u8>, DomainError> {
        todo!("TODO(swarm): implement FileBackupStore::read_settings_file")
    }
    async fn write_settings_file_atomic(&self, _bytes: &[u8]) -> Result<(), DomainError> {
        todo!("TODO(swarm): implement FileBackupStore::write_settings_file_atomic")
    }
}
