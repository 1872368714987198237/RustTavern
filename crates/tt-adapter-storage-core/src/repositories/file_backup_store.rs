use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, Utc};
use tt_domain::errors::DomainError;
use tt_ports::backup_store::{
    validate_backup_id, validate_file_name_component, BackupFileEntry, BackupMetaRecord,
    BackupStore,
};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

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

    fn backups_dir(&self) -> PathBuf {
        self.default_user_dir.join("backups")
    }

    fn characters_dir(&self) -> PathBuf {
        self.default_user_dir.join("characters")
    }

    fn settings_path(&self) -> PathBuf {
        self.default_user_dir.join("settings.json")
    }

    fn meta_path(&self, physical_id: &str) -> PathBuf {
        self.backups_dir().join(format!("{physical_id}.meta.json"))
    }

    fn require_backup_id(id: &str) -> Result<String, DomainError> {
        validate_backup_id(id).map_err(|message| DomainError::InvalidData(message.to_string()))
    }

    async fn read_meta_file(&self, physical_id: &str) -> Option<BackupMetaRecord> {
        let bytes = tokio::fs::read(self.meta_path(physical_id)).await.ok()?;
        serde_json::from_slice(&bytes).ok()
    }
}

fn file_modified_rfc3339(metadata: &std::fs::Metadata) -> String {
    metadata
        .modified()
        .ok()
        .map(|time| DateTime::<Utc>::from(time).to_rfc3339_opts(SecondsFormat::Secs, true))
        .unwrap_or_else(|| Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// Writes `bytes` to a sibling temp file and renames it over `destination`, so
/// a failed restore never leaves a truncated card or settings file behind.
async fn atomic_write_file(
    destination: &Path,
    bytes: &[u8],
    label: &str,
) -> Result<(), DomainError> {
    let parent = destination.parent().ok_or_else(|| {
        DomainError::InternalError(format!(
            "{label} destination has no parent: {}",
            destination.display()
        ))
    })?;
    let file_name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("restore");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let nonce = format!(
        "{}-{}-{}",
        std::process::id(),
        nanos,
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let temp = parent.join(format!(".{file_name}.{nonce}.tmp"));
    let result = async {
        tokio::fs::write(&temp, bytes).await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to write temporary {label} {}: {error}",
                temp.display()
            ))
        })?;
        tokio::fs::rename(&temp, destination)
            .await
            .map_err(|error| {
                DomainError::InternalError(format!(
                    "Failed to replace {label} {}: {error}",
                    destination.display()
                ))
            })
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&temp).await;
    }
    result
}

#[async_trait]
impl BackupStore for FileBackupStore {
    async fn ensure_backups_dir(&self) -> Result<(), DomainError> {
        let dir = self.backups_dir();
        tokio::fs::create_dir_all(&dir).await.map_err(|error| {
            DomainError::InternalError(format!("Failed to create backup directory: {error}"))
        })
    }

    async fn list_entries(&self) -> Result<Vec<BackupFileEntry>, DomainError> {
        let dir = self.backups_dir();
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(DomainError::InternalError(format!(
                    "Failed to list backup directory {}: {error}",
                    dir.display()
                )));
            }
        };
        let mut collected = Vec::new();
        while let Some(entry) = entries.next_entry().await.map_err(|error| {
            DomainError::InternalError(format!("Failed to list backup directory: {error}"))
        })? {
            let file_name = entry.file_name().to_string_lossy().to_string();
            if file_name.starts_with('.') || file_name.ends_with(".meta.json") {
                continue;
            }
            let metadata = match entry.metadata().await {
                Ok(metadata) if metadata.is_file() => metadata,
                _ => continue,
            };
            let meta = self.read_meta_file(&file_name).await;
            collected.push(BackupFileEntry {
                file_name,
                size_bytes: metadata.len(),
                modified_rfc3339: file_modified_rfc3339(&metadata),
                meta,
            });
        }
        Ok(collected)
    }

    async fn list_physical_names(&self) -> Result<HashSet<String>, DomainError> {
        let dir = self.backups_dir();
        let mut names = HashSet::new();
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(names),
            Err(error) => {
                return Err(DomainError::InternalError(format!(
                    "Failed to read backup directory {}: {error}",
                    dir.display()
                )));
            }
        };
        while let Some(entry) = entries.next_entry().await.map_err(|error| {
            DomainError::InternalError(format!("Failed to list backup directory: {error}"))
        })? {
            if entry
                .file_type()
                .await
                .map(|kind| kind.is_file())
                .unwrap_or(false)
            {
                names.insert(entry.file_name().to_string_lossy().to_string());
            }
        }
        Ok(names)
    }

    async fn backup_exists(&self, id: &str) -> bool {
        let Ok(valid_id) = validate_backup_id(id) else {
            return false;
        };
        tokio::fs::metadata(self.backups_dir().join(valid_id))
            .await
            .map(|metadata| metadata.is_file())
            .unwrap_or(false)
    }

    async fn meta_exists(&self, id: &str) -> bool {
        let Ok(valid_id) = validate_backup_id(id) else {
            return false;
        };
        tokio::fs::metadata(self.meta_path(&valid_id))
            .await
            .map(|metadata| metadata.is_file())
            .unwrap_or(false)
    }

    async fn read_backup_bytes(&self, id: &str) -> Result<Vec<u8>, DomainError> {
        let valid_id = Self::require_backup_id(id)?;
        let path = self.backups_dir().join(&valid_id);
        tokio::fs::read(&path).await.map_err(|error| {
            DomainError::NotFound(format!(
                "Failed to read backup file {}: {error}",
                path.display()
            ))
        })
    }

    async fn read_materialized_file(&self, path: &str) -> Result<Vec<u8>, DomainError> {
        tokio::fs::read(path).await.map_err(|error| {
            DomainError::InternalError(format!("Failed to read decoded chat backup: {error}"))
        })
    }

    async fn read_meta(&self, id: &str) -> Option<BackupMetaRecord> {
        let valid_id = validate_backup_id(id).ok()?;
        self.read_meta_file(&valid_id).await
    }

    async fn write_backup_bytes(&self, id: &str, bytes: &[u8]) -> Result<(), DomainError> {
        let valid_id = Self::require_backup_id(id)?;
        let dir = self.backups_dir();
        tokio::fs::create_dir_all(&dir).await.map_err(|error| {
            DomainError::InternalError(format!("Failed to create backup directory: {error}"))
        })?;
        let destination = dir.join(&valid_id);
        tokio::fs::write(&destination, bytes).await.map_err(|error| {
            DomainError::InternalError(format!("Failed to write backup {valid_id}: {error}"))
        })
    }

    async fn write_meta(&self, meta: &BackupMetaRecord) -> Result<(), DomainError> {
        let valid_id = Self::require_backup_id(&meta.id)?;
        let bytes = serde_json::to_vec_pretty(meta).map_err(|error| {
            DomainError::InternalError(format!("Failed to serialize backup metadata: {error}"))
        })?;
        let dir = self.backups_dir();
        tokio::fs::create_dir_all(&dir).await.map_err(|error| {
            DomainError::InternalError(format!("Failed to create backup directory: {error}"))
        })?;
        tokio::fs::write(self.meta_path(&valid_id), bytes)
            .await
            .map_err(|error| {
                DomainError::InternalError(format!("Failed to write backup metadata: {error}"))
            })
    }

    async fn delete_backup(&self, id: &str) -> Result<bool, DomainError> {
        let valid_id = Self::require_backup_id(id)?;
        let path = self.backups_dir().join(&valid_id);
        let deleted = match tokio::fs::remove_file(&path).await {
            Ok(()) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => {
                return Err(DomainError::InternalError(format!(
                    "Failed to delete backup {valid_id}: {error}"
                )));
            }
        };
        let _ = tokio::fs::remove_file(self.meta_path(&valid_id)).await;
        Ok(deleted)
    }

    async fn backup_file_stat(&self, id: &str) -> Result<(u64, String), DomainError> {
        let valid_id = Self::require_backup_id(id)?;
        let path = self.backups_dir().join(&valid_id);
        let metadata = tokio::fs::metadata(&path).await.map_err(|error| {
            DomainError::NotFound(format!(
                "Failed to read backup file {}: {error}",
                path.display()
            ))
        })?;
        Ok((metadata.len(), file_modified_rfc3339(&metadata)))
    }

    async fn read_character_file(&self, character_file: &str) -> Result<Vec<u8>, DomainError> {
        let file_name = validate_file_name_component(character_file)
            .map_err(|message| DomainError::InvalidData(message.to_string()))?;
        let path = self.characters_dir().join(&file_name);
        tokio::fs::read(&path).await.map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                DomainError::NotFound(format!("Character file not found: {file_name}"))
            } else {
                DomainError::InternalError(format!(
                    "Failed to read character file {}: {error}",
                    path.display()
                ))
            }
        })
    }

    async fn write_character_file_atomic(
        &self,
        character_file: &str,
        bytes: &[u8],
    ) -> Result<(), DomainError> {
        let file_name = validate_file_name_component(character_file)
            .map_err(|message| DomainError::InvalidData(message.to_string()))?;
        let destination = self.characters_dir().join(&file_name);
        atomic_write_file(&destination, bytes, "character card").await
    }

    async fn read_settings_file(&self) -> Result<Vec<u8>, DomainError> {
        let path = self.settings_path();
        tokio::fs::read(&path).await.map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                DomainError::NotFound("Settings file not found".to_string())
            } else {
                DomainError::InternalError(format!(
                    "Failed to read settings file {}: {error}",
                    path.display()
                ))
            }
        })
    }

    async fn write_settings_file_atomic(&self, bytes: &[u8]) -> Result<(), DomainError> {
        let destination = self.settings_path();
        atomic_write_file(&destination, bytes, "settings file").await
    }

    async fn write_settings_target_atomic(
        &self,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<(), DomainError> {
        let file_name = validate_file_name_component(file_name)
            .map_err(|message| DomainError::InvalidData(message.to_string()))?;
        let destination = self.default_user_dir.join(&file_name);
        atomic_write_file(&destination, bytes, "settings file").await
    }
}
