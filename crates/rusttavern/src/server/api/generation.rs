//! `/api/v1/generation/*` — starting, aborting, inspecting and branching a
//! generation.
//!
//! `start` assembles the prompt with the same code as
//! `POST /api/v1/prompt/assemble`, builds the gateway request, opens the
//! stream id and hands the run to [`GenerationService`]. Frames travel over
//! `GET /api/v1/stream/{id}` (replayed from the service for late
//! subscribers) and the global feed gets `generation_started`,
//! `message_updated` and `generation_done`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use axum::Json;
use axum::extract::{Path, State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use tt_application::dto::chat_dto::AddMessageDto;
use tt_application::errors::ApplicationError;
use tt_application::services::chat_state_service::{self, ChatInteractiveState};
use tt_application::services::generation::calibration::Calibration;
use tt_application::services::generation::request;
use tt_application::services::generation::{
    GenerationEvent, GenerationRequest, GenerationSink, GenerationStatus, Operation,
    RenderContext, ToolCall, ToolCallOutcome, ToolExecutor,
};
use tt_application::services::pi_tools::{self, PiToolContext};
use tt_application::services::prompt_assembly::{ChatAttachment, validate_attachments};
use tt_domain::models::chat::ChatMessage;

use super::interactive;
use super::prompt::{self, AssembleBody};
use super::regex::{ChatScope, body_error};
use crate::app::AppState;
use crate::app::events::EventBus;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;
use crate::server::stream::StreamSink;

/// One frame of the stream and the event feed: the registry carries the
/// pre-serialized frame, the bus the named event.
struct HostGenerationSink {
    stream: StreamSink,
    events: Arc<EventBus>,
}

impl GenerationSink for HostGenerationSink {
    fn emit(&self, event: &GenerationEvent) {
        let _ = self.stream.send(event);
    }

    fn publish(&self, event: &str, payload: &Value) {
        self.events.publish(event, payload.clone());
    }
}

/// Executes the built-in Pi tools against the chat's interactive state and
/// persists whatever they changed when the generation ends.
struct HostPiToolExecutor {
    interactive: Mutex<ChatInteractiveState>,
    messages: Vec<ChatMessage>,
    state: Arc<AppState>,
    events: Arc<EventBus>,
    character: String,
    chat: String,
    enabled: Vec<String>,
    state_changed: AtomicBool,
}

impl HostPiToolExecutor {
    fn lock_interactive(&self) -> std::sync::MutexGuard<'_, ChatInteractiveState> {
        self.interactive.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl ToolExecutor for HostPiToolExecutor {
    fn tool_schemas(&self) -> Vec<Value> {
        pi_tools::openai_tool_schemas(&self.enabled)
    }

    fn is_local(&self, name: &str) -> bool {
        self.enabled.iter().any(|enabled| enabled == name)
    }

    async fn execute_local(&self, call: &ToolCall) -> ToolCallOutcome {
        let name = call.name.as_deref().unwrap_or_default();
        let arguments: Value = if call.arguments.trim().is_empty() {
            Value::Object(Default::default())
        } else {
            match serde_json::from_str(&call.arguments) {
                Ok(value) => value,
                Err(error) => {
                    return ToolCallOutcome {
                        ok: false,
                        content: format!("invalid tool arguments JSON: {error}"),
                        data: Value::Null,
                        card_kind: None,
                    };
                }
            }
        };
        let mut interactive = self.lock_interactive();
        let mut context = PiToolContext::new(&mut interactive, &self.messages);
        let output = pi_tools::execute_builtin(name, &arguments, &mut context);
        if context.state_changed {
            self.state_changed.store(true, Ordering::Release);
        }
        ToolCallOutcome {
            ok: output.ok,
            content: output.content,
            data: output.data,
            card_kind: output.card_kind,
        }
    }

    async fn finish(&self) -> Result<(), ApplicationError> {
        if !self.state_changed.swap(false, Ordering::AcqRel) {
            return Ok(());
        }
        let interactive = self.lock_interactive().clone();
        interactive::persist_interactive_state(&self.state, &self.character, &self.chat, &interactive)
            .await?;
        interactive::publish_state_updated(
            &self.events,
            &self.character,
            &self.chat,
            &interactive,
        );
        Ok(())
    }
}

/// The built-in tools a start request turns on.
fn resolve_enabled_tools(request: &GenerationStartRequest) -> Vec<String> {
    if request.enable_tools == Some(false) {
        return Vec::new();
    }
    let requested: Vec<String> = request
        .enabled_tools
        .iter()
        .flatten()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect();
    if requested.is_empty() {
        if request.enable_tools == Some(true) {
            return pi_tools::BUILTIN_TOOL_NAMES
                .iter()
                .map(|name| (*name).to_string())
                .collect();
        }
        return Vec::new();
    }
    requested
        .into_iter()
        .filter(|name| pi_tools::BUILTIN_TOOL_NAMES.contains(&name.as_str()))
        .collect()
}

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
    /// Mark pending widget events consumed after they enter the prompt
    /// (default true, normal generation only).
    #[serde(default)]
    pub consume_widget_events: Option<bool>,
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

/// The checked fields of a start request.
struct ValidatedStart {
    operation: Operation,
    character: String,
    chat: Option<String>,
    generation_id: String,
}

fn validate_request(body: &GenerationStartRequest) -> Result<ValidatedStart, ApiError> {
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

fn is_first_reply(operation: Operation, chat_messages: usize) -> bool {
    match operation {
        Operation::Normal | Operation::Impersonate => chat_messages == 0,
        Operation::Swipe | Operation::Regenerate | Operation::Continue => chat_messages <= 1,
    }
}

/// Text of the user message to append, or `None` when there is nothing to send.
/// Attachments alone are enough to send an empty-text user message.
fn user_message_content(text: Option<&str>, attachments: &[ChatAttachment]) -> Option<String> {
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

    // The prompt included the pending widget events; consume them now so they
    // do not repeat on every following turn.
    if operation == Operation::Normal
        && body.consume_widget_events.unwrap_or(true)
        && let (Some(chat_file), Some(chat_dto)) =
            (chat.as_deref(), prepared.resolved.chat.as_ref())
    {
        let mut interactive = interactive::interactive_state_from_metadata(&chat_dto.chat_metadata);
        if interactive.widget_events.iter().any(|event| !event.consumed) {
            let consumed = chat_state_service::consume_widget_events(&mut interactive, None);
            if !consumed.is_empty() {
                interactive::persist_interactive_state(state, &character, chat_file, &interactive)
                    .await
                    .map_err(|error| {
                        ApiError::from(error).with_context(&format!(
                            "Failed to consume widget events for {character}/{chat_file}"
                        ))
                    })?;
                interactive::publish_state_updated(
                    &server.events,
                    &character,
                    chat_file,
                    &interactive,
                );
            }
        }
    }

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
    let tool_executor: Option<Arc<dyn ToolExecutor>> = if wants_tools {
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
                    messages,
                    state: Arc::clone(state),
                    events: Arc::clone(&server.events),
                    character: character.clone(),
                    chat: chat_file.to_string(),
                    enabled: enabled_tools,
                    state_changed: AtomicBool::new(false),
                }) as Arc<dyn ToolExecutor>)
            }
            None => None,
        }
    } else {
        None
    };
    let max_tool_rounds = body.max_tool_rounds.unwrap_or(4).clamp(1, 8);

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
    };

    // Open the stream before registering the generation: a subscriber
    // already waiting on the registry is woken before the first frame, and
    // a late one replays from the service's history.
    let sink = HostGenerationSink {
        stream: server.streams.open(&generation_id).await,
        events: Arc::clone(&server.events),
    };
    if let Err(error) = state
        .services
        .generation_service
        .start(generation_request, Arc::new(sink))
    {
        server.streams.close(&generation_id).await;
        return Err(ApiError::from(error).with_context("Failed to start generation"));
    }

    Ok(GenerationStartResponse {
        generation_id: generation_id.clone(),
        stream_id: generation_id,
        operation,
        status: "starting",
        estimated_prompt_tokens,
        calibration,
    })
}

/// `POST /api/v1/generation/start`
pub async fn start(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<GenerationStartRequest>, JsonRejection>,
) -> Result<Json<GenerationStartResponse>, ApiError> {
    log_api("generation_start");
    let Json(body) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    start_for(&server, &state, body).await.map(Json)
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[tokio::test]
    async fn invalid_or_non_normal_attachments_are_rejected_before_any_chat_write() {
        use axum::body::{Body, to_bytes};
        use axum::http::{Method, Request, StatusCode};
        use tower::ServiceExt;

        let (server, _state, root) = crate::server::api::slash::tests::test_state("generation-attachments").await;
        let router = crate::server::api::routes().with_state(server);

        let send = |body: Value| {
            let router = router.clone();
            async move {
                let response = router
                    .oneshot(
                        Request::builder()
                            .method(Method::POST)
                            .uri("/api/v1/generation/start")
                            .header("content-type", "application/json")
                            .body(Body::from(body.to_string()))
                            .expect("request"),
                    )
                    .await
                    .expect("response");
                let status = response.status();
                let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
                (status, serde_json::from_slice::<Value>(&bytes).expect("json"))
            }
        };

        let (status, json) = send(json!({
            "character": "Alice",
            "chat": "Story.jsonl",
            "attachments": [{
                "id": "img-1",
                "kind": "image",
                "name": "bad.png",
                "mime_type": "image/png",
                "data_url": "https://example.com/bad.png"
            }]
        }))
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
        assert_eq!(json["error"]["code"], "bad_request");
        assert!(json["error"]["message"].as_str().unwrap_or_default().contains("data:image"));

        let (status, json) = send(json!({
            "character": "Alice",
            "chat": "Story.jsonl",
            "operation": "swipe",
            "attachments": [{
                "id": "img-1",
                "kind": "image",
                "name": "ok.png",
                "mime_type": "image/png",
                "data_url": "data:image/png;base64,AAAA"
            }]
        }))
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{json}");
        assert_eq!(json["error"]["code"], "bad_request");
        assert!(json["error"]["message"].as_str().unwrap_or_default().contains("Attachments"));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn attachments_alone_make_an_empty_text_user_message_eligible_to_append() {
        use tt_application::services::prompt_assembly::{AttachmentKind, ChatAttachment};

        let image = ChatAttachment {
            id: "img-1".to_string(),
            kind: AttachmentKind::Image,
            name: "screen.png".to_string(),
            mime_type: "image/png".to_string(),
            data_url: Some("data:image/png;base64,AAAA".to_string()),
            text_content: None,
        };
        assert_eq!(user_message_content(Some("hello"), &[]), Some("hello".to_string()));
        assert_eq!(user_message_content(None, std::slice::from_ref(&image)), Some(String::new()));
        assert_eq!(user_message_content(Some("   "), &[image]), Some(String::new()));
        assert_eq!(user_message_content(Some("   "), &[]), None);
        assert_eq!(user_message_content(None, &[]), None);
    }

    #[test]
    fn attachments_default_to_empty_and_deserialize_into_the_start_request() {
        let minimal: GenerationStartRequest = serde_json::from_value(json!({})).expect("minimal");
        assert!(minimal.attachments.is_empty());

        let request: GenerationStartRequest = serde_json::from_value(json!({
            "character": "Alice",
            "chat": "Story.jsonl",
            "attachments": [{
                "id": "img-1",
                "kind": "image",
                "name": "screen.png",
                "mime_type": "image/png",
                "data_url": "data:image/png;base64,AAAA"
            }, {
                "id": "txt-1",
                "kind": "text",
                "name": "notes.md",
                "mime_type": "text/markdown",
                "text_content": "hello"
            }]
        }))
        .expect("request");
        assert_eq!(request.attachments.len(), 2);
        assert_eq!(
            request.attachments[0].kind,
            tt_application::services::prompt_assembly::AttachmentKind::Image
        );
        assert_eq!(request.attachments[1].text_content.as_deref(), Some("hello"));
    }

    #[test]
    fn a_start_request_reads_its_scope_defaults_and_explicit_stream_id() {
        let request: GenerationStartRequest = serde_json::from_value(json!({
            "character": "Alice",
            "chat": "Story.jsonl",
            "user_name": "Bob",
            "preset": "Default",
            "operation": "swipe",
            "text": "Hello",
            "quiet_prompt": "be brief",
            "max_context": 4096,
            "max_reply": 512,
            "stream_id": "gen-1"
        }))
        .expect("request");
        assert_eq!(request.scope.character.as_deref(), Some("Alice"));
        assert_eq!(request.scope.chat.as_deref(), Some("Story.jsonl"));
        assert_eq!(request.scope.user_name.as_deref(), Some("Bob"));
        assert_eq!(request.scope.preset.as_deref(), Some("Default"));
        assert_eq!(request.operation, "swipe");
        assert_eq!(request.text.as_deref(), Some("Hello"));
        assert_eq!(request.quiet_prompt.as_deref(), Some("be brief"));
        assert_eq!(request.max_context, Some(4096));
        assert_eq!(request.max_reply, Some(512));
        assert_eq!(request.stream_id.as_deref(), Some("gen-1"));

        let minimal: GenerationStartRequest = serde_json::from_value(json!({})).expect("minimal");
        assert_eq!(minimal.operation, "normal");
        assert!(minimal.text.is_none() && minimal.scope.character.is_none());
        assert!(minimal.delegated_tools.is_empty());
        assert!(minimal.enable_tools.is_none());
        assert!(minimal.enabled_tools.is_none());
        assert!(minimal.max_tool_rounds.is_none());
        assert!(minimal.consume_widget_events.is_none());
    }

    #[tokio::test]
    async fn host_pi_tool_executor_round_trips_state_through_the_chat_metadata() {
        use crate::server::api::assistant::{self, AssistantEnsureRequest};

        let (server, state, root) =
            crate::server::api::slash::tests::test_state("host-pi-tools").await;
        let Json(ensured) = assistant::ensure(
            State(Arc::clone(&server)),
            Ok(Json(AssistantEnsureRequest {
                create_chat: true,
                title: Some("Tools".to_string()),
                system_prompt: Some("You are a smoke assistant.".to_string()),
            })),
        )
        .await
        .expect("assistant chat");
        let character = ensured.character.name.clone();
        let chat = ensured.chat.expect("chat file");
        let metadata = state
            .services
            .chat_service
            .get_character_chat_metadata(&character, &chat)
            .await
            .expect("chat metadata");
        let executor = HostPiToolExecutor {
            interactive: Mutex::new(interactive::interactive_state_from_metadata(&metadata)),
            messages: Vec::new(),
            state: Arc::clone(&state),
            events: Arc::clone(&server.events),
            character: character.clone(),
            chat: chat.clone(),
            enabled: vec!["update_state".to_string()],
            state_changed: AtomicBool::new(false),
        };
        assert!(executor.is_local("update_state"));
        assert!(!executor.is_local("roll_dice"));
        assert_eq!(executor.tool_schemas().len(), 1);

        let call = ToolCall {
            index: 0,
            id: Some("call_1".to_string()),
            name: Some("update_state".to_string()),
            arguments: json!({ "patch": { "hp": 7 }, "reason": "tool" }).to_string(),
        };
        let outcome = executor.execute_local(&call).await;
        assert!(outcome.ok, "{}", outcome.content);
        assert_eq!(outcome.card_kind.as_deref(), Some("state"));

        let mut events = server.events.subscribe();
        executor.finish().await.expect("finish persists the state");
        let published = events.try_recv().expect("chat_state_updated event");
        assert_eq!(published.event, "chat_state_updated");

        let metadata = state
            .services
            .chat_service
            .get_character_chat_metadata(&character, &chat)
            .await
            .expect("chat metadata after finish");
        let persisted = interactive::interactive_state_from_metadata(&metadata);
        assert_eq!(persisted.state["hp"], json!(7));
        assert_eq!(persisted.version, json!(1));
        assert_eq!(
            metadata.pointer("/extensions/rusttavern/assistant_system_prompt"),
            Some(&json!("You are a smoke assistant.")),
            "sibling keys in the rusttavern namespace survive"
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn resolve_enabled_tools_handles_switches_and_requested_names() {
        let request = |enable_tools: Option<bool>, enabled_tools: Option<Vec<&str>>| {
            let mut request: GenerationStartRequest =
                serde_json::from_value(json!({})).expect("minimal");
            request.enable_tools = enable_tools;
            request.enabled_tools =
                enabled_tools.map(|names| names.into_iter().map(str::to_string).collect());
            resolve_enabled_tools(&request)
        };

        assert_eq!(
            request(Some(true), None),
            pi_tools::BUILTIN_TOOL_NAMES
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            request(None, Some(vec!["roll_dice", "not_a_tool", "calc"])),
            vec!["roll_dice".to_string(), "calc".to_string()]
        );
        assert!(request(Some(false), Some(vec!["roll_dice"])).is_empty());
        assert!(request(None, None).is_empty());
    }

    #[test]
    fn an_omitted_operation_defaults_to_normal_and_a_generated_id_is_a_uuid() {
        let request: GenerationStartRequest = serde_json::from_value(json!({
            "character": "Alice",
            "chat": "Story.jsonl"
        }))
        .expect("request");
        assert_eq!(request.operation, "normal");
        let validated = validate_request(&request).expect("valid");
        assert_eq!(validated.operation, Operation::Normal);
        assert_eq!(validated.character, "Alice");
        assert_eq!(validated.chat.as_deref(), Some("Story.jsonl"));
        assert_eq!(validated.generation_id.len(), 36, "a v4 UUID");
        assert!(uuid::Uuid::parse_str(&validated.generation_id).is_ok());
    }

    #[test]
    fn an_explicit_stream_id_is_the_generation_id() {
        let request: GenerationStartRequest = serde_json::from_value(json!({
            "character": "Alice",
            "chat": "Story.jsonl",
            "stream_id": "  gen-7  "
        }))
        .expect("request");
        let validated = validate_request(&request).expect("valid");
        assert_eq!(validated.generation_id, "gen-7");
    }

    #[test]
    fn unknown_operations_are_rejected_before_anything_else() {
        let request: GenerationStartRequest = serde_json::from_value(json!({
            "character": "Alice",
            "chat": "Story.jsonl",
            "operation": "teleport"
        }))
        .expect("request");
        let error = validate_request(&request).err().expect("error");
        assert_eq!(error.status, axum::http::StatusCode::BAD_REQUEST);
        assert_eq!(error.code, "bad_request");
        assert!(error.message.contains("teleport"));
    }

    #[test]
    fn a_missing_character_or_chat_is_a_bad_request() {
        let request: GenerationStartRequest = serde_json::from_value(json!({
            "chat": "Story.jsonl"
        }))
        .expect("request");
        let error = validate_request(&request).err().expect("error");
        assert_eq!(error.code, "bad_request");
        assert!(error.message.contains("character"));

        let request: GenerationStartRequest = serde_json::from_value(json!({
            "character": "Alice",
            "operation": "normal"
        }))
        .expect("request");
        let error = validate_request(&request).err().expect("error");
        assert_eq!(error.code, "bad_request");
        assert!(error.message.contains("chat"));

        let blank_chat: GenerationStartRequest = serde_json::from_value(json!({
            "character": "Alice",
            "chat": "   "
        }))
        .expect("request");
        assert!(validate_request(&blank_chat).is_err());
    }

    #[test]
    fn impersonate_does_not_require_a_chat() {
        let request: GenerationStartRequest = serde_json::from_value(json!({
            "character": "Alice",
            "operation": "impersonate"
        }))
        .expect("request");
        let validated = validate_request(&request).expect("valid");
        assert_eq!(validated.operation, Operation::Impersonate);
        assert_eq!(validated.chat, None);
    }

    #[test]
    fn tool_result_request_reads_its_fields_and_defaults() {
        let request: ToolResultSubmitRequest = serde_json::from_value(json!({
            "call_id": "call_bet",
            "ok": true,
            "content": "Bet placed.",
            "data": { "chips": 90 },
            "card_kind": "table"
        }))
        .expect("tool result");
        assert_eq!(request.call_id, "call_bet");
        assert!(request.ok);
        assert_eq!(request.content, "Bet placed.");
        assert_eq!(request.data["chips"], json!(90));
        assert_eq!(request.card_kind.as_deref(), Some("table"));

        let minimal: ToolResultSubmitRequest = serde_json::from_value(json!({
            "call_id": "call_1",
            "ok": false,
            "content": "err"
        }))
        .expect("minimal tool result");
        assert_eq!(minimal.data, Value::Null);
        assert_eq!(minimal.card_kind, None);
    }

    #[test]
    fn branch_request_requires_character_and_chat() {
        let request: GenerationBranchRequest = serde_json::from_value(json!({
            "character": "Alice",
            "chat": "Story.jsonl",
            "upto": 2,
            "swipe_id": 1
        }))
        .expect("request");
        assert_eq!(request.character, "Alice");
        assert_eq!(request.chat, "Story.jsonl");
        assert_eq!(request.upto, Some(2));
        assert_eq!(request.swipe_id, Some(1));
        assert!(serde_json::from_value::<GenerationBranchRequest>(json!({ "character": "Alice" })).is_err());
    }

    #[test]
    fn is_first_reply_follows_the_operation_target() {
        assert!(is_first_reply(Operation::Normal, 0));
        assert!(!is_first_reply(Operation::Normal, 1));
        assert!(is_first_reply(Operation::Impersonate, 0));
        assert!(!is_first_reply(Operation::Impersonate, 1));
        assert!(is_first_reply(Operation::Regenerate, 1));
        assert!(!is_first_reply(Operation::Regenerate, 2));
        assert!(is_first_reply(Operation::Swipe, 1));
        assert!(!is_first_reply(Operation::Continue, 2));
    }

    #[test]
    fn the_start_response_serializes_its_status_and_calibration() {
        let response = GenerationStartResponse {
            generation_id: "gen-1".to_string(),
            stream_id: "gen-1".to_string(),
            operation: Operation::Normal,
            status: "starting",
            estimated_prompt_tokens: 42,
            calibration: Calibration::NEUTRAL,
        };
        let value: Value = serde_json::to_value(&response).expect("json");
        assert_eq!(value["generation_id"], json!("gen-1"));
        assert_eq!(value["stream_id"], json!("gen-1"));
        assert_eq!(value["operation"], json!("normal"));
        assert_eq!(value["status"], json!("starting"));
        assert_eq!(value["estimated_prompt_tokens"], json!(42));
        assert_eq!(value["calibration"], json!({ "ratio": 1.0, "samples": 0 }));
    }
}
