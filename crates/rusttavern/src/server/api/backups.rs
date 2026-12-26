//! Cold snapshot & rollback API (`/api/v1/backups`).
//!
//! Chat snapshots use the existing SillyTavern-compatible cold backup
//! repository (`<data_root>/default-user/backups/chat_<character>_<timestamp>.jsonl[.zst]`).
//! Character cards and settings are snapshotted next to them. Every API-created
//! snapshot gets a `<file>.meta.json` sidecar so restore knows its original
//! target and reason without altering any SillyTavern file format.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State, rejection::JsonRejection};
use axum::http::{HeaderMap, StatusCode};
use chrono::{DateTime, Local, NaiveDateTime, SecondsFormat, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_application::dto::chat_history_dto::CurrentCommitReason;
use tt_application::errors::ApplicationError;
use tt_domain::models::chat::{Chat, ChatMessage};

use super::chats::{commit_chat, normalize_file_name};
use super::regex::body_error;
use super::sync_events;
use crate::app::AppState;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

#[derive(Debug, Clone, Serialize, TS)]
pub struct BackupItem {
    pub id: String,
    pub scope: String,
    pub target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub character: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub chat_file: Option<String>,
    pub created_at: String,
    pub size_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reason: Option<String>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct BackupsListQuery {
    /// `all` (default), `chat`, `character` or `settings`.
    #[serde(default)]
    pub scope: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct BackupsListResponse {
    pub backups: Vec<BackupItem>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct BackupPreviewQuery {
    #[serde(default)]
    pub backup_id: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct BackupPreviewMessage {
    pub name: String,
    pub is_user: bool,
    pub mes: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub send_date: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct BackupPreviewResponse {
    pub backup_id: String,
    pub message_count: usize,
    pub messages: Vec<BackupPreviewMessage>,
    pub snippet: String,
}

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct BackupCreateRequest {
    pub scope: String,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub chat_file: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct BackupRestoreRequest {
    pub backup_id: String,
    /// Snapshot the current target before overwriting it (default `true`).
    #[serde(default)]
    pub safety_backup: Option<bool>,
}

#[derive(Debug, Serialize, TS)]
pub struct BackupRestoreResponse {
    pub restored: bool,
    pub backup_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub safety_backup_id: Option<String>,
    pub target: String,
}

#[derive(Debug, Serialize, TS)]
pub struct BackupDeleteResponse {
    pub deleted: bool,
    pub backup_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct BackupMeta {
    id: String,
    scope: String,
    target: String,
    #[serde(default)]
    character: Option<String>,
    #[serde(default)]
    chat_file: Option<String>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    created_at: String,
}

#[derive(Debug, Clone)]
struct ChatBackupName {
    character_hint: String,
    created_at: String,
    sort_key: i64,
}

fn default_user_dir(state: &AppState) -> PathBuf {
    state.host.data_root.join("default-user")
}

fn backups_dir(state: &AppState) -> PathBuf {
    default_user_dir(state).join("backups")
}

fn characters_dir(state: &AppState) -> PathBuf {
    default_user_dir(state).join("characters")
}

fn settings_path(state: &AppState) -> PathBuf {
    default_user_dir(state).join("settings.json")
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn internal_error(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", message)
}

/// Writes `bytes` to a sibling temp file and renames it over `destination`, so
/// a failed restore never leaves a truncated card or settings file behind.
async fn atomic_write_file(destination: &Path, bytes: &[u8], label: &str) -> Result<(), ApiError> {
    let parent = destination
        .parent()
        .ok_or_else(|| internal_error(format!("{label} destination has no parent: {}", destination.display())))?;
    let file_name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("restore");
    let temp = parent.join(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4()));
    let result = async {
        tokio::fs::write(&temp, bytes).await.map_err(|error| {
            internal_error(format!("Failed to write temporary {label} {}: {error}", temp.display()))
        })?;
        tokio::fs::rename(&temp, destination).await.map_err(|error| {
            internal_error(format!("Failed to replace {label} {}: {error}", destination.display()))
        })
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&temp).await;
    }
    result
}

fn validate_backup_id(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::bad_request("Backup id is required"));
    }
    if trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.contains("..")
    {
        return Err(ApiError::bad_request(
            "Invalid backup id: path traversal is not allowed",
        ));
    }
    let path = Path::new(trimmed);
    if path.components().count() != 1 || path.file_name().and_then(|name| name.to_str()) != Some(trimmed)
    {
        return Err(ApiError::bad_request("Invalid backup id"));
    }
    if !(trimmed.starts_with("chat_")
        || trimmed.starts_with("character_")
        || trimmed.starts_with("settings_"))
    {
        return Err(ApiError::bad_request("Invalid backup id prefix"));
    }
    Ok(trimmed.to_string())
}

fn logical_chat_name(file_name: &str) -> String {
    file_name
        .strip_suffix(".zst")
        .unwrap_or(file_name)
        .to_string()
}

fn is_chat_backup_file(file_name: &str) -> bool {
    let logical = logical_chat_name(file_name);
    logical.starts_with("chat_") && logical.ends_with(".jsonl")
}

fn parse_chat_backup_name(file_name: &str) -> Option<ChatBackupName> {
    if !is_chat_backup_file(file_name) {
        return None;
    }
    let logical = logical_chat_name(file_name);
    let stem = logical.strip_prefix("chat_")?.strip_suffix(".jsonl")?;
    let (character_part, timestamp) = stem.rsplit_once('_')?;
    let naive = NaiveDateTime::parse_from_str(timestamp, "%Y%m%d-%H%M%S").ok()?;
    let local = Local.from_local_datetime(&naive).single();
    let (created_at, sort_key) = match local {
        Some(date) => (
            date.to_rfc3339_opts(SecondsFormat::Secs, false),
            date.timestamp_millis(),
        ),
        None => (
            format!("{}Z", naive.format("%Y-%m-%dT%H:%M:%S")),
            Utc.from_utc_datetime(&naive).timestamp_millis(),
        ),
    };
    Some(ChatBackupName {
        character_hint: character_part.to_string(),
        created_at,
        sort_key,
    })
}

fn classify_backup_file(file_name: &str) -> Option<&'static str> {
    if is_chat_backup_file(file_name) {
        Some("chat")
    } else if file_name.starts_with("character_") && file_name.ends_with(".png") {
        Some("character")
    } else if file_name.starts_with("settings_") && file_name.ends_with(".json") {
        Some("settings")
    } else {
        None
    }
}

fn sanitize_backup_component(input: &str) -> String {
    let sanitized: String = input
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = sanitized.trim_matches('_');
    let fallback = if trimmed.is_empty() { "backup" } else { trimmed };
    fallback.chars().take(64).collect()
}

fn meta_path(backups_dir: &Path, physical_id: &str) -> PathBuf {
    backups_dir.join(format!("{physical_id}.meta.json"))
}

async fn read_meta(backups_dir: &Path, physical_id: &str) -> Option<BackupMeta> {
    let bytes = tokio::fs::read(meta_path(backups_dir, physical_id))
        .await
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

async fn write_meta(backups_dir: &Path, meta: &BackupMeta) -> Result<(), ApiError> {
    let bytes = serde_json::to_vec_pretty(meta)
        .map_err(|error| internal_error(format!("Failed to serialize backup metadata: {error}")))?;
    tokio::fs::write(meta_path(backups_dir, &meta.id), bytes)
        .await
        .map_err(|error| internal_error(format!("Failed to write backup metadata: {error}")))
}

fn file_modified_rfc3339(metadata: &std::fs::Metadata) -> String {
    metadata
        .modified()
        .ok()
        .map(|time| DateTime::<Utc>::from(time).to_rfc3339_opts(SecondsFormat::Secs, true))
        .unwrap_or_else(|| Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true))
}

async fn list_physical_names(dir: &Path) -> Result<HashSet<String>, ApiError> {
    let mut names = HashSet::new();
    let mut entries = match tokio::fs::read_dir(dir).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(names),
        Err(error) => {
            return Err(internal_error(format!(
                "Failed to read backup directory {}: {error}",
                dir.display()
            )));
        }
    };
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|error| internal_error(format!("Failed to list backup directory: {error}")))?
    {
        if entry
            .file_type()
            .await
            .map(|kind| kind.is_file())
            .unwrap_or(false)
        {
            names.insert(entry.file_name().to_string_lossy().to_string());
        }
    }
    Ok(names)
}

async fn next_generic_backup_id(
    dir: &Path,
    prefix: &str,
    sanitized: Option<&str>,
    extension: &str,
) -> Result<String, ApiError> {
    let mut at = Local::now();
    loop {
        let timestamp = at.format("%Y%m%d-%H%M%S").to_string();
        let id = match sanitized {
            Some(name) => format!("{prefix}_{name}_{timestamp}.{extension}"),
            None => format!("{prefix}_{timestamp}.{extension}"),
        };
        if !dir.join(&id).exists() && !meta_path(dir, &id).exists() {
            return Ok(id);
        }
        at += chrono::Duration::seconds(1);
    }
}

async fn collect_backup_items(state: &AppState) -> Result<Vec<BackupItem>, ApiError> {
    let dir = backups_dir(state);
    let mut entries = match tokio::fs::read_dir(&dir).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(internal_error(format!(
                "Failed to list backup directory {}: {error}",
                dir.display()
            )));
        }
    };
    let mut collected: Vec<(i64, BackupItem)> = Vec::new();
    while let Some(entry) = entries
        .next_entry()
        .await
        .map_err(|error| internal_error(format!("Failed to list backup directory: {error}")))?
    {
        let file_name = entry.file_name().to_string_lossy().to_string();
        if file_name.starts_with('.') || file_name.ends_with(".meta.json") {
            continue;
        }
        let metadata = match entry.metadata().await {
            Ok(metadata) if metadata.is_file() => metadata,
            _ => continue,
        };
        let Some(scope) = classify_backup_file(&file_name).map(ToOwned::to_owned) else {
            continue;
        };
        let meta = read_meta(&dir, &file_name).await;
        let parsed_chat = if scope == "chat" {
            parse_chat_backup_name(&file_name)
        } else {
            None
        };
        let created_at = meta
            .as_ref()
            .map(|meta| meta.created_at.trim())
            .filter(|value| !value.is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| parsed_chat.as_ref().map(|chat| chat.created_at.clone()))
            .unwrap_or_else(|| file_modified_rfc3339(&metadata));
        let sort_key = DateTime::parse_from_rfc3339(&created_at)
            .map(|date| date.timestamp_millis())
            .unwrap_or_else(|_| parsed_chat.as_ref().map(|chat| chat.sort_key).unwrap_or(0));
        let character = meta
            .as_ref()
            .and_then(|meta| meta.character.clone())
            .or_else(|| parsed_chat.as_ref().map(|chat| chat.character_hint.clone()));
        let chat_file = meta.as_ref().and_then(|meta| meta.chat_file.clone());
        let target = meta
            .as_ref()
            .map(|meta| meta.target.clone())
            .filter(|target| !target.trim().is_empty())
            .unwrap_or_else(|| match scope.as_str() {
                "chat" => match (character.as_deref(), chat_file.as_deref()) {
                    (Some(character), Some(chat)) => format!("{character}/{chat}"),
                    (Some(character), None) => character.to_string(),
                    _ => file_name.clone(),
                },
                "character" => character.clone().unwrap_or_else(|| file_name.clone()),
                "settings" => "settings.json".to_string(),
                _ => file_name.clone(),
            });
        let reason = meta
            .as_ref()
            .and_then(|meta| meta.reason.clone())
            .filter(|reason| !reason.trim().is_empty());
        collected.push((
            sort_key,
            BackupItem {
                id: file_name,
                scope,
                target,
                character,
                chat_file,
                created_at,
                size_bytes: metadata.len(),
                reason,
            },
        ));
    }
    collected.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| right.1.id.cmp(&left.1.id)));
    Ok(collected.into_iter().map(|(_, item)| item).collect())
}

/// `GET /api/v1/backups?scope=all|chat|character|settings`
pub async fn list(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<BackupsListQuery>,
) -> Result<Json<BackupsListResponse>, ApiError> {
    log_api("list_backups");
    let state = app_state(&server).await?;
    let scope_filter = match query.scope.as_deref().map(str::trim).filter(|scope| !scope.is_empty()) {
        None | Some("all") => None,
        Some(scope @ ("chat" | "character" | "settings")) => Some(scope.to_string()),
        Some(other) => {
            return Err(ApiError::bad_request(format!(
                "Invalid backup scope `{other}`; expected all, chat, character or settings"
            )));
        }
    };
    let mut backups = collect_backup_items(&state).await?;
    if let Some(scope) = scope_filter {
        backups.retain(|item| item.scope == scope);
    }
    Ok(Json(BackupsListResponse { backups }))
}

/// `GET /api/v1/backups/preview?backup_id=…`
pub async fn preview(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<BackupPreviewQuery>,
) -> Result<Json<BackupPreviewResponse>, ApiError> {
    log_api("preview_backup");
    let state = app_state(&server).await?;
    let raw_id = non_empty(query.backup_id.as_deref())
        .ok_or_else(|| ApiError::bad_request("backup_id is required"))?;
    let requested_id = validate_backup_id(&raw_id)?;
    let dir = backups_dir(&state);
    let (physical_id, path) = resolve_backup_path(&dir, &requested_id).await?;
    if !is_chat_backup_file(&physical_id) {
        return Ok(Json(BackupPreviewResponse {
            backup_id: requested_id,
            message_count: 0,
            messages: Vec::new(),
            snippet: String::new(),
        }));
    }
    let bytes = read_chat_backup_bytes(&state, &physical_id, &path).await?;
    let chat = parse_chat_backup_bytes(&bytes, &physical_id)?;
    let message_count = chat.messages.len();
    let start = message_count.saturating_sub(5);
    let messages: Vec<BackupPreviewMessage> = chat.messages[start..]
        .iter()
        .map(|message| BackupPreviewMessage {
            name: message.name.clone(),
            is_user: message.is_user,
            mes: message.mes.clone(),
            send_date: (!message.send_date.trim().is_empty()).then(|| message.send_date.clone()),
        })
        .collect();
    let snippet = messages
        .iter()
        .rev()
        .map(|message| message.mes.trim())
        .find(|text| !text.is_empty())
        .map(|text| text.chars().take(120).collect())
        .unwrap_or_default();
    Ok(Json(BackupPreviewResponse {
        backup_id: requested_id,
        message_count,
        messages,
        snippet,
    }))
}

/// `POST /api/v1/backups/create`
pub async fn create(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    payload: Result<Json<BackupCreateRequest>, JsonRejection>,
) -> Result<Json<BackupItem>, ApiError> {
    log_api("create_backup");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let scope = request.scope.trim().to_ascii_lowercase();
    let reason = non_empty(request.reason.as_deref());
    let requested_target = non_empty(request.target.as_deref());

    let item = match scope.as_str() {
        "chat" => {
            let mut character = non_empty(request.character.as_deref());
            let mut chat_file = non_empty(request.chat_file.as_deref());
            if let Some(target) = requested_target.as_deref() {
                if let Some((target_character, target_chat)) = target.split_once('/') {
                    if character.is_none() {
                        character = non_empty(Some(target_character));
                    }
                    if chat_file.is_none() {
                        chat_file = non_empty(Some(target_chat));
                    }
                } else if chat_file.is_none() && character.is_some() {
                    chat_file = non_empty(Some(target));
                } else if character.is_none() && !target.ends_with(".jsonl") {
                    character = non_empty(Some(target));
                }
            }
            let character = character
                .ok_or_else(|| ApiError::bad_request("chat backup requires `character`"))?;
            let raw_chat = chat_file.ok_or_else(|| {
                ApiError::bad_request("chat backup requires `chat_file` or a `character/chat` target")
            })?;
            let chat_file = normalize_file_name(&raw_chat)?;
            let target = requested_target
                .unwrap_or_else(|| format!("{character}/{chat_file}"));
            match backup_chat_now(&state, &character, &chat_file, target, reason).await? {
                Some(item) => item,
                None => {
                    return Err(ApiError::not_found(format!(
                        "Chat not found: {character}/{chat_file}"
                    )));
                }
            }
        }
        "character" => {
            let identifier = non_empty(request.character.as_deref())
                .or_else(|| requested_target.clone())
                .ok_or_else(|| {
                    ApiError::bad_request("character backup requires `target` or `character`")
                })?;
            let target = requested_target.unwrap_or_else(|| identifier.clone());
            match backup_character_now(&state, &identifier, target, reason).await? {
                Some(item) => item,
                None => {
                    return Err(ApiError::not_found(format!(
                        "Character not found: {identifier}"
                    )));
                }
            }
        }
        "settings" => {
            let target = requested_target.unwrap_or_else(|| "settings.json".to_string());
            match backup_settings_now(&state, target, reason).await? {
                Some(item) => item,
                None => return Err(ApiError::not_found("Settings file not found")),
            }
        }
        other => {
            return Err(ApiError::bad_request(format!(
                "Unsupported backup scope `{other}`; expected chat, character or settings"
            )));
        }
    };
    sync_events::publish_resource_changed(&state, &headers, "backup", "created", Some(&item.id));
    Ok(Json(item))
}

/// `POST /api/v1/backups/restore`
pub async fn restore(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    payload: Result<Json<BackupRestoreRequest>, JsonRejection>,
) -> Result<Json<BackupRestoreResponse>, ApiError> {
    log_api("restore_backup");
    let Json(request) = payload.map_err(body_error)?;
    let requested_id = validate_backup_id(&request.backup_id)?;
    let state = app_state(&server).await?;
    let dir = backups_dir(&state);
    let (physical_id, path) = resolve_backup_path(&dir, &requested_id).await?;
    let meta = read_meta(&dir, &physical_id).await;
    let scope = meta
        .as_ref()
        .map(|meta| meta.scope.trim().to_ascii_lowercase())
        .filter(|scope| matches!(scope.as_str(), "chat" | "character" | "settings"))
        .or_else(|| classify_backup_file(&physical_id).map(ToOwned::to_owned))
        .ok_or_else(|| ApiError::bad_request(format!("Cannot determine backup scope for {physical_id}")))?;
    let safety_enabled = request.safety_backup.unwrap_or(true);
    let mut safety_backup_id = None;
    let target_string;

    match scope.as_str() {
        "chat" => {
            let parsed_name = parse_chat_backup_name(&physical_id);
            let character = meta
                .as_ref()
                .and_then(|meta| meta.character.clone())
                .or_else(|| parsed_name.as_ref().map(|parsed| parsed.character_hint.clone()))
                .ok_or_else(|| ApiError::bad_request("Chat backup is missing its character metadata"))?;
            let chat_file_raw = meta
                .as_ref()
                .and_then(|meta| meta.chat_file.clone())
                .ok_or_else(|| {
                    ApiError::bad_request(
                        "Chat backup has no recorded chat_file; create it via /api/v1/backups/create",
                    )
                })?;
            let chat_file = normalize_file_name(&chat_file_raw)?;
            target_string = meta
                .as_ref()
                .map(|meta| meta.target.clone())
                .filter(|target| !target.trim().is_empty())
                .unwrap_or_else(|| format!("{character}/{chat_file}"));

            let bytes = read_chat_backup_bytes(&state, &physical_id, &path).await?;
            let mut chat = parse_chat_backup_bytes(&bytes, &chat_file)?;
            state
                .services
                .character_service
                .get_character(&character)
                .await
                .map_err(|error| {
                    ApiError::from(error).with_context(&format!(
                        "Failed to load character {character}"
                    ))
                })?;
            if let Ok(existing) = state
                .services
                .chat_service
                .get_character_chat_metadata(&character, &chat_file)
                .await
                && let Some(integrity) = existing.get("integrity").and_then(Value::as_str)
            {
                chat.chat_metadata.integrity = Some(integrity.to_string());
            }
            chat.character_name = character.clone();
            chat.file_name = Some(chat_file.clone());

            if safety_enabled
                && let Some(item) = backup_chat_now(
                    &state,
                    &character,
                    &chat_file,
                    format!("{character}/{chat_file}"),
                    Some("safety-before-restore".to_string()),
                )
                .await?
            {
                safety_backup_id = Some(item.id);
            }

            commit_chat(&state, &character, &chat_file, &chat, CurrentCommitReason::Mutation)
                .await?;
            sync_events::publish_resource_changed(
                &state,
                &headers,
                "chat",
                "restored",
                Some(&target_string),
            );
        }
        "character" => {
            let character_name = meta
                .as_ref()
                .and_then(|meta| meta.character.clone())
                .or_else(|| meta.as_ref().map(|meta| meta.target.clone()))
                .ok_or_else(|| ApiError::bad_request("Character backup is missing its target"))?;
            target_string = meta
                .as_ref()
                .map(|meta| meta.target.clone())
                .filter(|target| !target.trim().is_empty())
                .unwrap_or_else(|| character_name.clone());
            let card = match state
                .services
                .character_service
                .get_character(&character_name)
                .await
            {
                Ok(card) => card,
                Err(ApplicationError::NotFound(_)) => {
                    return Err(ApiError::not_found(format!(
                        "Character not found: {character_name}"
                    )));
                }
                Err(error) => {
                    return Err(ApiError::from(error).with_context("Failed to load character"));
                }
            };
            if safety_enabled
                && let Some(item) = backup_character_now(
                    &state,
                    &card.name,
                    card.name.clone(),
                    Some("safety-before-restore".to_string()),
                )
                .await?
            {
                safety_backup_id = Some(item.id);
            }
            let bytes = tokio::fs::read(&path).await.map_err(|error| {
                ApiError::not_found(format!(
                    "Failed to read backup file {}: {error}",
                    path.display()
                ))
            })?;
            let destination = characters_dir(&state).join(&card.avatar);
            atomic_write_file(&destination, &bytes, "character card").await?;
            state
                .services
                .character_service
                .clear_cache()
                .await
                .map_err(|error| {
                    ApiError::from(error).with_context("Failed to refresh character cache after restore")
                })?;
            sync_events::publish_resource_changed(
                &state,
                &headers,
                "character",
                "restored",
                Some(&target_string),
            );
        }
        "settings" => {
            target_string = meta
                .as_ref()
                .map(|meta| meta.target.clone())
                .filter(|target| !target.trim().is_empty())
                .unwrap_or_else(|| "settings.json".to_string());
            let file_name = validate_settings_target(&target_string)?;
            if safety_enabled
                && let Some(item) = backup_settings_now(
                    &state,
                    file_name.clone(),
                    Some("safety-before-restore".to_string()),
                )
                .await?
            {
                safety_backup_id = Some(item.id);
            }
            let bytes = tokio::fs::read(&path).await.map_err(|error| {
                ApiError::not_found(format!(
                    "Failed to read backup file {}: {error}",
                    path.display()
                ))
            })?;
            let destination = default_user_dir(&state).join(&file_name);
            atomic_write_file(&destination, &bytes, "settings file").await?;
            state.services.settings_service.clear_cache().await;
            sync_events::publish_resource_changed(
                &state,
                &headers,
                "settings",
                "restored",
                Some(&target_string),
            );
        }
        _ => unreachable!("scope was validated above"),
    }
    if let Some(safety_id) = safety_backup_id.as_deref() {
        sync_events::publish_resource_changed(
            &state,
            &headers,
            "backup",
            "created",
            Some(safety_id),
        );
    }

    Ok(Json(BackupRestoreResponse {
        restored: true,
        backup_id: requested_id,
        safety_backup_id,
        target: target_string,
    }))
}

/// `DELETE /api/v1/backups/{backup_id}`
pub async fn delete(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    AxumPath(backup_id): AxumPath<String>,
) -> Result<Json<BackupDeleteResponse>, ApiError> {
    log_api("delete_backup");
    let requested_id = validate_backup_id(&backup_id)?;
    let state = app_state(&server).await?;
    let dir = backups_dir(&state);
    let (physical_id, path) = resolve_backup_path(&dir, &requested_id).await?;
    if is_chat_backup_file(&physical_id) {
        let logical = logical_chat_name(&physical_id);
        match state.services.chat_service.delete_chat_backup(&logical).await {
            Ok(()) => {}
            Err(ApplicationError::NotFound(_)) => {
                match tokio::fs::remove_file(&path).await {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        return Err(ApiError::not_found(format!(
                            "Backup not found: {backup_id}"
                        )));
                    }
                    Err(error) => {
                        return Err(internal_error(format!(
                            "Failed to delete backup {physical_id}: {error}"
                        )));
                    }
                }
            }
            Err(error) => {
                return Err(ApiError::from(error).with_context("Failed to delete chat backup"));
            }
        }
    } else {
        match tokio::fs::remove_file(&path).await {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(ApiError::not_found(format!("Backup not found: {backup_id}")));
            }
            Err(error) => {
                return Err(internal_error(format!(
                    "Failed to delete backup {physical_id}: {error}"
                )));
            }
        }
    }
    let _ = tokio::fs::remove_file(meta_path(&dir, &physical_id)).await;
    sync_events::publish_resource_changed(&state, &headers, "backup", "deleted", Some(&requested_id));
    Ok(Json(BackupDeleteResponse {
        deleted: true,
        backup_id,
    }))
}

async fn resolve_backup_path(
    dir: &Path,
    id: &str,
) -> Result<(String, PathBuf), ApiError> {
    let direct = dir.join(id);
    if tokio::fs::metadata(&direct)
        .await
        .map(|metadata| metadata.is_file())
        .unwrap_or(false)
    {
        return Ok((id.to_string(), direct));
    }
    if !id.ends_with(".zst") {
        let compressed_id = format!("{id}.zst");
        let compressed_path = dir.join(&compressed_id);
        if tokio::fs::metadata(&compressed_path)
            .await
            .map(|metadata| metadata.is_file())
            .unwrap_or(false)
        {
            return Ok((compressed_id, compressed_path));
        }
    }
    Err(ApiError::not_found(format!("Backup not found: {id}")))
}

async fn backup_chat_now(
    state: &AppState,
    character: &str,
    chat_file: &str,
    target: String,
    reason: Option<String>,
) -> Result<Option<BackupItem>, ApiError> {
    let dir = backups_dir(state);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|error| internal_error(format!("Failed to create backup directory: {error}")))?;
    let before = list_physical_names(&dir).await?;
    match state.services.chat_service.backup_chat(character, chat_file).await {
        Ok(()) => {}
        Err(ApplicationError::NotFound(_)) => return Ok(None),
        Err(error) => {
            return Err(ApiError::from(error).with_context(&format!(
                "Failed to back up chat {character}/{chat_file}"
            )));
        }
    }
    let after = list_physical_names(&dir).await?;
    let Some(id) = after
        .into_iter()
        .filter(|name| !before.contains(name))
        .max()
    else {
        return Err(internal_error(
            "Chat backup completed without creating a backup file",
        ));
    };
    let created_at = parse_chat_backup_name(&id)
        .map(|parsed| parsed.created_at)
        .unwrap_or_else(|| Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true));
    let size_bytes = tokio::fs::metadata(dir.join(&id))
        .await
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    let meta = BackupMeta {
        id: id.clone(),
        scope: "chat".to_string(),
        target: target.clone(),
        character: Some(character.to_string()),
        chat_file: Some(chat_file.to_string()),
        reason: reason.clone(),
        created_at: created_at.clone(),
    };
    write_meta(&dir, &meta).await?;
    Ok(Some(BackupItem {
        id,
        scope: "chat".to_string(),
        target,
        character: Some(character.to_string()),
        chat_file: Some(chat_file.to_string()),
        created_at,
        size_bytes,
        reason,
    }))
}

async fn backup_character_now(
    state: &AppState,
    identifier: &str,
    target: String,
    reason: Option<String>,
) -> Result<Option<BackupItem>, ApiError> {
    let character = match state.services.character_service.get_character(identifier).await {
        Ok(character) => character,
        Err(ApplicationError::NotFound(_)) => return Ok(None),
        Err(error) => {
            return Err(ApiError::from(error)
                .with_context(&format!("Failed to load character {identifier}")));
        }
    };
    let source = characters_dir(state).join(&character.avatar);
    if !source.is_file() {
        return Ok(None);
    }
    let dir = backups_dir(state);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|error| internal_error(format!("Failed to create backup directory: {error}")))?;
    let sanitized = sanitize_backup_component(&character.name);
    let id = next_generic_backup_id(&dir, "character", Some(&sanitized), "png").await?;
    let destination = dir.join(&id);
    tokio::fs::copy(&source, &destination)
        .await
        .map_err(|error| internal_error(format!("Failed to back up character card: {error}")))?;
    let created_at = Local::now().to_rfc3339_opts(SecondsFormat::Secs, false);
    let size_bytes = tokio::fs::metadata(&destination)
        .await
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    let meta = BackupMeta {
        id: id.clone(),
        scope: "character".to_string(),
        target: target.clone(),
        character: Some(character.name.clone()),
        chat_file: None,
        reason: reason.clone(),
        created_at: created_at.clone(),
    };
    write_meta(&dir, &meta).await?;
    Ok(Some(BackupItem {
        id,
        scope: "character".to_string(),
        target,
        character: Some(character.name),
        chat_file: None,
        created_at,
        size_bytes,
        reason,
    }))
}

async fn backup_settings_now(
    state: &AppState,
    target: String,
    reason: Option<String>,
) -> Result<Option<BackupItem>, ApiError> {
    let source = settings_path(state);
    if !source.is_file() {
        return Ok(None);
    }
    let dir = backups_dir(state);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|error| internal_error(format!("Failed to create backup directory: {error}")))?;
    let id = next_generic_backup_id(&dir, "settings", None, "json").await?;
    let destination = dir.join(&id);
    tokio::fs::copy(&source, &destination)
        .await
        .map_err(|error| internal_error(format!("Failed to back up settings: {error}")))?;
    let created_at = Local::now().to_rfc3339_opts(SecondsFormat::Secs, false);
    let size_bytes = tokio::fs::metadata(&destination)
        .await
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    let meta = BackupMeta {
        id: id.clone(),
        scope: "settings".to_string(),
        target: target.clone(),
        character: None,
        chat_file: None,
        reason: reason.clone(),
        created_at: created_at.clone(),
    };
    write_meta(&dir, &meta).await?;
    Ok(Some(BackupItem {
        id,
        scope: "settings".to_string(),
        target,
        character: None,
        chat_file: None,
        created_at,
        size_bytes,
        reason,
    }))
}

async fn read_chat_backup_bytes(
    state: &AppState,
    physical_id: &str,
    path: &Path,
) -> Result<Vec<u8>, ApiError> {
    if physical_id.ends_with(".zst") {
        let logical = logical_chat_name(physical_id);
        let materialized = state
            .services
            .chat_service
            .materialize_chat_backup(&logical)
            .await
            .map_err(|error| {
                ApiError::from(error).with_context("Failed to decode compressed chat backup")
            })?;
        let read_result = tokio::fs::read(&materialized).await;
        let _ = state
            .services
            .chat_service
            .discard_chat_backup_materialization(&materialized)
            .await;
        read_result.map_err(|error| {
            internal_error(format!("Failed to read decoded chat backup: {error}"))
        })
    } else {
        tokio::fs::read(path).await.map_err(|error| {
            ApiError::not_found(format!(
                "Failed to read backup file {}: {error}",
                path.display()
            ))
        })
    }
}

fn parse_chat_backup_bytes(bytes: &[u8], file_name: &str) -> Result<Chat, ApiError> {
    let text = std::str::from_utf8(bytes)
        .map_err(|error| ApiError::bad_request(format!("Chat backup is not valid UTF-8: {error}")))?;
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let Some(header_line) = lines.next() else {
        return Err(ApiError::bad_request(format!(
            "Chat backup {file_name} is empty"
        )));
    };
    let header: Value = serde_json::from_str(header_line)
        .map_err(|error| ApiError::bad_request(format!("Chat backup header is invalid JSON: {error}")))?;
    if !header.is_object() {
        return Err(ApiError::bad_request(
            "Chat backup header must be a JSON object",
        ));
    }
    let mut chat: Chat = serde_json::from_value(header)
        .map_err(|error| ApiError::bad_request(format!("Chat backup header is invalid: {error}")))?;
    chat.messages.clear();
    for (index, line) in lines.enumerate() {
        let message: ChatMessage = serde_json::from_str(line).map_err(|error| {
            ApiError::bad_request(format!(
                "Chat backup message at line {} is invalid: {error}",
                index + 2
            ))
        })?;
        chat.messages.push(message);
    }
    Ok(chat)
}

fn validate_settings_target(target: &str) -> Result<String, ApiError> {
    let trimmed = target.trim();
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return Err(ApiError::bad_request("Invalid settings backup target"));
    }
    if trimmed.is_empty() || trimmed == "settings" {
        return Ok("settings.json".to_string());
    }
    if trimmed.starts_with("settings") && trimmed.ends_with(".json") {
        return Ok(trimmed.to_string());
    }
    Err(ApiError::bad_request(format!(
        "Unsupported settings backup target: {target}"
    )))
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode};
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;
    use crate::server::api::routes;
    use crate::server::api::slash::tests::test_state;

    async fn request(
        router: &Router,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut builder = Request::builder().method(method).uri(uri);
        let body = match body {
            Some(value) => {
                builder = builder.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        let response = router
            .clone()
            .oneshot(builder.body(body).expect("request"))
            .await
            .expect("response");
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
        let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, json)
    }

    async fn seed_character_and_chat(router: &Router, character: &str, chat_file: &str) {
        let (status, created) = request(
            router,
            Method::POST,
            "/api/v1/characters",
            Some(json!({ "name": character })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{created}");
        let (status, saved) = request(
            router,
            Method::PUT,
            &format!("/api/v1/chats/{character}/{chat_file}"),
            Some(json!({
                "user_name": "Tester",
                "messages": [
                    { "name": "Tester", "is_user": true, "mes": "原始消息" },
                    { "name": character, "is_user": false, "mes": "原始回复" }
                ]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
    }

    #[tokio::test]
    async fn chat_backup_lifecycle_creates_lists_restores_and_keeps_safety_snapshot() {
        let (server, _state, root) = test_state("backups-lifecycle").await;
        let router = routes().with_state(server);
        seed_character_and_chat(&router, "Alice", "story.jsonl").await;

        let (status, created) = request(
            &router,
            Method::POST,
            "/api/v1/backups/create",
            Some(json!({
                "scope": "chat",
                "character": "Alice",
                "chat_file": "story.jsonl",
                "reason": "before rollback"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{created}");
        assert_eq!(created["scope"], json!("chat"));
        assert_eq!(created["character"], json!("Alice"));
        assert_eq!(created["chat_file"], json!("story.jsonl"));
        assert_eq!(created["reason"], json!("before rollback"));
        let backup_id = created["id"].as_str().expect("backup id").to_string();

        let (status, listed) = request(&router, Method::GET, "/api/v1/backups?scope=chat", None).await;
        assert_eq!(status, StatusCode::OK, "{listed}");
        let backups = listed["backups"].as_array().expect("backups array");
        assert!(backups.iter().any(|item| item["id"] == json!(backup_id)));
        let (status, filtered) = request(
            &router,
            Method::GET,
            "/api/v1/backups?scope=settings",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{filtered}");
        assert!(
            filtered["backups"]
                .as_array()
                .expect("filtered backups")
                .iter()
                .all(|item| item["scope"] == json!("settings"))
        );

        // Mutate the live chat after the backup.
        let (status, saved) = request(
            &router,
            Method::PUT,
            "/api/v1/chats/Alice/story.jsonl",
            Some(json!({
                "user_name": "Tester",
                "messages": [
                    { "name": "Tester", "is_user": true, "mes": "被修改的消息" }
                ]
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");

        let (status, restored) = request(
            &router,
            Method::POST,
            "/api/v1/backups/restore",
            Some(json!({ "backup_id": backup_id })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{restored}");
        assert_eq!(restored["restored"], json!(true));
        assert_eq!(restored["backup_id"], json!(backup_id));
        assert_eq!(restored["target"], json!("Alice/story.jsonl"));
        let safety_id = restored["safety_backup_id"]
            .as_str()
            .expect("safety backup id")
            .to_string();
        assert_ne!(safety_id, backup_id);

        let (status, chat) = request(&router, Method::GET, "/api/v1/chats/Alice/story.jsonl", None).await;
        assert_eq!(status, StatusCode::OK, "{chat}");
        let messages = chat["messages"].as_array().expect("restored messages");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0]["mes"], json!("原始消息"));
        assert_eq!(messages[1]["mes"], json!("原始回复"));

        let (status, listed) = request(&router, Method::GET, "/api/v1/backups", None).await;
        assert_eq!(status, StatusCode::OK, "{listed}");
        let safety = listed["backups"]
            .as_array()
            .expect("backups")
            .iter()
            .find(|item| item["id"] == json!(safety_id))
            .expect("safety backup listed")
            .clone();
        assert_eq!(safety["reason"], json!("safety-before-restore"));

        // Deleting the safety backup removes it from the list.
        let (status, deleted) = request(
            &router,
            Method::DELETE,
            &format!("/api/v1/backups/{safety_id}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{deleted}");
        assert_eq!(deleted["deleted"], json!(true));
        assert_eq!(deleted["backup_id"], json!(safety_id));
        let (_, listed) = request(&router, Method::GET, "/api/v1/backups", None).await;
        assert!(
            !listed["backups"]
                .as_array()
                .expect("backups")
                .iter()
                .any(|item| item["id"] == json!(safety_id))
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn backup_delete_and_restore_reject_path_traversal() {
        let (server, _state, root) = test_state("backups-traversal").await;
        let router = routes().with_state(server);

        for bad in [
            "..%2Fsettings.json",
            "chat_evil_20260101-000000.jsonl%2F..%2F..%2Fsettings.json",
            "..%5Csettings.json",
        ] {
            let (status, response) = request(
                &router,
                Method::DELETE,
                &format!("/api/v1/backups/{bad}"),
                None,
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {response}");
        }
        let (status, response) = request(
            &router,
            Method::POST,
            "/api/v1/backups/restore",
            Some(json!({ "backup_id": "../settings.json" })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");

        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn restore_without_live_chat_skips_safety_backup_and_recreates_chat() {
        let (server, _state, root) = test_state("backups-deleted-chat").await;
        let router = routes().with_state(server);
        seed_character_and_chat(&router, "Bob", "save.jsonl").await;

        let (status, created) = request(
            &router,
            Method::POST,
            "/api/v1/backups/create",
            Some(json!({ "scope": "chat", "character": "Bob", "chat_file": "save.jsonl" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{created}");
        let backup_id = created["id"].as_str().expect("backup id").to_string();

        let (status, deleted) = request(
            &router,
            Method::DELETE,
            "/api/v1/chats/Bob/save.jsonl",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{deleted}");

        let (status, restored) = request(
            &router,
            Method::POST,
            "/api/v1/backups/restore",
            Some(json!({ "backup_id": backup_id })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{restored}");
        assert_eq!(restored["restored"], json!(true));
        assert!(restored.get("safety_backup_id").is_none(), "{restored}");

        let (status, chat) = request(&router, Method::GET, "/api/v1/chats/Bob/save.jsonl", None).await;
        assert_eq!(status, StatusCode::OK, "{chat}");
        assert_eq!(chat["messages"].as_array().expect("messages").len(), 2);

        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn settings_backup_round_trips() {
        let (server, _state, root) = test_state("backups-settings").await;
        let router = routes().with_state(server);
        let settings_file = root.join("data/default-user/settings.json");
        std::fs::create_dir_all(settings_file.parent().expect("settings parent"))
            .expect("create settings dir");
        std::fs::write(&settings_file, br#"{"name1":"Original"}"#).expect("write settings");

        let (status, created) = request(
            &router,
            Method::POST,
            "/api/v1/backups/create",
            Some(json!({ "scope": "settings", "reason": "test" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{created}");
        assert_eq!(created["scope"], json!("settings"));
        let backup_id = created["id"].as_str().expect("backup id").to_string();

        std::fs::write(&settings_file, br#"{"name1":"Changed"}"#).expect("mutate settings");
        let (status, restored) = request(
            &router,
            Method::POST,
            "/api/v1/backups/restore",
            Some(json!({ "backup_id": backup_id })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{restored}");
        assert_eq!(restored["target"], json!("settings.json"));
        let restored_bytes = std::fs::read(&settings_file).expect("read restored settings");
        assert_eq!(restored_bytes, br#"{"name1":"Original"}"#);
        let leftovers: Vec<String> = std::fs::read_dir(settings_file.parent().expect("settings parent"))
            .expect("read settings dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "atomic restore left temp files: {leftovers:?}");

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn settings_target_only_accepts_settings_json_names() {
        assert_eq!(validate_settings_target("settings.json").expect("settings"), "settings.json");
        assert_eq!(validate_settings_target(" settings-prod.json ").expect("settings-prod"), "settings-prod.json");
        assert_eq!(validate_settings_target("settings").expect("bare settings"), "settings.json");
        for invalid in ["other.json", "my-settings.json", "settings/other.json", "../settings.json", "settings.txt"] {
            assert!(validate_settings_target(invalid).is_err(), "{invalid} must be rejected");
        }
    }

    #[tokio::test]
    async fn character_restore_is_atomic_and_clears_the_character_cache() {
        let (server, _state, root) = test_state("backups-character-restore").await;
        let router = routes().with_state(server);
        let (status, created) = request(
            &router,
            Method::POST,
            "/api/v1/characters",
            Some(json!({ "name": "Carol", "description": "Original card" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{created}");

        let (status, backup) = request(
            &router,
            Method::POST,
            "/api/v1/backups/create",
            Some(json!({ "scope": "character", "character": "Carol" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{backup}");
        let backup_id = backup["id"].as_str().expect("backup id").to_string();

        let (status, updated) = request(
            &router,
            Method::PUT,
            "/api/v1/characters/Carol",
            Some(json!({ "description": "Changed card" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{updated}");

        let (status, restored) = request(
            &router,
            Method::POST,
            "/api/v1/backups/restore",
            Some(json!({ "backup_id": backup_id })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{restored}");
        assert_eq!(restored["restored"], json!(true));

        let (status, character) = request(&router, Method::GET, "/api/v1/characters/Carol", None).await;
        assert_eq!(status, StatusCode::OK, "{character}");
        assert_eq!(character["description"], json!("Original card"), "restored card must be visible immediately");

        let leftovers: Vec<String> = std::fs::read_dir(root.join("data/default-user/characters"))
            .expect("read characters dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "atomic restore left temp files: {leftovers:?}");

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn backup_ids_reject_traversal_and_unknown_prefixes() {
        assert!(validate_backup_id("../settings.json").is_err());
        assert!(validate_backup_id("chat_a/20260101-000000.jsonl").is_err());
        assert!(validate_backup_id("random_file.json").is_err());
        assert!(validate_backup_id("chat_alice_20260101-000000.jsonl").is_ok());
        assert!(validate_backup_id("settings_20260101-000000.json").is_ok());
        assert!(validate_backup_id("character_alice_20260101-000000.png").is_ok());
    }
}
