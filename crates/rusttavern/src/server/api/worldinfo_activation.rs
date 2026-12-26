//! `POST /api/v1/worldinfo/activate` — which world info entries fire for a
//! chat, and where their text goes.
//!
//! The debug view of the scan, and the way the app itself will call it from
//! prompt assembly. Nothing is saved: the timed effects the scan would store
//! come back in the response.

use std::sync::Arc;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_application::services::regex_service::MacroContext;
use tt_application::services::world_info_activation::{
    Activation, ChatLine, GlobalScanData, Hooks, LoreBooks, ScanRequest, TimedEffectsState,
    activate, collect_entries, estimate_tokens, scan_messages,
};
use tt_domain::models::regex_script::{RegexContext, RegexPlacement, RegexScript};
use tt_domain::models::world_info::WorldInfo;
use tt_domain::models::world_info_entry::WorldInfoSettings;

use super::regex::{ChatScope, body_error, resolve};
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

const DEFAULT_CONTEXT: f64 = 4096.0;

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct ActivateRequest {
    #[serde(flatten)]
    pub scope: ChatScope,
    /// Read the timed effects without acting on them.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub dry_run: bool,
    /// `normal` (the default), `continue`, `impersonate`, `swipe`,
    /// `regenerate` or `quiet`.
    #[serde(default = "normal_trigger")]
    #[ts(optional = nullable)]
    pub trigger: String,
    /// Texts to scan instead of the chat's messages, oldest first.
    #[serde(default)]
    pub messages: Option<Vec<String>>,
    /// What the budget is a share of; the model's context when omitted.
    #[serde(default)]
    pub max_context: Option<f64>,
}

fn normal_trigger() -> String {
    "normal".to_string()
}

#[derive(Debug, Serialize, TS)]
pub struct ActivateResponse {
    #[serde(flatten)]
    pub activation: Activation,
    /// The settings the scan ran with.
    pub settings: WorldInfoSettings,
    /// How many entries were in scope.
    pub entries_in_scope: usize,
}

/// `POST /api/v1/worldinfo/activate`
pub async fn activate_world_info(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<ActivateRequest>, JsonRejection>,
) -> Result<Json<ActivateResponse>, ApiError> {
    log_api("worldinfo_activate");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let resolved = resolve(&state, &request.scope).await?;
    let document = state
        .services
        .settings_service
        .sillytavern_document()
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;

    let (activation, settings, entries_in_scope) =
        activation(&state, &resolved, &document, request.messages.as_deref(), &request.trigger, request.max_context, request.dry_run).await?;

    Ok(Json(ActivateResponse {
        activation,
        settings,
        entries_in_scope,
    }))
}

/// Runs the world info scan for a chat: what fires, and where it goes.
///
/// Shared by the activation endpoint and prompt assembly. `messages` scans
/// texts of the caller's choosing instead of the chat's own.
pub(crate) async fn activation(
    state: &crate::app::AppState,
    resolved: &super::regex::Resolved,
    document: &Value,
    messages: Option<&[String]>,
    trigger: &str,
    max_context: Option<f64>,
    dry_run: bool,
) -> Result<(Activation, WorldInfoSettings, usize), ApiError> {
    let settings = WorldInfoSettings::from_document(document);
    let books = load_books(state, document, resolved.card.as_ref(), resolved.chat.as_ref()).await?;
    let entries = Arc::new(collect_entries(&books, settings.character_strategy));
    let scripts: Arc<Vec<RegexScript>> = Arc::new(resolved.scripts.clone().into_scripts());

    let scan = GlobalScanData {
        persona_description: resolved.macros.environment().persona.description,
        character_description: resolved.card.as_ref().map(|card| card.description.clone()).unwrap_or_default(),
        character_personality: resolved.card.as_ref().map(|card| card.personality.clone()).unwrap_or_default(),
        character_depth_prompt: resolved
            .card
            .as_ref()
            .and_then(|card| card.extensions.as_ref())
            .and_then(|extensions| extensions.get("depth_prompt"))
            .and_then(|depth| depth.get("prompt"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        scenario: resolved.card.as_ref().map(|card| card.scenario.clone()).unwrap_or_default(),
        creator_notes: resolved.card.as_ref().map(|card| card.creator_notes.clone()).unwrap_or_default(),
        trigger: trigger.to_string(),
    };

    let messages: Vec<String> = match (messages, resolved.chat.as_ref()) {
        (Some(given), _) => given.to_vec(),
        (None, Some(chat)) => {
            let lines: Vec<ChatLine<'_>> = chat
                .messages
                .iter()
                .map(|message| ChatLine {
                    name: &message.name,
                    mes: &message.mes,
                    is_system: message.is_system,
                })
                .collect();
            scan_messages(&lines, settings.include_names)
        }
        (None, None) => Vec::new(),
    };
    let chat_length = resolved.chat.as_ref().map_or(messages.len(), |chat| chat.messages.len());
    let timed = resolved
        .chat
        .as_ref()
        .and_then(|chat| chat.chat_metadata.get("timedWorldInfo"))
        .map(TimedEffectsState::from_metadata)
        .unwrap_or_default();
    let character_file_name = resolved.card.as_ref().map(|card| card.avatar.clone());
    let character_tags: Vec<String> = resolved.card.as_ref().map(|card| card.tags.clone()).unwrap_or_default();
    let max_context = max_context.unwrap_or(DEFAULT_CONTEXT);

    let scan_request = ScanRequest {
        messages: &messages,
        entries: &entries,
        settings: &settings,
        timed_effects: &timed,
        chat_length,
        scan,
        character_file_name: character_file_name.as_deref(),
        character_tags: &character_tags,
        injects: &[],
        max_context,
        dry_run,
    };

    let macros = Arc::clone(&resolved.macros);
    let engine = state.services.regex_service.engine();
    let expand = |text: &str| macros.expand(text, None);
    let count = estimate_tokens;
    let prompt_scripts = Arc::clone(&scripts);
    let prompt_macros = Arc::clone(&macros);
    let prompt_rules = move |text: &str, depth: Option<usize>| {
        let context = RegexContext::prompt(RegexPlacement::WorldInfo, depth.unwrap_or(0));
        engine
            .apply_with(&prompt_scripts, text, &context, MacroContext::default(), prompt_macros.as_ref())
            .text
    };
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos() as u64)
        .unwrap_or(0x9E3779B97F4A7C15)
        | 1;
    let mut random = move || {
        // xorshift64*: no dependency, good enough for a die roll.
        seed ^= seed >> 12;
        seed ^= seed << 25;
        seed ^= seed >> 27;
        let result = seed.wrapping_mul(0x2545F4914F6CDD1D);
        (result >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut hooks = Hooks {
        expand_macros: &expand,
        count_tokens: &count,
        prompt_rules: &prompt_rules,
        random: &mut random,
    };
    let entries_in_scope = entries.len();
    let activation = activate(&scan_request, &mut hooks);
    Ok((activation, settings, entries_in_scope))
}

/// The books in scope: the globally selected ones, the character's, the
/// chat's and the persona's.
async fn load_books(
    state: &crate::app::AppState,
    document: &Value,
    card: Option<&tt_application::dto::character_dto::CharacterDto>,
    chat: Option<&tt_application::dto::chat_dto::ChatDto>,
) -> Result<LoreBooks, ApiError> {
    let strings = |value: Option<&Value>| {
        value
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_str).map(str::to_string).collect())
            .unwrap_or_default()
    };
    let load = |names: Vec<String>| async move {
        let mut books = Vec::new();
        for name in names {
            let data = state.services.world_info_service.get_world_info(&name).await?;
            books.push((
                name.clone(),
                WorldInfo {
                    name,
                    data,
                },
            ));
        }
        Ok::<_, ApiError>(books)
    };

    let global = load(strings(document.get("world_info"))).await?;

    let mut character_names: Vec<String> = Vec::new();
    if let Some(extensions) = card.and_then(|card| card.extensions.as_ref())
        && let Some(world) = extensions.get("world").and_then(Value::as_str)
    {
        character_names.push(world.to_string());
    }
    if let Some(extra) = document
        .pointer("/extension_settings/world_info/charLore")
        .and_then(Value::as_array)
        && let Some(file_name) = card.map(|card| card.avatar.clone())
        && let Some(avatar) = file_name.rsplit_once('.').map(|(stem, _)| stem.to_string())
    {
        for entry in extra {
            let matches_character = entry.get("name").and_then(Value::as_str) == Some(avatar.as_str());
            if matches_character {
                character_names.extend(strings(entry.get("extraBooks")));
            }
        }
    }
    let character = load(character_names).await?;

    let chat_book: Option<(String, WorldInfo)> = async {
        match chat.and_then(|chat| chat.chat_metadata.get("world_info")).and_then(Value::as_str) {
            Some(name) => {
                let data = state.services.world_info_service.get_world_info(name).await?;
                Ok(Some((name.to_string(), WorldInfo { name: name.to_string(), data })))
            }
            None => Ok::<_, ApiError>(None),
        }
    }
    .await?;
    let persona_book: Option<(String, WorldInfo)> = async {
        match document
            .pointer("/power_user/persona_description_lorebook")
            .and_then(Value::as_str)
        {
            Some(name) => {
                let data = state.services.world_info_service.get_world_info(name).await?;
                Ok(Some((name.to_string(), WorldInfo { name: name.to_string(), data })))
            }
            None => Ok::<_, ApiError>(None),
        }
    }
    .await?;

    Ok(LoreBooks {
        global,
        character,
        chat: chat_book,
        persona: persona_book,
    })
}
