//! `POST /api/v1/generation/compare` — stream 2–4 connection profiles side
//! by side against the same prompt.
//!
//! The prompt is assembled once. Each profile clones the settings document
//! with its own connection fields and starts a non-persisting `Quiet`
//! generation with a unique stream id. `Quiet` never writes to the chat file,
//! so the streams can run truly concurrently.

use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use tt_application::dto::chat_dto::AddMessageDto;
use tt_application::services::generation::calibration::{self, Calibration};
use tt_application::services::generation::request;
use tt_application::services::generation::{GenerationRequest, Operation, RenderContext};
use tt_application::services::prompt_assembly::ChatCompletionSettings;

use super::connections::{self, ConnectionProfile};
use super::generation;
use super::prompt::{self, AssembleBody};
use super::regex::{ChatScope, body_error};
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

const MIN_PROFILES: usize = 2;
const MAX_PROFILES: usize = 4;
const CONNECTION_FIELDS: [&str; 8] = [
    "chat_completion_source",
    "custom_api_format",
    "custom_url",
    "custom_model",
    "reverse_proxy",
    "secret_id",
    "reasoning_effort",
    "show_thoughts",
];

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct CompareStartRequest {
    pub character: String,
    pub chat: String,
    #[serde(default)]
    pub text: Option<String>,
    pub profile_ids: Vec<String>,
}

#[derive(Debug, Serialize, TS)]
pub struct CompareStreamItem {
    pub profile_id: String,
    pub profile_name: String,
    pub model: String,
    pub generation_id: String,
    pub stream_id: String,
}

#[derive(Debug, Serialize, TS)]
pub struct CompareStartResponse {
    pub items: Vec<CompareStreamItem>,
}

fn validate_profile_ids(profile_ids: &[String]) -> Result<(), ApiError> {
    if !(MIN_PROFILES..=MAX_PROFILES).contains(&profile_ids.len()) {
        return Err(ApiError::bad_request(format!(
            "Compare requires between {MIN_PROFILES} and {MAX_PROFILES} connection profiles"
        )));
    }
    Ok(())
}

fn resolve_profiles(
    document: &Value,
    profile_ids: &[String],
) -> Result<Vec<ConnectionProfile>, ApiError> {
    let profiles = connections::read_profiles(document)?;
    profile_ids
        .iter()
        .map(|id| {
            profiles
                .iter()
                .find(|profile| &profile.id == id)
                .cloned()
                .ok_or_else(|| ApiError::not_found(format!("Connection profile {id}")))
        })
        .collect()
}

fn optional_string(value: Option<&String>) -> Value {
    value
        .map(|value| Value::String(value.clone()))
        .unwrap_or(Value::Null)
}

/// Clones the settings document and applies one profile's connection fields
/// both at the top level and under `oai_settings`, the same two places the
/// connection endpoints keep in sync.
fn document_with_profile(
    base: &Value,
    profile: &ConnectionProfile,
    format: &str,
) -> Result<Value, ApiError> {
    let mut document = base.clone();
    let object = document.as_object_mut().ok_or_else(|| {
        ApiError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "Stored settings document is not a JSON object",
        )
    })?;
    let fields: [(&str, Value); CONNECTION_FIELDS.len()] = [
        ("chat_completion_source", json!("custom")),
        ("custom_api_format", json!(format)),
        ("custom_url", json!(profile.url.trim())),
        ("custom_model", json!(profile.model.trim())),
        (
            "reverse_proxy",
            json!(profile.reverse_proxy.clone().unwrap_or_default()),
        ),
        ("secret_id", optional_string(profile.secret_id.as_ref())),
        (
            "reasoning_effort",
            optional_string(profile.reasoning_effort.as_ref()),
        ),
        (
            "show_thoughts",
            profile.show_thoughts.map(Value::Bool).unwrap_or(Value::Null),
        ),
    ];
    let mut oai_settings = object
        .get("oai_settings")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (key, value) in fields {
        object.insert(key.to_string(), value.clone());
        oai_settings.insert(key.to_string(), value);
    }
    object.insert("oai_settings".to_string(), Value::Object(oai_settings));
    Ok(document)
}

fn show_thoughts(document: &Value) -> bool {
    document
        .get("show_thoughts")
        .or_else(|| document.get("oai_settings").and_then(|nested| nested.get("show_thoughts")))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// `POST /api/v1/generation/compare`
pub async fn compare(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<CompareStartRequest>, JsonRejection>,
) -> Result<Json<CompareStartResponse>, ApiError> {
    log_api("compare_generation");
    let Json(request) = payload.map_err(body_error)?;
    validate_profile_ids(&request.profile_ids)?;
    let character = request.character.trim().to_string();
    if character.is_empty() {
        return Err(ApiError::bad_request("character is required"));
    }
    let chat = request.chat.trim().to_string();
    if chat.is_empty() {
        return Err(ApiError::bad_request("chat is required"));
    }
    let state = app_state(&server).await?;
    let settings_document = state
        .services
        .settings_service
        .sillytavern_document()
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;
    let profiles = resolve_profiles(&settings_document, &request.profile_ids)?;

    if let Some(text) = request.text.as_deref().filter(|text| !text.trim().is_empty()) {
        state
            .services
            .chat_service
            .add_message(AddMessageDto {
                character_name: character.clone(),
                file_name: chat.clone(),
                is_user: true,
                content: text.to_string(),
                extra: None,
                attachments: Vec::new(),
            })
            .await
            .map_err(|error| {
                ApiError::from(error).with_context(&format!(
                    "Failed to append the user message to {character}/{chat}"
                ))
            })?;
    }

    let assemble_body = AssembleBody {
        scope: ChatScope {
            character: Some(character.clone()),
            user_name: None,
            preset: None,
            chat: Some(chat.clone()),
        },
        preset: None,
        generation_type: "normal".to_string(),
        messages: None,
        max_context: None,
        max_reply: None,
    };
    let prepared = prompt::assemble_for_generation(&state, &assemble_body, None).await?;

    let macros = Arc::clone(&prepared.resolved.macros);
    let environment = macros.environment();
    let user_name = environment.names.user.clone();
    let character_name = prepared
        .resolved
        .card
        .as_ref()
        .map(|card| card.name.clone())
        .unwrap_or_else(|| character.clone());
    let cleanup = request::reply_cleanup(&prepared.document, &user_name, &character_name);
    let continue_postfix = request::continue_postfix(&prepared.document);
    let count_tokens = prepared
        .document
        .pointer("/power_user/message_token_count_enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let expand = |text: &str| macros.expand(text, None);
    let chat_messages = prepared
        .resolved
        .chat
        .as_ref()
        .map(|chat| chat.messages.len())
        .unwrap_or(0);
    let render = RenderContext {
        scripts: Arc::new(prepared.resolved.scripts.clone().into_scripts()),
        character_name: Some(character.clone()),
        user_name: None,
        author_name: prepared.resolved.card.as_ref().map(|card| card.name.clone()),
        is_first: chat_messages == 0,
        macros: Some(Arc::clone(&macros)),
    };
    let estimated_prompt_tokens = prepared.raw_prompt_tokens;

    let mut pending = Vec::with_capacity(profiles.len());
    for profile in profiles {
        let format = connections::validate_format(&profile.format)?;
        let document = document_with_profile(&prepared.document, &profile, &format)?;
        let chat_settings = ChatCompletionSettings {
            custom_api_format: format.clone(),
            chat_completion_source: "custom".to_string(),
            ..prepared.chat_settings.clone()
        };
        let prepared_request = request::prepare(
            &document,
            &chat_settings,
            Operation::Quiet,
            prepared.response.prompt.messages.clone(),
            &expand,
        )
        .map_err(|error| {
            ApiError::from(error).with_context(&format!(
                "Failed to build the gateway request for profile {}",
                profile.name
            ))
        })?;
        let connection_key = calibration::connection_key(&document);
        let calibration: Calibration = calibration::from_document(&document, &connection_key);
        let generation_id = uuid::Uuid::new_v4().to_string();
        let generation_request = GenerationRequest {
            id: generation_id.clone(),
            operation: Operation::Quiet,
            character: character.clone(),
            // Quiet never persists; `chat: None` keeps it out of the chat's
            // active-generation guard, so every profile streams in parallel.
            chat: None,
            prepared: prepared_request,
            estimated_prompt_tokens,
            calibration,
            collect_reasoning: show_thoughts(&document),
            cleanup: cleanup.clone(),
            continue_postfix: continue_postfix.clone(),
            count_tokens,
            // Compare is read-only for variables too.
            macros: None,
            render: Some(render.clone()),
            tool_executor: None,
            delegated_tools: Vec::new(),
            max_tool_rounds: 0,
            tool_timeout: Duration::from_secs(30),
            auto_retry: Default::default(),
            client_id: None,
        };
        pending.push((profile, generation_id, generation_request));
    }

    let mut started: Vec<String> = Vec::new();
    let mut items = Vec::with_capacity(pending.len());
    for (profile, generation_id, generation_request) in pending {
        let sink = generation::open_generation_sink(&server, &generation_id).await;
        if let Err(error) = state
            .services
            .generation_service
            .start(generation_request, sink)
        {
            for id in &started {
                let _ = state.services.generation_service.abort(id);
            }
            return Err(ApiError::from(error).with_context("Failed to start compare generation"));
        }
        started.push(generation_id.clone());
        items.push(CompareStreamItem {
            profile_id: profile.id,
            profile_name: profile.name,
            model: profile.model,
            stream_id: generation_id.clone(),
            generation_id,
        });
    }
    Ok(Json(CompareStartResponse { items }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn profile() -> ConnectionProfile {
        ConnectionProfile {
            id: "p1".to_string(),
            name: "Fast".to_string(),
            format: "claude_messages".to_string(),
            url: "https://api.example.com".to_string(),
            model: "model-fast".to_string(),
            reverse_proxy: Some("http://proxy".to_string()),
            secret_id: Some("secret-1".to_string()),
            reasoning_effort: Some("low".to_string()),
            show_thoughts: Some(true),
            models_cache: Vec::new(),
        }
    }

    #[test]
    fn compare_requires_two_to_four_profiles() {
        assert!(validate_profile_ids(&[]).is_err());
        assert!(validate_profile_ids(&["a".to_string()]).is_err());
        assert!(validate_profile_ids(&["a".to_string(), "b".to_string()]).is_ok());
        assert!(validate_profile_ids(&["a".into(), "b".into(), "c".into(), "d".into()]).is_ok());
        assert!(validate_profile_ids(&["a".into(), "b".into(), "c".into(), "d".into(), "e".into()]).is_err());
    }

    #[test]
    fn document_with_profile_overrides_connection_fields_at_both_levels() {
        let base = json!({
            "chat_completion_source": "custom",
            "custom_model": "old",
            "oai_settings": { "custom_model": "old", "temperature": 1 }
        });
        let document = document_with_profile(&base, &profile(), "claude_messages").expect("document");
        assert_eq!(document["custom_api_format"], json!("claude_messages"));
        assert_eq!(document["custom_url"], json!("https://api.example.com"));
        assert_eq!(document["custom_model"], json!("model-fast"));
        assert_eq!(document["secret_id"], json!("secret-1"));
        assert_eq!(document["show_thoughts"], json!(true));
        assert_eq!(document["oai_settings"]["reasoning_effort"], json!("low"));
        assert_eq!(document["oai_settings"]["temperature"], json!(1));
        assert_eq!(base["custom_model"], json!("old"), "the base document is not mutated");
    }

    #[test]
    fn resolve_profiles_reports_the_missing_id() {
        let document = json!({
            "rusttavern_connection_profiles": [
                { "id": "p1", "name": "One", "format": "openai_compat", "url": "u", "model": "m" }
            ]
        });
        let resolved = resolve_profiles(&document, &["p1".to_string(), "p2".to_string()])
            .expect_err("p2 is missing");
        assert_eq!(resolved.status, axum::http::StatusCode::NOT_FOUND);
        assert!(resolved.message.contains("p2"));
    }
}
