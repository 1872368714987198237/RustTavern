use std::path::Path;
use std::sync::Arc;

use serde_json::Value;
use tokio::fs;
use tt_adapter_storage_core::file_system::{replace_file_with_fallback, unique_temp_path};
use tt_domain::errors::DomainError;
use tt_domain::json_merge::merge_json_value;
use tt_domain::models::character::Character;

use super::FileCharacterRepository;

impl FileCharacterRepository {
    pub(super) async fn replace_character_png_file(
        file_path: &Path,
        image_data: &[u8],
    ) -> Result<(), DomainError> {
        let temp_path = unique_temp_path(file_path);
        fs::write(&temp_path, image_data).await.map_err(|error| {
            tracing::error!(
                "Failed to write character temp file {}: {}",
                temp_path.display(),
                error
            );
            DomainError::InternalError(format!("Failed to write character temp file: {error}"))
        })?;
        replace_file_with_fallback(&temp_path, file_path).await
    }

    pub(super) fn with_storage_identity_and_json(
        character: &Character,
        file_name: &str,
        json_data: Option<String>,
    ) -> Character {
        let mut stored = character.clone();
        stored.file_name = Some(file_name.to_string());
        stored.avatar = format!("{}.png", file_name);
        stored.json_data = json_data;
        stored.shallow = false;
        stored.data_size = Self::calculate_data_size(&stored.to_v2().data);
        stored
    }

    pub(crate) async fn discard_character_read_cache(&self, file_name: &str) {
        {
            let mut cache = self.memory_cache.lock().await;
            cache.remove(file_name);
        }
        self.clear_shallow_index_cache().await;
    }

    pub(crate) async fn publish_character_write(&self, file_name: String, character: Character) {
        {
            let mut cache = self.memory_cache.lock().await;
            cache.set(file_name, character);
        }
        self.clear_shallow_index_cache().await;
    }

    pub(super) fn next_duplicate_file_stem(
        &self,
        source_file_stem: &str,
    ) -> Result<String, DomainError> {
        let source_file_stem = Self::normalize_character_file_stem(source_file_stem)?;
        let (base, mut suffix) = if let Some((base, suffix)) = source_file_stem.rsplit_once('_') {
            if !base.is_empty() {
                match suffix.parse::<usize>() {
                    Ok(value) => (base.to_string(), value + 1),
                    Err(_) => (source_file_stem.clone(), 1),
                }
            } else {
                (source_file_stem.clone(), 1)
            }
        } else {
            (source_file_stem.clone(), 1)
        };

        loop {
            let candidate = format!("{}_{}", base, suffix);
            if !self.get_character_path(&candidate).exists() {
                return Ok(candidate);
            }
            suffix += 1;
        }
    }

    pub(super) fn parse_card_json(json_data: &str, context: &str) -> Result<Value, DomainError> {
        let value: Value = serde_json::from_str(json_data)
            .map_err(|e| DomainError::InvalidData(format!("Failed to parse {}: {}", context, e)))?;

        if !value.is_object() {
            return Err(DomainError::InvalidData(format!(
                "{} must be a JSON object",
                context
            )));
        }

        Ok(value)
    }

    pub(super) fn serialize_card_value(
        card_value: &Value,
        context: &str,
    ) -> Result<String, DomainError> {
        serde_json::to_string(card_value).map_err(|e| {
            DomainError::InvalidData(format!("Failed to serialize {}: {}", context, e))
        })
    }

    pub(super) fn serialize_character_card(character: &Character) -> Result<String, DomainError> {
        serde_json::to_string(&character.to_v2()).map_err(|e| {
            DomainError::InvalidData(format!("Failed to serialize character card: {}", e))
        })
    }

    fn character_projection_value(
        character: &Character,
        preserve_existing_spec: bool,
        preserve_existing_character_book_when_unbound: bool,
    ) -> Result<Value, DomainError> {
        let mut projection = serde_json::to_value(character.to_v2()).map_err(|e| {
            DomainError::InvalidData(format!("Failed to serialize character projection: {}", e))
        })?;

        let Some(projection_object) = projection.as_object_mut() else {
            return Err(DomainError::InvalidData(
                "Character projection must be a JSON object".to_string(),
            ));
        };

        if preserve_existing_spec {
            projection_object.remove("spec");
            projection_object.remove("spec_version");
        }

        if preserve_existing_character_book_when_unbound
            && character.data.character_book.is_none()
            && let Some(data_object) = projection
                .get_mut("data")
                .and_then(serde_json::Value::as_object_mut)
        {
            data_object.remove("character_book");
        }

        Ok(projection)
    }

    fn merge_character_projection_into_card_value_with_options(
        card_value: &mut Value,
        character: &Character,
        preserve_existing_spec: bool,
        preserve_existing_character_book_when_unbound: bool,
    ) -> Result<(), DomainError> {
        let projection = Self::character_projection_value(
            character,
            preserve_existing_spec,
            preserve_existing_character_book_when_unbound,
        )?;

        merge_json_value(card_value, projection);

        let Some(card_object) = card_value.as_object_mut() else {
            return Err(DomainError::InvalidData(
                "Character card payload must be a JSON object".to_string(),
            ));
        };
        card_object.remove("json_data");

        Ok(())
    }

    pub(super) fn merge_existing_character_projection_into_card_value(
        card_value: &mut Value,
        character: &Character,
    ) -> Result<(), DomainError> {
        Self::merge_character_projection_into_card_value_with_options(
            card_value, character, true, false,
        )
    }

    pub(super) fn merge_existing_character_projection_into_card_json(
        json_data: &str,
        character: &Character,
        context: &str,
    ) -> Result<String, DomainError> {
        let mut card_value = Self::parse_card_json(json_data, context)?;
        Self::merge_existing_character_projection_into_card_value(&mut card_value, character)?;
        Self::serialize_card_value(&card_value, context)
    }

    /// Per-card write lock (see `path_write_locks`): prune the Weak table
    /// when it grows past the retention bound, then hand out the live lock.
    pub(super) async fn character_file_lock(&self, path: &Path) -> Arc<tokio::sync::Mutex<()>> {
        const MAX_RETAINED_LOCK_ENTRIES: usize = 1024;

        let key = path.to_path_buf();
        {
            let mut locks = self.path_write_locks.lock().await;
            if locks.len() > MAX_RETAINED_LOCK_ENTRIES {
                locks.retain(|_, value| value.strong_count() > 0);
            }

            match locks.get(&key).and_then(std::sync::Weak::upgrade) {
                Some(existing) => existing,
                None => {
                    let created = Arc::new(tokio::sync::Mutex::new(()));
                    locks.insert(key, Arc::downgrade(&created));
                    created
                }
            }
        }
    }

    pub(super) fn merge_create_character_projection_into_card_json(
        json_data: &str,
        character: &Character,
        context: &str,
    ) -> Result<String, DomainError> {
        let mut card_value = Self::parse_card_json(json_data, context)?;
        Self::merge_character_projection_into_card_value_with_options(
            &mut card_value,
            character,
            false,
            true,
        )?;
        Self::serialize_card_value(&card_value, context)
    }
}
