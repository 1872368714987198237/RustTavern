use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use chrono::DateTime;
use crc32fast::Hasher;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use rand::random;
use serde_json::{Value, json};
use tokio::fs;

use crate::png_card_metadata::{
    read_character_data_from_png, read_text_chunks_from_png, write_character_data_to_png,
};
use tt_adapter_storage_core::{
    FileChatRepository, chat_directory_identity::new_shared_chat_alias_store_for_user_dir,
};
use tt_domain::errors::DomainError;
use tt_domain::models::character::{Character, CharacterData};
use tt_ports::repositories::character_repository::{
    CHARACTER_CREATE_WARNING_AVATAR_IMPORT_FAILED, CharacterRepository,
};

use super::FileCharacterRepository;

fn unique_temp_root() -> PathBuf {
    std::env::temp_dir().join(format!("rusttavern-character-import-{}", random::<u64>()))
}

fn build_minimal_png() -> Vec<u8> {
    let image = DynamicImage::ImageRgba8(RgbaImage::new(1, 1));
    let mut output = Vec::new();
    let mut cursor = Cursor::new(&mut output);
    image
        .write_to(&mut cursor, ImageFormat::Png)
        .expect("should build png image");
    output
}

fn build_distinct_png() -> Vec<u8> {
    let mut image = RgbaImage::new(2, 2);
    image.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
    image.put_pixel(1, 0, Rgba([0, 255, 0, 255]));
    image.put_pixel(0, 1, Rgba([0, 0, 255, 255]));
    image.put_pixel(1, 1, Rgba([255, 255, 0, 255]));

    let image = DynamicImage::ImageRgba8(image);
    let mut output = Vec::new();
    let mut cursor = Cursor::new(&mut output);
    image
        .write_to(&mut cursor, ImageFormat::Png)
        .expect("should build png image");
    output
}

fn build_text_chunk(keyword: &str, text: &str) -> Vec<u8> {
    let mut data = Vec::with_capacity(keyword.len() + 1 + text.len());
    data.extend_from_slice(keyword.as_bytes());
    data.push(0);
    data.extend_from_slice(text.as_bytes());

    let chunk_type = *b"tEXt";
    let mut chunk = Vec::with_capacity(data.len() + 12);
    chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
    chunk.extend_from_slice(&chunk_type);
    chunk.extend_from_slice(&data);

    let mut hasher = Hasher::new();
    hasher.update(&chunk_type);
    hasher.update(&data);
    chunk.extend_from_slice(&hasher.finalize().to_be_bytes());
    chunk
}

fn insert_text_chunk_before_iend(mut png: Vec<u8>, keyword: &str, text: &str) -> Vec<u8> {
    let iend_start = png
        .len()
        .checked_sub(12)
        .expect("minimal png should contain IEND");
    let text_chunk = build_text_chunk(keyword, text);
    png.splice(iend_start..iend_start, text_chunk);
    png
}

async fn repository_for_root(root: &Path) -> FileCharacterRepository {
    let characters_dir = root.join("characters");
    let chats_dir = root.join("chats");
    let default_avatar = root.join("default.png");

    fs::create_dir_all(&characters_dir)
        .await
        .expect("create characters dir");
    fs::create_dir_all(&chats_dir)
        .await
        .expect("create chats dir");
    fs::write(&default_avatar, build_minimal_png())
        .await
        .expect("write default avatar");

    let chat_aliases = new_shared_chat_alias_store_for_user_dir(root);
    let chat_repository = Arc::new(FileChatRepository::with_chat_aliases(
        characters_dir.clone(),
        chats_dir.clone(),
        root.join("group chats"),
        root.join("backups"),
        chat_aliases.clone(),
    ));

    FileCharacterRepository::with_chat_repository(
        characters_dir,
        chats_dir,
        default_avatar,
        chat_aliases,
        chat_repository,
    )
}

async fn setup_repository() -> (FileCharacterRepository, PathBuf) {
    let root = unique_temp_root();
    let repository = repository_for_root(&root).await;
    (repository, root)
}

fn shallow_index_path(root: &Path) -> PathBuf {
    root.join("user")
        .join("cache")
        .join("character_shallow_index_v1.json")
}

/// `load_shallow_character_index` serves a list confirmed within its
/// revalidation window without touching the filesystem, so an external change
/// is only seen afterwards. Backdate the confirmation so the next
/// `find_all(true)` rescans and compares signatures again.
async fn expire_shallow_index_revalidation_window(repository: &FileCharacterRepository) {
    let mut cache = repository.shallow_index_cache.lock().await;
    let cache = cache
        .as_mut()
        .expect("shallow index should be cached before its window is expired");
    cache.validated_at = Instant::now()
        .checked_sub(Duration::from_secs(10))
        .expect("old timestamp should be representable");
}

fn chat_summary_index_path(root: &Path) -> PathBuf {
    root.join("user")
        .join("cache")
        .join("chat_summary_index_v1.json")
}

mod chat_and_avatar;
mod card_metadata;
mod crud;
mod index_cache;
