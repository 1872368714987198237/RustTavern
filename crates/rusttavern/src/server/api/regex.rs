//! `/api/v1/regex/*` — the regex rules that apply to a chat, for the editor
//! and for the view behind a message.
//!
//! [`regex::apply`] runs the rules over a text and reports every rule (the
//! editor's live test). [`render`] (in `render.rs`) is the same with Markdown
//! and sanitising on top. [`resolve`] reads the scope of a request: the
//! settings document's global rules, the open character's card, and the
//! selected preset, each gated by the settings allow-lists — and builds the
//! macro environment (names, card, chat, variables) the rules and the
//! renderer share. Nothing here writes: rules and messages are read as they
//! are stored.

use std::sync::Arc;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;
use tt_application::dto::character_dto::CharacterDto;
use tt_application::dto::chat_dto::ChatDto;
use tt_application::errors::ApplicationError;
use tt_application::services::macro_service::{MacroService, SettingsFacts, SharedMacros, SystemExtras};
use tt_application::services::regex_service::{
    CharacterRegex, MacroExpander, PresetRegex, RegexRequest, RegexSettings, RunState, ScriptRun, ScriptSet,
};
use tt_domain::models::preset::PresetType;
use tt_domain::models::regex_script::{RegexPlacement, RegexStage, RegexTarget};

use super::variables::VariablesResponse;
use crate::app::AppState;
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

/// The chat-completion preset kind, as the settings allow-list keys it.
pub(crate) const CHAT_COMPLETION_API_ID: &str = "openai";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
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

/// The parts of a request that say whose chat the text belongs to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(default, deny_unknown_fields)]
pub struct ChatScope {
    /// The open character: loads its card rules and fills `{{char}}`.
    pub character: Option<String>,
    /// The user; fills `{{user}}`.
    pub user_name: Option<String>,
    /// The selected chat-completion preset, by file name.
    pub preset: Option<String>,
    /// A chat of the character, by file name: its messages feed the chat
    /// macros and `chat_metadata.variables` are the local variables.
    pub chat: Option<String>,
}

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct RegexApplyRequest {
    pub text: String,
    pub placement: RegexPlacementName,
    /// `display` when omitted.
    pub target: Option<RegexTargetName>,
    /// Distance from the newest message; omitted means no depth window.
    pub depth: Option<usize>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub streaming: bool,
    #[serde(flatten)]
    pub scope: ChatScope,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
pub struct RegexSourceCounts {
    pub global: usize,
    pub preset: usize,
    pub character: usize,
}

#[derive(Debug, Serialize, TS)]
pub struct RegexApplyResponse {
    pub text: String,
    /// Whether at least one rule replaced something.
    pub changed: bool,
    pub runs: Vec<ScriptRun>,
    pub sources: RegexSourceCounts,
    /// Stored entries that could not be read and were skipped.
    pub malformed: usize,
}

/// The stored file stem of a character card from its avatar filename.
pub(crate) fn character_storage_stem(avatar: &str, fallback: &str) -> String {
    let stem = avatar
        .get(avatar.len().saturating_sub(4)..)
        .filter(|suffix| suffix.eq_ignore_ascii_case(".png"))
        .and_then(|_| avatar.get(..avatar.len() - 4))
        .filter(|stem| !stem.is_empty())
        .unwrap_or(fallback);
    stem.to_string()
}

/// The rules and the macros that apply to the chat a request describes.
pub(crate) struct Resolved {
    pub scripts: ScriptSet,
    /// Stored rule entries that could not be read and were skipped.
    pub malformed: usize,
    /// The macro environment, shared so that variable changes add up.
    pub macros: Arc<SharedMacros>,
    /// The open character's card, when the scope names one.
    pub card: Option<CharacterDto>,
    /// The chat, when the scope names one.
    pub chat: Option<ChatDto>,
}

/// Resolves the scope of a request: which rules apply, and the macro
/// environment they and the renderer expand with.
pub(crate) async fn resolve(state: &AppState, scope: &ChatScope) -> Result<Resolved, ApiError> {
    let document = state
        .services
        .settings_service
        .sillytavern_document()
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;
    let settings = RegexSettings::from_document(&document);
    let facts = SettingsFacts::from_document(&document);

    let mut card = None;
    let mut card_json = None;
    let mut storage_stem = None;
    if let Some(name) = scope.character.as_deref() {
        let loaded = state
            .services
            .character_service
            .get_character(name)
            .await
            .map_err(|error| {
                ApiError::from(error).with_context(&format!("Failed to load character {name}"))
            })?;
        card_json = Some((
            loaded.avatar.clone(),
            json!({ "data": { "extensions": loaded.extensions } }),
        ));
        storage_stem = Some(character_storage_stem(&loaded.avatar, name));
        card = Some(loaded);
    }

    let mut chat = None;
    if let (Some(character), Some(file)) = (storage_stem.as_deref(), scope.chat.as_deref()) {
        let requested = scope.character.as_deref().unwrap_or(character);
        let loaded = match state.services.chat_service.get_chat(character, file).await {
            Ok(chat) => chat,
            // Clients address chats by the character name they created them
            // with, which can differ from the card's storage stem.
            Err(ApplicationError::NotFound(_)) if requested != character => state
                .services
                .chat_service
                .get_chat(requested, file)
                .await
                .map_err(|error| {
                    ApiError::from(error)
                        .with_context(&format!("Failed to load chat {requested}/{file}"))
                })?,
            Err(error) => {
                return Err(ApiError::from(error)
                    .with_context(&format!("Failed to load chat {character}/{file}")));
            }
        };
        chat = Some(loaded);
    }

    let mut preset = None;
    if let Some(name) = scope.preset.as_deref() {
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
        card_json
            .as_ref()
            .map(|(avatar, card)| CharacterRegex {
                avatar: avatar.as_str(),
                card,
            }),
        preset.as_ref().map(|data| PresetRegex {
            api_id: CHAT_COMPLETION_API_ID,
            name: scope.preset.as_deref().unwrap_or_default(),
            preset: data,
        }),
    );

    let mut environment = MacroService::environment(
        &facts,
        card.as_ref(),
        chat.as_ref(),
        MacroService::now(),
        SystemExtras::default(),
    );
    // The request may name the user itself.
    if let Some(user) = scope.user_name.as_deref()
        && !user.is_empty()
    {
        environment.names.user = user.to_string();
    }

    Ok(Resolved {
        scripts: set,
        malformed: settings.malformed,
        macros: MacroService::shared(environment),
        card,
        chat,
    })
}

/// The variables of a resolved scope, as they stand after any expansion ran.
pub(crate) fn variables_of(macros: &SharedMacros) -> VariablesResponse {
    let variables = macros.environment().variables;
    VariablesResponse {
        local: variables.local,
        global: variables.global,
    }
}

impl RegexSourceCounts {
    pub(crate) fn of(set: &ScriptSet) -> Self {
        Self {
            global: set.global.len(),
            preset: set.preset.len(),
            character: set.character.len(),
        }
    }
}

/// A request body that did not parse becomes the API's own error shape.
pub(crate) fn body_error(rejection: JsonRejection) -> ApiError {
    ApiError::bad_request(format!("Invalid request body: {rejection}"))
}

pub(crate) fn changed(runs: &[ScriptRun]) -> bool {
    runs.iter()
        .any(|run| matches!(&run.state, RunState::Applied { replacements } if *replacements > 0))
}

/// `POST /api/v1/regex/apply`
pub async fn apply(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<RegexApplyRequest>, JsonRejection>,
) -> Result<Json<RegexApplyResponse>, ApiError> {
    log_api("regex_apply");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let resolved = resolve(&state, &request.scope).await?;
    let sources = RegexSourceCounts::of(&resolved.scripts);

    let regex_request = RegexRequest {
        text: request.text,
        placement: request.placement.into(),
        target: request.target.map(RegexTarget::from).unwrap_or(RegexTarget::Display),
        stage: RegexStage::Text,
        depth: request.depth,
        streaming: request.streaming,
        character_name: request.scope.character,
        user_name: request.scope.user_name,
        author_name: None,
        macros: Some(Arc::clone(&resolved.macros) as Arc<dyn MacroExpander>),
    };
    let outcome = state
        .services
        .regex_service
        .apply(Arc::new(resolved.scripts.into_scripts()), regex_request)
        .await
        .map_err(ApiError::from)?;

    Ok(Json(RegexApplyResponse {
        changed: changed(&outcome.runs),
        runs: outcome.runs,
        text: outcome.text,
        sources,
        malformed: resolved.malformed,
    }))
}

/// Lets the compiler prove the wire shapes.
#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn placement_and_target_names_match_the_domain_codes() {
        assert_eq!(RegexPlacement::from(RegexPlacementName::AiOutput), RegexPlacement::AiOutput);
        assert_eq!(RegexPlacement::from(RegexPlacementName::UserInput).code(), 1);
        assert_eq!(RegexTarget::from(RegexTargetName::Prompt), RegexTarget::Prompt);
    }

    #[test]
    fn a_request_reads_its_scope_and_defaults() {
        let request: RegexApplyRequest = serde_json::from_value(json!({
            "text": "hi",
            "placement": "ai_output",
            "depth": 3,
            "character": "Alice",
            "preset": "Default"
        }))
        .unwrap();
        assert_eq!(request.target, None);
        assert_eq!(request.depth, Some(3));
        assert!(!request.streaming);
        assert_eq!(request.scope, ChatScope {
            character: Some("Alice".to_string()),
            user_name: None,
            preset: Some("Default".to_string()),
            chat: None,
        });
    }

    #[test]
    fn unknown_names_are_rejected() {
        assert!(serde_json::from_value::<RegexApplyRequest>(json!({ "text": "hi", "placement": "display" })).is_err());
    }

    #[test]
    fn the_response_serializes_with_every_rule() {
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
        assert!(changed(&response.runs));
        assert!(!changed(&[ScriptRun {
            id: None,
            name: "x".to_string(),
            state: RunState::Unmatched
        }]));
    }
}
