//! `/api/v1/generation/*` — starting, aborting, inspecting and branching a
//! generation.
//!
//! `start` assembles the prompt with the same code as
//! `POST /api/v1/prompt/assemble`, builds the gateway request, opens the
//! stream id and hands the run to [`GenerationService`]. Frames travel over
//! `GET /api/v1/stream/{id}` (replayed from the service for late
//! subscribers) and the global feed gets `generation_started`,
//! `message_updated` and `generation_done`.

mod host_bridge;
mod start;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State, rejection::JsonRejection};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_application::services::generation::calibration::Calibration;
use tt_application::services::generation::{
    AutoRetryConfig, GenerationStatus, Operation, ToolCallOutcome,
};
use tt_application::services::prompt_assembly::ChatAttachment;

use super::regex::{ChatScope, body_error};
use super::sync_events;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;
pub(crate) use host_bridge::open_generation_sink;
pub(crate) use start::start_for;

#[cfg(test)]
use std::sync::Mutex;
#[cfg(test)]
use std::time::Duration;
#[cfg(test)]
use super::interactive;
#[cfg(test)]
use host_bridge::{HostPiToolExecutor, pending_widget_event_ids, resolve_enabled_tools};
#[cfg(test)]
use tt_application::services::generation::ToolExecutor;
#[cfg(test)]
use start::{is_first_reply, user_message_content, validate_request};

fn normal_operation() -> String {
    "normal".to_string()
}

/// `POST /api/v1/generation/start`
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct GenerationStartRequest {
    #[serde(flatten)]
    pub scope: ChatScope,
    /// `normal` when omitted.
    #[serde(default = "normal_operation")]
    #[ts(optional = nullable)]
    pub operation: String,
    /// A user message to append before the prompt is assembled (normal only).
    #[serde(default)]
    pub text: Option<String>,
    /// Image and text attachments appended with the user message.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub attachments: Vec<ChatAttachment>,
    #[serde(default)]
    pub quiet_prompt: Option<String>,
    #[serde(default)]
    pub max_context: Option<usize>,
    #[serde(default)]
    pub max_reply: Option<usize>,
    /// The id of both the generation and its stream; a UUID when omitted.
    #[serde(default)]
    pub stream_id: Option<String>,
    /// Turn on the built-in Pi tools (for example `roll_dice`, `update_state`).
    #[serde(default)]
    pub enable_tools: Option<bool>,
    /// The built-in tools to offer; empty with `enable_tools: true` means all.
    #[serde(default)]
    pub enabled_tools: Option<Vec<String>>,
    /// OpenAI-format tool schemas executed by the host extension; calls that
    /// are not local are delegated back to the client.
    #[serde(default)]
    pub delegated_tools: Vec<Value>,
    /// Tool rounds allowed before the final answer (default 4, clamped 1..=8).
    #[serde(default)]
    pub max_tool_rounds: Option<usize>,
    /// Mark the pending widget events that entered the prompt consumed after a
    /// successful reply (default true, normal generation only).
    #[serde(default)]
    pub consume_widget_events: Option<bool>,
    /// Per-request auto-retry override; defaults to `rusttavern_auto_retry`.
    #[serde(default)]
    pub auto_retry: Option<AutoRetryConfig>,
}

#[derive(Debug, Serialize, TS)]
pub struct GenerationStartResponse {
    pub generation_id: String,
    pub stream_id: String,
    pub operation: Operation,
    pub status: &'static str,
    pub estimated_prompt_tokens: usize,
    pub calibration: Calibration,
}

/// `POST /api/v1/generation/abort`
#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct GenerationAbortRequest {
    #[serde(default)]
    pub generation_id: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct GenerationAbortResponse {
    pub aborted: bool,
    pub generation_id: Option<String>,
}

/// `POST /api/v1/generation/branch`
#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct GenerationBranchRequest {
    pub character: String,
    pub chat: String,
    #[serde(default)]
    pub upto: Option<usize>,
    #[serde(default)]
    pub swipe_id: Option<usize>,
}

#[derive(Debug, Serialize, TS)]
pub struct GenerationBranchResponse {
    pub chat: String,
}

/// `POST /api/v1/generation/{id}/tool-result` — settles a delegated tool call.
#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct ToolResultSubmitRequest {
    pub call_id: String,
    pub ok: bool,
    pub content: String,
    #[serde(default)]
    pub data: Value,
    #[serde(default)]
    pub card_kind: Option<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct ToolResultSubmitResponse {
    pub accepted: bool,
}

/// `POST /api/v1/generation/start`
pub async fn start(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    payload: Result<Json<GenerationStartRequest>, JsonRejection>,
) -> Result<Json<GenerationStartResponse>, ApiError> {
    log_api("generation_start");
    let Json(body) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let client_id = sync_events::client_id(&headers);
    start_for(&server, &state, body, client_id).await.map(Json)
}

/// `POST /api/v1/generation/abort`
pub async fn abort(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<GenerationAbortRequest>, JsonRejection>,
) -> Result<Json<GenerationAbortResponse>, ApiError> {
    log_api("generation_abort");
    let Json(body) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let requested = body
        .generation_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string);
    let (aborted, generation_id) = match requested {
        Some(id) => {
            let aborted = state.services.generation_service.abort(&id);
            (aborted, Some(id))
        }
        None => {
            let id = state.services.generation_service.abort_active();
            (id.is_some(), id)
        }
    };
    Ok(Json(GenerationAbortResponse { aborted, generation_id }))
}

/// `GET /api/v1/generation/{id}`
pub async fn status(
    State(server): State<Arc<ServerState>>,
    Path(id): Path<String>,
) -> Result<Json<GenerationStatus>, ApiError> {
    log_api("generation_status");
    let state = app_state(&server).await?;
    state
        .services
        .generation_service
        .status(&id)
        .map(Json)
        .ok_or_else(|| ApiError::not_found(format!("Generation not found: {id}")))
}

/// `POST /api/v1/generation/branch`
pub async fn branch(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<GenerationBranchRequest>, JsonRejection>,
) -> Result<Json<GenerationBranchResponse>, ApiError> {
    log_api("generation_branch");
    let Json(body) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let chat = state
        .services
        .generation_service
        .branch(&body.character, &body.chat, body.upto, body.swipe_id)
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to branch chat"))?;
    Ok(Json(GenerationBranchResponse { chat }))
}

/// `POST /api/v1/generation/{id}/tool-result`
pub async fn tool_result(
    State(server): State<Arc<ServerState>>,
    Path(id): Path<String>,
    payload: Result<Json<ToolResultSubmitRequest>, JsonRejection>,
) -> Result<Json<ToolResultSubmitResponse>, ApiError> {
    log_api("generation_tool_result");
    let Json(body) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    if body.call_id.trim().is_empty() {
        return Err(ApiError::bad_request("call_id is required"));
    }
    let accepted = state
        .services
        .generation_service
        .submit_tool_result(
            &id,
            &body.call_id,
            ToolCallOutcome {
                ok: body.ok,
                content: body.content,
                data: body.data,
                card_kind: body.card_kind,
            },
        )
        .map_err(|error| {
            ApiError::from(error)
                .with_context(&format!("Failed to submit tool result for {id}"))
        })?;
    Ok(Json(ToolResultSubmitResponse { accepted }))
}
