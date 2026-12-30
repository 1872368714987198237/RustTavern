//! `/api/v1/interactive/*`, `/api/v1/dice/roll` and `/api/v1/tools` — the
//! host-side interactive pieces of the Pi-style reactive chat kernel.
//!
//! Interactive state lives in `chat_metadata.extensions.rusttavern.interactive`
//! and keeps sibling keys (topic settings, ...) untouched. Widget events are
//! queued there and can carry an RFC 7396 merge patch. Every successful write
//! persists the whole interactive state atomically through the chat
//! repository and announces the change on the global event bus.

mod state_ops;

use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State, rejection::JsonRejection};
use tt_application::services::chat_recall_service::{self, RecallQuery};
use tt_application::services::chat_state_service::{self, ChatInteractiveState, WidgetEvent};
use tt_application::services::interactive_cards::build_cards_response;
use tt_application::services::pi_tools;
use tt_domain::dice::{DiceRollOptions, roll_dice};
use tt_domain::models::chat::ChatMessage;

use super::regex::body_error;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

pub use tt_application::services::interactive_cards::WidgetCardsResponse;
#[cfg(test)]
pub use tt_application::services::interactive_cards::{
    WidgetCardAction, WidgetCardBadge, WidgetCardRow, WidgetStateCard,
};

pub use state_ops::{
    ChatRecallRequest, ChatRecallResponse, DiceRollRequest, DiceRollResponse,
    InteractiveStatePatchRequest, InteractiveStateQuery, InteractiveStateRollbackRequest,
    ToolsListResponse, WidgetEventRecordRequest, WidgetEventRecordResponse,
    WidgetEventsConsumeRequest, WidgetEventsConsumeResponse, WidgetEventsQuery,
    WidgetEventsResponse,
};
pub(crate) use state_ops::{
    interactive_state_from_metadata, load_state, new_event_id, non_empty, now_timestamp,
    persist_error, persist_interactive_state, publish_state_updated, publish_widget_event,
    query_locator,
};
#[cfg(test)]
use state_ops::extensions_from_metadata;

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

/// `GET /api/v1/interactive/cards?character=&chat=`
// Mounted by the Wave 1 router wiring; kept here for the native card API.
#[allow(dead_code)]
pub async fn list_cards(
    State(server): State<Arc<ServerState>>,
    Query(query): Query<InteractiveStateQuery>,
) -> Result<Json<WidgetCardsResponse>, ApiError> {
    log_api("list_interactive_cards");
    let state = app_state(&server).await?;
    let (character, chat) = query_locator(query.character.as_deref(), query.chat.as_deref())?;
    let interactive = load_state(&state, &character, &chat).await?;
    Ok(Json(build_cards_response(&interactive)))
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
mod tests;
