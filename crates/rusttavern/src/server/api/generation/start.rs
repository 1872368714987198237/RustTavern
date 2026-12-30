//! Validation and orchestration behind `POST /api/v1/generation/start`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;
use tt_application::dto::chat_dto::AddMessageDto;
use tt_application::errors::ApplicationError;
use tt_application::services::generation::request;
use tt_application::services::generation::{
    AutoRetryConfig, GenerationRequest, Operation, RenderContext, ToolExecutor,
};
use tt_application::services::prompt_assembly::{ChatAttachment, validate_attachments};
use tt_domain::models::chat::ChatMessage;

use super::host_bridge::{
    HostGenerationSink, HostPiToolExecutor, pending_widget_event_ids, resolve_enabled_tools,
};
use super::{GenerationStartRequest, GenerationStartResponse};
use crate::app::AppState;
use crate::server::api::prompt::{self, AssembleBody};
use crate::server::api::{ApiError, interactive, sync_events};
use crate::server::router::ServerState;

/// The checked fields of a start request.
pub(super) struct ValidatedStart {
    pub(super) operation: Operation,
    pub(super) character: String,
    pub(super) chat: Option<String>,
    pub(super) generation_id: String,
}

pub(super) fn validate_request(body: &GenerationStartRequest) -> Result<ValidatedStart, ApiError> {
    let operation = Operation::parse(&body.operation)
        .ok_or_else(|| ApiError::bad_request(format!("Unknown generation operation: {}", body.operation)))?;
    let character = body
        .scope
        .character
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .ok_or_else(|| ApiError::bad_request("character is required"))?;
    let chat = body
        .scope
        .chat
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string);
    if operation.persists() && chat.is_none() {
        return Err(ApiError::bad_request(format!(
            "chat is required for {} generation",
            operation.as_str()
        )));
    }
    let generation_id = body
        .stream_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    Ok(ValidatedStart {
        operation,
        character,
        chat,
        generation_id,
    })
}

/// `show_thoughts`, at the top level or under `oai_settings` (the legacy
/// keeps both depending on the age of the file).
fn flag(document: &Value, key: &str) -> bool {
    document
        .get(key)
        .or_else(|| document.get("oai_settings").and_then(|nested| nested.get(key)))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub(super) fn is_first_reply(operation: Operation, chat_messages: usize) -> bool {
    match operation {
        Operation::Normal | Operation::Impersonate | Operation::Quiet => chat_messages == 0,
        Operation::Swipe | Operation::Regenerate | Operation::Continue => chat_messages <= 1,
    }
}

/// Text of the user message to append, or `None` when there is nothing to send.
/// Attachments alone are enough to send an empty-text user message.
pub(super) fn user_message_content(text: Option<&str>, attachments: &[ChatAttachment]) -> Option<String> {
    let text = text.filter(|text| !text.trim().is_empty());
    if text.is_none() && attachments.is_empty() {
        return None;
    }
    Some(text.unwrap_or_default().to_string())
}

/// Starts one generation for a `start` request. Shared with the slash
/// command path so it does not assemble or validate a second time.
pub(crate) async fn start_for(
    server: &ServerState,
    state: &Arc<AppState>,
    mut body: GenerationStartRequest,
    client_id: Option<String>,
) -> Result<GenerationStartResponse, ApiError> {
    let ValidatedStart {
        operation,
        character,
        chat,
        generation_id,
    } = validate_request(&body)?;
    let attachments = std::mem::take(&mut body.attachments);
    validate_attachments(&attachments).map_err(ApiError::from)?;
    if !attachments.is_empty() && operation != Operation::Normal {
        return Err(ApiError::bad_request(format!(
            "Attachments are not supported for {} generation",
            operation.as_str()
        )));
    }

    // Refuse before appending the user message: a double submit must not
    // leave a duplicate message in the chat.
    let generation_service = &state.services.generation_service;
    if generation_service.has_active_for_chat(&character, chat.as_deref()) {
        return Err(ApiError::from(ApplicationError::Conflict(format!(
            "A generation is already running on {}/{}",
            character,
            chat.as_deref().unwrap_or_default()
        ))));
    }
    if body.stream_id.as_deref().map(str::trim).is_some_and(|id| !id.is_empty())
        && generation_service.has_generation(&generation_id)
    {
        return Err(ApiError::from(ApplicationError::Conflict(format!(
            "Generation id already in use: {generation_id}"
        ))));
    }

    let mut scope = body.scope.clone();
    scope.character = Some(character.clone());
    scope.chat = chat.clone();

    if operation == Operation::Normal
        && let Some(chat_file) = chat.as_deref()
        && let Some(content) = user_message_content(body.text.as_deref(), &attachments)
    {
        state
            .services
            .chat_service
            	.add_message(AddMessageDto {
                character_name: character.clone(),
                file_name: chat_file.to_string(),
                is_user: true,
                content,
                extra: None,
                attachments,
            })
            .await
            .map_err(|error| {
                ApiError::from(error).with_context(&format!(
                    "Failed to append the user message to {character}/{chat_file}"
                ))
            })?;
        let target = format!("{character}/{chat_file}");
        sync_events::publish_resource_changed_with_client(
            state,
            "chat",
            "updated",
            Some(&target),
            client_id.clone(),
        );
    }

    let assemble_body = AssembleBody {
        scope: scope.clone(),
        preset: None,
        generation_type: operation.generation_type().as_str().to_string(),
        messages: None,
        max_context: body.max_context,
        max_reply: body.max_reply,
    };
    let prepared = prompt::assemble_for_generation(state, &assemble_body, body.quiet_prompt.clone()).await?;

    // Keep the exact pending event ids that entered the prompt. They stay
    // pending until a successful reply, then `finish()` consumes only these.
    let pending_event_ids = if operation == Operation::Normal
        && body.consume_widget_events.unwrap_or(true)
    {
        prepared
            .resolved
            .chat
            .as_ref()
            .map(|chat_dto| pending_widget_event_ids(&chat_dto.chat_metadata))
            .unwrap_or_default()
    } else {
        Vec::new()
    };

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
    let collect_reasoning = flag(&prepared.document, "show_thoughts");
    let count_tokens = prepared
        .document
        .pointer("/power_user/message_token_count_enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let expand = |text: &str| macros.expand(text, None);
    let prepared_request = request::prepare(
        &prepared.document,
        &prepared.chat_settings,
        operation,
        prepared.response.prompt.messages.clone(),
        &expand,
    )
    .map_err(|error| ApiError::from(error).with_context("Failed to build the gateway request"))?;

    let chat_messages = prepared
        .resolved
        .chat
        .as_ref()
        .map(|chat| chat.messages.len())
        .unwrap_or(0);
    let render = RenderContext {
        scripts: Arc::new(prepared.resolved.scripts.clone().into_scripts()),
        character_name: Some(character.clone()),
        user_name: scope.user_name.clone(),
        author_name: prepared.resolved.card.as_ref().map(|card| card.name.clone()),
        is_first: is_first_reply(operation, chat_messages),
        macros: Some(Arc::clone(&macros)),
    };
    let estimated_prompt_tokens = prepared.response.prompt.total_tokens;
    let raw_prompt_tokens = prepared.raw_prompt_tokens;
    let calibration = prepared.calibration;

    let enabled_tools = resolve_enabled_tools(&body);
    let delegated_tools = std::mem::take(&mut body.delegated_tools);
    let wants_tools = !enabled_tools.is_empty() || !delegated_tools.is_empty();
    // Even without tools, pending prompt events need the executor's `finish()`
    // hook to be consumed after a successful reply.
    let needs_executor = wants_tools || !pending_event_ids.is_empty();
    let tool_executor: Option<Arc<dyn ToolExecutor>> = if needs_executor {
        match chat.as_deref() {
            Some(chat_file) => {
                let metadata = state
                    .services
                    .chat_service
                    .get_character_chat_metadata(&character, chat_file)
                    .await
                    .map_err(|error| {
                        ApiError::from(error).with_context(&format!(
                            "Failed to load chat metadata {character}/{chat_file}"
                        ))
                    })?;
                let interactive = interactive::interactive_state_from_metadata(&metadata);
                let messages = prepared
                    .resolved
                    .chat
                    .as_ref()
                    .map(|chat| {
                        chat.messages
                            .iter()
                            .cloned()
                            .map(ChatMessage::from)
                            .collect()
                    })
                    .unwrap_or_default();
                Some(Arc::new(HostPiToolExecutor {
                    interactive: Mutex::new(interactive),
                    patch_log: Mutex::new(Vec::new()),
                    pending_event_ids,
                    messages,
                    state: Arc::clone(state),
                    events: Arc::clone(&server.events),
                    character: character.clone(),
                    chat: chat_file.to_string(),
                    enabled: enabled_tools,
                }) as Arc<dyn ToolExecutor>)
            }
            None => None,
        }
    } else {
        None
    };
    let max_tool_rounds = body.max_tool_rounds.unwrap_or(4).clamp(1, 8);
    let settings_auto_retry = prepared
        .document
        .get("rusttavern_auto_retry")
        .cloned()
        .and_then(|value| serde_json::from_value::<AutoRetryConfig>(value).ok())
        .unwrap_or_default();
    let auto_retry = body
        .auto_retry
        .clone()
        .unwrap_or(settings_auto_retry)
        .normalized();

    let event_target = chat.as_ref().map(|chat_file| format!("{character}/{chat_file}"));
    let event_client_id = client_id.clone();
    let generation_request = GenerationRequest {
        id: generation_id.clone(),
        operation,
        character,
        chat,
        prepared: prepared_request,
        estimated_prompt_tokens: raw_prompt_tokens,
        calibration,
        collect_reasoning,
        cleanup,
        continue_postfix,
        count_tokens,
        macros: Some(macros),
        render: Some(render),
        tool_executor,
        delegated_tools,
        max_tool_rounds,
        tool_timeout: Duration::from_secs(30),
        auto_retry,
        client_id,
    };

    // Open the stream before registering the generation: a subscriber
    // already waiting on the registry is woken before the first frame, and
    // a late one replays from the service's history.
    let sink = HostGenerationSink {
        stream: server.streams.open(&generation_id).await,
        events: Arc::clone(&server.events),
        app_state: Some(Arc::clone(state)),
    };
    if let Err(error) = state
        .services
        .generation_service
        .start(generation_request, Arc::new(sink))
    {
        server.streams.close(&generation_id).await;
        return Err(ApiError::from(error).with_context("Failed to start generation"));
    }

    sync_events::publish_resource_changed_with_generation(
        state,
        "chat",
        "generation_started",
        event_target.as_deref(),
        event_client_id,
        Some(generation_id.clone()),
    );

    Ok(GenerationStartResponse {
        generation_id: generation_id.clone(),
        stream_id: generation_id,
        operation,
        status: "starting",
        estimated_prompt_tokens,
        calibration,
    })
}
