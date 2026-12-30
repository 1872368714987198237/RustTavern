use chrono::{Local, SecondsFormat, Utc};
use tt_domain::errors::DomainError;
use tt_domain::models::chat::normalize_chat_file_name;
use tt_ports::backup_store::{BackupMetaRecord, validate_backup_id as validate_backup_id_raw};

use super::naming::{logical_chat_name, parse_chat_backup_name, sanitize_backup_component};
use super::*;
use crate::dto::chat_history_dto::{ChatHistoryLocator, CurrentCommitReason};

impl BackupService {
    pub(super) async fn resolve_physical_id(&self, requested_id: &str) -> Result<String, ApplicationError> {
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

    pub(super) async fn next_generic_backup_id(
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

    pub(super) async fn backup_chat_now(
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

    pub(super) async fn backup_character_now(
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

    pub(super) async fn backup_settings_now(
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

    pub(super) async fn read_chat_backup_bytes(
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

    pub(super) async fn commit_chat(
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

pub(super) fn validate_backup_id_application(raw: &str) -> Result<String, ApplicationError> {
    validate_backup_id_raw(raw)
        .map_err(|message| ApplicationError::ValidationError(message.to_string()))
}

pub(super) fn normalize_chat_file_name_or_error(file_name: &str) -> Result<String, ApplicationError> {
    if file_name.trim().is_empty() {
        return Err(ApplicationError::ValidationError(
            "Chat file name cannot be empty or invalid".to_string(),
        ));
    }
    normalize_chat_file_name(file_name).ok_or_else(|| {
        ApplicationError::ValidationError("Chat file name cannot be empty or invalid".to_string())
    })
}

pub(super) fn encode_chat_payload(chat: &Chat) -> Result<Vec<u8>, ApplicationError> {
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
