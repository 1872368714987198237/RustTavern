mod card_contract;
mod import_export;
mod lorebook;
mod lorebook_codec;

use crate::dto::character_dto::{
    CharacterChatDto, CharacterDto, CreateCharacterDto, CreateCharacterWithAvatarResultDto,
    CreateWithAvatarDto, DeleteCharacterDto, GetCharacterChatsDto, UpdateAvatarDto,
    UpdateCharacterCardDataDto, UpdateCharacterDto, merge_character_extensions,
};
use crate::errors::ApplicationError;
use crate::services::chat_history_coordinator::ChatHistoryCoordinator;
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use tt_domain::errors::DomainError;
use tt_domain::json_merge::merge_json_value;
use tt_domain::models::character::Character;
use tt_ports::repositories::character_repository::{CharacterRepository, ImageCrop};
use tt_ports::repositories::world_info_repository::WorldInfoRepository;

/// Service for character management
pub struct CharacterService {
    repository: Arc<dyn CharacterRepository>,
    world_info_repository: Arc<dyn WorldInfoRepository>,
    chat_history_coordinator: Arc<ChatHistoryCoordinator>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CharacterCardValidationMode {
    ReadableOnly,
    Strict,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CharacterCardLorebookMaterializationMode {
    MaterializePrimary,
    Skip,
}

impl CharacterService {
    /// Create a new CharacterService
    pub fn new(
        repository: Arc<dyn CharacterRepository>,
        world_info_repository: Arc<dyn WorldInfoRepository>,
        chat_history_coordinator: Arc<ChatHistoryCoordinator>,
    ) -> Self {
        Self {
            repository,
            world_info_repository,
            chat_history_coordinator,
        }
    }

    /// Get all characters
    pub async fn get_all_characters(
        &self,
        shallow: bool,
    ) -> Result<Vec<CharacterDto>, ApplicationError> {
        tracing::debug!("Getting all characters");
        let characters = self.repository.find_all(shallow).await?;
        Ok(characters.into_iter().map(CharacterDto::from).collect())
    }

    /// Get a character by name
    pub async fn get_character(&self, name: &str) -> Result<CharacterDto, ApplicationError> {
        tracing::debug!("Getting character: {}", name);
        let character = self.repository.find_by_name(name).await?;
        let raw_json = character.json_data.clone();
        Ok(CharacterDto::from(character).with_json_data(raw_json))
    }

    /// Create a new character
    pub async fn create_character(
        &self,
        dto: CreateCharacterDto,
    ) -> Result<CharacterDto, ApplicationError> {
        tracing::debug!("Creating character: {}", dto.name);
        let primary_lorebook = dto.primary_lorebook.clone();

        // Convert DTO to domain model
        let mut character = Character::try_from(dto).map_err(Self::map_extensions_error)?;

        // Validate character
        self.validate_character(&character)?;
        self.materialize_create_lorebook(&mut character, primary_lorebook.as_deref())
            .await?;

        let created = self
            .repository
            .create_with_avatar(&character, None, None)
            .await?;

        Ok(CharacterDto::from(created.character))
    }

    /// Create a character with an avatar
    pub async fn create_with_avatar(
        &self,
        dto: CreateWithAvatarDto,
    ) -> Result<CreateCharacterWithAvatarResultDto, ApplicationError> {
        tracing::debug!("Creating character with avatar: {}", dto.character.name);
        let primary_lorebook = dto.character.primary_lorebook.clone();

        // Convert DTO to domain model
        let mut character =
            Character::try_from(dto.character).map_err(Self::map_extensions_error)?;

        // Validate character
        self.validate_character(&character)?;
        self.materialize_create_lorebook(&mut character, primary_lorebook.as_deref())
            .await?;

        // Convert avatar path
        let avatar_path_ref: Option<&Path> = dto.avatar_path.as_deref().map(Path::new);

        // Convert crop parameters
        let crop = dto.crop.map(ImageCrop::from);

        // Create character with avatar
        let created = self
            .repository
            .create_with_avatar(&character, avatar_path_ref, crop)
            .await?;

        Ok(CreateCharacterWithAvatarResultDto::from(created))
    }

    /// Update a character
    pub async fn update_character(
        &self,
        name: &str,
        dto: UpdateCharacterDto,
    ) -> Result<CharacterDto, ApplicationError> {
        tracing::debug!("Updating character: {}", name);

        // Get the existing character
        let mut character = self.repository.find_by_name(name).await?;
        let raw_json = match character.json_data.clone() {
            Some(value) => value,
            None => self.repository.read_character_card_json(name).await?,
        };
        let mut card_value = card_contract::parse_character_card_json(&raw_json)?;
        let UpdateCharacterDto {
            name: new_name,
            chat,
            description,
            personality,
            scenario,
            first_mes,
            mes_example,
            creator,
            creator_notes,
            character_version,
            tags,
            talkativeness,
            fav,
            alternate_greetings,
            system_prompt,
            post_history_instructions,
            extensions,
        } = dto;

        // Apply updates
        if let Some(new_name) = new_name {
            character.name = new_name;
            character.data.name = character.name.clone();
        }

        if let Some(chat) = chat {
            character.chat = chat;
        }

        if let Some(description) = description {
            character.description = description;
            character.data.description = character.description.clone();
        }

        if let Some(personality) = personality {
            character.personality = personality;
            character.data.personality = character.personality.clone();
        }

        if let Some(scenario) = scenario {
            character.scenario = scenario;
            character.data.scenario = character.scenario.clone();
        }

        if let Some(first_mes) = first_mes {
            character.first_mes = first_mes;
            character.data.first_mes = character.first_mes.clone();
        }

        if let Some(mes_example) = mes_example {
            character.mes_example = mes_example;
            character.data.mes_example = character.mes_example.clone();
        }

        if let Some(creator) = creator {
            character.creator = creator;
            character.data.creator = character.creator.clone();
        }

        if let Some(creator_notes) = creator_notes {
            character.creator_notes = creator_notes;
            character.data.creator_notes = character.creator_notes.clone();
        }

        if let Some(character_version) = character_version {
            character.character_version = character_version;
            character.data.character_version = character.character_version.clone();
        }

        if let Some(tags) = tags {
            character.tags = tags;
            character.data.tags = character.tags.clone();
        }

        if let Some(talkativeness) = talkativeness {
            character.talkativeness = talkativeness;
            character.data.extensions.talkativeness = character.talkativeness;
        }

        if let Some(fav) = fav {
            character.fav = fav;
            character.data.extensions.fav = character.fav;
        }

        if let Some(alternate_greetings) = alternate_greetings {
            character.data.alternate_greetings = alternate_greetings;
        }

        if let Some(system_prompt) = system_prompt {
            character.data.system_prompt = system_prompt;
        }

        if let Some(post_history_instructions) = post_history_instructions {
            character.data.post_history_instructions = post_history_instructions;
        }

        if let Some(extensions) = extensions {
            merge_character_extensions(&mut character, extensions)
                .map_err(Self::map_extensions_error)?;
        }

        if talkativeness.is_some() {
            character.data.extensions.talkativeness = character.talkativeness;
        } else {
            character.talkativeness = character.data.extensions.talkativeness;
        }

        if fav.is_some() {
            character.data.extensions.fav = character.fav;
        } else {
            character.fav = character.data.extensions.fav;
        }

        let mut updated_value = serde_json::to_value(character.to_v2()).map_err(|error| {
            ApplicationError::InternalError(format!(
                "Failed to serialize updated character payload: {}",
                error
            ))
        })?;
        if let Some(updated_object) = updated_value.as_object_mut() {
            updated_object.remove("spec");
            updated_object.remove("spec_version");
        }
        merge_json_value(&mut card_value, updated_value);

        let updated = self
            .write_character_card_value(
                name,
                card_value,
                None,
                None,
                CharacterCardValidationMode::ReadableOnly,
                CharacterCardLorebookMaterializationMode::MaterializePrimary,
            )
            .await?;

        Ok(CharacterDto::from(updated))
    }

    /// Update a character card using upstream-compatible raw card JSON semantics.
    pub async fn update_character_card_data(
        &self,
        name: &str,
        dto: UpdateCharacterCardDataDto,
    ) -> Result<CharacterDto, ApplicationError> {
        tracing::debug!("Updating character card data: {}", name);

        let crop = dto.crop.map(ImageCrop::from);
        let avatar_path = dto.avatar_path.as_deref().map(Path::new);
        let updated = self
            .write_character_card_value(
                name,
                card_contract::parse_character_card_json(&dto.card_json)?,
                avatar_path,
                crop,
                CharacterCardValidationMode::ReadableOnly,
                CharacterCardLorebookMaterializationMode::MaterializePrimary,
            )
            .await?;

        Ok(CharacterDto::from(updated))
    }

    /// Delete a character
    pub async fn delete_character(&self, dto: DeleteCharacterDto) -> Result<(), ApplicationError> {
        tracing::debug!("Deleting character: {}", dto.name);

        let character = self.repository.find_by_name(&dto.name).await?;
        let storage_name = character.get_file_name();
        let execution_guard = self
            .chat_history_coordinator
            .lock_snapshot_execution()
            .await;
        self.chat_history_coordinator
            .invalidate_character(&dto.name)
            .await;
        self.chat_history_coordinator
            .invalidate_character(&storage_name)
            .await;
        self.repository.delete(&storage_name, dto.delete_chats).await?;
        self.chat_history_coordinator
            .invalidate_character(&dto.name)
            .await;
        self.chat_history_coordinator
            .invalidate_character(&storage_name)
            .await;
        drop(execution_guard);
        Ok(())
    }

    /// Update a character's avatar
    pub async fn update_avatar(&self, dto: UpdateAvatarDto) -> Result<(), ApplicationError> {
        tracing::debug!("Updating avatar for character: {}", dto.name);
        let mut character = self.repository.find_by_name(&dto.name).await?;
        self.materialize_primary_lorebook(&mut character).await?;

        let crop = dto.crop.map(ImageCrop::from);
        self.repository
            .update_avatar(&character, Path::new(&dto.avatar_path), crop)
            .await?;
        Ok(())
    }

    /// Get character chats
    pub async fn get_character_chats(
        &self,
        dto: GetCharacterChatsDto,
    ) -> Result<Vec<CharacterChatDto>, ApplicationError> {
        tracing::debug!("Getting chats for character: {}", dto.name);
        let chats = self
            .repository
            .get_character_chats(&dto.name, dto.simple)
            .await?;
        Ok(chats.into_iter().map(CharacterChatDto::from).collect())
    }

    /// Clear the character cache
    pub async fn clear_cache(&self) -> Result<(), DomainError> {
        tracing::debug!("Clearing character cache");
        self.repository.clear_cache().await
    }

    /// Validate a character
    fn validate_character(&self, character: &Character) -> Result<(), DomainError> {
        self.validate_character_name(&character.name)
    }

    pub(super) fn validate_character_name(&self, name: &str) -> Result<(), DomainError> {
        if name.trim().is_empty() {
            return Err(DomainError::InvalidData(
                "Character name is required".to_string(),
            ));
        }

        Ok(())
    }

    fn map_extensions_error(error: serde_json::Error) -> ApplicationError {
        ApplicationError::ValidationError(format!("Invalid character extensions: {}", error))
    }

    pub(super) fn validate_character_card_for_write(
        &self,
        card_value: &Value,
        validation_mode: CharacterCardValidationMode,
    ) -> Result<(), ApplicationError> {
        match validation_mode {
            CharacterCardValidationMode::ReadableOnly => {
                let name = card_contract::character_card_name(card_value)?;
                self.validate_character_name(name)?;
                card_contract::ensure_readable_character_card(card_value)
            }
            CharacterCardValidationMode::Strict => {
                self.validate_character_card_value(card_value)?;
                card_contract::ensure_readable_character_card(card_value)
            }
        }
    }

    pub(super) fn validate_character_card_value(
        &self,
        card_value: &Value,
    ) -> Result<(), DomainError> {
        card_contract::validate_character_card_schema(card_value)?;
        let name = card_contract::character_card_name(card_value)?;
        self.validate_character_name(name)
    }
}

#[cfg(test)]
mod tests;
