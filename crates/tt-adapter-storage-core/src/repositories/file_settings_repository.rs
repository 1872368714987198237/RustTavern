use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::fs;

use crate::file_system::{
    list_files_with_extension, read_json_file, write_json_file, write_json_file_sync,
};
use crate::preset_file_naming::load_named_preset_files;
use crate::sillytavern_sorting::{
    sort_paths_by_file_name_js_default, sort_strings_sillytavern_name,
};
use tt_domain::errors::DomainError;
use tt_domain::models::settings::{SettingsSnapshot, RustTavernSettings, UserSettings};
use tt_ports::repositories::settings_repository::{
    SettingsAggregateSignature, SettingsRepository, UserSettingsRevision,
};

pub struct FileSettingsRepository {
    rusttavern_settings_file: PathBuf,
    user_settings_file: PathBuf,
    user_settings_revision_file: PathBuf,
    base_directory: PathBuf,
}

const SILLYTAVERN_SETTINGS_AGGREGATE_DIRECTORIES: &[&str] = &[
    "KoboldAI Settings",
    "NovelAI Settings",
    "OpenAI Settings",
    "TextGen Settings",
    "worlds",
    "themes",
    "movingUI",
    "QuickReplies",
    "instruct",
    "context",
    "sysprompt",
    "reasoning",
];

const USER_SETTINGS_REVISION_CACHE_VERSION: u32 = 1;

#[derive(Clone, Debug, Eq, PartialEq)]
struct SettingsAggregateSignatureEntry {
    label: String,
    size: u64,
    modified_nanos: u128,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct UserSettingsRevisionCacheFile {
    version: u32,
    hash_algorithm: String,
    settings_hash: String,
    settings_file_size: u64,
    settings_file_modified_nanos: u128,
}

fn map_tauritavern_settings_read_error(path: &Path, error: std::io::Error) -> DomainError {
    tracing::error!("Failed to read file {:?}: {}", path, error);

    if error.kind() == std::io::ErrorKind::NotFound {
        DomainError::NotFound(format!("File not found: {}", path.display()))
    } else {
        DomainError::InternalError(format!("Failed to read file: {}", error))
    }
}

fn parse_tauritavern_settings(
    path: &Path,
    contents: &str,
) -> Result<RustTavernSettings, DomainError> {
    RustTavernSettings::from_json_str_with_compat(contents).map_err(|error| {
        tracing::error!("Failed to parse JSON from file {:?}: {}", path, error);
        DomainError::InvalidData(format!("Invalid JSON: {}", error))
    })
}

impl FileSettingsRepository {
    pub fn new(settings_dir: PathBuf) -> Self {
        let rusttavern_settings_file = settings_dir.join("tauritavern-settings.json");
        let user_settings_file = settings_dir.join("settings.json");
        let user_settings_revision_file = settings_dir
            .join("user")
            .join("cache")
            .join("settings_revision_v1.json");
        let base_directory = settings_dir;

        Self {
            rusttavern_settings_file,
            user_settings_file,
            user_settings_revision_file,
            base_directory,
        }
    }

    pub fn load_rusttavern_settings_sync(&self) -> Result<RustTavernSettings, DomainError> {
        if !self.rusttavern_settings_file.exists() {
            let default_settings = RustTavernSettings::default();
            self.save_tauritavern_settings_sync(&default_settings)?;
            return Ok(default_settings);
        }

        tracing::debug!(
            "Loading RustTavern settings from {}",
            self.rusttavern_settings_file.display()
        );

        let contents =
            std::fs::read_to_string(&self.rusttavern_settings_file).map_err(|error| {
                map_tauritavern_settings_read_error(&self.rusttavern_settings_file, error)
            })?;

        parse_tauritavern_settings(&self.rusttavern_settings_file, &contents)
    }

    fn save_tauritavern_settings_sync(
        &self,
        settings: &RustTavernSettings,
    ) -> Result<(), DomainError> {
        write_json_file_sync(&self.rusttavern_settings_file, settings)
    }

    async fn ensure_directory_exists(&self) -> Result<(), DomainError> {
        if let Some(parent) = self.rusttavern_settings_file.parent()
            && !parent.exists()
        {
            tracing::debug!("Creating settings directory: {:?}", parent);
            fs::create_dir_all(parent).await.map_err(|e| {
                tracing::error!("Failed to create settings directory: {}", e);
                DomainError::InternalError(format!("Failed to create settings directory: {}", e))
            })?;
        }
        Ok(())
    }

    async fn ensure_snapshots_directory_exists(&self) -> Result<PathBuf, DomainError> {
        let snapshots_dir = self.base_directory.join("snapshots");

        if !snapshots_dir.exists() {
            tracing::info!("Creating snapshots directory: {:?}", snapshots_dir);
            fs::create_dir_all(&snapshots_dir).await.map_err(|e| {
                tracing::error!("Failed to create snapshots directory: {}", e);
                DomainError::InternalError(format!("Failed to create snapshots directory: {}", e))
            })?;
        }

        Ok(snapshots_dir)
    }

    fn get_timestamp_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64
    }

    async fn read_json_files_from_directory(
        &self,
        dir: &Path,
    ) -> Result<Vec<UserSettings>, DomainError> {
        let mut result = Vec::new();
        let mut paths = list_files_with_extension(dir, "json").await?;
        sort_paths_by_file_name_js_default(&mut paths)?;

        for path in paths {
            match read_json_file::<UserSettings>(&path).await {
                Ok(settings) => {
                    result.push(settings);
                }
                Err(e) => {
                    tracing::warn!("Failed to read settings file {}: {}", path.display(), e);
                }
            }
        }

        Ok(result)
    }

    async fn read_presets_from_directory(
        &self,
        dir_name: &str,
    ) -> Result<Vec<UserSettings>, DomainError> {
        let dir = self.base_directory.join(dir_name);
        self.read_json_files_from_directory(&dir).await
    }

    async fn read_ai_settings(
        &self,
        dir_name: &str,
    ) -> Result<(Vec<String>, Vec<String>), DomainError> {
        let dir = self.base_directory.join(dir_name);

        let named_files = load_named_preset_files(&dir).await?;
        let mut settings = Vec::with_capacity(named_files.len());
        let mut names = Vec::with_capacity(named_files.len());

        for file in named_files {
            settings.push(file.raw_content);
            names.push(file.name);
        }

        Ok((settings, names))
    }

    fn settings_signature_entry(
        label: String,
        metadata: std::fs::Metadata,
    ) -> Result<SettingsAggregateSignatureEntry, DomainError> {
        Ok(SettingsAggregateSignatureEntry {
            label,
            size: metadata.len(),
            modified_nanos: Self::metadata_modified_nanos(&metadata)?,
        })
    }

    fn metadata_modified_nanos(metadata: &std::fs::Metadata) -> Result<u128, DomainError> {
        Ok(metadata
            .modified()
            .map_err(|error| {
                DomainError::InternalError(format!("Failed to read file modified time: {}", error))
            })?
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos())
    }

    async fn user_settings_file_revision_source(&self) -> Result<Option<(u64, u128)>, DomainError> {
        match fs::metadata(&self.user_settings_file).await {
            Ok(metadata) => {
                if !metadata.is_file() {
                    return Err(DomainError::InvalidData(format!(
                        "User settings path is not a file: {}",
                        self.user_settings_file.display()
                    )));
                }

                Ok(Some((
                    metadata.len(),
                    Self::metadata_modified_nanos(&metadata)?,
                )))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(DomainError::InternalError(format!(
                "Failed to read user settings metadata '{}': {}",
                self.user_settings_file.display(),
                error
            ))),
        }
    }

    async fn push_file_signature(
        entries: &mut Vec<SettingsAggregateSignatureEntry>,
        label: String,
        path: &Path,
    ) -> Result<(), DomainError> {
        match fs::metadata(path).await {
            Ok(metadata) => {
                if !metadata.is_file() {
                    return Err(DomainError::InvalidData(format!(
                        "Settings aggregate source is not a file: {}",
                        path.display()
                    )));
                }
                entries.push(Self::settings_signature_entry(label, metadata)?);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(DomainError::InternalError(format!(
                    "Failed to read settings aggregate source metadata '{}': {}",
                    path.display(),
                    error
                )));
            }
        }

        Ok(())
    }

    async fn push_directory_signature(
        &self,
        entries: &mut Vec<SettingsAggregateSignatureEntry>,
        dir_name: &str,
    ) -> Result<(), DomainError> {
        let dir = self.base_directory.join(dir_name);
        let mut paths = list_files_with_extension(&dir, "json").await?;
        paths.sort();

        for path in paths {
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| {
                    DomainError::InvalidData(format!(
                        "Settings aggregate file name is not valid UTF-8: {}",
                        path.display()
                    ))
                })?;
            Self::push_file_signature(entries, format!("{dir_name}/{file_name}"), &path).await?;
        }

        Ok(())
    }

    fn settings_signature_from_entries(
        entries: &[SettingsAggregateSignatureEntry],
    ) -> SettingsAggregateSignature {
        let mut revision = String::new();

        for entry in entries {
            revision.push_str(&entry.label);
            revision.push('\0');
            revision.push_str(&entry.size.to_string());
            revision.push('\0');
            revision.push_str(&entry.modified_nanos.to_string());
            revision.push('\n');
        }

        SettingsAggregateSignature::from_revision(revision)
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    fn enforce_mobile_theme_chat_width(theme: &mut UserSettings) {
        if let Some(theme_obj) = theme.data.as_object_mut() {
            theme_obj.insert("chat_width".to_string(), serde_json::Value::from(100));
        }
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    fn enforce_mobile_theme_chat_width(_theme: &mut UserSettings) {}
}

#[async_trait]
impl SettingsRepository for FileSettingsRepository {
    async fn save_tauritavern_settings(
        &self,
        settings: &RustTavernSettings,
    ) -> Result<(), DomainError> {
        self.ensure_directory_exists().await?;

        write_json_file(&self.rusttavern_settings_file, settings).await?;
        Ok(())
    }

    async fn load_tauritavern_settings(&self) -> Result<RustTavernSettings, DomainError> {
        if !self.rusttavern_settings_file.exists() {
            let default_settings = RustTavernSettings::default();
            self.save_tauritavern_settings(&default_settings).await?;
            return Ok(default_settings);
        }

        tracing::debug!(
            "Loading RustTavern settings from {}",
            self.rusttavern_settings_file.display()
        );

        let contents = fs::read_to_string(&self.rusttavern_settings_file)
            .await
            .map_err(|error| {
                map_tauritavern_settings_read_error(&self.rusttavern_settings_file, error)
            })?;

        parse_tauritavern_settings(&self.rusttavern_settings_file, &contents)
    }

    async fn save_user_settings(&self, settings: &UserSettings) -> Result<(), DomainError> {
        self.ensure_directory_exists().await?;

        tracing::info!(
            "Saving user settings to {}",
            self.user_settings_file.display()
        );
        write_json_file(&self.user_settings_file, settings).await?;
        Ok(())
    }

    async fn load_user_settings(&self) -> Result<UserSettings, DomainError> {
        if !self.user_settings_file.exists() {
            let default_settings = UserSettings::default();
            self.save_user_settings(&default_settings).await?;
            return Ok(default_settings);
        }

        tracing::info!(
            "Loading user settings from {}",
            self.user_settings_file.display()
        );
        read_json_file::<UserSettings>(&self.user_settings_file).await
    }

    async fn load_user_settings_revision(
        &self,
    ) -> Result<Option<UserSettingsRevision>, DomainError> {
        let Some((settings_file_size, settings_file_modified_nanos)) =
            self.user_settings_file_revision_source().await?
        else {
            return Ok(None);
        };

        let cache = match read_json_file::<UserSettingsRevisionCacheFile>(
            &self.user_settings_revision_file,
        )
        .await
        {
            Ok(cache) => cache,
            Err(DomainError::NotFound(_)) => return Ok(None),
            Err(error) => {
                tracing::warn!(
                    "Ignoring user settings revision cache '{}': {}",
                    self.user_settings_revision_file.display(),
                    error
                );
                return Ok(None);
            }
        };

        if cache.version != USER_SETTINGS_REVISION_CACHE_VERSION
            || cache.settings_file_size != settings_file_size
            || cache.settings_file_modified_nanos != settings_file_modified_nanos
        {
            return Ok(None);
        }

        Ok(Some(UserSettingsRevision {
            hash_algorithm: cache.hash_algorithm,
            settings_hash: cache.settings_hash,
        }))
    }

    async fn save_user_settings_revision(
        &self,
        revision: &UserSettingsRevision,
    ) -> Result<(), DomainError> {
        let Some((settings_file_size, settings_file_modified_nanos)) =
            self.user_settings_file_revision_source().await?
        else {
            return Err(DomainError::NotFound(format!(
                "File not found: {}",
                self.user_settings_file.display()
            )));
        };

        let cache = UserSettingsRevisionCacheFile {
            version: USER_SETTINGS_REVISION_CACHE_VERSION,
            hash_algorithm: revision.hash_algorithm.clone(),
            settings_hash: revision.settings_hash.clone(),
            settings_file_size,
            settings_file_modified_nanos,
        };

        write_json_file(&self.user_settings_revision_file, &cache).await
    }

    async fn create_snapshot(&self) -> Result<(), DomainError> {
        let snapshots_dir = self.ensure_snapshots_directory_exists().await?;
        let settings = self.load_user_settings().await?;
        let timestamp = self.get_timestamp_ms();
        let snapshot_file = snapshots_dir.join(format!("settings_{}.json", timestamp));

        tracing::info!("Creating settings snapshot: {}", snapshot_file.display());
        write_json_file(&snapshot_file, &settings).await?;

        Ok(())
    }

    async fn get_snapshots(&self) -> Result<Vec<SettingsSnapshot>, DomainError> {
        let snapshots_dir = self.ensure_snapshots_directory_exists().await?;

        let mut snapshots = Vec::new();
        let mut entries = fs::read_dir(&snapshots_dir).await.map_err(|e| {
            DomainError::InternalError(format!("Failed to read snapshots directory: {}", e))
        })?;

        while let Some(entry) = entries.next_entry().await.map_err(|e| {
            DomainError::InternalError(format!("Failed to read directory entry: {}", e))
        })? {
            let path = entry.path();

            if path.is_file() && path.extension().is_some_and(|ext| ext == "json") {
                let file_name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default();

                if let Some(timestamp_str) = file_name.strip_prefix("settings_")
                    && let Ok(timestamp) = timestamp_str.parse::<i64>()
                {
                    let metadata = fs::metadata(&path).await.map_err(|e| {
                        DomainError::InternalError(format!("Failed to get file metadata: {}", e))
                    })?;

                    snapshots.push(SettingsSnapshot {
                        date: timestamp,
                        name: file_name.to_string(),
                        size: metadata.len(),
                    });
                }
            }
        }

        snapshots.sort_by_key(|snapshot| Reverse(snapshot.date));

        Ok(snapshots)
    }

    async fn load_snapshot(&self, name: &str) -> Result<UserSettings, DomainError> {
        let snapshots_dir = self.ensure_snapshots_directory_exists().await?;
        let snapshot_file = snapshots_dir.join(format!("{}.json", name));

        if !snapshot_file.exists() {
            return Err(DomainError::NotFound(format!(
                "Snapshot {} not found",
                name
            )));
        }

        tracing::info!("Loading settings snapshot: {}", snapshot_file.display());
        let settings = read_json_file::<UserSettings>(&snapshot_file).await?;

        Ok(settings)
    }

    async fn restore_snapshot(&self, name: &str) -> Result<(), DomainError> {
        let settings = self.load_snapshot(name).await?;
        self.save_user_settings(&settings).await?;

        Ok(())
    }

    async fn get_sillytavern_settings_signature(
        &self,
    ) -> Result<SettingsAggregateSignature, DomainError> {
        let mut entries = Vec::new();

        Self::push_file_signature(
            &mut entries,
            "settings.json".to_string(),
            &self.user_settings_file,
        )
        .await?;

        for dir_name in SILLYTAVERN_SETTINGS_AGGREGATE_DIRECTORIES {
            self.push_directory_signature(&mut entries, dir_name)
                .await?;
        }

        entries.sort_by(|left, right| left.label.cmp(&right.label));

        Ok(Self::settings_signature_from_entries(&entries))
    }

    async fn get_themes(&self) -> Result<Vec<UserSettings>, DomainError> {
        let mut themes = self.read_presets_from_directory("themes").await?;

        for theme in &mut themes {
            Self::enforce_mobile_theme_chat_width(theme);
        }

        Ok(themes)
    }

    async fn get_moving_ui_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
        self.read_presets_from_directory("movingUI").await
    }

    async fn get_quick_reply_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
        self.read_presets_from_directory("QuickReplies").await
    }

    async fn get_instruct_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
        self.read_presets_from_directory("instruct").await
    }

    async fn get_context_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
        self.read_presets_from_directory("context").await
    }

    async fn get_sysprompt_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
        self.read_presets_from_directory("sysprompt").await
    }

    async fn get_reasoning_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
        self.read_presets_from_directory("reasoning").await
    }

    async fn get_koboldai_settings(&self) -> Result<(Vec<String>, Vec<String>), DomainError> {
        self.read_ai_settings("KoboldAI Settings").await
    }

    async fn get_novelai_settings(&self) -> Result<(Vec<String>, Vec<String>), DomainError> {
        self.read_ai_settings("NovelAI Settings").await
    }

    async fn get_openai_settings(&self) -> Result<(Vec<String>, Vec<String>), DomainError> {
        self.read_ai_settings("OpenAI Settings").await
    }

    async fn get_textgen_settings(&self) -> Result<(Vec<String>, Vec<String>), DomainError> {
        self.read_ai_settings("TextGen Settings").await
    }

    async fn get_world_names(&self) -> Result<Vec<String>, DomainError> {
        let worlds_dir = self.base_directory.join("worlds");

        if !worlds_dir.exists() {
            return Ok(Vec::new());
        }

        let mut world_names = list_files_with_extension(&worlds_dir, "json")
            .await?
            .into_iter()
            .filter_map(|path| {
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .map(|name| name.to_string())
            })
            .collect::<Vec<_>>();

        sort_strings_sillytavern_name(&mut world_names);

        Ok(world_names)
    }
}

#[cfg(test)]
mod tests;
