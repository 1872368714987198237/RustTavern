use std::collections::HashSet;
use std::path::Path;

use tokio::fs::{self, File};
use tokio::io::{AsyncBufReadExt, BufReader};
use tt_domain::errors::DomainError;
use tt_domain::models::chat::strip_jsonl_extension;
use tt_ports::repositories::chat_repository::ChatSearchResult;

use crate::file_system::list_files_with_extension;

use super::super::FileChatRepository;
use super::cache::SummaryCacheEntry;

#[derive(Clone, Debug)]
pub(crate) struct ChatFileDescriptor {
    pub character_name: String,
    pub file_name: String,
    pub path: std::path::PathBuf,
}

impl FileChatRepository {
    async fn list_character_chat_directory_keys(&self) -> Result<Vec<String>, DomainError> {
        if !self.characters_dir.exists() {
            return Ok(Vec::new());
        }

        let mut entries = fs::read_dir(&self.characters_dir).await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to read characters directory {:?}: {}",
                self.characters_dir, error
            ))
        })?;

        let mut keys = HashSet::new();
        while let Some(entry) = entries.next_entry().await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to read characters directory entry {:?}: {}",
                self.characters_dir, error
            ))
        })? {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }

            let is_character_card = path
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("png"))
                .unwrap_or(false);
            if !is_character_card {
                continue;
            }

            let Some(file_stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if file_stem.is_empty() {
                continue;
            }
            keys.insert(file_stem.to_string());
        }

        let mut sorted_keys: Vec<String> = keys.into_iter().collect();
        sorted_keys.sort();
        Ok(sorted_keys)
    }

    pub(crate) async fn clear_summary_cache(&self) {
        let mut cache = self.summary_cache.lock().await;
        if cache.ensure_loaded().is_err() {
            return;
        }
        cache.clear();
    }

    pub(crate) async fn remove_summary_cache_for_path(&self, path: &Path) {
        let mut cache = self.summary_cache.lock().await;
        if cache.ensure_loaded().is_err() {
            return;
        }
        cache.remove(&Self::summary_cache_key(path));
    }

    pub(crate) async fn get_cached_search_results(
        &self,
        key: &str,
    ) -> Option<Vec<ChatSearchResult>> {
        let mut cache = self.summary_cache.lock().await;
        if cache.ensure_loaded().is_err() {
            return None;
        }
        cache.get_search_results(key)
    }

    pub(crate) async fn cache_search_results(&self, key: String, results: Vec<ChatSearchResult>) {
        let mut cache = self.summary_cache.lock().await;
        if cache.ensure_loaded().is_err() {
            return;
        }
        cache.set_search_results(key, results);
    }

    async fn ensure_summary_index_loaded(&self) -> Result<(), DomainError> {
        let mut cache = self.summary_cache.lock().await;
        cache.ensure_loaded()
    }

    pub(crate) async fn flush_summary_index_if_needed(&self) -> Result<(), DomainError> {
        let mut cache = self.summary_cache.lock().await;
        cache.ensure_loaded()?;
        if !cache.is_dirty() {
            return Ok(());
        }

        let index_path = cache.index_path().to_path_buf();
        let bytes = cache.serialize_snapshot()?;

        if let Some(parent) = index_path.parent() {
            fs::create_dir_all(parent).await.map_err(|error| {
                DomainError::InternalError(format!(
                    "Failed to create chat summary index directory {:?}: {}",
                    parent, error
                ))
            })?;
        }

        fs::write(&index_path, bytes).await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to write chat summary index {:?}: {}",
                index_path, error
            ))
        })?;

        cache.mark_clean();

        Ok(())
    }

    pub(crate) async fn list_character_chat_files(
        &self,
        character_filter: Option<&str>,
    ) -> Result<Vec<ChatFileDescriptor>, DomainError> {
        self.ensure_directory_exists().await?;

        if let Some(character_name) = character_filter {
            let dir = self.resolve_character_chat_dir(character_name).await?;
            let files = list_files_with_extension(&dir, "jsonl").await?;
            return Ok(files
                .into_iter()
                .filter_map(|path| {
                    let file_name = path.file_name()?.to_str()?.to_string();
                    Some(ChatFileDescriptor {
                        character_name: character_name.to_string(),
                        file_name,
                        path,
                    })
                })
                .collect());
        }

        let mut descriptors = Vec::new();
        for character_name in self.list_character_chat_directory_keys().await? {
            let path = self.resolve_character_chat_dir(&character_name).await?;
            let files = list_files_with_extension(&path, "jsonl").await?;
            descriptors.extend(files.into_iter().filter_map(|file_path| {
                let file_name = file_path.file_name()?.to_str()?.to_string();
                Some(ChatFileDescriptor {
                    character_name: character_name.clone(),
                    file_name,
                    path: file_path,
                })
            }));
        }

        let root_chat_files = list_files_with_extension(&self.chats_dir, "jsonl").await?;
        descriptors.extend(root_chat_files.into_iter().filter_map(|path| {
            let file_name = path.file_name()?.to_str()?.to_string();
            Some(ChatFileDescriptor {
                character_name: String::new(),
                file_name,
                path,
            })
        }));

        Ok(descriptors)
    }

    pub(crate) async fn list_group_chat_files(
        &self,
        chat_ids: Option<&[String]>,
    ) -> Result<Vec<ChatFileDescriptor>, DomainError> {
        self.ensure_directory_exists().await?;

        if let Some(chat_ids) = chat_ids {
            let id_set: HashSet<String> = chat_ids
                .iter()
                .map(|id| strip_jsonl_extension(id).to_string())
                .collect();

            let mut descriptors = Vec::new();
            for id in id_set {
                let path = self.get_group_chat_path(&id)?;
                if !path.exists() {
                    continue;
                }
                descriptors.push(ChatFileDescriptor {
                    character_name: String::new(),
                    file_name: Self::normalize_jsonl_file_name(&id)?,
                    path,
                });
            }
            return Ok(descriptors);
        }

        let files = list_files_with_extension(&self.group_chats_dir, "jsonl").await?;
        Ok(files
            .into_iter()
            .filter_map(|path| {
                let file_name = path.file_name()?.to_str()?.to_string();
                Some(ChatFileDescriptor {
                    character_name: String::new(),
                    file_name,
                    path,
                })
            })
            .collect())
    }

    pub(crate) async fn get_chat_summary_entry(
        &self,
        descriptor: &ChatFileDescriptor,
        require_fingerprint: bool,
    ) -> Result<SummaryCacheEntry, DomainError> {
        self.ensure_summary_index_loaded().await?;

        let metadata = fs::metadata(&descriptor.path).await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to read chat metadata {:?}: {}",
                descriptor.path, error
            ))
        })?;
        let signature = Self::file_signature_from_metadata(&metadata);
        let cache_key = Self::summary_cache_key(&descriptor.path);

        {
            let cache = self.summary_cache.lock().await;
            if let Some(entry) = cache.get(&cache_key) {
                let has_required_fingerprint = !require_fingerprint || entry.fingerprint.is_some();
                if entry.signature == signature && has_required_fingerprint {
                    return Ok(entry.clone());
                }
            }
        }

        let scanned = self
            .scan_chat_summary_file(
                &descriptor.path,
                &descriptor.character_name,
                &descriptor.file_name,
                signature,
                require_fingerprint,
            )
            .await?;

        {
            let mut cache = self.summary_cache.lock().await;
            cache.set(cache_key, scanned.clone());
        }

        Ok(scanned)
    }

    pub(crate) async fn get_chat_summary(
        &self,
        descriptor: &ChatFileDescriptor,
        include_metadata: bool,
    ) -> Result<ChatSearchResult, DomainError> {
        let mut summary = self
            .get_chat_summary_entry(descriptor, false)
            .await?
            .summary;
        if !include_metadata {
            summary.chat_metadata = None;
        }
        Ok(summary)
    }

    pub(crate) async fn get_character_chat_summary_internal(
        &self,
        character_name: &str,
        file_name: &str,
        include_metadata: bool,
    ) -> Result<ChatSearchResult, DomainError> {
        self.ensure_directory_exists().await?;

        let path = self
            .resolve_character_chat_path(character_name, file_name)
            .await?;
        if !path.exists() {
            return Err(DomainError::NotFound(format!(
                "Chat not found: {}/{}",
                character_name, file_name
            )));
        }

        let descriptor = ChatFileDescriptor {
            character_name: character_name.to_string(),
            file_name: Self::normalize_jsonl_file_name(file_name)?,
            path,
        };

        self.get_chat_summary(&descriptor, include_metadata).await
    }

    pub(crate) async fn get_group_chat_summary_internal(
        &self,
        chat_id: &str,
        include_metadata: bool,
    ) -> Result<ChatSearchResult, DomainError> {
        self.ensure_directory_exists().await?;

        let path = self.get_group_chat_path(chat_id)?;
        if !path.exists() {
            return Err(DomainError::NotFound(format!(
                "Group chat not found: {}",
                chat_id
            )));
        }

        let descriptor = ChatFileDescriptor {
            character_name: String::new(),
            file_name: Self::normalize_jsonl_file_name(chat_id)?,
            path,
        };

        self.get_chat_summary(&descriptor, include_metadata).await
    }

    pub(crate) fn file_stem_matches_all(file_stem: &str, fragments: &[String]) -> bool {
        if fragments.is_empty() {
            return true;
        }
        let lowered = file_stem.to_lowercase();
        fragments.iter().all(|fragment| lowered.contains(fragment))
    }

    pub(crate) async fn file_matches_query(
        &self,
        path: &Path,
        file_stem: &str,
        fragments: &[String],
    ) -> Result<bool, DomainError> {
        if fragments.is_empty() {
            return Ok(true);
        }

        let mut matches = vec![false; fragments.len()];
        let file_stem_lower = file_stem.to_lowercase();
        for (index, fragment) in fragments.iter().enumerate() {
            if file_stem_lower.contains(fragment) {
                matches[index] = true;
            }
        }

        if matches.iter().all(|matched| *matched) {
            return Ok(true);
        }

        let file = File::open(path).await.map_err(|error| {
            DomainError::InternalError(format!("Failed to open chat file {:?}: {}", path, error))
        })?;
        let reader = BufReader::new(file);
        let mut lines = reader.lines();

        while let Some(line) = lines.next_line().await.map_err(|error| {
            DomainError::InternalError(format!("Failed to read chat file {:?}: {}", path, error))
        })? {
            if line.trim().is_empty() {
                continue;
            }

            let lower = line.to_lowercase();
            for (index, fragment) in fragments.iter().enumerate() {
                if !matches[index] && lower.contains(fragment) {
                    matches[index] = true;
                }
            }

            if matches.iter().all(|matched| *matched) {
                return Ok(true);
            }
        }

        Ok(false)
    }

    pub(crate) fn normalize_search_query(query: &str) -> String {
        query
            .trim()
            .to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub(crate) fn search_fragments(query: &str) -> Vec<String> {
        query
            .trim()
            .to_lowercase()
            .split_whitespace()
            .filter(|fragment| !fragment.is_empty())
            .map(ToString::to_string)
            .collect()
    }

    pub async fn clear_chat_summary_index(&self) -> Result<(), DomainError> {
        {
            let mut cache = self.summary_cache.lock().await;
            cache.ensure_loaded()?;
            cache.clear();
        }
        self.flush_summary_index_if_needed().await
    }
}
