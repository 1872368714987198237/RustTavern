//! `/api/v1/macros/expand` — expand the macros in a text for a given scope.
//!
//! The editor's live test and the debug view behind a prompt or a message.
//! Chat content takes the same path inside the app. Variables the macros set
//! come back in the response, in memory only: the endpoint does not save
//! them.

use std::sync::Arc;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::regex::{ChatScope, body_error, resolve, variables_of};
use super::variables::VariablesResponse;
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Deserialize, TS)]
pub struct ExpandRequest {
    pub text: String,
    #[serde(flatten)]
    pub scope: ChatScope,
}

#[derive(Debug, Serialize, TS)]
pub struct ExpandResponse {
    pub text: String,
    /// The variables after expanding, in memory.
    pub variables: VariablesResponse,
}

/// `POST /api/v1/macros/expand`
pub async fn expand(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<ExpandRequest>, JsonRejection>,
) -> Result<Json<ExpandResponse>, ApiError> {
    log_api("macros_expand");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let resolved = resolve(&state, &request.scope).await?;
    let text = resolved.macros.expand(&request.text, None);
    Ok(Json(ExpandResponse {
        text,
        variables: variables_of(&resolved.macros),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_reads_its_text_and_scope() {
        let request: ExpandRequest = serde_json::from_value(serde_json::json!({
            "text": "{{user}}",
            "character": "Alice",
            "chat": "2025-09-04@1505-Bob.jsonl"
        }))
        .unwrap();
        assert_eq!(request.text, "{{user}}");
        assert_eq!(request.scope.chat.as_deref(), Some("2025-09-04@1505-Bob.jsonl"));
    }
}
