use std::io::SeekFrom;
use std::path::Path;
use std::sync::Arc;

use serde_json::Value;
use tokio::fs::{self, File};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::{Mutex, Semaphore};
use tokio::task::JoinSet;

use crate::chat_directory_identity::{self, SharedChatAliasStore};
use crate::file_system::list_files_with_extension;
use tt_domain::errors::DomainError;
use tt_domain::models::chat::{normalize_chat_file_stem, parse_message_timestamp_value};

use super::super::FileChatRepository;
use super::cache::{ChatStatsCacheEntry, FileSignature, SummaryCache};
use super::metadata::ChatFileDescriptor;
use super::parse::SUMMARY_SCAN_BUFFER_BYTES;

const MAX_CONCURRENT_CHAT_STATS_READS: usize = 8;

impl FileChatRepository {
    pub async fn calculate_character_chat_stats(
        &self,
        character_name: &str,
    ) -> Result<(u64, i64), DomainError> {
        let mut results = self
            .calculate_character_chat_stats_batch(vec![character_name.to_string()])
            .await?;
        let (_, result) = results.pop().ok_or_else(|| {
            DomainError::InternalError("Character chat stats batch returned no result".to_string())
        })?;
        result
    }

    pub async fn calculate_character_chat_stats_batch(
        &self,
        character_names: Vec<String>,
    ) -> Result<Vec<(String, Result<(u64, i64), DomainError>)>, DomainError> {
        let mut results = Vec::with_capacity(character_names.len());
        let semaphore = Arc::new(Semaphore::new(Self::chat_stats_parallelism()));
        let mut jobs = JoinSet::new();

        for character_name in character_names {
            let permit = semaphore.clone().acquire_owned().await.map_err(|_| {
                DomainError::InternalError("Character chat stats scanner gate closed".to_string())
            })?;
            let characters_dir = self.characters_dir.clone();
            let chats_dir = self.chats_dir.clone();
            let chat_aliases = self.chat_aliases.clone();
            let summary_cache = self.summary_cache.clone();

            jobs.spawn(async move {
                let _permit = permit;
                let result = Self::calculate_character_chat_stats_from_parts(
                    &characters_dir,
                    &chats_dir,
                    &chat_aliases,
                    &summary_cache,
                    &character_name,
                )
                .await;
                (character_name, result)
            });
        }

        while let Some(joined) = jobs.join_next().await {
            results.push(joined.map_err(|error| {
                DomainError::InternalError(format!(
                    "Character chat stats scanner failed: {}",
                    error
                ))
            })?);
        }

        if let Err(error) = self.flush_summary_index_if_needed().await {
            tracing::warn!("Failed to persist chat stats index: {}", error);
        }

        Ok(results)
    }

    async fn calculate_character_chat_stats_from_parts(
        characters_dir: &Path,
        chats_dir: &Path,
        chat_aliases: &SharedChatAliasStore,
        summary_cache: &Arc<Mutex<SummaryCache>>,
        character_name: &str,
    ) -> Result<(u64, i64), DomainError> {
        let dir_key = chat_directory_identity::resolve_character_chat_dir_key(
            characters_dir,
            chats_dir,
            chat_aliases,
            character_name,
        )
        .await?;
        let chat_dir = chats_dir.join(dir_key);
        let files = list_files_with_extension(&chat_dir, "jsonl").await?;

        let mut total_size = 0;
        let mut latest_chat_date = 0;
        for path in files {
            let Some(file_name) = path
                .file_name()
                .and_then(|value| value.to_str())
                .map(ToString::to_string)
            else {
                continue;
            };
            let descriptor = ChatFileDescriptor {
                character_name: character_name.to_string(),
                file_name,
                path,
            };
            let entry = Self::get_chat_stats_entry(summary_cache, &descriptor).await?;
            total_size += entry.signature.size;
            latest_chat_date = latest_chat_date.max(entry.date);
        }

        Ok((total_size, latest_chat_date))
    }

    /// File stem of the character's most recently updated chat, or `None` when
    /// the character has no chat on disk.
    ///
    /// Ordering uses the same last-message date the chat list is sorted by, so
    /// a card whose stored pointer is unusable resolves to the chat a client
    /// would pick. Every read goes through the summary cache the chat stats
    /// scan already populates.
    pub(crate) async fn get_chat_stats_date(
        summary_cache: &Arc<Mutex<SummaryCache>>,
        descriptor: &ChatFileDescriptor,
    ) -> Result<i64, DomainError> {
        Ok(Self::get_chat_stats_entry(summary_cache, descriptor)
            .await?
            .date)
    }

    async fn get_chat_stats_entry(
        summary_cache: &Arc<Mutex<SummaryCache>>,
        descriptor: &ChatFileDescriptor,
    ) -> Result<ChatStatsCacheEntry, DomainError> {
        let metadata = fs::metadata(&descriptor.path).await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to read chat metadata {:?}: {}",
                descriptor.path, error
            ))
        })?;
        let signature = Self::file_signature_from_metadata(&metadata);
        let cache_key = Self::summary_cache_key(&descriptor.path);

        {
            let mut cache = summary_cache.lock().await;
            cache.ensure_loaded()?;
            if let Some(entry) = cache.get_stats(&cache_key, signature) {
                return Ok(entry);
            }
        }

        let mut file = File::open(&descriptor.path).await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to open chat file {:?}: {}",
                descriptor.path, error
            ))
        })?;
        let metadata = file.metadata().await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to read chat metadata {:?}: {}",
                descriptor.path, error
            ))
        })?;
        let signature = Self::file_signature_from_metadata(&metadata);
        {
            let mut cache = summary_cache.lock().await;
            cache.ensure_loaded()?;
            if let Some(entry) = cache.get_stats(&cache_key, signature) {
                return Ok(entry);
            }
        }

        let date = Self::scan_chat_stats_date(&mut file, &descriptor.path, signature).await?;
        let entry = ChatStatsCacheEntry { signature, date };

        {
            let mut cache = summary_cache.lock().await;
            cache.ensure_loaded()?;
            cache.set_stats(cache_key, entry.clone());
        }

        Ok(entry)
    }

    async fn scan_chat_stats_date(
        file: &mut File,
        path: &Path,
        signature: FileSignature,
    ) -> Result<i64, DomainError> {
        let Some(line) = Self::read_last_non_empty_line(file, path, signature.size).await? else {
            return Ok(signature.modified_millis);
        };
        let last_message = serde_json::from_slice::<Value>(&line).ok();
        let parsed_date = parse_message_timestamp_value(
            last_message
                .as_ref()
                .and_then(|message| message.get("send_date")),
        );

        if parsed_date > 0 {
            Ok(parsed_date)
        } else {
            Ok(signature.modified_millis)
        }
    }

    async fn read_last_non_empty_line(
        file: &mut File,
        path: &Path,
        file_size: u64,
    ) -> Result<Option<Vec<u8>>, DomainError> {
        if file_size == 0 {
            return Ok(None);
        }

        let mut position = file_size;
        let mut reversed_line = Vec::new();

        while position > 0 {
            let read_len = position.min(SUMMARY_SCAN_BUFFER_BYTES as u64) as usize;
            position -= read_len as u64;
            file.seek(SeekFrom::Start(position))
                .await
                .map_err(|error| {
                    DomainError::InternalError(format!(
                        "Failed to seek chat file {:?}: {}",
                        path, error
                    ))
                })?;

            let mut buffer = vec![0u8; read_len];
            file.read_exact(&mut buffer).await.map_err(|error| {
                DomainError::InternalError(format!(
                    "Failed to read chat file {:?}: {}",
                    path, error
                ))
            })?;

            for &byte in buffer.iter().rev() {
                if byte == b'\n' {
                    if let Some(line) = Self::finish_reversed_stats_line(path, &mut reversed_line)?
                    {
                        return Ok(Some(line));
                    }
                } else {
                    reversed_line.push(byte);
                }
            }
        }

        Self::finish_reversed_stats_line(path, &mut reversed_line)
    }

    fn finish_reversed_stats_line(
        path: &Path,
        reversed_line: &mut Vec<u8>,
    ) -> Result<Option<Vec<u8>>, DomainError> {
        let mut line = std::mem::take(reversed_line);
        line.reverse();
        Self::trim_trailing_carriage_returns(&mut line);
        let is_empty = std::str::from_utf8(&line)
            .map_err(|error| {
                DomainError::InternalError(format!(
                    "Failed to decode chat line in chat file {:?}: {}",
                    path, error
                ))
            })?
            .trim()
            .is_empty();

        if is_empty { Ok(None) } else { Ok(Some(line)) }
    }

    pub(crate) fn chat_stats_parallelism() -> usize {
        std::thread::available_parallelism()
            .map(|value| value.get())
            .unwrap_or(4)
            .clamp(1, MAX_CONCURRENT_CHAT_STATS_READS)
    }

    /// File stem of the character's most recently updated chat, or `None` when
    /// the character has no chat on disk.
    ///
    /// Ordering uses the same last-message date the chat list is sorted by, so
    /// a card whose stored pointer is unusable resolves to the chat a client
    /// would pick. Every read goes through the summary cache the chat stats
    /// scan already populates.
    pub async fn latest_character_chat_stem(
        &self,
        character_name: &str,
    ) -> Result<Option<String>, DomainError> {
        let dir_key = chat_directory_identity::resolve_character_chat_dir_key(
            &self.characters_dir,
            &self.chats_dir,
            &self.chat_aliases,
            character_name,
        )
        .await?;
        let chat_dir = self.chats_dir.join(dir_key);
        let files = list_files_with_extension(&chat_dir, "jsonl").await?;

        let mut latest: Option<(i64, String)> = None;
        for path in files {
            let Some(file_name) = path
                .file_name()
                .and_then(|value| value.to_str())
                .map(ToString::to_string)
            else {
                continue;
            };
            let descriptor = ChatFileDescriptor {
                character_name: character_name.to_string(),
                file_name: file_name.clone(),
                path,
            };
            let date = Self::get_chat_stats_date(&self.summary_cache, &descriptor).await?;
            let is_newer = match latest.as_ref() {
                Some((best_date, _)) => date > *best_date,
                None => true,
            };
            if is_newer {
                latest = Some((date, file_name));
            }
        }

        if let Err(error) = self.flush_summary_index_if_needed().await {
            tracing::warn!("Failed to persist chat stats index: {}", error);
        }

        Ok(latest.and_then(|(_, file_name)| normalize_chat_file_stem(&file_name)))
    }
}
