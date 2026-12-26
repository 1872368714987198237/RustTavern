//! `/api/v1/interactive/*`, `/api/v1/dice/roll` and `/api/v1/tools` — the
//! host-side interactive pieces of the Pi-style reactive chat kernel.
//!
//! Interactive state lives in `chat_metadata.extensions.rusttavern.interactive`
//! and keeps sibling keys (topic settings, ...) untouched. Widget events are
//! queued there and can carry an RFC 7396 merge patch. Every successful write
//! persists the whole interactive state atomically through the chat
//! repository and announces the change on the global event bus.

use std::collections::HashMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use tt_application::errors::ApplicationError;
use tt_application::services::chat_recall_service::{self, RecallHit, RecallQuery};
use tt_application::services::chat_state_service::{self, ChatInteractiveState, ReactionMode, WidgetEvent};
use tt_application::services::pi_tools::{self, PiToolDefinition};
use tt_domain::dice::{DiceRollOptions, DiceRollResult, roll_dice};
use tt_domain::models::chat::ChatMessage;

use super::regex::body_error;
use crate::app::AppState;
use crate::app::events::EventBus;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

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

fn publish_widget_event(events: &EventBus, character: &str, chat: &str, event: &WidgetEvent) {
    events.publish(
        "widget_event_recorded",
        json!({
            "character": character,
            "chat": chat,
            "event": event,
        }),
    );
}

fn new_event_id() -> String {
    format!("evt-{}", uuid::Uuid::new_v4().simple())
}

fn now_timestamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn non_empty(value: &str, field: &str) -> Result<String, ApiError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(ApiError::bad_request(format!("{field} is required")))
    } else {
        Ok(trimmed.to_string())
    }
}

fn query_locator(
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

async fn load_state(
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

fn persist_error<'a>(
    character: &'a str,
    chat: &'a str,
) -> impl FnOnce(ApplicationError) -> ApiError + 'a {
    move |error| {
        ApiError::from(error).with_context(&format!(
            "Failed to save interactive state for {character}/{chat}"
        ))
    }
}

/// `POST /api/v1/dice/roll`
pub async fn dice_roll(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<DiceRollRequest>, JsonRejection>,
) -> Result<Json<DiceRollResponse>, ApiError> {
    log_api("dice_roll");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let options = DiceRollOptions {
        label: request.label.clone(),
        dc: request.dc,
        target_under: request.target_under,
        secret: request.secret.unwrap_or(false),
    };
    let result =
        roll_dice(&request.formula, &options).map_err(|error| ApiError::bad_request(error.to_string()))?;

    let mut widget_event = None;
    if request.record_event == Some(true)
        && let (Some(character), Some(chat)) = (request.character.as_deref(), request.chat.as_deref())
    {
        let character = character.trim();
        let chat = chat.trim();
        if !character.is_empty() && !chat.is_empty() {
            let mut interactive = load_state(&state, character, chat).await?;
            let event = WidgetEvent {
                id: new_event_id(),
                source: "dice".to_string(),
                event: "dice_rolled".to_string(),
                summary: result.summary.clone(),
                state_patch: None,
                reaction: None,
                created_at: now_timestamp(),
                consumed: false,
            };
            let (event, _) = chat_state_service::push_widget_event(&mut interactive, event);
            persist_interactive_state(&state, character, chat, &interactive)
                .await
                .map_err(persist_error(character, chat))?;
            publish_widget_event(&server.events, character, chat, &event);
            widget_event = Some(event);
        }
    }

    Ok(Json(DiceRollResponse { result, widget_event }))
}

/// `GET /api/v1/tools`
pub async fn list_tools(
    State(server): State<Arc<ServerState>>,
) -> Result<Json<ToolsListResponse>, ApiError> {
    log_api("list_tools");
    let _state = app_state(&server).await?;
    Ok(Json(ToolsListResponse {
        tools: pi_tools::list_builtin_definitions(),
    }))
}

/// `GET /api/v1/interactive/state?character=&chat=`
pub async fn get_state(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<InteractiveStateQuery>,
) -> Result<Json<ChatInteractiveState>, ApiError> {
    log_api("get_interactive_state");
    let state = app_state(&server).await?;
    let (character, chat) = query_locator(query.character.as_deref(), query.chat.as_deref())?;
    load_state(&state, &character, &chat).await.map(Json)
}

/// `PATCH /api/v1/interactive/state`
pub async fn patch_state(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<InteractiveStatePatchRequest>, JsonRejection>,
) -> Result<Json<ChatInteractiveState>, ApiError> {
    log_api("patch_interactive_state");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let character = non_empty(&request.character, "character")?;
    let chat = non_empty(&request.chat, "chat")?;
    if request.patch.is_none() && request.reaction_mode.is_none() {
        return Err(ApiError::bad_request(
            "At least one of patch or reaction_mode is required",
        ));
    }

    let mut interactive = load_state(&state, &character, &chat).await?;
    if let Some(patch) = request.patch.as_ref() {
        if !patch.is_object() {
            return Err(ApiError::bad_request("patch must be a JSON object"));
        }
        chat_state_service::validate_state_patch(patch).map_err(ApiError::bad_request)?;
        let reason = request
            .reason
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "api_patch".to_string());
        let source = request
            .source
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "api".to_string());
        chat_state_service::apply_state_patch(&mut interactive, patch, reason, source);
    }
    if let Some(mode) = request.reaction_mode {
        interactive.reaction_mode = mode;
    }

    persist_interactive_state(&state, &character, &chat, &interactive)
        .await
        .map_err(persist_error(&character, &chat))?;
    publish_state_updated(&server.events, &character, &chat, &interactive);
    Ok(Json(interactive))
}

/// `POST /api/v1/interactive/state/rollback`
pub async fn rollback_state(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<InteractiveStateRollbackRequest>, JsonRejection>,
) -> Result<Json<ChatInteractiveState>, ApiError> {
    log_api("rollback_interactive_state");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let character = non_empty(&request.character, "character")?;
    let chat = non_empty(&request.chat, "chat")?;

    let mut interactive = load_state(&state, &character, &chat).await?;
    chat_state_service::rollback_state(&mut interactive, request.target_version)
        .map_err(ApiError::bad_request)?;
    persist_interactive_state(&state, &character, &chat, &interactive)
        .await
        .map_err(persist_error(&character, &chat))?;
    publish_state_updated(&server.events, &character, &chat, &interactive);
    Ok(Json(interactive))
}

/// `GET /api/v1/interactive/events?character=&chat=&pending_only=`
pub async fn list_events(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<WidgetEventsQuery>,
) -> Result<Json<WidgetEventsResponse>, ApiError> {
    log_api("list_widget_events");
    let state = app_state(&server).await?;
    let (character, chat) = query_locator(query.character.as_deref(), query.chat.as_deref())?;
    let interactive = load_state(&state, &character, &chat).await?;
    let reaction_mode = interactive.reaction_mode;
    let events = if query.pending_only.unwrap_or(false) {
        interactive
            .widget_events
            .into_iter()
            .filter(|event| !event.consumed)
            .collect()
    } else {
        interactive.widget_events
    };
    Ok(Json(WidgetEventsResponse {
        reaction_mode,
        events,
    }))
}

/// `POST /api/v1/interactive/events`
pub async fn record_event(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<WidgetEventRecordRequest>, JsonRejection>,
) -> Result<Json<WidgetEventRecordResponse>, ApiError> {
    log_api("record_widget_event");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let character = non_empty(&request.character, "character")?;
    let chat = non_empty(&request.chat, "chat")?;
    let source = non_empty(&request.source, "source")?;
    let event_name = non_empty(&request.event, "event")?;
    if let Some(patch) = request.state_patch.as_ref() {
        if !patch.is_object() {
            return Err(ApiError::bad_request("state_patch must be a JSON object"));
        }
        chat_state_service::validate_state_patch(patch).map_err(ApiError::bad_request)?;
    }
    let has_patch = request.state_patch.is_some();

    let mut interactive = load_state(&state, &character, &chat).await?;
    let event = WidgetEvent {
        id: new_event_id(),
        source,
        event: event_name,
        summary: request.summary,
        state_patch: request.state_patch,
        reaction: request.reaction,
        created_at: now_timestamp(),
        consumed: false,
    };
    let (event, effective_reaction) = chat_state_service::push_widget_event(&mut interactive, event);
    persist_interactive_state(&state, &character, &chat, &interactive)
        .await
        .map_err(persist_error(&character, &chat))?;
    publish_widget_event(&server.events, &character, &chat, &event);
    if has_patch {
        publish_state_updated(&server.events, &character, &chat, &interactive);
    }
    Ok(Json(WidgetEventRecordResponse {
        event,
        effective_reaction,
        state: interactive,
    }))
}

/// `POST /api/v1/interactive/events/consume`
pub async fn consume_events(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<WidgetEventsConsumeRequest>, JsonRejection>,
) -> Result<Json<WidgetEventsConsumeResponse>, ApiError> {
    log_api("consume_widget_events");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let character = non_empty(&request.character, "character")?;
    let chat = non_empty(&request.chat, "chat")?;

    let mut interactive = load_state(&state, &character, &chat).await?;
    let consumed =
        chat_state_service::consume_widget_events(&mut interactive, request.event_ids.as_deref());
    if !consumed.is_empty() {
        persist_interactive_state(&state, &character, &chat, &interactive)
            .await
            .map_err(persist_error(&character, &chat))?;
        publish_state_updated(&server.events, &character, &chat, &interactive);
    }
    let remaining_pending = interactive
        .widget_events
        .iter()
        .filter(|event| !event.consumed)
        .count();
    Ok(Json(WidgetEventsConsumeResponse {
        consumed,
        remaining_pending,
    }))
}

/// `POST /api/v1/interactive/recall`
pub async fn recall(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<ChatRecallRequest>, JsonRejection>,
) -> Result<Json<ChatRecallResponse>, ApiError> {
    log_api("chat_recall");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let character = non_empty(&request.character, "character")?;
    let chat = non_empty(&request.chat, "chat")?;
    let loaded = state
        .services
        .chat_service
        .get_chat(&character, &chat)
        .await
        .map_err(|error| {
            ApiError::from(error)
                .with_context(&format!("Failed to load chat {character}/{chat}"))
        })?;
    let messages: Vec<ChatMessage> = loaded.messages.into_iter().map(ChatMessage::from).collect();
    let query = RecallQuery {
        query: request.query,
        limit: request.limit,
        exclude_last: request.exclude_last,
    };
    let hits = chat_recall_service::search_messages(&messages, &query);
    Ok(Json(ChatRecallResponse { hits }))
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode};
    use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
    use serde_json::json;
    use tower::ServiceExt;

    use super::*;

    #[test]
    fn dice_roll_request_reads_its_optional_fields() {
        let request: DiceRollRequest = serde_json::from_value(json!({
            "formula": "2d20kh1+5",
            "label": "感知检定",
            "dc": 15,
            "record_event": true
        }))
        .expect("dice request");
        assert_eq!(request.formula, "2d20kh1+5");
        assert_eq!(request.label.as_deref(), Some("感知检定"));
        assert_eq!(request.dc, Some(15));
        assert_eq!(request.target_under, None);
        assert_eq!(request.secret, None);
        assert_eq!(request.record_event, Some(true));

        let minimal: DiceRollRequest =
            serde_json::from_value(json!({ "formula": "1d6" })).expect("minimal");
        assert_eq!(minimal.record_event, None);
        assert_eq!(minimal.character, None);
    }

    #[test]
    fn interactive_state_reads_from_chat_metadata_and_ignores_foreign_shapes() {
        let metadata = json!({
            "extensions": {
                "rusttavern": {
                    "topic_title": "Blackjack",
                    "interactive": {
                        "state": { "chips": 100 },
                        "version": 3,
                        "reaction_mode": "auto"
                    }
                }
            }
        });
        let interactive = interactive_state_from_metadata(&metadata);
        assert_eq!(interactive.version, 3);
        assert_eq!(interactive.state["chips"], json!(100));
        assert_eq!(interactive.reaction_mode, ReactionMode::Auto);
        assert!(interactive_state_from_metadata(&json!({})).state.is_empty());
        assert!(interactive_state_from_metadata(&json!({ "extensions": [] })).state.is_empty());
    }

    #[test]
    fn query_locator_requires_both_character_and_chat() {
        assert_eq!(
            query_locator(Some(" Alice "), Some(" chat.jsonl ")).expect("locator"),
            ("Alice".to_string(), "chat.jsonl".to_string())
        );
        assert_eq!(
            query_locator(Some("   "), Some("chat.jsonl"))
                .expect_err("blank character")
                .message,
            "character is required"
        );
        assert_eq!(
            query_locator(Some("Alice"), None)
                .expect_err("missing chat")
                .message,
            "chat is required"
        );
    }

    async fn call(
        router: &Router,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(match body {
                Some(body) => Body::from(body.to_string()),
                None => Body::empty(),
            })
            .expect("request");
        let response = router
            .clone()
            .oneshot(request)
            .await
            .expect("response");
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        let json = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
        (status, json)
    }

    #[tokio::test]
    async fn interactive_routes_round_trip_state_events_prompt_and_recall() {
        let (server, _state, root) =
            crate::server::api::slash::tests::test_state("interactive-routes").await;
        let router = crate::server::api::routes().with_state(server);
        let encode = |value: &str| utf8_percent_encode(value, NON_ALPHANUMERIC).to_string();

        let (status, ensured) = call(
            &router,
            Method::POST,
            "/api/v1/assistant/ensure",
            Some(json!({
                "create_chat": true,
                "title": "Smoke",
                "system_prompt": "You are a smoke assistant."
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{ensured}");
        let character = ensured["character"]["name"].as_str().expect("character name").to_string();
        let chat = ensured["chat"].as_str().expect("chat file").to_string();

        let (status, patched) = call(
            &router,
            Method::PATCH,
            "/api/v1/interactive/state",
            Some(json!({
                "character": character,
                "chat": chat,
                "patch": { "hp": 12, "location": "黑森林" },
                "reason": "init",
                "source": "test"
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{patched}");
        assert_eq!(patched["version"], json!(1));
        assert_eq!(patched["state"]["hp"], json!(12));

        // The topic system prompt lives beside `interactive` in the same namespace.
        let (status, saved_chat) = call(
            &router,
            Method::GET,
            &format!("/api/v1/chats/{}/{}", encode(&character), encode(&chat)),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved_chat}");
        assert_eq!(
            saved_chat["chat_metadata"]["extensions"]["rusttavern"]["assistant_system_prompt"],
            json!("You are a smoke assistant.")
        );

        let (status, dice) = call(
            &router,
            Method::POST,
            "/api/v1/dice/roll",
            Some(json!({
                "formula": "2d20kh1+5",
                "dc": 15,
                "character": character,
                "chat": chat,
                "record_event": true
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{dice}");
        assert_eq!(dice["result"]["dc"], json!(15));
        assert_eq!(dice["widget_event"]["event"], json!("dice_rolled"));
        assert_eq!(dice["widget_event"]["source"], json!("dice"));

        let (status, recorded) = call(
            &router,
            Method::POST,
            "/api/v1/interactive/events",
            Some(json!({
                "character": character,
                "chat": chat,
                "source": "widget",
                "event": "click",
                "summary": "clicked",
                "state_patch": { "clicks": 1 }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{recorded}");
        assert_eq!(recorded["effective_reaction"], json!("queue"));
        assert_eq!(recorded["state"]["version"], json!(2));
        assert_eq!(recorded["state"]["state"]["clicks"], json!(1));

        let oversized = || json!({ "blob": "x".repeat(chat_state_service::MAX_STATE_PATCH_BYTES) });
        let (status, rejected) = call(
            &router,
            Method::PATCH,
            "/api/v1/interactive/state",
            Some(json!({
                "character": character,
                "chat": chat,
                "patch": oversized()
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{rejected}");
        assert!(
            rejected["error"]["message"]
                .as_str()
                .unwrap_or_default()
                .contains("maximum"),
            "{rejected}"
        );

        let (status, rejected) = call(
            &router,
            Method::POST,
            "/api/v1/interactive/events",
            Some(json!({
                "character": character,
                "chat": chat,
                "source": "widget",
                "event": "oversized",
                "state_patch": oversized()
            })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{rejected}");
        assert!(
            rejected["error"]["message"]
                .as_str()
                .unwrap_or_default()
                .contains("maximum"),
            "{rejected}"
        );

        // The test profile starts without a preset; give the assembler a
        // minimal prompt order with a chat history so the injection is visible.
        let (status, settings) = call(
            &router,
            Method::PATCH,
            "/api/v1/settings",
            Some(json!({
                "patch": {
                    "prompts": [
                        { "identifier": "main", "name": "Main", "content": "Main" },
                        { "identifier": "chatHistory", "marker": true }
                    ],
                    "prompt_order": [{
                        "character_id": 100001,
                        "order": [
                            { "identifier": "main", "enabled": true },
                            { "identifier": "chatHistory", "enabled": true }
                        ]
                    }]
                }
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{settings}");

        let (status, assembled) = call(
            &router,
            Method::POST,
            "/api/v1/prompt/assemble",
            Some(json!({
                "character": character,
                "chat": chat,
                "messages": [{ "role": "user", "content": "hello" }],
                "max_context": 8000
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{assembled}");
        let messages = assembled["messages"].as_array().expect("messages");
        assert!(
            messages.iter().any(|message| {
                message["content"]
                    .as_str()
                    .is_some_and(|content| content.contains("[实时状态与互动事件]") && content.contains("clicks"))
            }),
            "live state is injected into the prompt: {assembled}"
        );

        let query = format!("character={}&chat={}", encode(&character), encode(&chat));
        let (status, listed) = call(
            &router,
            Method::GET,
            &format!("/api/v1/interactive/events?{query}&pending_only=true"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{listed}");
        let events = listed["events"].as_array().expect("events");
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|event| event["consumed"] == json!(false)));

        let (status, consumed) = call(
            &router,
            Method::POST,
            "/api/v1/interactive/events/consume",
            Some(json!({ "character": character, "chat": chat })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{consumed}");
        assert_eq!(consumed["consumed"].as_array().map(Vec::len), Some(2));
        assert_eq!(consumed["remaining_pending"], json!(0));

        let (status, rolled_back) = call(
            &router,
            Method::POST,
            "/api/v1/interactive/state/rollback",
            Some(json!({ "character": character, "chat": chat, "target_version": 1 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{rolled_back}");
        assert_eq!(rolled_back["version"], json!(1));
        assert_eq!(rolled_back["state"]["hp"], json!(12));
        assert!(rolled_back["state"].get("clicks").is_none());

        let (status, recall) = call(
            &router,
            Method::POST,
            "/api/v1/interactive/recall",
            Some(json!({ "character": character, "chat": chat, "query": "hello" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{recall}");
        assert!(recall["hits"].is_array());

        let (status, tools) = call(&router, Method::GET, "/api/v1/tools", None).await;
        assert_eq!(status, StatusCode::OK, "{tools}");
        assert!(
            tools["tools"]
                .as_array()
                .is_some_and(|tools| tools.iter().any(|tool| tool["name"] == json!("roll_dice"))),
            "{tools}"
        );

        let (status, missing) = call(
            &router,
            Method::POST,
            "/api/v1/generation/__no_such_generation__/tool-result",
            Some(json!({ "call_id": "call_1", "ok": true, "content": "ok" })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
        assert_eq!(missing["error"]["code"], json!("not_found"));

        let _ = std::fs::remove_dir_all(root);
    }
}
