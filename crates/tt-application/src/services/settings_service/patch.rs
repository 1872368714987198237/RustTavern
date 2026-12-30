use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::Write;

use super::SettingsService;
use crate::dto::settings_dto::{UserSettingsPatchDto, UserSettingsPatchOpDto};
use crate::errors::ApplicationError;
use crate::services::hashing::hex_lower;

pub const USER_SETTINGS_HASH_ALGORITHM: &str = "tt-user-settings-stable-sha256-v1";

impl SettingsService {
    pub(super) fn validate_user_settings_patch(
        patch: &UserSettingsPatchDto,
    ) -> Result<(), ApplicationError> {
        if patch.hash_algorithm != USER_SETTINGS_HASH_ALGORITHM {
            return Err(ApplicationError::ValidationError(format!(
                "Unsupported settings hash algorithm: {}",
                patch.hash_algorithm
            )));
        }

        Self::validate_user_settings_hash("base_hash", &patch.base_hash)?;

        Ok(())
    }

    pub(super) fn validate_user_settings_hash(
        label: &str,
        value: &str,
    ) -> Result<(), ApplicationError> {
        if value.len() == 64
            && value
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Ok(());
        }

        Err(ApplicationError::ValidationError(format!(
            "Invalid settings {label}"
        )))
    }

    pub(super) fn apply_user_settings_patch(
        settings: &mut Value,
        ops: &[UserSettingsPatchOpDto],
    ) -> Result<(), ApplicationError> {
        for op in ops {
            match op {
                UserSettingsPatchOpDto::Set { path, value } => {
                    Self::apply_user_settings_patch_set(settings, path, value.clone())?;
                }
                UserSettingsPatchOpDto::Delete { path } => {
                    Self::apply_user_settings_patch_delete(settings, path)?;
                }
            }
        }

        Ok(())
    }

    fn apply_user_settings_patch_set(
        settings: &mut Value,
        path: &[String],
        value: Value,
    ) -> Result<(), ApplicationError> {
        if path.is_empty() {
            *settings = value;
            return Ok(());
        }

        let mut cursor = settings;
        for segment in &path[..path.len() - 1] {
            cursor = cursor
                .as_object_mut()
                .and_then(|object| object.get_mut(segment))
                .ok_or_else(|| {
                    ApplicationError::ValidationError(format!(
                        "Invalid settings patch path: {}",
                        Self::format_patch_path(path)
                    ))
                })?;
        }

        let parent = cursor.as_object_mut().ok_or_else(|| {
            ApplicationError::ValidationError(format!(
                "Invalid settings patch parent: {}",
                Self::format_patch_path(path)
            ))
        })?;
        let last = path.last().expect("non-empty path has last segment");
        parent.insert(last.clone(), value);

        Ok(())
    }

    fn apply_user_settings_patch_delete(
        settings: &mut Value,
        path: &[String],
    ) -> Result<(), ApplicationError> {
        if path.is_empty() {
            return Err(ApplicationError::ValidationError(
                "Settings patch cannot delete the root".to_string(),
            ));
        }

        let mut cursor = settings;
        for segment in &path[..path.len() - 1] {
            cursor = cursor
                .as_object_mut()
                .and_then(|object| object.get_mut(segment))
                .ok_or_else(|| {
                    ApplicationError::ValidationError(format!(
                        "Invalid settings patch path: {}",
                        Self::format_patch_path(path)
                    ))
                })?;
        }

        let parent = cursor.as_object_mut().ok_or_else(|| {
            ApplicationError::ValidationError(format!(
                "Invalid settings patch parent: {}",
                Self::format_patch_path(path)
            ))
        })?;
        let last = path.last().expect("non-empty path has last segment");
        if parent.remove(last).is_none() {
            return Err(ApplicationError::ValidationError(format!(
                "Settings patch delete path does not exist: {}",
                Self::format_patch_path(path)
            )));
        }

        Ok(())
    }

    fn format_patch_path(path: &[String]) -> String {
        if path.is_empty() {
            "$".to_string()
        } else {
            format!("$.{}", path.join("."))
        }
    }

    pub(super) fn stable_user_settings_hash(value: &Value) -> Result<String, ApplicationError> {
        let mut canonical = Vec::new();
        Self::write_canonical_json(value, &mut canonical)?;
        let digest = Sha256::digest(&canonical);
        Ok(hex_lower(&digest))
    }

    fn write_canonical_json<W: Write>(
        value: &Value,
        writer: &mut W,
    ) -> Result<(), ApplicationError> {
        match value {
            Value::Array(items) => {
                writer.write_all(b"[").map_err(Self::canonical_json_error)?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        writer.write_all(b",").map_err(Self::canonical_json_error)?;
                    }
                    Self::write_canonical_json(item, writer)?;
                }
                writer.write_all(b"]").map_err(Self::canonical_json_error)?;
            }
            Value::Object(object) => {
                writer.write_all(b"{").map_err(Self::canonical_json_error)?;
                let mut entries = object.iter().collect::<Vec<_>>();
                entries.sort_by_key(|(key, _)| *key);
                for (index, (key, nested)) in entries.into_iter().enumerate() {
                    if index > 0 {
                        writer.write_all(b",").map_err(Self::canonical_json_error)?;
                    }
                    serde_json::to_writer(&mut *writer, key)
                        .map_err(Self::canonical_json_serialize_error)?;
                    writer.write_all(b":").map_err(Self::canonical_json_error)?;
                    Self::write_canonical_json(nested, writer)?;
                }
                writer.write_all(b"}").map_err(Self::canonical_json_error)?;
            }
            _ => {
                serde_json::to_writer(writer, value)
                    .map_err(Self::canonical_json_serialize_error)?;
            }
        }

        Ok(())
    }

    fn canonical_json_error(error: std::io::Error) -> ApplicationError {
        ApplicationError::InternalError(format!("Failed to canonicalize settings: {}", error))
    }

    fn canonical_json_serialize_error(error: serde_json::Error) -> ApplicationError {
        ApplicationError::InternalError(format!("Failed to serialize settings: {}", error))
    }
}
