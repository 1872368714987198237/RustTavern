use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, UNIX_EPOCH};

use chrono::DateTime;
use rand::random;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::fs;
use tokio::sync::Barrier;

use crate::chat_directory_identity::new_shared_chat_alias_store_for_user_dir;
use tt_domain::errors::DomainError;
use tt_domain::models::filename::sanitize_filename;
use tt_domain::models::settings::ChatBackupSettings;
use tt_ports::repositories::chat_payload_commit_repository::{
    ChatPayloadBaseline, ChatPayloadCommitRepository, ChatPayloadTarget, CommittedChatPayload,
};
use tt_ports::repositories::chat_repository::{
    ChatMessageRole, ChatMessageSearchFilters, ChatMessageSearchQuery, ChatRepository,
    FindLastMessageQuery, PinnedCharacterChat, PinnedGroupChat,
};
use tt_ports::repositories::group_chat_repository::GroupChatRepository;
use tt_ports::settings::ChatBackupRuntime;

use super::FileChatRepository;
use super::backup_codec::set_backup_modified;
use super::backup_inventory::BackupInventoryState;
use super::chat_payload_commit::{CHAT_COMMIT_SESSION_TTL, MAX_ACTIVE_CHAT_COMMIT_SESSIONS};

fn unique_temp_root() -> PathBuf {
    std::env::temp_dir().join(format!("rusttavern-chat-repo-{}", random::<u64>()))
}

async fn setup_repository() -> (FileChatRepository, PathBuf) {
    let root = unique_temp_root();
    let repository = repository_for_root(&root);

    repository
        .ensure_directory_exists()
        .await
        .expect("create chat directories");

    (repository, root)
}

fn repository_for_root(root: &Path) -> FileChatRepository {
    FileChatRepository::with_chat_aliases(
        root.join("characters"),
        root.join("chats"),
        root.join("group chats"),
        root.join("backups"),
        new_shared_chat_alias_store_for_user_dir(root),
    )
}

async fn commit_payload_bytes(
    repository: &FileChatRepository,
    target: ChatPayloadTarget,
    bytes: &[u8],
    force: bool,
) -> Result<CommittedChatPayload, DomainError> {
    let session = repository.begin(target, force, None).await?;
    let frame_bytes = session.max_frame_bytes as usize;
    let mut offset = 0;
    for frame in bytes.chunks(frame_bytes) {
        offset = repository
            .append(&session.session_id, offset, frame)
            .await?;
    }
    repository
        .finish(&session.session_id, bytes.len() as u64)
        .await
}

async fn commit_character_payload_file(
    repository: &FileChatRepository,
    character_id: &str,
    file_name: &str,
    source_path: &Path,
    force: bool,
) -> Result<CommittedChatPayload, DomainError> {
    let bytes = fs::read(source_path).await.map_err(|error| {
        DomainError::InternalError(format!("Failed to read test payload fixture: {error}"))
    })?;
    commit_payload_bytes(
        repository,
        ChatPayloadTarget::Character {
            character_id: character_id.to_string(),
            file_name: file_name.to_string(),
        },
        &bytes,
        force,
    )
    .await
}

async fn commit_group_payload_file(
    repository: &FileChatRepository,
    chat_id: &str,
    source_path: &Path,
    force: bool,
) -> Result<CommittedChatPayload, DomainError> {
    let bytes = fs::read(source_path).await.map_err(|error| {
        DomainError::InternalError(format!("Failed to read test payload fixture: {error}"))
    })?;
    commit_payload_bytes(
        repository,
        ChatPayloadTarget::Group {
            chat_id: chat_id.to_string(),
        },
        &bytes,
        force,
    )
    .await
}

fn character_target(character_id: &str, file_name: &str) -> ChatPayloadTarget {
    ChatPayloadTarget::Character {
        character_id: character_id.to_string(),
        file_name: file_name.to_string(),
    }
}

fn backup_policy(
    max_files_per_prefix: i64,
    max_total_files: i64,
    max_total_bytes: i64,
) -> ChatBackupSettings {
    ChatBackupSettings {
        automatic_enabled: true,
        zstd_compression_enabled: false,
        max_files_per_prefix,
        max_total_files,
        max_total_bytes,
    }
}

async fn apply_and_reconcile_backups(repository: &FileChatRepository, policy: ChatBackupSettings) {
    repository
        .apply_chat_backup_settings(policy)
        .await
        .expect("apply backup policy");
    repository
        .reconcile_chat_backups()
        .await
        .expect("reconcile backup inventory");
}

async fn backup_file_names(root: &Path) -> Vec<String> {
    let mut names = Vec::new();
    let mut entries = fs::read_dir(root.join("backups"))
        .await
        .expect("read backups directory");
    while let Some(entry) = entries.next_entry().await.expect("read backup entry") {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("chat_") && (name.ends_with(".jsonl") || name.ends_with(".jsonl.zst")) {
            names.push(name);
        }
    }
    names.sort();
    names
}

fn payload_with_integrity(integrity: &str) -> Vec<Value> {
    vec![
        json!({
            "chat_metadata": {
                "integrity": integrity,
            },
            "user_name": "unused",
            "character_name": "unused",
        }),
        json!({
            "name": "User",
            "is_user": true,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "hello",
            "extra": {},
        }),
    ]
}

fn payload_without_integrity() -> Vec<Value> {
    vec![
        json!({
            "chat_metadata": {},
            "user_name": "unused",
            "character_name": "unused",
        }),
        json!({
            "name": "User",
            "is_user": true,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "hello",
            "extra": {},
        }),
    ]
}

fn payload_with_message(
    integrity: &str,
    send_date: &str,
    message: &str,
    character_name: &str,
) -> Vec<Value> {
    vec![
        json!({
            "chat_metadata": {
                "integrity": integrity,
            },
            "user_name": "unused",
            "character_name": character_name,
        }),
        json!({
            "name": character_name,
            "is_user": false,
            "send_date": send_date,
            "mes": message,
            "extra": {},
        }),
    ]
}

fn timestamp_millis(value: &str) -> i64 {
    DateTime::parse_from_rfc3339(value)
        .expect("parse timestamp")
        .timestamp_millis()
}

async fn modified_millis(path: &Path) -> i64 {
    fs::metadata(path)
        .await
        .expect("read file metadata")
        .modified()
        .expect("read modified time")
        .duration_since(std::time::UNIX_EPOCH)
        .expect("modified time after UNIX_EPOCH")
        .as_millis() as i64
}

async fn save_chat_payload_from_values(
    repository: &FileChatRepository,
    root: &Path,
    character_name: &str,
    file_name: &str,
    payload: &[Value],
    force: bool,
) -> Result<(), DomainError> {
    let source_path = root.join(format!("chat-payload-{}.jsonl", random::<u64>()));
    fs::write(&source_path, payload_to_jsonl(payload))
        .await
        .expect("write chat payload source file");

    commit_character_payload_file(repository, character_name, file_name, &source_path, force)
        .await
        .map(|_| ())
}

async fn save_group_chat_payload_from_values(
    repository: &FileChatRepository,
    root: &Path,
    chat_id: &str,
    payload: &[Value],
    force: bool,
) -> Result<(), DomainError> {
    let source_path = root.join(format!("group-chat-payload-{}.jsonl", random::<u64>()));
    fs::write(&source_path, payload_to_jsonl(payload))
        .await
        .expect("write group chat payload source file");

    commit_group_payload_file(repository, chat_id, &source_path, force)
        .await
        .map(|_| ())
}

fn payload_to_jsonl(payload: &[Value]) -> String {
    payload
        .iter()
        .map(|item| serde_json::to_string(item).expect("serialize line"))
        .collect::<Vec<_>>()
        .join("\n")
}

mod backups;
mod commit_protocol;
mod group_and_import;
mod payloads_and_aliases;
mod queries_and_search;
mod stores_and_paging;
mod summaries_and_caches;
