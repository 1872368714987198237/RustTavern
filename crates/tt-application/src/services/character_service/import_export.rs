use crate::dto::character_dto::{
    BulkMergeCharacterCardDataDto, BulkMergeCharacterCardDataResultDto, CharacterDto,
    DuplicateCharacterDto, ExportCharacterContentDto, ExportCharacterContentResultDto,
    ExportCharacterDto, ImportCharacterDto, MergeCharacterCardDataDto, RenameCharacterDto,
    ReplaceCharacterDto,
};
use crate::errors::ApplicationError;
use serde_json::Value;
use std::path::Path;
use tt_contracts::client_asset_paths::validate_path_segment;
use tt_domain::errors::DomainError;
use tt_domain::json_merge::merge_json_value_with_unset;
use tt_domain::models::character::Character;
use tt_ports::repositories::character_repository::ImageCrop;

use super::{
    CharacterCardLorebookMaterializationMode, CharacterCardValidationMode, CharacterService,
    card_contract,
};

impl CharacterService {
    /// Rename a character
    pub async fn rename_character(
        &self,
        dto: RenameCharacterDto,
    ) -> Result<CharacterDto, ApplicationError> {
        self.validate_character_name(&dto.new_name)?;

        tracing::debug!("Renaming character: {} -> {}", dto.old_name, dto.new_name);
        let execution_guard = self
            .chat_history_coordinator
            .lock_snapshot_execution()
            .await;
        self.chat_history_coordinator
            .invalidate_character(&dto.old_name)
            .await;
        self.chat_history_coordinator
            .invalidate_character(&dto.new_name)
            .await;
        let character = self.repository.rename(&dto.old_name, &dto.new_name).await?;
        self.chat_history_coordinator
            .invalidate_character(&dto.old_name)
            .await;
        self.chat_history_coordinator
            .invalidate_character(&dto.new_name)
            .await;
        drop(execution_guard);
        Ok(CharacterDto::from(character))
    }

    /// Duplicate a character using upstream file-copy semantics.
    pub async fn duplicate_character(
        &self,
        dto: DuplicateCharacterDto,
    ) -> Result<CharacterDto, ApplicationError> {
        tracing::debug!("Duplicating character: {}", dto.name);
        let character = self.repository.duplicate(&dto.name).await?;
        Ok(CharacterDto::from(character))
    }

    /// Import a character
    pub async fn import_character(
        &self,
        dto: ImportCharacterDto,
    ) -> Result<CharacterDto, ApplicationError> {
        tracing::debug!("Importing character from: {}", dto.file_path);
        let mut character = self
            .repository
            .import_character(Path::new(&dto.file_path), dto.preserve_file_name)
            .await?;

        if let Err(error) = self
            .try_auto_import_embedded_world_info(&mut character)
            .await
        {
            let rollback_name = character.get_file_name();
            if let Err(rollback_error) = self.repository.delete(&rollback_name, false).await {
                return Err(ApplicationError::InternalError(format!(
                    "Failed to rollback imported character {} after embedded world info import error ({}): {}",
                    rollback_name, error, rollback_error
                )));
            }

            return Err(error.into());
        }

        Ok(CharacterDto::from(character))
    }

    /// Import a character from raw PNG or JSON bytes
    pub async fn import_character_bytes(
        &self,
        file_stem: &str,
        extension: &str,
        bytes: &[u8],
    ) -> Result<CharacterDto, ApplicationError> {
        tracing::debug!("Importing character bytes: {file_stem}.{extension}");
        let mut character = self
            .repository
            .import_character_bytes(file_stem, extension, bytes)
            .await?;

        if let Err(error) = self
            .try_auto_import_embedded_world_info(&mut character)
            .await
        {
            let rollback_name = character.get_file_name();
            if let Err(rollback_error) = self.repository.delete(&rollback_name, false).await {
                return Err(ApplicationError::InternalError(format!(
                    "Failed to rollback imported character {} after embedded world info import error ({}): {}",
                    rollback_name, error, rollback_error
                )));
            }

            return Err(error.into());
        }

        Ok(CharacterDto::from(character))
    }

    /// Replace a stored character while preserving its local primary lorebook binding.
    pub async fn replace_character(
        &self,
        dto: ReplaceCharacterDto,
    ) -> Result<CharacterDto, ApplicationError> {
        tracing::debug!("Replacing character {} from: {}", dto.name, dto.file_path);
        if !validate_path_segment(&dto.name) {
            return Err(ApplicationError::ValidationError(
                "Character storage identity is invalid".to_string(),
            ));
        }
        let current = self.repository.find_by_name(&dto.name).await?;
        let storage_name = current.get_file_name();
        let primary_lorebook = (!current.data.extensions.world.is_empty())
            .then_some(current.data.extensions.world.as_str());
        let character = self
            .repository
            .replace_character(Path::new(&dto.file_path), &storage_name, primary_lorebook)
            .await?;

        Ok(CharacterDto::from(character))
    }

    /// Export a character
    pub async fn export_character(&self, dto: ExportCharacterDto) -> Result<(), ApplicationError> {
        tracing::debug!("Exporting character: {} to {}", dto.name, dto.target_path);
        let export_value = self.build_export_card_value(&dto.name).await?;
        let export_json = serde_json::to_string_pretty(&export_value).map_err(|error| {
            ApplicationError::InternalError(format!(
                "Failed to serialize exported character JSON: {}",
                error
            ))
        })?;

        self.repository
            .export_character(&dto.name, Path::new(&dto.target_path), &export_json)
            .await?;
        Ok(())
    }

    /// Export character as downloadable content (PNG/JSON)
    pub async fn export_character_content(
        &self,
        dto: ExportCharacterContentDto,
    ) -> Result<ExportCharacterContentResultDto, ApplicationError> {
        let format = dto.format.trim().to_ascii_lowercase();
        if format != "png" && format != "json" {
            return Err(ApplicationError::ValidationError(format!(
                "Unsupported character export format: {}",
                dto.format
            )));
        }

        let export_value = self.build_export_card_value(&dto.name).await?;

        if format == "json" {
            let pretty_json = serde_json::to_string_pretty(&export_value).map_err(|error| {
                ApplicationError::InternalError(format!(
                    "Failed to serialize exported character JSON: {}",
                    error
                ))
            })?;

            return Ok(ExportCharacterContentResultDto {
                data: pretty_json.into_bytes(),
                mime_type: "application/json".to_string(),
            });
        }

        let card_json = serde_json::to_string(&export_value).map_err(|error| {
            ApplicationError::InternalError(format!(
                "Failed to serialize exported character card JSON: {}",
                error
            ))
        })?;

        let png_bytes = self
            .repository
            .export_character_png_bytes(&dto.name, &card_json)
            .await?;

        Ok(ExportCharacterContentResultDto {
            data: png_bytes,
            mime_type: "image/png".to_string(),
        })
    }

    /// Merge raw attributes into a stored character card using upstream-compatible deep merge semantics.
    pub async fn merge_character_card_data(
        &self,
        name: &str,
        dto: MergeCharacterCardDataDto,
    ) -> Result<CharacterDto, ApplicationError> {
        tracing::debug!("Merging character card data: {}", name);

        let raw_json = self.repository.read_character_card_json(name).await?;
        let mut card_value = card_contract::parse_character_card_json(&raw_json)?;
        merge_json_value_with_unset(&mut card_value, dto.update);
        let updated = self
            .write_character_card_value(
                name,
                card_value,
                None,
                None,
                CharacterCardValidationMode::Strict,
                CharacterCardLorebookMaterializationMode::Skip,
            )
            .await?;

        Ok(CharacterDto::from(updated))
    }

    /// Merge raw attributes into many stored character cards using upstream-compatible bulk semantics.
    pub async fn bulk_merge_character_card_data(
        &self,
        dto: BulkMergeCharacterCardDataDto,
    ) -> Result<BulkMergeCharacterCardDataResultDto, ApplicationError> {
        if !dto.data.is_object() {
            return Err(ApplicationError::ValidationError(
                "No valid update data provided.".to_string(),
            ));
        }

        let target_avatars = if dto.avatars.is_empty() {
            self.repository.list_avatar_filenames().await?
        } else {
            dto.avatars
        };

        let filter_path = dto
            .filter
            .as_ref()
            .map(|filter| filter.path.trim())
            .filter(|path| !path.is_empty());
        let mut result = BulkMergeCharacterCardDataResultDto {
            updated: Vec::new(),
            skipped: Vec::new(),
            failed: Vec::new(),
        };

        for avatar in target_avatars {
            let avatar = Self::normalize_merge_avatar_filename(&avatar)?;
            let name = Self::avatar_file_stem(&avatar);
            let merge_result = self
                .merge_character_card_value_for_bulk(name, dto.data.clone(), filter_path)
                .await;

            match merge_result {
                Ok(true) => result.updated.push(avatar),
                Ok(false) => result.skipped.push(avatar),
                Err(error) => {
                    tracing::warn!("Bulk character merge failed for {}: {}", avatar, error);
                    result.failed.push(avatar);
                }
            }
        }

        Ok(result)
    }

    pub(super) fn normalize_merge_avatar_filename(
        avatar: &str,
    ) -> Result<String, ApplicationError> {
        let value = avatar;
        let is_png = value
            .get(value.len().saturating_sub(4)..)
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(".png"));

        if value.is_empty()
            || value.contains('/')
            || value.contains('\\')
            || value.chars().any(char::is_control)
            || !is_png
        {
            return Err(ApplicationError::ValidationError(format!(
                "Invalid avatar filename: {}",
                avatar
            )));
        }

        Ok(value.to_string())
    }

    fn avatar_file_stem(avatar: &str) -> &str {
        if avatar
            .get(avatar.len().saturating_sub(4)..)
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(".png"))
        {
            &avatar[..avatar.len() - 4]
        } else {
            avatar
        }
    }

    pub(super) fn value_at_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
        if path.trim().is_empty() {
            return Some(value);
        }

        let mut current = value;
        for segment in path.split('.') {
            if segment.is_empty() {
                return None;
            }

            current = match current {
                Value::Object(object) => object.get(segment)?,
                Value::Array(array) => {
                    let index = segment.parse::<usize>().ok()?;
                    array.get(index)?
                }
                _ => return None,
            };
        }

        Some(current)
    }

    async fn merge_character_card_value_for_bulk(
        &self,
        name: &str,
        update: Value,
        filter_path: Option<&str>,
    ) -> Result<bool, ApplicationError> {
        let raw_json = self.repository.read_character_card_json(name).await?;
        let mut card_value = card_contract::parse_character_card_json(&raw_json)?;

        if let Some(filter_path) = filter_path
            && Self::value_at_path(&card_value, filter_path).is_none()
        {
            return Ok(false);
        }

        merge_json_value_with_unset(&mut card_value, update);
        self.write_character_card_value(
            name,
            card_value,
            None,
            None,
            CharacterCardValidationMode::ReadableOnly,
            CharacterCardLorebookMaterializationMode::Skip,
        )
        .await?;

        Ok(true)
    }

    pub(super) async fn write_character_card_value(
        &self,
        name: &str,
        mut card_value: Value,
        avatar_path: Option<&Path>,
        crop: Option<ImageCrop>,
        validation_mode: CharacterCardValidationMode,
        lorebook_mode: CharacterCardLorebookMaterializationMode,
    ) -> Result<Character, ApplicationError> {
        let card_json = self
            .prepare_character_card_json_for_write(&mut card_value, validation_mode, lorebook_mode)
            .await?;

        self.repository
            .write_character_card_json(name, &card_json, avatar_path, crop)
            .await
            .map_err(Into::into)
    }

    async fn prepare_character_card_json_for_write(
        &self,
        card_value: &mut Value,
        validation_mode: CharacterCardValidationMode,
        lorebook_mode: CharacterCardLorebookMaterializationMode,
    ) -> Result<String, ApplicationError> {
        card_contract::strip_character_card_json_data(card_value);
        if lorebook_mode == CharacterCardLorebookMaterializationMode::MaterializePrimary {
            self.materialize_primary_lorebook_value(card_value).await?;
        }
        card_contract::normalize_v2_creator_metadata_projection(card_value)?;
        card_contract::normalize_v2_character_book_extensions(card_value)?;
        self.validate_character_card_for_write(card_value, validation_mode)?;

        serde_json::to_string(card_value).map_err(|error| {
            ApplicationError::ValidationError(format!(
                "Failed to serialize character card payload: {}",
                error
            ))
        })
    }

    async fn build_export_card_value(&self, name: &str) -> Result<Value, DomainError> {
        let raw_json = self.repository.read_character_card_json(name).await?;
        let mut export_value: Value = serde_json::from_str(&raw_json).map_err(|error| {
            DomainError::InvalidData(format!(
                "Failed to parse stored character payload: {}",
                error
            ))
        })?;

        self.materialize_primary_lorebook_value(&mut export_value)
            .await?;
        card_contract::normalize_v2_creator_metadata_projection(&mut export_value)?;
        card_contract::normalize_v2_character_book_extensions(&mut export_value)?;
        card_contract::unset_private_fields(&mut export_value)?;
        card_contract::sanitize_agent_profiles_for_export(&mut export_value)?;

        Ok(export_value)
    }
}
