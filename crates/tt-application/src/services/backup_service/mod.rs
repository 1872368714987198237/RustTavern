//! Cold snapshot & rollback application service (`/api/v1/backups`).
//!
//! All filesystem IO lives behind [`BackupStore`]; this service owns naming,
//! metadata sidecars, chat restore commits and safety snapshots.

pub mod naming;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use chrono::{DateTime, Local, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_domain::errors::DomainError;
use tt_domain::models::chat::{normalize_chat_file_name, Chat};
use tt_ports::backup_store::{
    validate_backup_id as validate_backup_id_raw, BackupMetaRecord, BackupStore,
};

use self::naming::{
    classify_backup_file, is_chat_backup_file, logical_chat_name, non_empty,
    parse_chat_backup_bytes, parse_chat_backup_name, sanitize_backup_component,
    validate_settings_target,
};
use crate::dto::chat_history_dto::{ChatHistoryLocator, CurrentCommitReason};
use crate::errors::ApplicationError;
use crate::services::character_service::CharacterService;
use crate::services::chat_payload_commit_service::ChatPayloadCommitService;
use crate::services::chat_service::ChatService;
use crate::services::settings_service::SettingsService;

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

/// Restore result plus the resource kind that was overwritten (for sync events).
pub struct BackupRestoreOutcome {
    pub resource: &'static str,
    pub response: BackupRestoreResponse,
}

pub struct BackupService {
    store: Arc<dyn BackupStore>,
    chat_service: Arc<ChatService>,
    character_service: Arc<CharacterService>,
    settings_service: Arc<SettingsService>,
    chat_payload_commit_service: Arc<ChatPayloadCommitService>,
    chat_backup_lock: tokio::sync::Mutex<()>,
}

impl BackupService {
    pub fn new(
        store: Arc<dyn BackupStore>,
        chat_service: Arc<ChatService>,
        character_service: Arc<CharacterService>,
        settings_service: Arc<SettingsService>,
        chat_payload_commit_service: Arc<ChatPayloadCommitService>,
    ) -> Self {
        Self {
            store,
            chat_service,
            character_service,
            settings_service,
            chat_payload_commit_service,
            chat_backup_lock: tokio::sync::Mutex::new(()),
        }
    }

    pub async fn list(
        &self,
        query: BackupsListQuery,
    ) -> Result<BackupsListResponse, ApplicationError> {
        let scope_filter =
            match query.scope.as_deref().map(str::trim).filter(|scope| !scope.is_empty()) {
                None | Some("all") => None,
                Some(scope @ ("chat" | "character" | "settings")) => Some(scope.to_string()),
                Some(other) => {
                    return Err(ApplicationError::ValidationError(format!(
                        "Invalid backup scope `{other}`; expected all, chat, character or settings"
                    )));
                }
            };
        let entries = self.store.list_entries().await?;
        let mut collected: Vec<(i64, BackupItem)> = Vec::new();
        for entry in entries {
            let file_name = entry.file_name;
            let Some(scope) = classify_backup_file(&file_name).map(ToOwned::to_owned) else {
                continue;
            };
            let meta = entry.meta;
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
                .unwrap_or(entry.modified_rfc3339);
            let sort_key = DateTime::parse_from_rfc3339(&created_at)
                .map(|date| date.timestamp_millis())
                .unwrap_or_else(|_| {
                    parsed_chat
                        .as_ref()
                        .map(|chat| chat.sort_key)
                        .unwrap_or(0)
                });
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
                    size_bytes: entry.size_bytes,
                    reason,
                },
            ));
        }
        collected
            .sort_by(|left, right| right.0.cmp(&left.0).then_with(|| right.1.id.cmp(&left.1.id)));
        let mut backups: Vec<BackupItem> = collected.into_iter().map(|(_, item)| item).collect();
        if let Some(scope) = scope_filter {
            backups.retain(|item| item.scope == scope);
        }
        Ok(BackupsListResponse { backups })
    }

    pub async fn preview(
        &self,
        query: BackupPreviewQuery,
    ) -> Result<BackupPreviewResponse, ApplicationError> {
        let raw_id = non_empty(query.backup_id.as_deref())
            .ok_or_else(|| ApplicationError::ValidationError("backup_id is required".to_string()))?;
        let requested_id = validate_backup_id_application(&raw_id)?;
        let physical_id = self.resolve_physical_id(&requested_id).await?;
        if !is_chat_backup_file(&physical_id) {
            return Ok(BackupPreviewResponse {
                backup_id: requested_id,
                message_count: 0,
                messages: Vec::new(),
                snippet: String::new(),
            });
        }
        let bytes = self.read_chat_backup_bytes(&physical_id).await?;
        let chat = parse_chat_backup_bytes(&bytes, &physical_id)?;
        let message_count = chat.messages.len();
        let start = message_count.saturating_sub(5);
        let messages: Vec<BackupPreviewMessage> = chat.messages[start..]
            .iter()
            .map(|message| BackupPreviewMessage {
                name: message.name.clone(),
                is_user: message.is_user,
                mes: message.mes.clone(),
                send_date: (!message.send_date.trim().is_empty())
                    .then(|| message.send_date.clone()),
            })
            .collect();
        let snippet = messages
            .iter()
            .rev()
            .map(|message| message.mes.trim())
            .find(|text| !text.is_empty())
            .map(|text| text.chars().take(120).collect())
            .unwrap_or_default();
        Ok(BackupPreviewResponse {
            backup_id: requested_id,
            message_count,
            messages,
            snippet,
        })
    }

    pub async fn create(&self, request: BackupCreateRequest) -> Result<BackupItem, ApplicationError> {
        let scope = request.scope.trim().to_ascii_lowercase();
        let reason = non_empty(request.reason.as_deref());
        let requested_target = non_empty(request.target.as_deref());
        match scope.as_str() {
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
                let character = character.ok_or_else(|| {
                    ApplicationError::ValidationError("chat backup requires `character`".to_string())
                })?;
                let raw_chat = chat_file.ok_or_else(|| {
                    ApplicationError::ValidationError(
                        "chat backup requires `chat_file` or a `character/chat` target"
                            .to_string(),
                    )
                })?;
                let chat_file = normalize_chat_file_name_or_error(&raw_chat)?;
                let target =
                    requested_target.unwrap_or_else(|| format!("{character}/{chat_file}"));
                self.backup_chat_now(&character, &chat_file, target, reason)
                    .await?
                    .ok_or_else(|| {
                        ApplicationError::NotFound(format!(
                            "Chat not found: {character}/{chat_file}"
                        ))
                    })
            }
            "character" => {
                let identifier = non_empty(request.character.as_deref())
                    .or_else(|| requested_target.clone())
                    .ok_or_else(|| {
                        ApplicationError::ValidationError(
                            "character backup requires `target` or `character`".to_string(),
                        )
                    })?;
                let target = requested_target.unwrap_or_else(|| identifier.clone());
                self.backup_character_now(&identifier, target, reason)
                    .await?
                    .ok_or_else(|| {
                        ApplicationError::NotFound(format!("Character not found: {identifier}"))
                    })
            }
            "settings" => {
                let target = requested_target.unwrap_or_else(|| "settings.json".to_string());
                self.backup_settings_now(target, reason)
                    .await?
                    .ok_or_else(|| {
                        ApplicationError::NotFound("Settings file not found".to_string())
                    })
            }
            other => Err(ApplicationError::ValidationError(format!(
                "Unsupported backup scope `{other}`; expected chat, character or settings"
            ))),
        }
    }

    pub async fn restore(
        &self,
        request: BackupRestoreRequest,
    ) -> Result<BackupRestoreOutcome, ApplicationError> {
        let requested_id = validate_backup_id_application(&request.backup_id)?;
        let physical_id = self.resolve_physical_id(&requested_id).await?;
        let meta = self.store.read_meta(&physical_id).await;
        let scope = meta
            .as_ref()
            .map(|meta| meta.scope.trim().to_ascii_lowercase())
            .filter(|scope| matches!(scope.as_str(), "chat" | "character" | "settings"))
            .or_else(|| classify_backup_file(&physical_id).map(ToOwned::to_owned))
            .ok_or_else(|| {
                ApplicationError::ValidationError(format!(
                    "Cannot determine backup scope for {physical_id}"
                ))
            })?;
        let safety_enabled = request.safety_backup.unwrap_or(true);
        let mut safety_backup_id = None;
        let target_string;
        let resource: &'static str;

        match scope.as_str() {
            "chat" => {
                resource = "chat";
                let parsed_name = parse_chat_backup_name(&physical_id);
                let character = meta
                    .as_ref()
                    .and_then(|meta| meta.character.clone())
                    .or_else(|| parsed_name.as_ref().map(|parsed| parsed.character_hint.clone()))
                    .ok_or_else(|| {
                        ApplicationError::ValidationError(
                            "Chat backup is missing its character metadata".to_string(),
                        )
                    })?;
                let chat_file_raw = meta
                    .as_ref()
                    .and_then(|meta| meta.chat_file.clone())
                    .ok_or_else(|| {
                        ApplicationError::ValidationError(
                            "Chat backup has no recorded chat_file; create it via /api/v1/backups/create"
                                .to_string(),
                        )
                    })?;
                let chat_file = normalize_chat_file_name_or_error(&chat_file_raw)?;
                target_string = meta
                    .as_ref()
                    .map(|meta| meta.target.clone())
                    .filter(|target| !target.trim().is_empty())
                    .unwrap_or_else(|| format!("{character}/{chat_file}"));

                let bytes = self.read_chat_backup_bytes(&physical_id).await?;
                let mut chat = parse_chat_backup_bytes(&bytes, &chat_file)?;
                self.character_service.get_character(&character).await?;
                if let Ok(existing) = self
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
                    && let Some(item) = self
                        .backup_chat_now(
                            &character,
                            &chat_file,
                            format!("{character}/{chat_file}"),
                            Some("safety-before-restore".to_string()),
                        )
                        .await?
                {
                    safety_backup_id = Some(item.id);
                }

                self.commit_chat(&character, &chat_file, &chat).await?;
            }
            "character" => {
                resource = "character";
                let character_name = meta
                    .as_ref()
                    .and_then(|meta| meta.character.clone())
                    .or_else(|| meta.as_ref().map(|meta| meta.target.clone()))
                    .ok_or_else(|| {
                        ApplicationError::ValidationError(
                            "Character backup is missing its target".to_string(),
                        )
                    })?;
                target_string = meta
                    .as_ref()
                    .map(|meta| meta.target.clone())
                    .filter(|target| !target.trim().is_empty())
                    .unwrap_or_else(|| character_name.clone());
                let card = match self.character_service.get_character(&character_name).await {
                    Ok(card) => card,
                    Err(ApplicationError::NotFound(_)) => {
                        return Err(ApplicationError::NotFound(format!(
                            "Character not found: {character_name}"
                        )));
                    }
                    Err(error) => return Err(error),
                };
                if safety_enabled
                    && let Some(item) = self
                        .backup_character_now(
                            &card.name,
                            card.name.clone(),
                            Some("safety-before-restore".to_string()),
                        )
                        .await?
                {
                    safety_backup_id = Some(item.id);
                }
                let bytes = self.store.read_backup_bytes(&physical_id).await?;
                self.store
                    .write_character_file_atomic(&card.avatar, &bytes)
                    .await?;
                self.character_service.clear_cache().await?;
            }
            "settings" => {
                resource = "settings";
                target_string = meta
                    .as_ref()
                    .map(|meta| meta.target.clone())
                    .filter(|target| !target.trim().is_empty())
                    .unwrap_or_else(|| "settings.json".to_string());
                let file_name = validate_settings_target(&target_string)?;
                if safety_enabled
                    && let Some(item) = self
                        .backup_settings_now(
                            file_name.clone(),
                            Some("safety-before-restore".to_string()),
                        )
                        .await?
                {
                    safety_backup_id = Some(item.id);
                }
                let bytes = self.store.read_backup_bytes(&physical_id).await?;
                self.store
                    .write_settings_target_atomic(&file_name, &bytes)
                    .await?;
                self.settings_service.clear_cache().await;
            }
            _ => unreachable!("scope was validated above"),
        }

        Ok(BackupRestoreOutcome {
            resource,
            response: BackupRestoreResponse {
                restored: true,
                backup_id: requested_id,
                safety_backup_id,
                target: target_string,
            },
        })
    }

    pub async fn delete(&self, backup_id: &str) -> Result<BackupDeleteResponse, ApplicationError> {
        let requested_id = validate_backup_id_application(backup_id)?;
        let physical_id = self.resolve_physical_id(&requested_id).await?;
        if is_chat_backup_file(&physical_id) {
            let logical = logical_chat_name(&physical_id);
            match self.chat_service.delete_chat_backup(&logical).await {
                Ok(()) => {
                    let _ = self.store.delete_backup(&physical_id).await;
                }
                Err(ApplicationError::NotFound(_)) => {
                    if !self.store.delete_backup(&physical_id).await? {
                        return Err(ApplicationError::NotFound(format!(
                            "Backup not found: {backup_id}"
                        )));
                    }
                }
                Err(error) => return Err(error),
            }
        } else if !self.store.delete_backup(&physical_id).await? {
            return Err(ApplicationError::NotFound(format!(
                "Backup not found: {backup_id}"
            )));
        }
        Ok(BackupDeleteResponse {
            deleted: true,
            backup_id: backup_id.to_string(),
        })
    }

    async fn resolve_physical_id(&self, requested_id: &str) -> Result<String, ApplicationError> {
        if self.store.backup_exists(requested_id).await {
            return Ok(requested_id.to_string());
        }
        if !requested_id.ends_with(".zst") {
            let compressed = format!("{requested_id}.zst");
            if self.store.backup_exists(&compressed).await {
                return Ok(compressed);
            }
        }
        Err(ApplicationError::NotFound(format!(
            "Backup not found: {requested_id}"
        )))
    }

    async fn next_generic_backup_id(
        &self,
        prefix: &str,
        sanitized: Option<&str>,
        extension: &str,
    ) -> Result<String, ApplicationError> {
        let mut at = Local::now();
        loop {
            let timestamp = at.format("%Y%m%d-%H%M%S").to_string();
            let id = match sanitized {
                Some(name) => format!("{prefix}_{name}_{timestamp}.{extension}"),
                None => format!("{prefix}_{timestamp}.{extension}"),
            };
            if !self.store.backup_exists(&id).await && !self.store.meta_exists(&id).await {
                return Ok(id);
            }
            at += chrono::Duration::seconds(1);
        }
    }

    async fn backup_chat_now(
        &self,
        character: &str,
        chat_file: &str,
        target: String,
        reason: Option<String>,
    ) -> Result<Option<BackupItem>, ApplicationError> {
        let _guard = self.chat_backup_lock.lock().await;
        self.store.ensure_backups_dir().await?;
        let before = self.store.list_physical_names().await?;
        match self.chat_service.backup_chat(character, chat_file).await {
            Ok(()) => {}
            Err(ApplicationError::NotFound(_)) => return Ok(None),
            Err(error) => return Err(error),
        }
        let after = self.store.list_physical_names().await?;
        let Some(id) = after.into_iter().filter(|name| !before.contains(name)).max() else {
            return Err(ApplicationError::InternalError(
                "Chat backup completed without creating a backup file".to_string(),
            ));
        };
        let created_at = parse_chat_backup_name(&id)
            .map(|parsed| parsed.created_at)
            .unwrap_or_else(|| Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true));
        let size_bytes = self
            .store
            .backup_file_stat(&id)
            .await
            .map(|(size, _)| size)
            .unwrap_or(0);
        let meta = BackupMetaRecord {
            id: id.clone(),
            scope: "chat".to_string(),
            target: target.clone(),
            character: Some(character.to_string()),
            chat_file: Some(chat_file.to_string()),
            reason: reason.clone(),
            created_at: created_at.clone(),
        };
        self.store.write_meta(&meta).await?;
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
        &self,
        identifier: &str,
        target: String,
        reason: Option<String>,
    ) -> Result<Option<BackupItem>, ApplicationError> {
        let character = match self.character_service.get_character(identifier).await {
            Ok(character) => character,
            Err(ApplicationError::NotFound(_)) => return Ok(None),
            Err(error) => return Err(error),
        };
        let bytes = match self.store.read_character_file(&character.avatar).await {
            Ok(bytes) => bytes,
            Err(DomainError::NotFound(_)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        self.store.ensure_backups_dir().await?;
        let sanitized = sanitize_backup_component(&character.name);
        let id = self
            .next_generic_backup_id("character", Some(&sanitized), "png")
            .await?;
        self.store.write_backup_bytes(&id, &bytes).await?;
        let created_at = Local::now().to_rfc3339_opts(SecondsFormat::Secs, false);
        let size_bytes = self
            .store
            .backup_file_stat(&id)
            .await
            .map(|(size, _)| size)
            .unwrap_or(0);
        let meta = BackupMetaRecord {
            id: id.clone(),
            scope: "character".to_string(),
            target: target.clone(),
            character: Some(character.name.clone()),
            chat_file: None,
            reason: reason.clone(),
            created_at: created_at.clone(),
        };
        self.store.write_meta(&meta).await?;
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
        &self,
        target: String,
        reason: Option<String>,
    ) -> Result<Option<BackupItem>, ApplicationError> {
        let bytes = match self.store.read_settings_file().await {
            Ok(bytes) => bytes,
            Err(DomainError::NotFound(_)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        self.store.ensure_backups_dir().await?;
        let id = self.next_generic_backup_id("settings", None, "json").await?;
        self.store.write_backup_bytes(&id, &bytes).await?;
        let created_at = Local::now().to_rfc3339_opts(SecondsFormat::Secs, false);
        let size_bytes = self
            .store
            .backup_file_stat(&id)
            .await
            .map(|(size, _)| size)
            .unwrap_or(0);
        let meta = BackupMetaRecord {
            id: id.clone(),
            scope: "settings".to_string(),
            target: target.clone(),
            character: None,
            chat_file: None,
            reason: reason.clone(),
            created_at: created_at.clone(),
        };
        self.store.write_meta(&meta).await?;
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
        &self,
        physical_id: &str,
    ) -> Result<Vec<u8>, ApplicationError> {
        if physical_id.ends_with(".zst") {
            let logical = logical_chat_name(physical_id);
            let materialized = self.chat_service.materialize_chat_backup(&logical).await?;
            let read_result = self.store.read_materialized_file(&materialized).await;
            let _ = self
                .chat_service
                .discard_chat_backup_materialization(&materialized)
                .await;
            read_result.map_err(Into::into)
        } else {
            self.store
                .read_backup_bytes(physical_id)
                .await
                .map_err(Into::into)
        }
    }

    async fn commit_chat(
        &self,
        character: &str,
        file_name: &str,
        chat: &Chat,
    ) -> Result<(), ApplicationError> {
        let payload = encode_chat_payload(chat)?;
        let locator = ChatHistoryLocator::Character {
            character_id: character.to_string(),
            file_name: file_name.to_string(),
        };
        let session = self
            .chat_payload_commit_service
            .begin(locator, false, None)
            .await?;
        if let Err(error) = self
            .chat_payload_commit_service
            .append(&session.session_id, 0, &payload)
            .await
        {
            let _ = self
                .chat_payload_commit_service
                .abort(&session.session_id)
                .await;
            return Err(error);
        }
        self.chat_payload_commit_service
            .finish(&session.session_id, payload.len() as u64, CurrentCommitReason::Mutation)
            .await?;
        Ok(())
    }
}

fn validate_backup_id_application(raw: &str) -> Result<String, ApplicationError> {
    validate_backup_id_raw(raw)
        .map_err(|message| ApplicationError::ValidationError(message.to_string()))
}

fn normalize_chat_file_name_or_error(file_name: &str) -> Result<String, ApplicationError> {
    if file_name.trim().is_empty() {
        return Err(ApplicationError::ValidationError(
            "Chat file name cannot be empty or invalid".to_string(),
        ));
    }
    normalize_chat_file_name(file_name).ok_or_else(|| {
        ApplicationError::ValidationError("Chat file name cannot be empty or invalid".to_string())
    })
}

fn encode_chat_payload(chat: &Chat) -> Result<Vec<u8>, ApplicationError> {
    let header = serde_json::json!({
        "user_name": &chat.user_name,
        "character_name": &chat.character_name,
        "create_date": &chat.create_date,
        "chat_metadata": &chat.chat_metadata,
    });
    let header = serde_json::to_string(&header).map_err(|error| {
        ApplicationError::InternalError(format!("Failed to serialize chat header: {error}"))
    })?;
    let mut payload = String::with_capacity(header.len() + chat.messages.len() * 128);
    payload.push_str(&header);
    payload.push('\n');
    for message in &chat.messages {
        let line = serde_json::to_string(message).map_err(|error| {
            ApplicationError::InternalError(format!("Failed to serialize chat message: {error}"))
        })?;
        payload.push_str(&line);
        payload.push('\n');
    }
    Ok(payload.into_bytes())
}
