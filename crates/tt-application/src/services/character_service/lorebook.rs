use crate::dto::character_dto::{
    CharacterLorebookConflictDto, CharacterLorebookConflictResolution,
    CheckCharacterLorebookConflictDto, ResolveCharacterLorebookConflictDto,
    ResolveCharacterLorebookConflictResultDto,
};
use crate::errors::ApplicationError;
use crate::services::hashing::hex_lower;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use tt_domain::errors::DomainError;
use tt_domain::models::character::Character;
use tt_domain::models::filename::MAX_SANITIZED_FILENAME_BYTES;
use tt_domain::models::world_info::{WORLD_INFO_EXTENSION, sanitize_world_info_name};

use super::lorebook_codec::{character_book_to_world_info, world_info_to_character_book};
use super::{
    CharacterCardLorebookMaterializationMode, CharacterCardValidationMode, CharacterService,
    card_contract,
};

impl CharacterService {
    pub async fn check_lorebook_conflict(
        &self,
        dto: CheckCharacterLorebookConflictDto,
    ) -> Result<CharacterLorebookConflictDto, ApplicationError> {
        tracing::debug!("Checking character lorebook conflict: {}", dto.name);

        let character = self.repository.find_by_name(&dto.name).await?;
        self.character_lorebook_conflict(&character).await
    }

    pub async fn resolve_lorebook_conflict(
        &self,
        dto: ResolveCharacterLorebookConflictDto,
    ) -> Result<ResolveCharacterLorebookConflictResultDto, ApplicationError> {
        tracing::debug!(
            "Resolving character lorebook conflict: {} ({:?})",
            dto.name,
            dto.resolution
        );

        let conflict = self
            .character_lorebook_conflict(&self.repository.find_by_name(&dto.name).await?)
            .await?;
        if !conflict.conflict {
            return Err(ApplicationError::ValidationError(
                "Character has no lorebook conflict".to_string(),
            ));
        }
        if dto.resolution == CharacterLorebookConflictResolution::Copy
            && dto.conflict_token.is_none()
        {
            return Err(ApplicationError::ValidationError(
                "Lorebook copy resolution requires a conflict token".to_string(),
            ));
        }
        if let Some(token) = dto.conflict_token.as_deref()
            && conflict.conflict_token.as_deref() != Some(token)
        {
            return Err(ApplicationError::Conflict(
                "Character lorebook changed while awaiting resolution".to_string(),
            ));
        }

        match dto.resolution {
            CharacterLorebookConflictResolution::Current => {
                let linked_world = self
                    .resolve_lorebook_conflict_with_current_world(&dto.name)
                    .await?;
                Ok(ResolveCharacterLorebookConflictResultDto {
                    world: linked_world,
                    affected_world: None,
                    world_written: false,
                })
            }
            CharacterLorebookConflictResolution::Embedded => {
                self.resolve_lorebook_conflict_with_embedded_book(&dto.name)
                    .await
            }
            CharacterLorebookConflictResolution::Copy => {
                self.resolve_lorebook_conflict_with_copy(&dto.name).await
            }
        }
    }

    async fn character_lorebook_conflict(
        &self,
        character: &Character,
    ) -> Result<CharacterLorebookConflictDto, ApplicationError> {
        let world_name = character.data.extensions.world.clone();
        let embedded_name = character
            .data
            .character_book
            .as_ref()
            .and_then(Self::character_book_display_name);

        let Some(embedded_book) = character.data.character_book.as_ref() else {
            return Ok(CharacterLorebookConflictDto {
                conflict: false,
                world: world_name,
                embedded_name,
                current_available: false,
                conflict_token: None,
            });
        };

        if world_name.is_empty() {
            return Ok(CharacterLorebookConflictDto {
                conflict: false,
                conflict_token: None,
                world: world_name,
                embedded_name,
                current_available: false,
            });
        }

        let embedded_canonical = Self::canonical_character_book_for_compare(embedded_book)?;
        let Some(world_info) = self
            .world_info_repository
            .get_world_info(&world_name, false)
            .await?
        else {
            return Ok(CharacterLorebookConflictDto {
                conflict: true,
                conflict_token: Some(Self::lorebook_conflict_token(
                    &world_name,
                    &embedded_canonical,
                    None,
                )?),
                world: world_name,
                embedded_name,
                current_available: false,
            });
        };

        let current_canonical = Self::canonical_world_info_for_compare(&world_info)?;
        let conflict = embedded_canonical != current_canonical;

        Ok(CharacterLorebookConflictDto {
            conflict,
            conflict_token: conflict
                .then(|| {
                    Self::lorebook_conflict_token(
                        &world_name,
                        &embedded_canonical,
                        Some(&current_canonical),
                    )
                })
                .transpose()?,
            world: world_name,
            embedded_name,
            current_available: true,
        })
    }

    fn lorebook_conflict_token(
        world_name: &str,
        embedded: &Value,
        current: Option<&Value>,
    ) -> Result<String, ApplicationError> {
        let mut hasher = Sha256::new();
        hasher.update(world_name.as_bytes());
        hasher.update([0]);
        hasher.update(serde_json::to_vec(embedded).map_err(|error| {
            ApplicationError::InternalError(format!(
                "Failed to serialize embedded lorebook for conflict check: {}",
                error
            ))
        })?);
        hasher.update([0]);
        if let Some(current) = current {
            hasher.update(serde_json::to_vec(current).map_err(|error| {
                ApplicationError::InternalError(format!(
                    "Failed to serialize current lorebook for conflict check: {}",
                    error
                ))
            })?);
        }

        Ok(hex_lower(&hasher.finalize()))
    }

    async fn resolve_lorebook_conflict_with_current_world(
        &self,
        name: &str,
    ) -> Result<String, ApplicationError> {
        let raw_json = self.repository.read_character_card_json(name).await?;
        let mut card_value = card_contract::parse_character_card_json(&raw_json)?;
        let world_name = card_value
            .pointer("/data/extensions/world")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        if world_name.is_empty() {
            return Err(ApplicationError::ValidationError(
                "Character has no linked world info".to_string(),
            ));
        }

        self.materialize_primary_lorebook_value(&mut card_value)
            .await?;
        self.write_character_card_value(
            name,
            card_value,
            None,
            None,
            CharacterCardValidationMode::ReadableOnly,
            CharacterCardLorebookMaterializationMode::Skip,
        )
        .await?;

        Ok(world_name)
    }

    async fn resolve_lorebook_conflict_with_embedded_book(
        &self,
        name: &str,
    ) -> Result<ResolveCharacterLorebookConflictResultDto, ApplicationError> {
        let character = self.repository.find_by_name(name).await?;
        let world_name = character.data.extensions.world.clone();
        if world_name.is_empty() {
            return Err(ApplicationError::ValidationError(
                "Character has no linked world info".to_string(),
            ));
        }
        let Some(embedded_book) = character.data.character_book.as_ref() else {
            return Err(ApplicationError::ValidationError(
                "Character has no embedded world info".to_string(),
            ));
        };

        let world_info = character_book_to_world_info(embedded_book)?;
        self.world_info_repository
            .save_world_info(&world_name, &world_info)
            .await?;

        Ok(ResolveCharacterLorebookConflictResultDto {
            affected_world: Some(world_name.clone()),
            world: world_name,
            world_written: true,
        })
    }

    async fn resolve_lorebook_conflict_with_copy(
        &self,
        name: &str,
    ) -> Result<ResolveCharacterLorebookConflictResultDto, ApplicationError> {
        let character = self.repository.find_by_name(name).await?;
        let world_name = character.data.extensions.world.clone();
        let Some(embedded_book) = character.data.character_book.as_ref() else {
            return Err(ApplicationError::ValidationError(
                "Character has no embedded world info".to_string(),
            ));
        };

        let world_info = character_book_to_world_info(embedded_book)?;
        let preferred_name = Self::resolve_embedded_world_name(&character, embedded_book);
        let (copied_world, should_save) = self
            .resolve_available_world_copy_name(&preferred_name, &world_info)
            .await?;

        if should_save {
            self.world_info_repository
                .save_world_info(&copied_world, &world_info)
                .await?;
        }

        let current_available = !world_name.is_empty()
            && self
                .world_info_repository
                .get_world_info(&world_name, false)
                .await?
                .is_some();
        let linked_world = if current_available {
            self.resolve_lorebook_conflict_with_current_world(name)
                .await?;
            world_name
        } else {
            self.clear_unavailable_lorebook_binding(name).await?;
            String::new()
        };

        Ok(ResolveCharacterLorebookConflictResultDto {
            world: linked_world,
            affected_world: Some(copied_world),
            world_written: should_save,
        })
    }

    async fn clear_unavailable_lorebook_binding(&self, name: &str) -> Result<(), ApplicationError> {
        let raw_json = self.repository.read_character_card_json(name).await?;
        let mut card_value = card_contract::parse_character_card_json(&raw_json)?;
        if let Some(data) = card_value.get_mut("data").and_then(Value::as_object_mut) {
            data.remove("character_book");
        }
        let world = card_value
            .pointer_mut("/data/extensions/world")
            .ok_or_else(|| {
                ApplicationError::ValidationError("Character has no linked world info".to_string())
            })?;
        *world = Value::String(String::new());
        self.write_character_card_value(
            name,
            card_value,
            None,
            None,
            CharacterCardValidationMode::ReadableOnly,
            CharacterCardLorebookMaterializationMode::Skip,
        )
        .await?;
        Ok(())
    }

    fn character_book_display_name(character_book: &Value) -> Option<String> {
        character_book
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(ToString::to_string)
    }

    fn canonical_character_book_for_compare(character_book: &Value) -> Result<Value, DomainError> {
        let world_info = character_book_to_world_info(character_book)?;
        Self::canonical_world_info_for_compare(&world_info)
    }

    fn canonical_world_info_for_compare(world_info: &Value) -> Result<Value, DomainError> {
        let mut character_book = world_info_to_character_book("", world_info)?;
        if let Some(character_book_object) = character_book.as_object_mut() {
            character_book_object.remove("name");
        }

        Ok(character_book)
    }

    pub(super) async fn materialize_primary_lorebook(
        &self,
        character: &mut Character,
    ) -> Result<bool, DomainError> {
        let world_name = character.data.extensions.world.clone();
        if world_name.is_empty() {
            let removed = character.data.character_book.take().is_some();
            return Ok(removed);
        }

        self.materialize_lorebook(character, &world_name).await
    }

    pub(super) async fn materialize_create_lorebook(
        &self,
        character: &mut Character,
        primary_lorebook: Option<&str>,
    ) -> Result<(), DomainError> {
        let Some(world_name) = primary_lorebook.filter(|value| !value.is_empty()) else {
            return Ok(());
        };

        let Some(world_info) = self
            .world_info_repository
            .get_world_info(world_name, false)
            .await?
        else {
            tracing::warn!(
                "Failed to read world info file: {}. Character book will not be available.",
                world_name
            );
            return Ok(());
        };

        Self::apply_materialized_lorebook(character, world_name, &world_info)?;
        Ok(())
    }

    async fn materialize_lorebook(
        &self,
        character: &mut Character,
        world_name: &str,
    ) -> Result<bool, DomainError> {
        let world_info = self
            .world_info_repository
            .get_world_info(world_name, false)
            .await?
            .ok_or_else(|| {
                DomainError::NotFound(format!("World info file {} doesn't exist", world_name))
            })?;

        Self::apply_materialized_lorebook(character, world_name, &world_info)
    }

    fn apply_materialized_lorebook(
        character: &mut Character,
        world_name: &str,
        world_info: &Value,
    ) -> Result<bool, DomainError> {
        let character_book = world_info_to_character_book(world_name, world_info)?;

        if character.data.character_book.as_ref() == Some(&character_book) {
            return Ok(false);
        }

        character.data.character_book = Some(character_book);
        Ok(true)
    }

    pub(super) async fn try_auto_import_embedded_world_info(
        &self,
        character: &mut Character,
    ) -> Result<(), DomainError> {
        let Some(character_book) = character.data.character_book.clone() else {
            return Ok(());
        };

        let converted_world = character_book_to_world_info(&character_book).map_err(|error| {
            DomainError::InvalidData(format!(
                "Embedded world info import failed for {}: {}",
                character.name, error
            ))
        })?;

        let preferred_name = Self::resolve_embedded_world_name(character, &character_book);
        let (world_name, should_save) = self
            .resolve_available_world_name(&preferred_name, &converted_world)
            .await?;

        if should_save {
            self.world_info_repository
                .save_world_info(&world_name, &converted_world)
                .await?;
        }

        if character.data.extensions.world != world_name {
            character.data.extensions.world = world_name;
            self.repository.update(character).await?;
        }

        Ok(())
    }

    fn resolve_embedded_world_name(character: &Character, character_book: &Value) -> String {
        if !character.data.extensions.world.is_empty() {
            return character.data.extensions.world.clone();
        }

        if let Some(book_name) = character_book.get("name").and_then(Value::as_str)
            && !book_name.is_empty()
        {
            return book_name.to_string();
        }

        format!("{}'s Lorebook", character.name)
    }

    async fn resolve_available_world_name(
        &self,
        preferred_name: &str,
        payload: &Value,
    ) -> Result<(String, bool), DomainError> {
        let base_name = sanitize_world_info_name(preferred_name);
        if base_name.is_empty() {
            return Err(DomainError::InvalidData(
                "Embedded world info name is invalid".to_string(),
            ));
        }

        let existing = self
            .world_info_repository
            .get_world_info(&base_name, false)
            .await?;

        if let Some(existing_payload) = existing {
            if existing_payload.get("entries") == payload.get("entries") {
                return Ok((base_name, false));
            }

            let names: HashSet<String> = self
                .world_info_repository
                .list_world_names()
                .await?
                .into_iter()
                .collect();
            let base_candidate = Self::strip_trailing_index_suffix(&base_name);
            for suffix in 2..100_000 {
                let candidate = Self::indexed_world_name(base_candidate, suffix)?;
                if !names.contains(&candidate) {
                    return Ok((candidate, true));
                }
            }

            return Err(DomainError::InvalidData(
                "Unable to allocate an embedded world info name".to_string(),
            ));
        }

        Ok((base_name, true))
    }

    async fn resolve_available_world_copy_name(
        &self,
        preferred_name: &str,
        payload: &Value,
    ) -> Result<(String, bool), DomainError> {
        let base_name = sanitize_world_info_name(preferred_name);
        if base_name.is_empty() {
            return Err(DomainError::InvalidData(
                "Embedded world info name is invalid".to_string(),
            ));
        }

        let payload_canonical = Self::canonical_world_info_for_compare(payload)?;
        self.resolve_available_suffixed_world_name(
            Self::strip_trailing_index_suffix(&base_name),
            &payload_canonical,
        )
        .await
    }

    async fn resolve_available_suffixed_world_name(
        &self,
        base_name: &str,
        payload_canonical: &Value,
    ) -> Result<(String, bool), DomainError> {
        for suffix in 2..100_000 {
            let candidate = Self::indexed_world_name(base_name, suffix)?;
            match self
                .world_info_repository
                .get_world_info(&candidate, false)
                .await?
            {
                Some(candidate_payload)
                    if Self::canonical_world_info_for_compare(&candidate_payload)?
                        == *payload_canonical =>
                {
                    return Ok((candidate, false));
                }
                Some(_) => continue,
                None => return Ok((candidate, true)),
            }
        }

        Err(DomainError::InvalidData(
            "Unable to allocate a world info copy name".to_string(),
        ))
    }

    pub(super) fn strip_trailing_index_suffix(name: &str) -> &str {
        let trimmed = name.trim_end();
        let Some(close_paren) = trimmed.rfind(')') else {
            return name;
        };
        let Some(open_paren) = trimmed[..close_paren].rfind('(') else {
            return name;
        };
        let prefix = trimmed[..open_paren].trim_end();
        let digits = trimmed[open_paren + 1..close_paren].trim();
        if close_paren + 1 != trimmed.len()
            || prefix.is_empty()
            || digits.is_empty()
            || !digits.chars().all(|character| character.is_ascii_digit())
        {
            return name;
        }

        prefix
    }

    pub(super) fn indexed_world_name(base_name: &str, index: usize) -> Result<String, DomainError> {
        let suffix = format!(" ({index})");
        let max_base_bytes = MAX_SANITIZED_FILENAME_BYTES
            .checked_sub(WORLD_INFO_EXTENSION.len() + 1 + suffix.len())
            .ok_or_else(|| {
                DomainError::InvalidData("World info name suffix is too long".to_string())
            })?;
        let mut end = base_name.len().min(max_base_bytes);
        while !base_name.is_char_boundary(end) {
            end -= 1;
        }

        let candidate = sanitize_world_info_name(&format!("{}{suffix}", &base_name[..end]));
        if candidate.is_empty() {
            return Err(DomainError::InvalidData(
                "Unable to allocate a world info copy name".to_string(),
            ));
        }

        Ok(candidate)
    }

    pub(super) async fn materialize_primary_lorebook_value(
        &self,
        export_value: &mut Value,
    ) -> Result<(), DomainError> {
        let world_name = export_value
            .pointer("/data/extensions/world")
            .and_then(Value::as_str)
            .unwrap_or("");

        if world_name.is_empty() {
            if let Some(data_object) = export_value.get_mut("data").and_then(Value::as_object_mut) {
                data_object.remove("character_book");
            }
            return Ok(());
        }

        let world_info = self
            .world_info_repository
            .get_world_info(world_name, false)
            .await?
            .ok_or_else(|| {
                DomainError::NotFound(format!("World info file {} doesn't exist", world_name))
            })?;
        let character_book = world_info_to_character_book(world_name, &world_info)?;

        let Some(root_object) = export_value.as_object_mut() else {
            return Err(DomainError::InvalidData(
                "Character payload must be a JSON object".to_string(),
            ));
        };

        let data = root_object
            .entry("data")
            .or_insert_with(|| Value::Object(serde_json::Map::new()));
        let Some(data_object) = data.as_object_mut() else {
            return Err(DomainError::InvalidData(
                "Character payload data must be a JSON object".to_string(),
            ));
        };

        data_object.insert("character_book".to_string(), character_book);

        Ok(())
    }
}
