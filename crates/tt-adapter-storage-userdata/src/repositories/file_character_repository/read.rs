use std::io::SeekFrom;
use std::path::Path;

use serde_json::Value;
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tt_domain::errors::DomainError;
use tt_domain::models::character::Character;
use tt_domain::models::chat::parse_message_timestamp_value;
use tt_ports::repositories::character_repository::CharacterChat;
use tt_ports::repositories::chat_repository::{ChatRepository, ChatSearchResult};

use crate::png_card_metadata::{read_character_data_from_png, write_character_data_to_png};

use super::FileCharacterRepository;

const CHARACTER_CHAT_TAIL_SCAN_BUFFER_BYTES: usize = 64 * 1024;

impl FileCharacterRepository {
    pub(super) async fn find_character_by_name(&self, name: &str) -> Result<Character, DomainError> {
        let file_stem = self.resolve_character_identifier(name).await?;

        let cached = {
            let cache = self.memory_cache.lock().await;
            cache.get(&file_stem)
        };

        if let Some(character) = cached
            && !character.shallow
        {
            return Ok(character);
        }

        let file_path = self.get_character_path(&file_stem);
        let character = self.read_character_from_file(&file_path).await?;

        let mut cache = self.memory_cache.lock().await;
        cache.set(file_stem, character.clone());

        Ok(character)
    }

    pub(super) async fn read_card_json(&self, name: &str) -> Result<String, DomainError> {
        let file_stem = self.resolve_character_identifier(name).await?;
        let file_path = self.get_character_path(&file_stem);
        if !file_path.exists() {
            return Err(DomainError::NotFound(format!(
                "Character not found: {}",
                name
            )));
        }

        let image_data = fs::read(&file_path).await.map_err(|error| {
            tracing::error!(
                "Failed to read character file {}: {}",
                file_path.display(),
                error
            );
            DomainError::InternalError(format!("Failed to read character file: {}", error))
        })?;

        read_character_data_from_png(&image_data)
    }

    pub(super) async fn build_exported_character_png(
        &self,
        name: &str,
        character_card_json: &str,
    ) -> Result<Vec<u8>, DomainError> {
        let file_stem = self.resolve_character_identifier(name).await?;
        let file_path = self.get_character_path(&file_stem);
        if !file_path.exists() {
            return Err(DomainError::NotFound(format!(
                "Character not found: {}",
                name
            )));
        }

        let image_data = fs::read(&file_path).await.map_err(|e| {
            tracing::error!(
                "Failed to read character file for export {}: {}",
                file_path.display(),
                e
            );
            DomainError::InternalError(format!("Failed to read character file: {}", e))
        })?;

        write_character_data_to_png(&image_data, character_card_json)
    }

    pub(super) async fn list_character_chats(
        &self,
        name: &str,
        simple: bool,
    ) -> Result<Vec<CharacterChat>, DomainError> {
        // Orphan chat directories may exist without a card; only known cards
        // need identifier resolution to their stored file stem.
        let storage_name = match self.resolve_character_identifier(name).await {
            Ok(stem) => stem,
            Err(DomainError::NotFound(_)) => name.to_string(),
            Err(error) => return Err(error),
        };
        let chat_dir = self.resolve_chat_directory(&storage_name).await?;

        if !chat_dir.exists() {
            return Ok(Vec::new());
        }

        if simple {
            let mut entries = fs::read_dir(&chat_dir).await.map_err(|e| {
                tracing::error!("Failed to read chat directory: {}", e);
                DomainError::InternalError(format!("Failed to read chat directory: {}", e))
            })?;

            let mut chats = Vec::new();
            while let Some(entry) = entries.next_entry().await.map_err(|e| {
                tracing::error!("Failed to read directory entry: {}", e);
                DomainError::InternalError(format!("Failed to read directory entry: {}", e))
            })? {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                    continue;
                }

                let file_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                chats.push(CharacterChat {
                    file_name,
                    file_size: "".to_string(),
                    chat_items: 0,
                    last_message: "".to_string(),
                    last_message_date: 0,
                });
            }

            return Ok(chats);
        }

        let summaries = self
            .chat_repository
            .list_chat_summaries(Some(&storage_name), false)
            .await?;

        let mut chats = Vec::with_capacity(summaries.len());
        for summary in summaries {
            chats.push(Self::character_chat_from_summary(&chat_dir, summary).await?);
        }

        Ok(chats)
    }

    async fn character_chat_from_summary(
        chat_dir: &Path,
        summary: ChatSearchResult,
    ) -> Result<CharacterChat, DomainError> {
        let path = chat_dir.join(&summary.file_name);
        let (last_message, last_message_date) =
            Self::read_last_message_from_chat_file(&path, summary.date).await?;

        Ok(CharacterChat {
            file_name: summary.file_name,
            file_size: format!("{:.2}kb", summary.file_size as f64 / 1024.0),
            chat_items: summary.message_count,
            last_message,
            last_message_date,
        })
    }

    async fn read_last_message_from_chat_file(
        path: &Path,
        fallback_date: i64,
    ) -> Result<(String, i64), DomainError> {
        let Some(line) = Self::read_last_non_empty_chat_line(path).await? else {
            return Ok(("[The chat is empty]".to_string(), fallback_date));
        };

        let json = match serde_json::from_slice::<Value>(&line) {
            Ok(json) => json,
            Err(_) => return Ok(("[Invalid chat format]".to_string(), fallback_date)),
        };

        let message = json
            .get("mes")
            .and_then(Value::as_str)
            .unwrap_or("[The chat is empty]")
            .to_string();
        let parsed_date = parse_message_timestamp_value(json.get("send_date"));
        let last_message_date = if parsed_date > 0 {
            parsed_date
        } else {
            fallback_date
        };

        Ok((message, last_message_date))
    }

    async fn read_last_non_empty_chat_line(path: &Path) -> Result<Option<Vec<u8>>, DomainError> {
        let mut file = fs::File::open(path).await.map_err(|e| {
            DomainError::InternalError(format!(
                "Failed to open chat file '{}': {}",
                path.display(),
                e
            ))
        })?;
        let metadata = file.metadata().await.map_err(|e| {
            DomainError::InternalError(format!(
                "Failed to read chat metadata '{}': {}",
                path.display(),
                e
            ))
        })?;

        let mut position = metadata.len();
        if position == 0 {
            return Ok(None);
        }

        let mut reversed_line = Vec::new();
        while position > 0 {
            let read_len = position.min(CHARACTER_CHAT_TAIL_SCAN_BUFFER_BYTES as u64) as usize;
            position -= read_len as u64;
            file.seek(SeekFrom::Start(position)).await.map_err(|e| {
                DomainError::InternalError(format!(
                    "Failed to seek chat file '{}': {}",
                    path.display(),
                    e
                ))
            })?;

            let mut buffer = vec![0_u8; read_len];
            file.read_exact(&mut buffer).await.map_err(|e| {
                DomainError::InternalError(format!(
                    "Failed to read chat file '{}': {}",
                    path.display(),
                    e
                ))
            })?;

            for &byte in buffer.iter().rev() {
                if byte == b'\n' {
                    if let Some(line) = Self::finish_reversed_chat_line(path, &mut reversed_line)? {
                        return Ok(Some(line));
                    }
                } else {
                    reversed_line.push(byte);
                }
            }
        }

        Self::finish_reversed_chat_line(path, &mut reversed_line)
    }

    fn finish_reversed_chat_line(
        path: &Path,
        reversed_line: &mut Vec<u8>,
    ) -> Result<Option<Vec<u8>>, DomainError> {
        if reversed_line.is_empty() {
            return Ok(None);
        }

        reversed_line.reverse();
        let mut line = std::mem::take(reversed_line);
        Self::trim_trailing_carriage_returns(&mut line);
        let text = std::str::from_utf8(&line).map_err(|e| {
            DomainError::InternalError(format!(
                "Failed to decode chat line '{}': {}",
                path.display(),
                e
            ))
        })?;

        if text.trim().is_empty() {
            Ok(None)
        } else {
            Ok(Some(line))
        }
    }

    fn trim_trailing_carriage_returns(line: &mut Vec<u8>) {
        while line.last() == Some(&b'\r') {
            line.pop();
        }
    }

    pub(super) async fn clear_character_cache(&self) -> Result<(), DomainError> {
        {
            let mut cache = self.memory_cache.lock().await;
            cache.clear();
        }
        self.clear_shallow_index_cache().await;
        Ok(())
    }
}
