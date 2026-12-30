//! Pi single-file JavaScript extension application service.
//!
//! Extensions live under `<data_root>/_tauritavern/pi-extensions/` (managed by
//! the injected [`PiExtensionStore`]): `registry.json` holds the metadata list
//! and each extension's code is stored as `<id>.js` (UTF-8, at most 256 KiB).
//! The first read seeds two built-in starter extensions; they can be edited
//! and toggled, but not deleted.

pub mod starters;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use ts_rs::TS;
use tt_ports::pi_extension_store::{
    DEFAULT_PI_EXTENSION_SCOPE, PiExtensionRecord, PiExtensionStore,
};

use crate::errors::ApplicationError;
use starters::{DEFAULT_VERSION, builtin_code, builtin_records};

/// Maximum size of one extension's JavaScript source, in bytes.
pub const MAX_EXTENSION_CODE_BYTES: usize = 256 * 1024;

const MAX_EXTENSION_ID_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PiExtensionSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub enabled: bool,
    pub builtin: bool,
    pub scope: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PiExtensionDetail {
    #[serde(flatten)]
    pub summary: PiExtensionSummary,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ExtensionsListResponse {
    pub extensions: Vec<PiExtensionSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct PiExtensionUpsertRequest {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub scope: Option<String>,
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct PiExtensionToggleRequest {
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PiExtensionDeleteResponse {
    pub deleted: bool,
}

impl From<&PiExtensionRecord> for PiExtensionSummary {
    fn from(record: &PiExtensionRecord) -> Self {
        Self {
            id: record.id.clone(),
            name: record.name.clone(),
            description: record.description.clone(),
            version: record.version.clone(),
            enabled: record.enabled,
            builtin: record.builtin,
            scope: record.scope.clone(),
            updated_at: record.updated_at.clone(),
        }
    }
}

fn now_timestamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn is_windows_reserved_id(id: &str) -> bool {
    matches!(id, "con" | "prn" | "aux" | "nul")
        || id
            .strip_prefix("com")
            .is_some_and(|suffix| suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_digit())
        || id
            .strip_prefix("lpt")
            .is_some_and(|suffix| suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_digit())
}

pub fn validate_extension_id(id: &str) -> Result<(), ApplicationError> {
    let bytes = id.as_bytes();
    let valid_length = !bytes.is_empty() && bytes.len() <= MAX_EXTENSION_ID_LEN;
    let valid_first = bytes
        .first()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    let valid_rest = bytes.iter().skip(1).all(|byte| {
        byte.is_ascii_lowercase()
            || byte.is_ascii_digit()
            || *byte == b'_'
            || *byte == b'-'
    });
    if valid_length && valid_first && valid_rest && !is_windows_reserved_id(id) {
        Ok(())
    } else {
        Err(ApplicationError::ValidationError(
            "Invalid extension id; expected 1-64 characters of [a-z0-9_-] starting with [a-z0-9] and not a reserved device name"
                .to_string(),
        ))
    }
}

pub fn validate_scope(scope: &str) -> Result<(), ApplicationError> {
    match scope {
        "global" | "character" | "chat" => Ok(()),
        other => Err(ApplicationError::ValidationError(format!(
            "Invalid extension scope {other:?}; expected global, character or chat"
        ))),
    }
}

pub fn validate_code(code: &str) -> Result<(), ApplicationError> {
    if code.len() > MAX_EXTENSION_CODE_BYTES {
        return Err(ApplicationError::ValidationError(format!(
            "Extension code must be at most {MAX_EXTENSION_CODE_BYTES} bytes"
        )));
    }
    Ok(())
}

fn new_extension_id() -> String {
    format!("ext-{}", uuid::Uuid::new_v4().simple())
}

fn extension_not_found(id: &str) -> ApplicationError {
    ApplicationError::NotFound(format!("Extension {id}"))
}

/// Application service for Pi single-file JS extensions.
pub struct PiExtensionService {
    store: Arc<dyn PiExtensionStore>,
    lock: Mutex<()>,
}

impl PiExtensionService {
    pub fn new(store: Arc<dyn PiExtensionStore>) -> Self {
        Self {
            store,
            lock: Mutex::new(()),
        }
    }

    pub async fn list(&self) -> Result<ExtensionsListResponse, ApplicationError> {
        let _guard = self.lock.lock().await;
        let records = self.read_registry_locked().await?;
        Ok(ExtensionsListResponse {
            extensions: records.iter().map(PiExtensionSummary::from).collect(),
        })
    }

    pub async fn get(&self, id: &str) -> Result<PiExtensionDetail, ApplicationError> {
        let _guard = self.lock.lock().await;
        self.get_locked(id).await
    }

    pub async fn upsert(
        &self,
        request: PiExtensionUpsertRequest,
        path_id: Option<&str>,
    ) -> Result<(PiExtensionDetail, bool), ApplicationError> {
        let _guard = self.lock.lock().await;
        self.upsert_locked(request, path_id).await
    }

    pub async fn toggle(
        &self,
        id: &str,
        enabled: bool,
    ) -> Result<PiExtensionSummary, ApplicationError> {
        let _guard = self.lock.lock().await;
        self.toggle_locked(id, enabled).await
    }

    pub async fn delete(&self, id: &str) -> Result<(), ApplicationError> {
        let _guard = self.lock.lock().await;
        self.delete_locked(id).await
    }

    async fn seed_builtins_locked(&self) -> Result<(), ApplicationError> {
        let timestamp = now_timestamp();
        let records = builtin_records(&timestamp);
        for record in &records {
            let Some(code) = builtin_code(&record.id) else {
                return Err(ApplicationError::InternalError(format!(
                    "Missing starter code for built-in extension {}",
                    record.id
                )));
            };
            self.store.write_code(&record.id, code).await?;
        }
        self.store.write_registry(&records).await?;
        Ok(())
    }

    async fn read_registry_locked(&self) -> Result<Vec<PiExtensionRecord>, ApplicationError> {
        if let Some(records) = self.store.read_registry().await? {
            return Ok(records);
        }
        self.seed_builtins_locked().await?;
        self.store.read_registry().await?.ok_or_else(|| {
            ApplicationError::InternalError(
                "Extension registry is missing after seeding built-in extensions".to_string(),
            )
        })
    }

    async fn get_locked(&self, id: &str) -> Result<PiExtensionDetail, ApplicationError> {
        validate_extension_id(id)?;
        let records = self.read_registry_locked().await?;
        let record = records
            .into_iter()
            .find(|record| record.id == id)
            .ok_or_else(|| extension_not_found(id))?;
        let code = self.store.read_code(id).await?.ok_or_else(|| {
            ApplicationError::InternalError(format!(
                "Extension {id} is registered but its code file is missing"
            ))
        })?;
        Ok(PiExtensionDetail {
            summary: PiExtensionSummary::from(&record),
            code,
        })
    }

    async fn upsert_locked(
        &self,
        request: PiExtensionUpsertRequest,
        path_id: Option<&str>,
    ) -> Result<(PiExtensionDetail, bool), ApplicationError> {
        validate_code(&request.code)?;
        let name = request.name.trim().to_string();
        if name.is_empty() {
            return Err(ApplicationError::ValidationError(
                "Extension name cannot be empty".to_string(),
            ));
        }
        if let Some(scope) = request.scope.as_deref() {
            validate_scope(scope)?;
        }
        if let (Some(path_id), Some(body_id)) = (path_id, request.id.as_deref())
            && path_id != body_id
        {
            return Err(ApplicationError::ValidationError(
                "Request body id does not match the path id".to_string(),
            ));
        }
        let id = match path_id {
            Some(path_id) => path_id.to_string(),
            None => match request.id.as_deref() {
                Some(id) => id.to_string(),
                None => new_extension_id(),
            },
        };
        validate_extension_id(&id)?;

        let mut records = self.read_registry_locked().await?;
        let existing_index = records.iter().position(|record| record.id == id);
        if path_id.is_some() && existing_index.is_none() {
            return Err(extension_not_found(&id));
        }

        let requested_version = request
            .version
            .map(|version| version.trim().to_string())
            .filter(|version| !version.is_empty());
        let created = existing_index.is_none();
        let record = match existing_index {
            Some(index) => {
                let existing = &records[index];
                PiExtensionRecord {
                    id: id.clone(),
                    name,
                    description: request
                        .description
                        .unwrap_or_else(|| existing.description.clone()),
                    version: requested_version.unwrap_or_else(|| existing.version.clone()),
                    enabled: request.enabled.unwrap_or(existing.enabled),
                    builtin: existing.builtin,
                    scope: request.scope.unwrap_or_else(|| existing.scope.clone()),
                    updated_at: now_timestamp(),
                }
            }
            None => PiExtensionRecord {
                id: id.clone(),
                name,
                description: request.description.unwrap_or_default(),
                version: requested_version.unwrap_or_else(|| DEFAULT_VERSION.to_string()),
                enabled: request.enabled.unwrap_or(true),
                builtin: false,
                scope: request
                    .scope
                    .unwrap_or_else(|| DEFAULT_PI_EXTENSION_SCOPE.to_string()),
                updated_at: now_timestamp(),
            },
        };

        let code = request.code;
        self.store.write_code(&id, &code).await?;
        match existing_index {
            Some(index) => records[index] = record.clone(),
            None => records.push(record.clone()),
        }
        self.store.write_registry(&records).await?;
        Ok((
            PiExtensionDetail {
                summary: PiExtensionSummary::from(&record),
                code,
            },
            created,
        ))
    }

    async fn toggle_locked(
        &self,
        id: &str,
        enabled: bool,
    ) -> Result<PiExtensionSummary, ApplicationError> {
        validate_extension_id(id)?;
        let mut records = self.read_registry_locked().await?;
        let record = records
            .iter_mut()
            .find(|record| record.id == id)
            .ok_or_else(|| extension_not_found(id))?;
        record.enabled = enabled;
        record.updated_at = now_timestamp();
        let summary = PiExtensionSummary::from(&*record);
        self.store.write_registry(&records).await?;
        Ok(summary)
    }

    async fn delete_locked(&self, id: &str) -> Result<(), ApplicationError> {
        validate_extension_id(id)?;
        let mut records = self.read_registry_locked().await?;
        let index = records
            .iter()
            .position(|record| record.id == id)
            .ok_or_else(|| extension_not_found(id))?;
        if records[index].builtin {
            return Err(ApplicationError::ValidationError(
                "Built-in extension can be disabled instead of deleted".to_string(),
            ));
        }
        records.remove(index);
        self.store.write_registry(&records).await?;
        self.store.delete_code(id).await?;
        Ok(())
    }
}
