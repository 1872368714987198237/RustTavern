//! `/api/v1/regex/apply` — run the scripts that apply to a chat over one
//! text, and say what each of them did.
//!
//! This is the regex editor's live test and the debug view behind a message.
//! Chat messages take the same path inside rendering and prompt assembly; the
//! endpoint only exposes it. Nothing is written: scripts and messages are read
//! as they are stored.

use std::sync::Arc;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tt_application::services::regex_service::{
    CharacterRegex, PresetRegex, RegexRequest, RegexSettings, RunState, ScriptRun, ScriptSet,
};
use tt_domain::models::preset::PresetType;
use tt_domain::models::regex_script::{RegexPlacement, RegexTarget};

use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

/// The chat-completion preset kind, as the settings allow-list keys it.
const CHAT_COMPLETION_API_ID: &str = "openai";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegexPlacementName {
    UserInput,
    AiOutput,
    SlashCommand,
    WorldInfo,
    Reasoning,
}

impl From<RegexPlacementName> for RegexPlacement {
    fn from(name: RegexPlacementName) -> Self {
        match name {
            RegexPlacementName::UserInput => RegexPlacement::UserInput,
            RegexPlacementName::AiOutput => RegexPlacement::AiOutput,
            RegexPlacementName::SlashCommand => RegexPlacement::SlashCommand,
            RegexPlacementName::WorldInfo => RegexPlacement::WorldInfo,
            RegexPlacementName::Reasoning => RegexPlacement::Reasoning,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegexTargetName {
    Display,
    Prompt,
    Edit,
}

impl From<RegexTargetName> for RegexTarget {
    fn from(name: RegexTargetName) -> Self {
        match name {
            RegexTargetName::Display => RegexTarget::Display,
            RegexTargetName::Prompt => RegexTarget::Prompt,
            RegexTargetName::Edit => RegexTarget::Edit,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegexApplyRequest {
    pub text: String,
    pub placement: RegexPlacementName,
    /// `display` when omitted.
    #[serde(default)]
    pub target: Option<RegexTargetName>,
    /// Distance from the newest message; omitted means no depth window.
    #[serde(default)]
    pub depth: Option<usize>,
    #[serde(default)]
    pub streaming: bool,
    /// The open character: loads its card scripts and fills `{{char}}`.
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub user_name: Option<String>,
    /// The selected chat-completion preset, by file name.
    #[serde(default)]
    pub preset: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RegexSourceCounts {
    pub global: usize,
    pub preset: usize,
    pub character: usize,
}

#[derive(Debug, Serialize)]
pub struct RegexApplyResponse {
    pub text: String,
    /// Whether at least one script replaced something.
    pub changed: bool,
    pub runs: Vec<ScriptRun>,
    pub sources: RegexSourceCounts,
    /// Stored entries that could not be read and were skipped.
    pub malformed: usize,
}

/// `POST /api/v1/regex/apply`
pub async fn apply(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<RegexApplyRequest>, JsonRejection>,
) -> Result<Json<RegexApplyResponse>, ApiError> {
    log_api("regex_apply");
    let Json(request) = payload
        .map_err(|rejection| ApiError::bad_request(format!("Invalid request body: {rejection}")))?;
    let state = app_state(&server).await?;

    let document = state
        .services
        .settings_service
        .sillytavern_document()
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;
    let settings = RegexSettings::from_document(&document);

    let mut character = None;
    if let Some(name) = request.character.as_deref() {
        let card = state
            .services
            .character_service
            .get_character(name)
            .await
            .map_err(|error| ApiError::from(error).with_context(&format!("Failed to load character {name}")))?;
        character = Some((
            card.avatar.clone(),
            json!({ "data": { "extensions": card.extensions } }),
        ));
    }

    let mut preset = None;
    if let Some(name) = request.preset.as_deref() {
        preset = state
            .services
            .preset_service
            .get_preset(name, &PresetType::OpenAI)
            .await
            .map_err(|error| ApiError::from(error).with_context("Failed to load preset"))?
            .map(|preset| preset.data);
    }

    let set = ScriptSet::collect(
        &settings,
        character
            .as_ref()
            .map(|(avatar, card)| CharacterRegex {
                avatar: avatar.as_str(),
                card,
            }),
        preset.as_ref().map(|data| PresetRegex {
            api_id: CHAT_COMPLETION_API_ID,
            name: request.preset.as_deref().unwrap_or_default(),
            preset: data,
        }),
    );
    let sources = RegexSourceCounts {
        global: set.global.len(),
        preset: set.preset.len(),
        character: set.character.len(),
    };
    let scripts = Arc::new(set.into_scripts());

    let regex_request = RegexRequest {
        text: request.text,
        placement: request.placement.into(),
        target: request.target.map(RegexTarget::from).unwrap_or(RegexTarget::Display),
        depth: request.depth,
        streaming: request.streaming,
        character_name: request.character,
        user_name: request.user_name,
        author_name: None,
    };
    let outcome = state
        .services
        .regex_service
        .apply(scripts, regex_request)
        .await
        .map_err(ApiError::from)?;

    let changed = outcome
        .runs
        .iter()
        .any(|run| matches!(&run.state, RunState::Applied { replacements } if *replacements > 0));
    Ok(Json(RegexApplyResponse {
        text: outcome.text,
        changed,
        runs: outcome.runs,
        sources,
        malformed: settings.malformed,
    }))
}

/// Lets the compiler prove the response is the shape the reference documents.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_and_target_names_match_the_domain_codes() {
        assert_eq!(RegexPlacement::from(RegexPlacementName::AiOutput), RegexPlacement::AiOutput);
        assert_eq!(RegexPlacement::from(RegexPlacementName::UserInput).code(), 1);
        assert_eq!(RegexTarget::from(RegexTargetName::Prompt), RegexTarget::Prompt);

        let request: RegexApplyRequest = serde_json::from_value(json!({
            "text": "hi",
            "placement": "ai_output",
            "depth": 3
        }))
        .unwrap();
        assert_eq!(request.target, None);
        assert_eq!(request.depth, Some(3));
        assert!(!request.streaming);
    }

    #[test]
    fn unknown_fields_and_names_are_rejected() {
        assert!(serde_json::from_value::<RegexApplyRequest>(json!({ "text": "hi", "placement": "ai_output", "extra": 1 })).is_err());
        assert!(serde_json::from_value::<RegexApplyRequest>(json!({ "text": "hi", "placement": "display" })).is_err());
    }

    #[test]
    fn the_response_serializes_with_every_script() {
        let response = RegexApplyResponse {
            text: "b".to_string(),
            changed: true,
            runs: vec![ScriptRun {
                id: Some("1".to_string()),
                name: "swap".to_string(),
                state: RunState::Applied { replacements: 1 },
            }],
            sources: RegexSourceCounts {
                global: 1,
                preset: 0,
                character: 0,
            },
            malformed: 0,
        };
        let value: Value = serde_json::to_value(&response).unwrap();
        assert_eq!(value["changed"], json!(true));
        assert_eq!(value["runs"][0]["state"], json!("applied"));
        assert_eq!(value["sources"]["global"], json!(1));
    }
}
