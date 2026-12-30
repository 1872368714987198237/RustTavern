use std::path::Path;

use tokio::fs;
use tt_contracts::client_asset_paths::validate_path_segment;
use tt_domain::errors::DomainError;
use tt_domain::models::character::Character;
use tt_ports::repositories::character_repository::{CharacterCreateResult, ImageCrop};

use crate::png_card_metadata::{
    process_avatar_image, read_character_data_from_png, write_character_data_to_png,
};

use super::FileCharacterRepository;
use super::importer::CharacterImportMode;

impl FileCharacterRepository {
    pub(super) async fn save_character(&self, character: &Character) -> Result<(), DomainError> {
        self.ensure_directory_exists().await?;

        let file_name = character.get_file_name();
        let file_path = self.get_character_path(&file_name);

        // The card is a read-merge-write over the PNG: without a per-file
        // lock, two concurrent saves of the same card both read the old
        // bytes and the later write silently drops the earlier merge.
        let _write_guard = self
            .character_file_lock(&file_path)
            .await
            .lock_owned()
            .await;

        let image_data = if file_path.exists() {
            fs::read(&file_path).await.map_err(|e| {
                tracing::error!("Failed to read character file: {}", e);
                DomainError::InternalError(format!("Failed to read character file: {}", e))
            })?
        } else {
            self.read_default_avatar().await?
        };

        let json_data = if file_path.exists() {
            let raw_json = read_character_data_from_png(&image_data)?;
            Self::merge_existing_character_projection_into_card_json(
                &raw_json,
                character,
                "stored character card",
            )?
        } else {
            Self::serialize_character_card(character)?
        };

        let new_image_data = write_character_data_to_png(&image_data, &json_data)?;

        Self::replace_character_png_file(&file_path, &new_image_data).await?;

        let cached_character =
            Self::with_storage_identity_and_json(character, &file_name, Some(json_data));

        self.publish_character_write(file_name, cached_character)
            .await;

        Ok(())
    }

    pub(super) async fn delete_character(
        &self,
        name: &str,
        delete_chats: bool,
    ) -> Result<(), DomainError> {
        let file_stem = self.resolve_character_identifier(name).await?;
        let file_path = self.get_character_path(&file_stem);
        if !file_path.exists() {
            return Err(DomainError::NotFound(format!(
                "Character not found: {}",
                name
            )));
        }

        fs::remove_file(&file_path).await.map_err(|e| {
            tracing::error!("Failed to delete character file: {}", e);
            DomainError::InternalError(format!("Failed to delete character file: {}", e))
        })?;

        if delete_chats {
            let chat_dir = self.resolve_chat_directory(&file_stem).await?;
            if chat_dir.exists() {
                fs::remove_dir_all(&chat_dir).await.map_err(|e| {
                    tracing::error!("Failed to delete chat directory: {}", e);
                    DomainError::InternalError(format!("Failed to delete chat directory: {}", e))
                })?;
            }
            self.chat_repository
                .invalidate_all_payload_signatures()
                .await;
            self.chat_repository.clear_chat_summary_index().await?;
        }

        {
            let mut cache = self.memory_cache.lock().await;
            cache.remove(&file_stem);
            if name != file_stem {
                cache.remove(name);
            }
        }
        self.clear_shallow_index_cache().await;

        Ok(())
    }

    pub(super) async fn update_character(&self, character: &Character) -> Result<(), DomainError> {
        let file_name = character.get_file_name();
        let file_path = self.get_character_path(&file_name);

        if !file_path.exists() {
            return Err(DomainError::NotFound(format!(
                "Character not found: {}",
                file_name
            )));
        }

        self.save_character(character).await
    }

    pub(super) async fn write_card_json(
        &self,
        name: &str,
        character_card_json: &str,
        avatar_path: Option<&Path>,
        crop: Option<ImageCrop>,
    ) -> Result<Character, DomainError> {
        let file_stem = self.resolve_character_identifier(name).await?;
        let file_path = self.get_character_path(&file_stem);

        if !file_path.exists() {
            return Err(DomainError::NotFound(format!(
                "Character not found: {}",
                name
            )));
        }

        let replaced_avatar = avatar_path.is_some();
        let image_data = if let Some(avatar_path) = avatar_path {
            let file_data = fs::read(avatar_path).await.map_err(|e| {
                tracing::error!("Failed to read avatar file: {}", e);
                DomainError::InternalError(format!("Failed to read avatar file: {}", e))
            })?;

            process_avatar_image(file_data, crop).await?
        } else {
            fs::read(&file_path).await.map_err(|e| {
                tracing::error!("Failed to read character file: {}", e);
                DomainError::InternalError(format!("Failed to read character file: {}", e))
            })?
        };

        let new_image_data = write_character_data_to_png(&image_data, character_card_json)?;
        if !replaced_avatar && new_image_data == image_data {
            let character = self.read_character_from_file(&file_path).await?;
            let mut cache = self.memory_cache.lock().await;
            cache.set(file_stem.clone(), character.clone());
            return Ok(character);
        }

        if let Err(error) = Self::replace_character_png_file(&file_path, &new_image_data).await {
            {
                let mut cache = self.memory_cache.lock().await;
                cache.remove(&file_stem);
            }
            self.clear_shallow_index_cache().await;
            return Err(error);
        }

        let character = self.read_character_from_file(&file_path).await?;
        self.publish_character_write(file_stem, character.clone())
            .await;

        Ok(character)
    }

    pub(super) async fn rename_character(
        &self,
        old_name: &str,
        new_name: &str,
    ) -> Result<Character, DomainError> {
        self.ensure_directory_exists().await?;

        let old_file_stem = self.resolve_character_identifier(old_name).await?;
        let old_path = self.get_character_path(&old_file_stem);
        if !old_path.exists() {
            return Err(DomainError::NotFound(format!(
                "Character not found: {}",
                old_name
            )));
        }

        let new_name = new_name.trim();
        let target_file_stem = self.resolve_renamed_file_stem(new_name, &old_file_stem)?;
        let new_path = self.get_character_path(&target_file_stem);

        let old_image_data = fs::read(&old_path).await.map_err(|e| {
            tracing::error!("Failed to read character file: {}", e);
            DomainError::InternalError(format!("Failed to read character file: {}", e))
        })?;

        let card_json = read_character_data_from_png(&old_image_data)?;
        let mut card_value: serde_json::Value = serde_json::from_str(&card_json).map_err(|e| {
            tracing::error!("Failed to parse character data: {}", e);
            DomainError::InvalidData(format!("Failed to parse character data: {}", e))
        })?;

        let card_object = card_value.as_object_mut().ok_or_else(|| {
            DomainError::InvalidData("Character card data is not a JSON object".to_string())
        })?;

        card_object.insert(
            "name".to_string(),
            serde_json::Value::String(new_name.to_string()),
        );

        let data_value = card_object
            .entry("data")
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));

        let data_object = data_value.as_object_mut().ok_or_else(|| {
            DomainError::InvalidData("Character card data field is invalid".to_string())
        })?;

        data_object.insert(
            "name".to_string(),
            serde_json::Value::String(new_name.to_string()),
        );

        let patched_json = serde_json::to_string(&card_value).map_err(|e| {
            tracing::error!("Failed to serialize character data: {}", e);
            DomainError::InvalidData(format!("Failed to serialize character data: {}", e))
        })?;

        let new_image_data = write_character_data_to_png(&old_image_data, &patched_json)?;

        Self::replace_character_png_file(&new_path, &new_image_data).await?;

        let old_chat_dir = self.resolve_chat_directory(&old_file_stem).await?;
        let new_chat_dir = self.get_chat_directory(&target_file_stem);

        if old_chat_dir.exists() && old_chat_dir != new_chat_dir && !new_chat_dir.exists() {
            fs::rename(&old_chat_dir, &new_chat_dir)
                .await
                .map_err(|e| {
                    tracing::error!("Failed to rename chat directory: {}", e);
                    DomainError::InternalError(format!("Failed to rename chat directory: {}", e))
                })?;
            self.chat_repository
                .invalidate_all_payload_signatures()
                .await;
            self.chat_repository.clear_chat_summary_index().await?;
        }

        if old_path != new_path {
            fs::remove_file(&old_path).await.map_err(|e| {
                tracing::error!("Failed to delete old character file: {}", e);
                DomainError::InternalError(format!("Failed to delete old character file: {}", e))
            })?;
        }

        let remove_old_cache_entry = old_file_stem != target_file_stem;
        let character = self.read_character_from_file(&new_path).await?;
        {
            let mut cache = self.memory_cache.lock().await;
            cache.set(target_file_stem.clone(), character.clone());
            if remove_old_cache_entry {
                cache.remove(&old_file_stem);
            }
            if old_name != old_file_stem {
                cache.remove(old_name);
            }
        }
        self.clear_shallow_index_cache().await;

        Ok(character)
    }

    pub(super) async fn duplicate_character(&self, name: &str) -> Result<Character, DomainError> {
        self.ensure_directory_exists().await?;

        let source_file_stem = self.resolve_character_identifier(name).await?;
        let source_path = self.get_character_path(&source_file_stem);
        if !source_path.exists() {
            return Err(DomainError::NotFound(format!(
                "Character not found: {}",
                source_file_stem
            )));
        }

        let target_file_stem = self.next_duplicate_file_stem(&source_file_stem)?;
        let target_path = self.get_character_path(&target_file_stem);

        fs::copy(&source_path, &target_path).await.map_err(|e| {
            tracing::error!("Failed to duplicate character file: {}", e);
            DomainError::InternalError(format!("Failed to duplicate character file: {}", e))
        })?;

        let character = self.read_character_from_file(&target_path).await?;
        self.publish_character_write(target_file_stem, character.clone())
            .await;

        Ok(character)
    }

    pub(super) async fn import_character_from_file(
        &self,
        file_path: &Path,
        preserve_file_name: Option<String>,
    ) -> Result<Character, DomainError> {
        self.ensure_directory_exists().await?;
        let character = self
            .import_character_file(
                file_path,
                CharacterImportMode::New {
                    preserve_file_name: preserve_file_name.as_deref(),
                },
            )
            .await?;

        let file_name = character.get_file_name();
        self.publish_character_write(file_name.clone(), character.clone())
            .await;
        Ok(character)
    }

    pub(super) async fn import_character_from_bytes(
        &self,
        file_stem: &str,
        extension: &str,
        bytes: &[u8],
    ) -> Result<Character, DomainError> {
        if !validate_path_segment(file_stem) {
            return Err(DomainError::InvalidData(
                "Character import file stem is invalid".to_string(),
            ));
        }
        let normalized_ext = extension.trim().to_ascii_lowercase();
        if !matches!(normalized_ext.as_str(), "png" | "json") {
            return Err(DomainError::InvalidData(format!(
                "Unsupported character import extension: {extension}"
            )));
        }
        static IMPORT_NONCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let nonce = IMPORT_NONCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let directory = std::env::temp_dir()
            .join("rusttavern-character-import")
            .join(format!("{}-{nanos}-{nonce}", std::process::id()));
        tokio::fs::create_dir_all(&directory).await.map_err(|error| {
            DomainError::InternalError(format!(
                "Failed to create character import staging directory: {error}"
            ))
        })?;
        let file_path = directory.join(format!("{file_stem}.{normalized_ext}"));
        let result = async {
            tokio::fs::write(&file_path, bytes).await.map_err(|error| {
                DomainError::InternalError(format!("Failed to stage character import: {error}"))
            })?;
            self.import_character_from_file(&file_path, None).await
        }
        .await;
        let _ = tokio::fs::remove_dir_all(&directory).await;
        result
    }

    pub(super) async fn replace_character_card(
        &self,
        file_path: &Path,
        name: &str,
        primary_lorebook: Option<&str>,
    ) -> Result<Character, DomainError> {
        self.ensure_directory_exists().await?;
        if !validate_path_segment(name) {
            return Err(DomainError::InvalidData(
                "Character storage identity is invalid".to_string(),
            ));
        }
        if !self.get_character_path(name).exists() {
            return Err(DomainError::NotFound(format!(
                "Character not found: {}",
                name
            )));
        }

        let character = self
            .import_character_file(
                file_path,
                CharacterImportMode::Replace {
                    file_stem: name,
                    primary_lorebook,
                },
            )
            .await?;
        self.publish_character_write(name.to_string(), character.clone())
            .await;
        Ok(character)
    }

    pub(super) async fn export_character_to_path(
        &self,
        name: &str,
        target_path: &Path,
        character_card_json: &str,
    ) -> Result<(), DomainError> {
        let extension = target_path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        match extension.as_str() {
            "png" => {
                let png_bytes = self
                    .build_exported_character_png(name, character_card_json)
                    .await?;
                fs::write(target_path, png_bytes).await.map_err(|error| {
                    tracing::error!("Failed to write exported character PNG: {}", error);
                    DomainError::InternalError(format!(
                        "Failed to write exported character PNG: {}",
                        error
                    ))
                })?;
                Ok(())
            }
            "json" => {
                fs::write(target_path, character_card_json.as_bytes())
                    .await
                    .map_err(|error| {
                        tracing::error!("Failed to write exported character JSON: {}", error);
                        DomainError::InternalError(format!(
                            "Failed to write exported character JSON: {}",
                            error
                        ))
                    })?;
                Ok(())
            }
            _ => Err(DomainError::InvalidData(format!(
                "Unsupported file format: {}",
                extension
            ))),
        }
    }

    pub(super) async fn create_character_with_avatar(
        &self,
        character: &Character,
        avatar_path: Option<&Path>,
        crop: Option<ImageCrop>,
    ) -> Result<CharacterCreateResult, DomainError> {
        self.ensure_directory_exists().await?;

        let avatar_carrier = self
            .resolve_create_avatar_carrier(avatar_path, crop)
            .await?;

        let json_data = match character.json_data.as_deref() {
            Some(raw_json) if !raw_json.trim().is_empty() => {
                Self::merge_create_character_projection_into_card_json(
                    raw_json,
                    character,
                    "character create json_data",
                )?
            }
            _ => Self::serialize_character_card(character)?,
        };

        let (new_image_data, warnings) = self
            .write_create_character_png(avatar_carrier, &json_data)
            .await?;

        let base = Self::normalize_character_file_stem(&character.get_file_name())?;
        let file_name = self.ensure_unique_file_stem(&base);
        let file_path = self.get_character_path(&file_name);

        Self::replace_character_png_file(&file_path, &new_image_data).await?;

        let stored_character =
            Self::with_storage_identity_and_json(character, &file_name, Some(json_data));

        self.publish_character_write(file_name, stored_character.clone())
            .await;

        Ok(CharacterCreateResult {
            character: stored_character,
            warnings,
        })
    }

    pub(super) async fn update_character_avatar(
        &self,
        character: &Character,
        avatar_path: &Path,
        crop: Option<ImageCrop>,
    ) -> Result<(), DomainError> {
        let file_name = character.get_file_name();
        let file_path = self.get_character_path(&file_name);
        if !file_path.exists() {
            return Err(DomainError::NotFound(format!(
                "Character not found: {}",
                file_name
            )));
        }

        let existing_image_data = fs::read(&file_path).await.map_err(|e| {
            tracing::error!("Failed to read character file: {}", e);
            DomainError::InternalError(format!("Failed to read character file: {}", e))
        })?;
        let raw_json = read_character_data_from_png(&existing_image_data)?;
        let json_data = Self::merge_existing_character_projection_into_card_json(
            &raw_json,
            character,
            "stored character card",
        )?;

        let file_data = fs::read(avatar_path).await.map_err(|e| {
            tracing::error!("Failed to read avatar file: {}", e);
            DomainError::InternalError(format!("Failed to read avatar file: {}", e))
        })?;
        let image_data = process_avatar_image(file_data, crop).await?;
        let new_image_data = write_character_data_to_png(&image_data, &json_data)?;

        Self::replace_character_png_file(&file_path, &new_image_data).await?;

        let cached_character =
            Self::with_storage_identity_and_json(character, &file_name, Some(json_data));
        self.publish_character_write(file_name.clone(), cached_character)
            .await;
        Ok(())
    }
}
