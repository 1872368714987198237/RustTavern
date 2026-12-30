//! Cold snapshot & rollback application service (`/api/v1/backups`).
//!
//! All filesystem IO lives behind [`BackupStore`]; this service owns naming,
//! metadata sidecars, chat restore commits and safety snapshots.

pub mod naming;
mod operations;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use chrono::DateTime;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_domain::models::chat::Chat;
use tt_ports::backup_store::BackupStore;

use self::naming::{
    classify_backup_file, is_chat_backup_file, logical_chat_name, non_empty,
    parse_chat_backup_bytes, parse_chat_backup_name, validate_settings_target,
};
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
}

use operations::{normalize_chat_file_name_or_error, validate_backup_id_application};
