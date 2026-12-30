use std::path::Path;

use async_trait::async_trait;
use tt_domain::errors::DomainError;
use tt_domain::models::character::Character;
use tt_ports::repositories::character_repository::{
    CharacterChat, CharacterCreateResult, CharacterRepository, ImageCrop,
};

use super::FileCharacterRepository;

#[async_trait]
impl CharacterRepository for FileCharacterRepository {
    async fn save(&self, character: &Character) -> Result<(), DomainError> {
        self.save_character(character).await
    }

    async fn find_by_name(&self, name: &str) -> Result<Character, DomainError> {
        self.find_character_by_name(name).await
    }

    async fn find_all(&self, shallow: bool) -> Result<Vec<Character>, DomainError> {
        self.load_all_characters(shallow).await
    }

    async fn list_avatar_filenames(&self) -> Result<Vec<String>, DomainError> {
        self.list_avatar_filenames().await
    }

    async fn delete(&self, name: &str, delete_chats: bool) -> Result<(), DomainError> {
        self.delete_character(name, delete_chats).await
    }

    async fn update(&self, character: &Character) -> Result<(), DomainError> {
        self.update_character(character).await
    }

    async fn write_character_card_json(
        &self,
        name: &str,
        character_card_json: &str,
        avatar_path: Option<&Path>,
        crop: Option<ImageCrop>,
    ) -> Result<Character, DomainError> {
        self.write_card_json(name, character_card_json, avatar_path, crop)
            .await
    }

    async fn rename(&self, old_name: &str, new_name: &str) -> Result<Character, DomainError> {
        self.rename_character(old_name, new_name).await
    }

    async fn duplicate(&self, name: &str) -> Result<Character, DomainError> {
        self.duplicate_character(name).await
    }

    async fn import_character(
        &self,
        file_path: &Path,
        preserve_file_name: Option<String>,
    ) -> Result<Character, DomainError> {
        self.import_character_from_file(file_path, preserve_file_name)
            .await
    }

    async fn import_character_bytes(
        &self,
        file_stem: &str,
        extension: &str,
        bytes: &[u8],
    ) -> Result<Character, DomainError> {
        self.import_character_from_bytes(file_stem, extension, bytes)
            .await
    }

    async fn replace_character(
        &self,
        file_path: &Path,
        name: &str,
        primary_lorebook: Option<&str>,
    ) -> Result<Character, DomainError> {
        self.replace_character_card(file_path, name, primary_lorebook)
            .await
    }

    async fn export_character(
        &self,
        name: &str,
        target_path: &Path,
        character_card_json: &str,
    ) -> Result<(), DomainError> {
        self.export_character_to_path(name, target_path, character_card_json)
            .await
    }

    async fn read_character_card_json(&self, name: &str) -> Result<String, DomainError> {
        self.read_card_json(name).await
    }

    async fn export_character_png_bytes(
        &self,
        name: &str,
        character_card_json: &str,
    ) -> Result<Vec<u8>, DomainError> {
        self.build_exported_character_png(name, character_card_json)
            .await
    }

    async fn create_with_avatar(
        &self,
        character: &Character,
        avatar_path: Option<&Path>,
        crop: Option<ImageCrop>,
    ) -> Result<CharacterCreateResult, DomainError> {
        self.create_character_with_avatar(character, avatar_path, crop)
            .await
    }

    async fn update_avatar(
        &self,
        character: &Character,
        avatar_path: &Path,
        crop: Option<ImageCrop>,
    ) -> Result<(), DomainError> {
        self.update_character_avatar(character, avatar_path, crop)
            .await
    }

    async fn get_character_chats(
        &self,
        name: &str,
        simple: bool,
    ) -> Result<Vec<CharacterChat>, DomainError> {
        self.list_character_chats(name, simple).await
    }

    async fn clear_cache(&self) -> Result<(), DomainError> {
        self.clear_character_cache().await
    }
}
