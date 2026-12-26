//! `/api/v1/render` — one message the way the page will show it.
//!
//! The same rules and scope as [`super::regex::apply`], with Markdown,
//! code-block marking and sanitising on top. Chat messages take this path
//! inside the app; the endpoint exposes it so the renderer can be checked
//! from outside (a snapshot to open in a browser, the debug view behind a
//! message) without writing anything.

use std::sync::Arc;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use tt_application::services::message_renderer::{RenderRequest, RenderedMessage};
use tt_application::services::regex_service::{MacroExpander, ScriptRun};

use super::regex::{ChatScope, RegexPlacementName, RegexSourceCounts, body_error, changed, resolve};
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct RenderRequestDto {
    /// What the message says: its display text when it has one, else its text.
    pub text: String,
    pub placement: RegexPlacementName,
    /// Who wrote it; only trim strings in rules may name them.
    #[serde(default)]
    pub author_name: Option<String>,
    /// Distance from the newest non-system message; omit for system messages.
    #[serde(default)]
    pub depth: Option<usize>,
    /// The first message of the chat skips the rules.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub is_first: bool,
    /// System messages skip the rules.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub is_system: bool,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub streaming: bool,
    #[serde(flatten)]
    pub scope: ChatScope,
}

#[derive(Debug, Serialize, TS)]
pub struct RenderResponse {
    /// Safe HTML for the page; HTML documents in code blocks carry `data-render="html"`.
    pub html: String,
    /// The text after the rules ran, before Markdown.
    pub text: String,
    /// Whether at least one rule replaced something.
    pub changed: bool,
    pub runs: Vec<ScriptRun>,
    pub sources: RegexSourceCounts,
    /// Stored rule entries that could not be read and were skipped.
    pub malformed: usize,
    /// `false` when the message skipped the rules.
    pub rules_applied: bool,
}

impl RenderResponse {
    fn new(rendered: RenderedMessage, sources: RegexSourceCounts, malformed: usize) -> Self {
        Self {
            html: rendered.html,
            changed: changed(&rendered.runs),
            runs: rendered.runs,
            text: rendered.text,
            sources,
            malformed,
            rules_applied: rendered.rules_applied,
        }
    }
}

/// `POST /api/v1/render`
pub async fn render(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<RenderRequestDto>, JsonRejection>,
) -> Result<Json<RenderResponse>, ApiError> {
    log_api("render_message");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let resolved = resolve(&state, &request.scope).await?;
    let sources = RegexSourceCounts::of(&resolved.scripts);

    let rendered = state
        .services
        .message_renderer
        .render(
            Arc::new(resolved.scripts.into_scripts()),
            RenderRequest {
                text: request.text,
                placement: request.placement.into(),
                depth: request.depth,
                is_first: request.is_first,
                is_system: request.is_system,
                streaming: request.streaming,
                character_name: request.scope.character,
                user_name: request.scope.user_name,
                author_name: request.author_name,
                macros: Some(Arc::clone(&resolved.macros) as Arc<dyn MacroExpander>),
            },
        )
        .await
        .map_err(ApiError::from)?;

    Ok(Json(RenderResponse::new(rendered, sources, resolved.malformed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_reads_its_flags_and_scope() {
        let request: RenderRequestDto = serde_json::from_value(serde_json::json!({
            "text": "hi",
            "placement": "ai_output",
            "is_first": true,
            "character": "Alice"
        }))
        .unwrap();
        assert!(request.is_first);
        assert!(!request.is_system && !request.streaming);
        assert_eq!(request.depth, None);
        assert_eq!(request.scope.character.as_deref(), Some("Alice"));
    }
}
