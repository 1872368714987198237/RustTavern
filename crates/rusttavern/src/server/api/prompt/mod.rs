//! `POST /api/v1/prompt/assemble` — the chat-completion prompt for a chat,
//! assembled the way the legacy frontend did it, shown message by message.
//!
//! Also the function the generation path calls: [`assemble_for_generation`].

use std::sync::Arc;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_application::services::generation::calibration::Calibration;
use tt_application::services::prompt_assembly::AssembledPrompt;

pub use tt_application::services::prompt_assembly::breakdown::{
    MessageKey, PromptTokenBreakdown, compute_breakdown, message_key,
};
#[cfg(test)]
pub use tt_application::services::prompt_assembly::breakdown::{TokenBucket, token_bucket};
pub use tt_application::services::prompt_assembly::inspect::{
    MacroEffectInspect, PresetEntryInspector, RecordingMacroExpander, RegexEffectInspect,
    WorldInfoEntryInspector, build_wire_payload_preview, effective_prompt_overrides,
    inspect_preset_entries, inspect_world_info, regex_placement_label, truncate_preview,
};
#[cfg(test)]
pub use tt_application::services::prompt_assembly::inspect::PromptOverride;

use super::regex::{ChatScope, body_error};
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

mod counter;
mod notes;
mod orchestrate;

#[cfg(test)]
use tt_application::services::generation::calibration;
#[cfg(test)]
use tt_application::services::prompt_assembly::ChatCompletionSettings;

#[cfg(test)]
pub(crate) use counter::ModelTokenCounter;
#[cfg(test)]
pub(crate) use notes::{assistant_system_prompt_override, author_note, fold_attachments, role_code};
pub(crate) use orchestrate::{assemble_for, assemble_for_generation};

/// Everything the generation path needs from one assembly: the prompt, the
/// resolved scope, the settings document, the chat-completion settings and the
/// calibration the counts used. Nothing is re-read twice.
// The generation path reads the remaining fields; this assembly only exposes them.
#[allow(dead_code)]
pub(crate) struct PreparedAssembly {
    pub response: AssembleResponse,
    pub resolved: super::regex::Resolved,
    pub document: Value,
    pub chat_settings: tt_application::services::prompt_assembly::ChatCompletionSettings,
    pub calibration: Calibration,
    /// The assembled prompt's unscaled token count: what calibration divides
    /// the API's reported usage by.
    pub raw_prompt_tokens: usize,
}

#[derive(Debug, Deserialize, TS)]
#[ts(as = "AssembleBodyShape")]
pub struct AssembleBody {
    #[serde(flatten)]
    pub scope: ChatScope,
    /// A chat-completion preset by name; the selected one when omitted.
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default = "normal_type")]
    pub generation_type: String,
    /// Messages in place of the chat's, oldest first.
    #[serde(default)]
    pub messages: Option<Vec<BodyMessage>>,
    #[serde(default)]
    pub max_context: Option<usize>,
    #[serde(default)]
    pub max_reply: Option<usize>,
}

/// TypeScript wire shape of [`AssembleBody`]. Its `preset` field wins over the
/// flattened [`ChatScope`]'s `preset` during deserialization, so the generated
/// type carries only one `preset` (and the remaining scope fields inlined).
// Only read by the derived `TS` impl, which `dead_code` does not count.
#[allow(dead_code)]
#[derive(TS)]
#[ts(optional_fields = nullable)]
struct AssembleBodyShape {
    character: Option<String>,
    user_name: Option<String>,
    preset: Option<String>,
    chat: Option<String>,
    #[ts(optional = nullable)]
    generation_type: String,
    messages: Option<Vec<BodyMessage>>,
    max_context: Option<usize>,
    max_reply: Option<usize>,
}

fn normal_type() -> String {
    "normal".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[ts(optional_fields = nullable)]
pub struct BodyMessage {
    #[serde(default = "assistant_role")]
    #[ts(optional = nullable)]
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub name: Option<String>,
}

fn assistant_role() -> String {
    "assistant".to_string()
}

#[derive(Debug, Serialize, TS)]
pub struct AssembleResponse {
    #[serde(flatten)]
    pub prompt: AssembledPrompt,
    /// `tokenizer` when the model's tokenizer counted, `estimate` when it
    /// could not be loaded and the character-based estimate stood in.
    pub counting: &'static str,
    pub preset: String,
    pub generation_type: String,
    /// The connection's token-usage calibration the counts were scaled by.
    pub calibration: Calibration,
    #[serde(default)]
    pub breakdown: PromptTokenBreakdown,
    #[serde(default)]
    pub preset_entries: Vec<PresetEntryInspector>,
    #[serde(default)]
    pub world_info_entries: Vec<WorldInfoEntryInspector>,
    #[serde(default)]
    pub macro_effects: Vec<MacroEffectInspect>,
    #[serde(default)]
    pub regex_effects: Vec<RegexEffectInspect>,
    #[serde(default)]
    pub wire_payload_preview: Value,
}

/// `POST /api/v1/prompt/assemble`
pub async fn assemble(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<AssembleBody>, JsonRejection>,
) -> Result<Json<AssembleResponse>, ApiError> {
    log_api("prompt_assemble");
    let Json(body) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let response = assemble_for(&state, &body).await?;
    Ok(Json(response))
}

#[cfg(test)]
mod tests;
