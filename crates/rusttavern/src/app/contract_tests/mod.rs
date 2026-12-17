use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use image::{DynamicImage, ImageFormat, RgbaImage};
use serde_json::{Value, json};
use tokio::fs;
use uuid::Uuid;

use tt_adapter_storage_core::FileChatRepository;
use tt_adapter_storage_core::chat_directory_identity::new_shared_chat_alias_store_for_user_dir;
use tt_adapter_storage_userdata::FileCharacterRepository;
use tt_adapter_storage_userdata::FileWorldInfoRepository;
use tt_adapter_storage_userdata::png_card_metadata::{
    read_character_data_from_png, write_character_data_to_png,
};
use tt_application::dto::character_dto::{
    BulkMergeCharacterCardDataDto, BulkMergeCharacterCardDataFilterDto,
    CharacterLorebookConflictResolution, CheckCharacterLorebookConflictDto, CreateCharacterDto,
    ExportCharacterContentDto, ExportCharacterDto, ImportCharacterDto, MergeCharacterCardDataDto,
    ReplaceCharacterDto, ResolveCharacterLorebookConflictDto, UpdateAvatarDto,
    UpdateCharacterCardDataDto, UpdateCharacterDto,
};
use tt_application::errors::ApplicationError;
use tt_application::services::character_service::CharacterService;
use tt_application::services::chat_history_coordinator::ChatHistoryCoordinator;
use tt_domain::errors::DomainError;
use tt_domain::models::preset::{DefaultPreset, Preset, PresetType};
use tt_ports::repositories::chat_repository::ChatRepository;
use tt_ports::repositories::group_chat_repository::GroupChatRepository;
use tt_ports::repositories::preset_repository::PresetRepository;
use tt_ports::repositories::world_info_repository::WorldInfoRepository;

mod architecture;
mod character;
mod chat_payload_commit;
mod host_resources;

fn temp_root(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "rusttavern-contract-{label}-{}",
        Uuid::new_v4().simple()
    ))
}

async fn character_service(root: &Path) -> CharacterService {
    character_service_with_world_repository(root).await.0
}

async fn character_service_with_world_repository(
    root: &Path,
) -> (CharacterService, Arc<FileWorldInfoRepository>) {
    let default_user = root.join("default-user");
    let characters = default_user.join("characters");
    let chats = default_user.join("chats");
    let default_avatar = default_user.join("default.png");
    fs::create_dir_all(&characters)
        .await
        .expect("create characters dir");
    fs::create_dir_all(&chats).await.expect("create chats dir");
    fs::write(&default_avatar, minimal_png())
        .await
        .expect("write default avatar");

    let aliases = new_shared_chat_alias_store_for_user_dir(&default_user);
    let file_chat_repository = Arc::new(FileChatRepository::with_chat_aliases(
        characters,
        chats,
        default_user.join("group chats"),
        default_user.join("backups"),
        aliases.clone(),
    ));
    let character_repository = Arc::new(FileCharacterRepository::with_chat_repository(
        default_user.join("characters"),
        default_user.join("chats"),
        default_avatar,
        aliases,
        file_chat_repository.clone(),
    ));
    let chat_repository: Arc<dyn ChatRepository> = file_chat_repository.clone();
    let group_chat_repository: Arc<dyn GroupChatRepository> = file_chat_repository;
    let chat_history_coordinator = Arc::new(ChatHistoryCoordinator::new(
        chat_repository.clone(),
        group_chat_repository,
    ));
    let world_repository = Arc::new(FileWorldInfoRepository::new(default_user.join("worlds")));
    (
        CharacterService::new(
            character_repository,
            chat_repository,
            world_repository.clone(),
            chat_history_coordinator,
        ),
        world_repository,
    )
}

fn create_character(name: &str, json_data: Option<Value>) -> CreateCharacterDto {
    CreateCharacterDto {
        file_name: Some(name.to_string()),
        json_data: json_data.map(|value| serde_json::to_string(&value).unwrap()),
        primary_lorebook: None,
        name: name.to_string(),
        description: "description".to_string(),
        personality: "personality".to_string(),
        scenario: "scenario".to_string(),
        first_mes: "hello".to_string(),
        mes_example: String::new(),
        creator: None,
        creator_notes: None,
        character_version: None,
        tags: None,
        talkativeness: None,
        fav: None,
        alternate_greetings: None,
        system_prompt: None,
        post_history_instructions: None,
        extensions: None,
    }
}

fn character_card(name: &str, extensions: Value) -> Value {
    json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "name": name,
        "description": "description",
        "personality": "personality",
        "scenario": "scenario",
        "first_mes": "hello",
        "mes_example": "",
        "data": {
            "name": name,
            "description": "description",
            "personality": "personality",
            "scenario": "scenario",
            "first_mes": "hello",
            "mes_example": "",
            "creator": "",
            "creator_notes": "",
            "character_version": "",
            "alternate_greetings": [],
            "tags": [],
            "extensions": extensions,
        },
        "unknownTop": {
            "kept": true
        }
    })
}

fn empty_update_character() -> UpdateCharacterDto {
    UpdateCharacterDto {
        name: None,
        chat: None,
        description: None,
        personality: None,
        scenario: None,
        first_mes: None,
        mes_example: None,
        creator: None,
        creator_notes: None,
        character_version: None,
        tags: None,
        talkativeness: None,
        fav: None,
        alternate_greetings: None,
        system_prompt: None,
        post_history_instructions: None,
        extensions: None,
    }
}

fn world_info(content: &str) -> Value {
    json!({
        "entries": {
            "1": {
                "uid": 1,
                "key": ["alpha"],
                "comment": "memo",
                "content": content,
                "order": 0,
                "position": 0,
                "disable": false
            }
        }
    })
}

fn character_book(name: &str, content: &str) -> Value {
    json!({
        "name": name,
        "entries": [{
            "uid": 1,
            "key": ["alpha"],
            "content": content,
            "extensions": {}
        }],
        "extensions": {}
    })
}

fn character_png(card: &Value) -> Vec<u8> {
    write_character_data_to_png(
        &minimal_png(),
        &serde_json::to_string(card).expect("serialize character card"),
    )
    .expect("write character card to png")
}

async fn read_stored_card(root: &Path, name: &str) -> Value {
    let stored_png = fs::read(root.join(format!("default-user/characters/{name}.png")))
        .await
        .expect("read stored character png");
    read_card_json(&stored_png)
}

fn read_card_json(png: &[u8]) -> Value {
    let card_json = read_character_data_from_png(png).expect("read character card from png");
    serde_json::from_str(&card_json).expect("parse character card json")
}

fn minimal_png() -> Vec<u8> {
    let image = DynamicImage::ImageRgba8(RgbaImage::new(1, 1));
    let mut output = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut output), ImageFormat::Png)
        .expect("build minimal png");
    output
}

struct NullPresetRepository;

#[async_trait]
impl PresetRepository for NullPresetRepository {
    async fn save_preset(&self, _preset: &Preset) -> Result<(), DomainError> {
        Ok(())
    }

    async fn delete_preset(
        &self,
        _name: &str,
        _preset_type: &PresetType,
    ) -> Result<(), DomainError> {
        Ok(())
    }

    async fn preset_exists(
        &self,
        _name: &str,
        _preset_type: &PresetType,
    ) -> Result<bool, DomainError> {
        Ok(false)
    }

    async fn get_preset(
        &self,
        _name: &str,
        _preset_type: &PresetType,
    ) -> Result<Option<Preset>, DomainError> {
        Ok(None)
    }

    async fn list_presets(&self, _preset_type: &PresetType) -> Result<Vec<String>, DomainError> {
        Ok(Vec::new())
    }

    async fn get_default_preset(
        &self,
        _name: &str,
        _preset_type: &PresetType,
    ) -> Result<Option<DefaultPreset>, DomainError> {
        Ok(None)
    }
}
