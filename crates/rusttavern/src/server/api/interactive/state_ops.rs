//! DTOs and state/event/metadata helpers for the interactive HTTP API.
//!
//! Kept in a sibling module so `interactive/mod.rs` stays focused on the thin
//! Axum handlers. Every public item is re-exported from `server::api::interactive`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use tt_application::errors::ApplicationError;
use tt_application::services::chat_recall_service::RecallHit;
use tt_application::services::chat_state_service::{self, ChatInteractiveState, ReactionMode, WidgetEvent};
use tt_application::services::pi_tools::PiToolDefinition;
use tt_domain::dice::DiceRollResult;

use crate::app::AppState;
use crate::app::events::EventBus;
use crate::server::api::ApiError;

/// Namespace inside `chat_metadata.extensions` holding RustTavern state.
const RUSTTAVERN_NAMESPACE: &str = "rusttavern";

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct DiceRollRequest {
    pub formula: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub dc: Option<i64>,
    #[serde(default)]
    pub target_under: Option<i64>,
    #[serde(default)]
    pub secret: Option<bool>,
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub chat: Option<String>,
    /// When `true`, also appends a `dice_rolled` widget event to the chat.
    #[serde(default)]
    pub record_event: Option<bool>,
}

#[derive(Debug, Serialize, TS)]
pub struct DiceRollResponse {
    pub result: DiceRollResult,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub widget_event: Option<WidgetEvent>,
}

#[derive(Debug, Serialize, TS)]
pub struct ToolsListResponse {
    pub tools: Vec<PiToolDefinition>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct InteractiveStateQuery {
    pub character: Option<String>,
    pub chat: Option<String>,
}

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct WidgetEventsQuery {
    pub character: Option<String>,
    pub chat: Option<String>,
    #[serde(default)]
    pub pending_only: Option<bool>,
}

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct InteractiveStatePatchRequest {
    pub character: String,
    pub chat: String,
    #[serde(default)]
    pub patch: Option<Value>,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub reaction_mode: Option<ReactionMode>,
}

#[derive(Debug, Deserialize, TS)]
pub struct InteractiveStateRollbackRequest {
    pub character: String,
    pub chat: String,
    pub target_version: u64,
}

#[derive(Debug, Serialize, TS)]
pub struct WidgetEventsResponse {
    pub reaction_mode: ReactionMode,
    pub events: Vec<WidgetEvent>,
}

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct WidgetEventRecordRequest {
    pub character: String,
    pub chat: String,
    pub source: String,
    pub event: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub state_patch: Option<Value>,
    #[serde(default)]
    pub reaction: Option<ReactionMode>,
}

#[derive(Debug, Serialize, TS)]
pub struct WidgetEventRecordResponse {
    pub event: WidgetEvent,
    pub effective_reaction: ReactionMode,
    pub state: ChatInteractiveState,
}

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct WidgetEventsConsumeRequest {
    pub character: String,
    pub chat: String,
    #[serde(default)]
    pub event_ids: Option<Vec<String>>,
}

#[derive(Debug, Serialize, TS)]
pub struct WidgetEventsConsumeResponse {
    pub consumed: Vec<WidgetEvent>,
    pub remaining_pending: usize,
}

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct ChatRecallRequest {
    pub character: String,
    pub chat: String,
    pub query: String,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub exclude_last: Option<usize>,
}

#[derive(Debug, Serialize, TS)]
pub struct ChatRecallResponse {
    pub hits: Vec<RecallHit>,
}

/// Extensions map of a `ChatDto.chat_metadata` value, empty when absent.
pub(crate) fn extensions_from_metadata(metadata: &Value) -> HashMap<String, Value> {
    metadata
        .get("extensions")
        .and_then(Value::as_object)
        .map(|extensions| {
            extensions
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// Read the interactive state stored in `chat_metadata.extensions`.
pub(crate) fn interactive_state_from_metadata(metadata: &Value) -> ChatInteractiveState {
    chat_state_service::read_interactive_state(&extensions_from_metadata(metadata))
}

/// Persist `interactive` under `chat_metadata.extensions.rusttavern`,
/// preserving the sibling keys already stored in that namespace.
pub(crate) async fn persist_interactive_state(
    state: &AppState,
    character: &str,
    chat: &str,
    interactive: &ChatInteractiveState,
) -> Result<(), ApplicationError> {
    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(character, chat)
        .await?;
    let existing = metadata.pointer("/extensions/rusttavern").cloned();
    let value = chat_state_service::write_interactive_state_value(existing.as_ref(), interactive);
    state
        .services
        .chat_service
        .set_character_chat_metadata_extension(character, chat, RUSTTAVERN_NAMESPACE, value)
        .await
}

/// Publish the compact state snapshot on the global event bus.
pub(crate) fn publish_state_updated(
    events: &EventBus,
    character: &str,
    chat: &str,
    interactive: &ChatInteractiveState,
) {
    events.publish(
        "chat_state_updated",
        json!({
            "character": character,
            "chat": chat,
            "version": interactive.version,
            "reaction_mode": interactive.reaction_mode,
            "state": interactive.state,
        }),
    );
}

pub(crate) fn publish_widget_event(
    events: &EventBus,
    character: &str,
    chat: &str,
    event: &WidgetEvent,
) {
    events.publish(
        "widget_event_recorded",
        json!({
            "character": character,
            "chat": chat,
            "event": event,
        }),
    );
}

pub(crate) fn new_event_id() -> String {
    format!("evt-{}", uuid::Uuid::new_v4().simple())
}

pub(crate) fn now_timestamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub(crate) fn non_empty(value: &str, field: &str) -> Result<String, ApiError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(ApiError::bad_request(format!("{field} is required")))
    } else {
        Ok(trimmed.to_string())
    }
}

pub(crate) fn query_locator(
    character: Option<&str>,
    chat: Option<&str>,
) -> Result<(String, String), ApiError> {
    let character = character
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("character is required"))?;
    let chat = chat
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("chat is required"))?;
    Ok((character.to_string(), chat.to_string()))
}

pub(crate) async fn load_state(
    state: &AppState,
    character: &str,
    chat: &str,
) -> Result<ChatInteractiveState, ApiError> {
    let metadata = state
        .services
        .chat_service
        .get_character_chat_metadata(character, chat)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!(
                "Failed to load chat metadata {character}/{chat}"
            ))
        })?;
    Ok(interactive_state_from_metadata(&metadata))
}

pub(crate) fn persist_error<'a>(
    character: &'a str,
    chat: &'a str,
) -> impl FnOnce(ApplicationError) -> ApiError + 'a {
    move |error| {
        ApiError::from(error).with_context(&format!(
            "Failed to save interactive state for {character}/{chat}"
        ))
    }
}
