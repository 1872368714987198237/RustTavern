//! Request/response DTOs of the `/api/v1/characters` resource.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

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

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct CharacterCreateRequest {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub personality: Option<String>,
    #[serde(default)]
    pub scenario: Option<String>,
    #[serde(default)]
    pub first_mes: Option<String>,
    #[serde(default)]
    pub mes_example: Option<String>,
    #[serde(default)]
    pub system_prompt: Option<String>,
    #[serde(default)]
    pub post_history_instructions: Option<String>,
    #[serde(default)]
    pub creator_notes: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub alternate_greetings: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct ExportCharacterQuery {
    /// `json` (default) or `png`.
    #[serde(default)]
    pub format: Option<String>,
}
