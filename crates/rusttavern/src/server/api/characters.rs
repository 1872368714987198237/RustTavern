//! `/api/v1/characters` — the character library.
//!
//! List entries are shallow by default (no description / greeting text, which
//! is what a grid of cards needs); `?full=1` returns whole cards. Writes
//! import PNG/JSON cards, update a card in place and delete one (optionally
//! with its chats).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State, rejection::JsonRejection};
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_application::dto::character_dto::{
    CharacterDto, DeleteCharacterDto, ImportCharacterDto, UpdateCharacterDto,
};
use tt_application::dto::chat_dto::ChatSearchResultDto;
use tt_domain::models::filename::sanitize_filename;

use super::regex::{body_error, character_storage_stem};
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct ListCharactersQuery {
    /// Whole cards instead of list entries.
    #[serde(default)]
    pub full: Option<bool>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct DeleteCharacterQuery {
    /// Also delete the character's chat directory.
    #[serde(default)]
    pub delete_chats: Option<bool>,
}

/// Body of `POST /api/v1/characters/import`. Provide either `card` (a V1/V2
/// JSON card value) or `data_base64` (base64 PNG/JSON bytes).
#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct ImportCharacterRequest {
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub data_base64: Option<String>,
    #[serde(default)]
    pub card: Option<Value>,
}

#[derive(Debug, Serialize, TS)]
pub struct DeletedCharacterResponse {
    pub deleted: bool,
}

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// `GET /api/v1/characters?full=0|1`
pub async fn list(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<ListCharactersQuery>,
) -> Result<Json<Vec<CharacterDto>>, ApiError> {
    log_api("list_characters");
    let state = app_state(&server).await?;
    let shallow = !query.full.unwrap_or(false);
    state
        .services
        .character_service
        .get_all_characters(shallow)
        .await
        .map(Json)
        .map_err(|error| ApiError::from(error).with_context("Failed to list characters"))
}

/// A character name must be a single path component under the character
/// directory: reject empty names, path separators and traversal.
fn validate_character_name(name: &str) -> Result<(), ApiError> {
    if name.trim().is_empty() || name.contains('/') || name.contains('\\') || name.contains('\0') || name.contains("..") {
        return Err(ApiError::bad_request(format!(
            "Invalid character name: {name:?}"
        )));
    }
    Ok(())
}

/// `GET /api/v1/characters/{name}`
pub async fn get(
    State(server): State<Arc<ServerState>>,
    Path(name): Path<String>,
) -> Result<Json<CharacterDto>, ApiError> {
    log_api("get_character");
    validate_character_name(&name)?;
    let state = app_state(&server).await?;
    state
        .services
        .character_service
        .get_character(&name)
        .await
        .map(Json)
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to get character {name}"))
        })
}

/// `GET /api/v1/characters/{name}/chats` — chat list of one character.
pub async fn chats(
    State(server): State<Arc<ServerState>>,
    Path(name): Path<String>,
) -> Result<Json<Vec<ChatSearchResultDto>>, ApiError> {
    log_api("list_character_chats");
    validate_character_name(&name)?;
    let state = app_state(&server).await?;
    let character = state
        .services
        .character_service
        .get_character(&name)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to load character {name}"))
        })?;
    let storage_name = character_storage_stem(&character.avatar, &name);
    state
        .services
        .chat_service
        .list_chat_summaries(Some(&storage_name), false)
        .await
        .map(Json)
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to list chats of {name}"))
        })
}

/// `POST /api/v1/characters/import` — import a JSON card (raw `card` value) or
/// base64 PNG/JSON bytes through the character repository's normal import path.
pub async fn import(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<ImportCharacterRequest>, JsonRejection>,
) -> Result<Json<CharacterDto>, ApiError> {
    log_api("import_character");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let (extension, bytes) = resolve_import_payload(&request)?;

    let directory = std::env::temp_dir()
        .join("rusttavern-character-import")
        .join(uuid::Uuid::new_v4().simple().to_string());
    tokio::fs::create_dir_all(&directory).await.map_err(|error| {
        ApiError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            format!("Failed to create character import staging directory: {error}"),
        )
    })?;
    let file_path = directory.join(format!("{}.{extension}", import_file_stem(request.file_name.as_deref())));
    let result = async {
        tokio::fs::write(&file_path, &bytes).await.map_err(|error| {
            ApiError::new(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("Failed to stage character import: {error}"),
            )
        })?;
        state
            .services
            .character_service
            .import_character(ImportCharacterDto {
                file_path: file_path.to_string_lossy().into_owned(),
                preserve_file_name: None,
            })
            .await
            .map_err(|error| ApiError::from(error).with_context("Failed to import character"))
    }
    .await;
    let _ = tokio::fs::remove_dir_all(&directory).await;
    result.map(Json)
}

/// `PUT /api/v1/characters/{name}` — patch a character card. A full
/// `CharacterDto` is accepted; read-only fields are ignored by the update DTO.
pub async fn update(
    State(server): State<Arc<ServerState>>,
    Path(name): Path<String>,
    payload: Result<Json<UpdateCharacterDto>, JsonRejection>,
) -> Result<Json<CharacterDto>, ApiError> {
    log_api("update_character");
    validate_character_name(&name)?;
    let Json(dto) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    state
        .services
        .character_service
        .update_character(&name, dto)
        .await
        .map(Json)
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to update character {name}"))
        })
}

/// `DELETE /api/v1/characters/{name}?delete_chats=false`
pub async fn delete(
    State(server): State<Arc<ServerState>>,
    Path(name): Path<String>,
    Query(query): Query<DeleteCharacterQuery>,
) -> Result<Json<DeletedCharacterResponse>, ApiError> {
    log_api("delete_character");
    validate_character_name(&name)?;
    let state = app_state(&server).await?;
    state
        .services
        .character_service
        .delete_character(DeleteCharacterDto {
            name: name.clone(),
            delete_chats: query.delete_chats.unwrap_or(false),
        })
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to delete character {name}"))
        })?;
    Ok(Json(DeletedCharacterResponse { deleted: true }))
}

fn import_file_stem(file_name: Option<&str>) -> String {
    file_name
        .map(|name| {
            name.rsplit_once('.')
                .map(|(stem, _)| stem)
                .unwrap_or(name)
        })
        .map(sanitize_filename)
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "character".to_string())
}

fn parse_import_format(format: Option<&str>) -> Result<Option<&'static str>, ApiError> {
    match format.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) if value.eq_ignore_ascii_case("json") => Ok(Some("json")),
        Some(value) if value.eq_ignore_ascii_case("png") => Ok(Some("png")),
        Some(_) => Err(ApiError::bad_request(
            "Character import format must be json or png",
        )),
    }
}

fn decode_base64_payload(data: &str) -> Result<Vec<u8>, ApiError> {
    let trimmed = data.trim();
    let payload = trimmed
        .strip_prefix("data:")
        .and_then(|rest| rest.split_once(',').map(|(_, payload)| payload))
        .unwrap_or(trimmed);
    base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .map_err(|error| ApiError::bad_request(format!("Invalid base64 character payload: {error}")))
}

fn resolve_import_payload(request: &ImportCharacterRequest) -> Result<(&'static str, Vec<u8>), ApiError> {
    let explicit_format = parse_import_format(request.format.as_deref())?;
    match (&request.card, &request.data_base64) {
        (Some(_), Some(_)) => Err(ApiError::bad_request(
            "Provide either card or data_base64, not both",
        )),
        (Some(card), None) => {
            if explicit_format == Some("png") {
                return Err(ApiError::bad_request(
                    "A JSON card requires the json import format",
                ));
            }
            if !card.is_object() {
                return Err(ApiError::bad_request(
                    "Character card must be a JSON object",
                ));
            }
            let bytes = serde_json::to_vec(card).map_err(|error| {
                ApiError::new(
                    axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    format!("Failed to serialize character card: {error}"),
                )
            })?;
            Ok(("json", bytes))
        }
        (None, Some(data)) => {
            let bytes = decode_base64_payload(data)?;
            let format = explicit_format.unwrap_or_else(|| {
                if request
                    .file_name
                    .as_deref()
                    .is_some_and(|name| name.to_ascii_lowercase().ends_with(".png"))
                    || bytes.starts_with(PNG_SIGNATURE)
                {
                    "png"
                } else {
                    "json"
                }
            });
            Ok((format, bytes))
        }
        (None, None) => Err(ApiError::bad_request(
            "Character import requires card or data_base64",
        )),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn json_cards_import_without_base64() {
        let request = ImportCharacterRequest {
            format: Some("json".to_string()),
            file_name: Some("黑杰克.json".to_string()),
            data_base64: None,
            card: Some(json!({ "spec": "chara_card_v2", "data": { "name": "黑杰克" } })),
        };
        let (extension, bytes) = resolve_import_payload(&request).expect("json card payload");
        assert_eq!(extension, "json");
        let value: Value = serde_json::from_slice(&bytes).expect("serialized card");
        assert_eq!(value.pointer("/data/name"), Some(&json!("黑杰克")));
    }

    #[test]
    fn base64_png_infers_png_and_strips_data_url_prefix() {
        let mut png = PNG_SIGNATURE.to_vec();
        png.extend_from_slice(b"rest");
        let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
        let request = ImportCharacterRequest {
            format: None,
            file_name: Some("card.bin".to_string()),
            data_base64: Some(format!("data:image/png;base64,{encoded}")),
            card: None,
        };
        let (extension, bytes) = resolve_import_payload(&request).expect("png payload");
        assert_eq!(extension, "png");
        assert_eq!(bytes, png);
    }

    #[test]
    fn import_rejects_unknown_formats_and_missing_payloads() {
        let bad_format = ImportCharacterRequest {
            format: Some("yaml".to_string()),
            ..Default::default()
        };
        assert_eq!(
            resolve_import_payload(&bad_format).unwrap_err().status,
            axum::http::StatusCode::BAD_REQUEST
        );
        assert_eq!(
            resolve_import_payload(&ImportCharacterRequest::default())
                .unwrap_err()
                .code,
            "bad_request"
        );
    }

    #[test]
    fn import_stem_uses_sanitized_file_stem_or_fallback() {
        assert_eq!(import_file_stem(Some("黑杰克.json")), "黑杰克");
        assert_eq!(import_file_stem(Some("a/b?.png")), "ab");
        assert_eq!(import_file_stem(None), "character");
    }

    #[test]
    fn character_names_with_path_separators_or_traversal_are_rejected() {
        for bad in ["", "   ", "alice/bob", "alice\\bob", "alice\0bob", "..", "a..b"] {
            let error = validate_character_name(bad).expect_err(bad);
            assert_eq!(error.status, axum::http::StatusCode::BAD_REQUEST, "{bad:?}");
            assert_eq!(error.code, "bad_request", "{bad:?}");
        }
        for good in ["Alice", "黑杰克", "A B", "a.b"] {
            assert!(validate_character_name(good).is_ok(), "{good}");
        }
    }
}
