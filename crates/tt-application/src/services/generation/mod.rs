//! Generation: one request from prompt to saved reply.
//!
//! - [`machine`]: the state machine, pure and synchronous.
//! - [`stream`]: the upstream chunks read into items.
//! - [`persist`]: what the reply does to the chat; branches.
//! - [`cleanup`]: the stored text's rules.
//! - [`request`]: the gateway payload from the settings.
//! - [`calibration`]: token usage against the estimate (§11.7).
//!
//! [`GenerationService`] is the async shell around them: it registers the
//! generation, runs the gateway, feeds the machine, sends the frames of
//! `GET /api/v1/stream/{id}`, and when the stream ends it saves the reply,
//! the variables the macros changed and the calibration. The logic is in
//! the modules above; the shell only sequences I/O.

pub mod calibration;
pub mod cleanup;
pub mod machine;
pub mod persist;
pub mod request;
pub mod stream;

pub use machine::{
    CalibrationReport, GenerationError, GenerationEvent, GenerationMachine, GenerationResult, GenerationSnapshot, HtmlThrottle, MachineOptions,
    Operation, PersistedMessage, Phase, RenderCache, StreamItem, TokenUsage, ToolCall,
};
pub use persist::{PersistError, PersistSettings};
pub use request::PreparedRequest;
pub use stream::{StreamError, WireFormat};

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tt_domain::models::chat::Chat;
use tt_domain::models::regex_script::{RegexPlacement, RegexScript};
use tt_ports::repositories::chat_repository::ChatRepository;

use crate::dto::chat_completion_dto::ChatCompletionGenerateRequestDto;
use crate::dto::chat_history_dto::{ChatHistoryLocator, CurrentCommitReason};
use crate::dto::settings_dto::UserSettingsPatchDto;
use crate::dto::tokenization_dto::OpenAiTokenCountRequestDto;
use crate::errors::ApplicationError;
use crate::services::chat_completion_service::ChatCompletionService;
use crate::services::chat_history_coordinator::ChatHistoryCoordinator;
use crate::services::macro_service::SharedMacros;
use crate::services::message_renderer::{MessageRenderer, RenderRequest};
use crate::services::settings_service::{SettingsService, USER_SETTINGS_HASH_ALGORITHM};
use crate::services::tokenization_service::TokenizationService;

/// How often the message is re-rendered while it streams.
pub const RENDER_INTERVAL: Duration = Duration::from_millis(250);
/// How long a finished generation stays visible to `status`.
const FINISHED_TTL: Duration = Duration::from_secs(600);

/// A settings key, at the top level or under `oai_settings` (the legacy
/// keeps both, depending on the age of the file).
pub(crate) fn setting<'a>(document: &'a Value, key: &str) -> Option<&'a Value> {
    document.get(key).or_else(|| document.get("oai_settings").and_then(|nested| nested.get(key)))
}

/// Where the frames of one generation go.
///
/// The host implements it with the stream registry and the event bus; tests
/// collect into a vector.
pub trait GenerationSink: Send + Sync {
    /// One frame of `GET /api/v1/stream/{id}`.
    fn emit(&self, event: &GenerationEvent);
    /// An event for the global feed (`GET /api/v1/events`).
    fn publish(&self, event: &str, payload: &Value);
}

/// The LLM gateway as the generation path uses it: the chat-completion
/// service in the app, a scripted one in tests.
#[async_trait]
pub trait CompletionGateway: Send + Sync {
    /// Streams one request; the chunks arrive on `sender` as the provider
    /// sent them. Resolves when the stream ended.
    async fn stream(&self, payload: ChatCompletionGenerateRequestDto, stream_id: &str, sender: UnboundedSender<String>) -> Result<(), ApplicationError>;
    /// Stops a stream started with `stream_id`; `false` when none was running.
    fn cancel(&self, stream_id: &str) -> bool;
}

#[async_trait]
impl CompletionGateway for ChatCompletionService {
    async fn stream(&self, payload: ChatCompletionGenerateRequestDto, stream_id: &str, sender: UnboundedSender<String>) -> Result<(), ApplicationError> {
        let cancel = self.register_stream(stream_id);
        let result = self.generate_stream(payload, sender, cancel).await;
        self.complete_stream(stream_id);
        result
    }

    fn cancel(&self, stream_id: &str) -> bool {
        self.cancel_stream(stream_id)
    }
}

/// What the `html` frames render with.
#[derive(Debug, Clone)]
pub struct RenderContext {
    /// The display rules that apply to the chat.
    pub scripts: Arc<Vec<RegexScript>>,
    pub character_name: Option<String>,
    pub user_name: Option<String>,
    /// The author of the reply.
    pub author_name: Option<String>,
    /// The reply will be the first message of the chat.
    pub is_first: bool,
    /// The macros of the request, shared with the rules.
    pub macros: Option<Arc<SharedMacros>>,
}

/// One generation to run.
#[derive(Debug)]
pub struct GenerationRequest {
    /// The id the client subscribes to; unique per running generation.
    pub id: String,
    pub operation: Operation,
    /// The character the chat belongs to.
    pub character: String,
    /// The chat file. Required for every operation that persists, and for
    /// the variables.
    pub chat: Option<String>,
    pub prepared: PreparedRequest,
    /// What the prompt was estimated at, after the calibration multiplier.
    pub estimated_prompt_tokens: usize,
    /// The calibration the estimate was scaled by.
    pub calibration: calibration::Calibration,
    /// `show_thoughts`.
    pub collect_reasoning: bool,
    pub cleanup: cleanup::ReplyCleanup,
    pub continue_postfix: String,
    /// `power_user.message_token_count_enabled`.
    pub count_tokens: bool,
    /// The macros of the request: whatever they set is saved at the end.
    pub macros: Option<Arc<SharedMacros>>,
    pub render: Option<RenderContext>,
}

/// What `status` answers: which chat, and the machine's state.
#[derive(Debug, Clone, Serialize)]
pub struct GenerationStatus {
    #[serde(flatten)]
    pub snapshot: GenerationSnapshot,
    pub character: String,
    pub chat: Option<String>,
}

struct InFlight {
    machine: Mutex<GenerationMachine>,
    character: String,
    chat: Option<String>,
    /// When the run ended, for the sweep.
    finished_at: Mutex<Option<Instant>>,
}

impl InFlight {
    fn lock(&self) -> std::sync::MutexGuard<'_, GenerationMachine> {
        self.machine.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The service behind `/api/v1/generation/*`.
pub struct GenerationService {
    gateway: Arc<dyn CompletionGateway>,
    chats: Arc<dyn ChatRepository>,
    history: Option<Arc<ChatHistoryCoordinator>>,
    settings: Arc<SettingsService>,
    renderer: Arc<MessageRenderer>,
    tokenization: Option<Arc<TokenizationService>>,
    in_flight: Mutex<HashMap<String, Arc<InFlight>>>,
}

impl GenerationService {
    pub fn new(
        gateway: Arc<dyn CompletionGateway>,
        chats: Arc<dyn ChatRepository>,
        history: Option<Arc<ChatHistoryCoordinator>>,
        settings: Arc<SettingsService>,
        renderer: Arc<MessageRenderer>,
        tokenization: Option<Arc<TokenizationService>>,
    ) -> Self {
        Self {
            gateway,
            chats,
            history,
            settings,
            renderer,
            tokenization,
            in_flight: Mutex::new(HashMap::new()),
        }
    }

    /// Registers the generation and starts it; the frames go to `sink`.
    ///
    /// One generation at a time per chat: two writers of one file would
    /// lose one of the replies.
    pub fn start(self: &Arc<Self>, request: GenerationRequest, sink: Arc<dyn GenerationSink>) -> Result<(), ApplicationError> {
        let options = MachineOptions {
            stop_strings: request.prepared.stop_strings.clone(),
            collect_reasoning: request.collect_reasoning,
            api: request.prepared.api.clone(),
            model: request.prepared.model.clone(),
        };
        let machine = GenerationMachine::new(&request.id, request.operation, options, chrono::Utc::now());
        let entry = Arc::new(InFlight {
            machine: Mutex::new(machine),
            character: request.character.clone(),
            chat: request.chat.clone(),
            finished_at: Mutex::new(None),
        });

        let mut in_flight = self.lock_registry();
        Self::sweep(&mut in_flight);
        if in_flight.values().any(|active| !active.lock().is_terminal() && active.character == request.character && active.chat == request.chat) {
            return Err(ApplicationError::Conflict(format!(
                "A generation is already running on {}/{}",
                request.character,
                request.chat.clone().unwrap_or_default()
            )));
        }
        in_flight.insert(request.id.clone(), Arc::clone(&entry));
        drop(in_flight);

        let service = Arc::clone(self);
        tokio::spawn(async move { service.run(request, entry, sink).await });
        Ok(())
    }

    /// The user's stop. The text so far is kept; `done` follows with
    /// `status: "aborted"`. `false` when the id is unknown or already ended.
    pub fn abort(&self, id: &str) -> bool {
        let Some(entry) = self.find(id) else {
            return false;
        };
        let aborted = entry.lock().abort();
        self.gateway.cancel(id);
        aborted
    }

    pub fn status(&self, id: &str) -> Option<GenerationStatus> {
        let entry = self.find(id)?;
        let snapshot = entry.lock().snapshot();
        Some(GenerationStatus { snapshot, character: entry.character.clone(), chat: entry.chat.clone() })
    }

    /// A new chat with the messages up to `upto`, the target on `swipe_id`
    /// when given; the source message records the branch's name. Returns
    /// the new chat's file name.
    pub async fn branch(&self, character: &str, chat_file: &str, upto: Option<usize>, swipe_id: Option<usize>) -> Result<String, ApplicationError> {
        let mut source: Chat = self.chats.get_chat(character, chat_file).await?;
        let upto = upto.unwrap_or(source.messages.len().checked_sub(1).ok_or_else(|| ApplicationError::ValidationError("The chat is empty".to_string()))?);
        let existing: std::collections::BTreeSet<String> = self
            .chats
            .get_character_chats(character)
            .await?
            .iter()
            .filter_map(|chat| chat.file_name.as_deref())
            .map(tt_domain::models::chat::strip_jsonl_extension)
            .map(str::to_string)
            .collect();
        let main = tt_domain::models::chat::strip_jsonl_extension(chat_file).to_string();
        let name = persist::branch_name(&main, &existing).ok_or_else(|| ApplicationError::ValidationError("Could not find a free branch name".to_string()))?;
        let branch = persist::build_branch(&source, upto, swipe_id, &main, &name).map_err(persist_error)?;
        self.chats.save(&branch).await?;
        let branch_name = branch.file_name.clone().unwrap_or_else(|| name.clone());
        if let Some(target) = source.messages.get_mut(upto) {
            let branches = target.extra.additional.entry("branches".to_string()).or_insert_with(|| json!([]));
            if let Some(list) = branches.as_array_mut() {
                list.push(Value::String(name.clone()));
            }
            self.chats.save(&source).await?;
        }
        self.note_committed(character, &branch_name).await;
        Ok(name)
    }

    fn find(&self, id: &str) -> Option<Arc<InFlight>> {
        self.lock_registry().get(id).cloned()
    }

    fn lock_registry(&self) -> std::sync::MutexGuard<'_, HashMap<String, Arc<InFlight>>> {
        self.in_flight.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets the generations that ended more than [`FINISHED_TTL`] ago.
    fn sweep(in_flight: &mut HashMap<String, Arc<InFlight>>) {
        in_flight.retain(|_, entry| {
            let finished_at = *entry.finished_at.lock().unwrap_or_else(PoisonError::into_inner);
            finished_at.is_none_or(|at| at.elapsed() < FINISHED_TTL)
        });
    }

    async fn run(self: Arc<Self>, request: GenerationRequest, entry: Arc<InFlight>, sink: Arc<dyn GenerationSink>) {
        let id = request.id.clone();
        let operation = request.operation;
        let scope = json!({ "generation_id": id, "operation": operation, "character": request.character, "chat": request.chat });
        for event in entry.lock().begin() {
            sink.emit(&event);
        }
        sink.publish("generation_started", &scope);

        let (sender, mut receiver) = unbounded_channel::<String>();
        let gateway = Arc::clone(&self.gateway);
        let gateway_id = id.clone();
        let payload = ChatCompletionGenerateRequestDto { payload: request.prepared.payload.clone() };
        let gateway_task = tokio::spawn(async move { gateway.stream(payload, &gateway_id, sender).await });

        let mut throttle = HtmlThrottle::new(RENDER_INTERVAL);
        let mut cache = RenderCache::default();
        let mut stream_error: Option<StreamError> = None;
        while let Some(chunk) = receiver.recv().await {
            let items = match stream::parse_chunk(&chunk, request.prepared.wire) {
                Ok(items) => items,
                Err(error) => {
                    stream_error = Some(error);
                    self.gateway.cancel(&id);
                    break;
                }
            };
            let mut dirty = false;
            let events: Vec<GenerationEvent> = {
                let mut machine = entry.lock();
                items
                    .into_iter()
                    .flat_map(|item| machine.apply(item))
                    .inspect(|event| dirty |= matches!(event, GenerationEvent::Delta { .. }))
                    .collect()
            };
            for event in &events {
                sink.emit(event);
            }
            let (stopped, display_text) = {
                let machine = entry.lock();
                (machine.is_stopped(), machine.display_text().to_string())
            };
            if stopped {
                self.gateway.cancel(&id);
                break;
            }
            if dirty && throttle.due(Instant::now()) && cache.get(&display_text).is_none() && let Some(render) = &request.render {
                let html = self.render(render, &display_text, true).await;
                cache.put(&display_text, html.clone());
                throttle.rendered(Instant::now());
                sink.emit(&GenerationEvent::Html { html, text: display_text, is_final: false });
                sink.publish("message_updated", &json!({ "generation_id": id, "character": request.character, "chat": request.chat, "text": display_text, "is_final": false }));
            }
        }

        let outcome = gateway_task.await.unwrap_or_else(|error| Err(ApplicationError::InternalError(format!("Stream task join failed: {error}"))));
        let aborted = entry.lock().is_aborted();
        if let Some(error) = stream_error {
            let (code, message) = stream_failure(&error);
            self.fail(&entry, &sink, &scope, code, message);
        } else if let Err(error) = outcome {
            let (code, message) = failure(&error);
            self.fail(&entry, &sink, &scope, code, message);
        } else {
            for event in entry.lock().finish(chrono::Utc::now()) {
                sink.emit(&event);
            }
            self.complete(&request, &entry, &sink, &scope, &mut cache, aborted).await;
        }
        *entry.finished_at.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    /// The stream ended: save the reply, the variables and the calibration,
    /// send the final `html` and `done`.
    async fn complete(self: &Arc<Self>, request: &GenerationRequest, entry: &Arc<InFlight>, sink: &Arc<dyn GenerationSink>, scope: &Value, cache: &mut RenderCache, aborted: bool) {
        let id = &request.id;
        let Some(result) = entry.lock().result() else {
            return;
        };
        let mut final_text = result.text.clone();
        if request.operation.persists() {
            match self.persist(request, &result).await {
                Ok(Some((message, text))) => {
                    final_text = text;
                    entry.lock().record_persistence(Some(PersistedMessage { index: message.message_index.unwrap_or(0), swipe_id: message.swipe_id.unwrap_or(0), text: final_text.clone() }));
                }
                Ok(None) => {}
                Err(error) => {
                    let (code, message) = failure(&error);
                    tracing::error!(generation_id = %id, code = %code, "the reply could not be saved: {message}");
                    entry.lock().record_error(code.clone(), message.clone());
                    sink.emit(&GenerationEvent::Error { code, message });
                }
            }
        } else {
            final_text = request.cleanup.clean(&result.text, true);
        }
        if let Err(error) = self.save_variables(request).await {
            let (code, message) = failure(&error);
            tracing::warn!(generation_id = %id, code = %code, "the variables could not be saved: {message}");
            entry.lock().record_error(code, message);
        }
        if let Some(report) = self.record_calibration(request, &result).await {
            entry.lock().record_calibration(report);
        }

        if let Some(render) = &request.render {
            let text = entry.lock().display_text().to_string();
            let text = if final_text.starts_with(&text) { final_text.clone() } else { text };
            let html = match cache.get(&text) {
                Some(html) => html.to_string(),
                None => self.render(render, &text, false).await,
            };
            sink.emit(&GenerationEvent::Html { html, text: text.clone(), is_final: true });
            sink.publish("message_updated", &json!({ "generation_id": id, "character": request.character, "chat": request.chat, "text": text, "is_final": true }));
        }
        if let Some(done) = entry.lock().done_event() {
            sink.emit(&done);
        }
        let snapshot = entry.lock().snapshot();
        sink.publish(
            "generation_done",
            &json!({ "generation_id": id, "operation": request.operation, "character": request.character, "chat": request.chat, "status": snapshot.phase, "aborted": aborted, "message_index": snapshot.message_index, "swipe_id": snapshot.swipe_id, "persisted": snapshot.persisted }),
        );
    }

    /// Applies the reply to the chat and saves it. Returns where it went and
    /// the stored text.
    async fn persist(&self, request: &GenerationRequest, result: &GenerationResult) -> Result<Option<(persist::Persisted, String)>, ApplicationError> {
        let Some(chat_file) = request.chat.as_deref() else {
            return Err(ApplicationError::ValidationError("A chat is required to save a reply".to_string()));
        };
        let mut chat: Chat = self.chats.get_chat(&request.character, chat_file).await?;
        let token_count = match (&self.tokenization, request.count_tokens) {
            (Some(tokenization), true) => count_tokens(tokenization, &request.prepared.model, result).await,
            _ => None,
        };
        let settings = PersistSettings { continue_postfix: request.continue_postfix.clone(), cleanup: &request.cleanup, token_count };
        let persisted = persist::apply(&mut chat, request.operation, result, &settings).map_err(persist_error)?;
        let stored = persisted
            .message_index
            .and_then(|index| chat.messages.get(index))
            .map(|message| message.mes.clone())
            .unwrap_or_else(|| result.text.clone());
        self.chats.save(&chat).await?;
        self.note_committed(&request.character, chat_file).await;
        Ok(Some((persisted, stored)))
    }

    /// The variables the macros set: the chat's own into the chat header,
    /// the global ones into the settings document. Only what changed.
    async fn save_variables(&self, request: &GenerationRequest) -> Result<(), ApplicationError> {
        let Some(macros) = &request.macros else {
            return Ok(());
        };
        let variables = macros.environment().variables;
        if let (Some(chat_file), false) = (request.chat.as_deref(), variables.local.is_empty()) {
            let stored = self.chats.get_character_chat_metadata(&request.character, chat_file).await?;
            let stored = tt_application_services_object(stored.get("variables"));
            if stored != variables.local {
                self.chats.set_character_chat_metadata_variables(&request.character, chat_file, serde_json::to_value(&variables.local)?).await?;
            }
        }
        if !variables.global.is_empty() {
            let document = self.settings.sillytavern_document().await?;
            let stored = tt_application_services_object(document.pointer("/extension_settings/variables/global"));
            if stored != variables.global {
                let ops = calibration::set_nested(&document, &["extension_settings", "variables", "global"], serde_json::to_value(&variables.global)?);
                self.save_settings(ops).await?;
            }
        }
        Ok(())
    }

    /// The usage against the estimate, stored for the next request.
    async fn record_calibration(&self, request: &GenerationRequest, result: &GenerationResult) -> Option<CalibrationReport> {
        let reported = result.usage?.prompt_tokens;
        if reported == 0 || request.estimated_prompt_tokens == 0 {
            return None;
        }
        let updated = request.calibration.observe(reported, request.estimated_prompt_tokens);
        let document = match self.settings.sillytavern_document().await {
            Ok(document) => document,
            Err(error) => {
                tracing::warn!(%error, "the token calibration could not read the settings");
                return Some(CalibrationReport { applied: request.calibration.multiplier(), updated: updated.multiplier(), samples: updated.samples });
            }
        };
        let ops = calibration::patch_ops(&document, &request.prepared.connection_key, updated);
        if let Err(error) = self.save_settings(ops).await {
            tracing::warn!(%error, "the token calibration could not be saved");
        }
        Some(CalibrationReport { applied: request.calibration.multiplier(), updated: updated.multiplier(), samples: updated.samples })
    }

    /// A settings patch against the current revision; once more when the
    /// document changed in between.
    async fn save_settings(&self, ops: Vec<crate::dto::settings_dto::UserSettingsPatchOpDto>) -> Result<(), ApplicationError> {
        for attempt in 0..2 {
            let revision = self.settings.get_sillytavern_settings().await?.rusttavern_settings_revision;
            let document = self.settings.sillytavern_document().await?;
            let ops = if attempt == 0 { ops.clone() } else { rebase_ops(&ops, &document) };
            match self
                .settings
                .save_user_settings_patch(UserSettingsPatchDto { hash_algorithm: revision.hash_algorithm, base_hash: revision.settings_hash, ops })
                .await
            {
                Ok(_) => return Ok(()),
                Err(ApplicationError::Conflict(_)) if attempt == 0 => continue,
                Err(error) => return Err(error),
            }
        }
        Err(ApplicationError::Conflict("The settings changed while saving".to_string()))
    }

    async fn render(&self, render: &RenderContext, text: &str, streaming: bool) -> String {
        let request = RenderRequest {
            text: text.to_string(),
            placement: RegexPlacement::AiOutput,
            depth: Some(0),
            is_first: render.is_first,
            is_system: false,
            streaming,
            character_name: render.character_name.clone(),
            user_name: render.user_name.clone(),
            author_name: render.author_name.clone(),
            macros: render.macros.clone().map(|macros| macros as Arc<dyn crate::services::regex_service::MacroExpander>),
        };
        match self.renderer.render(Arc::clone(&render.scripts), request).await {
            Ok(rendered) => rendered.html,
            Err(error) => {
                tracing::warn!(%error, "the streaming message could not be rendered");
                String::new()
            }
        }
    }

    fn fail(&self, entry: &Arc<InFlight>, sink: &Arc<dyn GenerationSink>, scope: &Value, code: String, message: String) {
        for event in entry.lock().fail(code, message) {
            sink.emit(&event);
        }
        let snapshot = entry.lock().snapshot();
        sink.publish(
            "generation_done",
            &json!({ "generation_id": scope["generation_id"], "operation": scope["operation"], "character": scope["character"], "chat": scope["chat"], "status": snapshot.phase, "persisted": false }),
        );
    }

    async fn note_committed(&self, character: &str, chat_file: &str) {
        if let Some(history) = &self.history {
            history
                .note_current_committed(
                    ChatHistoryLocator::Character { character_id: character.to_string(), file_name: chat_file.to_string() },
                    CurrentCommitReason::GenerationCheckpoint,
                )
                .await;
        }
    }
}

/// `extra.token_count`: the legacy counted `reasoning + mes` with the model's tokenizer.
async fn count_tokens(tokenization: &TokenizationService, model: &str, result: &GenerationResult) -> Option<u32> {
    let content = format!("{}{}", result.reasoning, result.text);
    if content.is_empty() {
        return None;
    }
    match tokenization
        .count_openai_tokens(OpenAiTokenCountRequestDto { model: model.to_string(), messages: vec![json!({ "role": "assistant", "content": content })] })
        .await
    {
        Ok(count) => Some(count.token_count),
        Err(error) => {
            tracing::warn!(%error, "the reply's token count fell back to nothing");
            None
        }
    }
}

/// The variables object of a settings or metadata value; `{}` when absent.
fn tt_application_services_object(value: Option<&Value>) -> serde_json::Map<String, Value> {
    value.and_then(Value::as_object).cloned().unwrap_or_default()
}

/// After a conflict, the same write against the document as it is now.
fn rebase_ops(ops: &[crate::dto::settings_dto::UserSettingsPatchOpDto], document: &Value) -> Vec<crate::dto::settings_dto::UserSettingsPatchOpDto> {
    ops.iter()
        .map(|op| match op {
            crate::dto::settings_dto::UserSettingsPatchOpDto::Set { path, value } => {
                let merged = merge_with_document(value, document, path);
                crate::dto::settings_dto::UserSettingsPatchOpDto::Set { path: path.clone(), value: merged }
            }
            other => other.clone(),
        })
        .collect()
}

/// The leaf keys of `value` written over what the document has at `path`.
fn merge_with_document(value: &Value, document: &Value, path: &[String]) -> Value {
    let current = path.iter().try_fold(document, |cursor, segment| cursor.get(segment).filter(|found| found.is_object()));
    let (Some(current), Some(incoming)) = (current, value.as_object()) else {
        return value.clone();
    };
    let mut merged = current.clone();
    for (key, value) in incoming {
        merged.insert(key.clone(), value.clone());
    }
    Value::Object(merged)
}

fn failure(error: &ApplicationError) -> (String, String) {
    match error {
        ApplicationError::UpstreamFailure(failure) => ("upstream_failure".to_string(), failure.to_string()),
        ApplicationError::Cancelled(message) => ("cancelled".to_string(), message.clone()),
        ApplicationError::RateLimited(message) => ("too_many_requests".to_string(), message.clone()),
        ApplicationError::ValidationError(message) => ("bad_request".to_string(), message.clone()),
        ApplicationError::Conflict(message) => ("conflict".to_string(), message.clone()),
        ApplicationError::NotFound(message) => ("not_found".to_string(), message.clone()),
        ApplicationError::Unauthorized(message) | ApplicationError::PermissionDenied(message) => ("unauthorized".to_string(), message.clone()),
        ApplicationError::Transient(message) | ApplicationError::InternalError(message) => ("internal".to_string(), message.clone()),
    }
}

fn stream_failure(error: &StreamError) -> (String, String) {
    match error {
        StreamError::Upstream { code, message } => ("upstream_failure".to_string(), format!("{code}: {message}")),
        StreamError::InvalidJson(raw) => ("invalid_stream".to_string(), format!("Invalid JSON in the upstream stream: {raw}")),
    }
}

fn persist_error(error: PersistError) -> ApplicationError {
    ApplicationError::ValidationError(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use tt_domain::errors::DomainError;
    use tt_ports::repositories::chat_types::{ChatExportFormat, ChatImportFormat, ChatMessageReadResult, ChatMessagesReadResult, ChatMessageSearchHit, ChatMessageSearchQuery, ChatPayloadChunk, ChatPayloadCursor, ChatPayloadTail, ChatSearchResult, FindLastMessageQuery, LocatedChatMessage, PinnedCharacterChat, PinnedGroupChat};

    use super::*;

    /// A gateway that replays scripted chunks.
    struct FakeGateway {
        chunks: Vec<Result<&'static str, &'static str>>,
        streams: AtomicUsize,
    }

    impl FakeGateway {
        fn of(chunks: Vec<&'static str>) -> Arc<Self> {
            Arc::new(Self { chunks: chunks.into_iter().map(Ok).collect(), streams: AtomicUsize::new(0) })
        }
        fn failing(chunks: Vec<&'static str>, error: &'static str) -> Arc<Self> {
            let mut script: Vec<Result<&'static str, &'static str>> = chunks.into_iter().map(Ok).collect();
            script.push(Err(error));
            Arc::new(Self { chunks: script, streams: AtomicUsize::new(0) })
        }
    }

    #[async_trait]
    impl CompletionGateway for FakeGateway {
        async fn stream(&self, _payload: ChatCompletionGenerateRequestDto, _stream_id: &str, sender: UnboundedSender<String>) -> Result<(), ApplicationError> {
            self.streams.fetch_add(1, Ordering::SeqCst);
            for chunk in &self.chunks {
                match chunk {
                    Ok(chunk) => {
                        if sender.send((*chunk).to_string()).is_err() {
                            return Err(ApplicationError::Cancelled("gone".to_string()));
                        }
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                    Err(error) => return Err(ApplicationError::UpstreamFailure(tt_domain::models::upstream_failure::UpstreamFailure::network("boom", None, error))),
                }
            }
            Ok(())
        }

        fn cancel(&self, _stream_id: &str) -> bool {
            true
        }
    }

    /// A chat repository that keeps everything in memory and counts writes.
    struct MemoryChats {
        chat: Mutex<Chat>,
        saves: AtomicUsize,
        variables_writes: Mutex<Vec<Value>>,
    }

    impl MemoryChats {
        fn new(chat: Chat) -> Arc<Self> {
            Arc::new(Self { chat: Mutex::new(chat), saves: AtomicUsize::new(0), variables_writes: Mutex::new(Vec::new()) })
        }
        fn saved(&self) -> Chat {
            self.chat.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl ChatRepository for MemoryChats {
        async fn save(&self, chat: &Chat) -> Result<(), DomainError> {
            *self.chat.lock().unwrap() = chat.clone();
            self.saves.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        async fn get_chat(&self, _character_name: &str, _file_name: &str) -> Result<Chat, DomainError> {
            Ok(self.chat.lock().unwrap().clone())
        }
        async fn get_character_chats(&self, _character_name: &str) -> Result<Vec<Chat>, DomainError> {
            Ok(vec![self.chat.lock().unwrap().clone()])
        }
        async fn get_all_chats(&self) -> Result<Vec<Chat>, DomainError> {
            self.get_character_chats("").await
        }
        async fn delete_chat(&self, _character_name: &str, _file_name: &str) -> Result<(), DomainError> {
            Ok(())
        }
        async fn rename_chat(&self, _character_name: &str, _old_file_name: &str, _new_file_name: &str) -> Result<String, DomainError> {
            Ok(String::new())
        }
        async fn add_message(&self, _character_name: &str, _file_name: &str, message: tt_domain::models::chat::ChatMessage) -> Result<Chat, DomainError> {
            let mut chat = self.chat.lock().unwrap();
            chat.add_message(message);
            Ok(chat.clone())
        }
        async fn search_chats(&self, _query: &str, _character_filter: Option<&str>) -> Result<Vec<ChatSearchResult>, DomainError> {
            Ok(Vec::new())
        }
        async fn list_chat_summaries(&self, _character_filter: Option<&str>, _include_metadata: bool) -> Result<Vec<ChatSearchResult>, DomainError> {
            Ok(Vec::new())
        }
        async fn list_recent_chat_summaries(&self, _character_filter: Option<&str>, _include_metadata: bool, _max_entries: usize, _pinned: &[PinnedCharacterChat]) -> Result<Vec<ChatSearchResult>, DomainError> {
            Ok(Vec::new())
        }
        async fn import_chat(&self, _character_name: &str, _file_path: &std::path::Path, _format: ChatImportFormat) -> Result<Chat, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }
        async fn export_chat(&self, _character_name: &str, _file_name: &str, _target_path: &std::path::Path, _format: ChatExportFormat) -> Result<(), DomainError> {
            Ok(())
        }
        async fn backup_chat(&self, _character_name: &str, _file_name: &str) -> Result<(), DomainError> {
            Ok(())
        }
        async fn backup_chat_automatic(&self, _character_name: &str, _file_name: &str) -> Result<(), DomainError> {
            Ok(())
        }
        async fn list_chat_backups(&self) -> Result<Vec<ChatSearchResult>, DomainError> {
            Ok(Vec::new())
        }
        async fn materialize_chat_backup(&self, _backup_file_name: &str) -> Result<std::path::PathBuf, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }
        async fn discard_chat_backup_materialization(&self, _path: &std::path::Path) -> Result<(), DomainError> {
            Ok(())
        }
        async fn restore_character_chat_backup(&self, _backup_file_name: &str, _character_name: &str, _character_display_name: &str) -> Result<Vec<String>, DomainError> {
            Ok(Vec::new())
        }
        async fn delete_chat_backup(&self, _backup_file_name: &str) -> Result<(), DomainError> {
            Ok(())
        }
        async fn get_chat_payload(&self, _character_name: &str, _file_name: &str) -> Result<Vec<Value>, DomainError> {
            Ok(Vec::new())
        }
        async fn get_chat_payload_bytes(&self, _character_name: &str, _file_name: &str) -> Result<Vec<u8>, DomainError> {
            Ok(Vec::new())
        }
        async fn get_chat_payload_path(&self, _character_name: &str, _file_name: &str) -> Result<std::path::PathBuf, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }
        async fn get_chat_payload_tail_lines(&self, _character_name: &str, _file_name: &str, _max_lines: usize) -> Result<ChatPayloadTail, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }
        async fn get_chat_payload_before_lines(&self, _character_name: &str, _file_name: &str, _cursor: ChatPayloadCursor, _max_lines: usize) -> Result<ChatPayloadChunk, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }
        async fn import_chat_payload(&self, _character_name: &str, _character_display_name: &str, _user_name: &str, _file_path: &std::path::Path, _format: &str) -> Result<Vec<String>, DomainError> {
            Ok(Vec::new())
        }
        async fn get_character_chat_summary(&self, _character_name: &str, _file_name: &str, _include_metadata: bool) -> Result<ChatSearchResult, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }
        async fn get_character_chat_metadata(&self, _character_name: &str, _file_name: &str) -> Result<Value, DomainError> {
            let chat = self.chat.lock().unwrap();
            Ok(serde_json::to_value(&chat.chat_metadata).unwrap_or_else(|_| json!({})))
        }
        async fn set_character_chat_metadata_extension(&self, _character_name: &str, _file_name: &str, _namespace: &str, _value: Value) -> Result<(), DomainError> {
            Ok(())
        }
        async fn set_character_chat_metadata_variables(&self, _character_name: &str, _file_name: &str, variables: Value) -> Result<(), DomainError> {
            self.variables_writes.lock().unwrap().push(variables.clone());
            let mut chat = self.chat.lock().unwrap();
            chat.chat_metadata.variables = serde_json::from_value::<BTreeMap<String, Value>>(variables.clone()).unwrap_or_default().into_iter().collect();
            Ok(())
        }
        async fn get_character_chat_store_json(&self, _character_name: &str, _file_name: &str, _namespace: &str, _key: &str) -> Result<Value, DomainError> {
            Ok(Value::Null)
        }
        async fn set_character_chat_store_json(&self, _character_name: &str, _file_name: &str, _namespace: &str, _key: &str, _value: Value) -> Result<(), DomainError> {
            Ok(())
        }
        async fn update_character_chat_store_json(&self, _character_name: &str, _file_name: &str, _namespace: &str, _key: &str, _value: Value) -> Result<(), DomainError> {
            Ok(())
        }
        async fn rename_character_chat_store_key(&self, _character_name: &str, _file_name: &str, _namespace: &str, _key: &str, _new_key: &str) -> Result<(), DomainError> {
            Ok(())
        }
        async fn delete_character_chat_store_json(&self, _character_name: &str, _file_name: &str, _namespace: &str, _key: &str) -> Result<(), DomainError> {
            Ok(())
        }
        async fn list_character_chat_store_keys(&self, _character_name: &str, _file_name: &str, _namespace: &str) -> Result<Vec<String>, DomainError> {
            Ok(Vec::new())
        }
        async fn find_last_character_chat_message(&self, _character_name: &str, _file_name: &str, _query: FindLastMessageQuery) -> Result<Option<LocatedChatMessage>, DomainError> {
            Ok(None)
        }
        async fn read_character_chat_messages(&self, _character_name: &str, _file_name: &str, _indices: &[usize]) -> Result<ChatMessagesReadResult, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }
        async fn search_character_chat_messages(&self, _character_name: &str, _file_name: &str, _query: ChatMessageSearchQuery) -> Result<Vec<ChatMessageSearchHit>, DomainError> {
            Ok(Vec::new())
        }
        async fn clear_cache(&self) -> Result<(), DomainError> {
            Ok(())
        }
    }

    /// Collects the frames; publishes go to a second list.
    #[derive(Default)]
    struct CollectingSink {
        frames: Mutex<Vec<GenerationEvent>>,
        published: Mutex<Vec<(String, Value)>>,
    }

    impl CollectingSink {
        fn events(&self) -> Vec<GenerationEvent> {
            self.frames.lock().unwrap().clone()
        }
        fn kinds(&self) -> Vec<&'static str> {
            self.events().iter().map(GenerationEvent::kind).collect()
        }
        fn published(&self) -> Vec<String> {
            self.published.lock().unwrap().iter().map(|(name, _)| name.clone()).collect()
        }
    }

    impl GenerationSink for CollectingSink {
        fn emit(&self, event: &GenerationEvent) {
            self.frames.lock().unwrap().push(event.clone());
        }
        fn publish(&self, event: &str, payload: &Value) {
            self.published.lock().unwrap().push((event.to_string(), payload.clone()));
        }
    }

    fn sample_chat() -> Chat {
        Chat {
            user_name: "Bob".to_string(),
            character_name: "Alice".to_string(),
            create_date: "d".to_string(),
            chat_metadata: Default::default(),
            messages: vec![tt_domain::models::chat::ChatMessage::user("Bob", "Hello there")],
            file_name: Some("Story".to_string()),
        }
    }

    fn prepared() -> PreparedRequest {
        PreparedRequest {
            payload: serde_json::Map::new(),
            wire: WireFormat::OpenAi,
            connection_key: "custom|gpt|http://x".to_string(),
            model: "gpt".to_string(),
            api: "custom".to_string(),
            stop_strings: Default::default(),
        }
    }

    fn request(id: &str, operation: Operation) -> GenerationRequest {
        GenerationRequest {
            id: id.to_string(),
            operation,
            character: "Alice".to_string(),
            chat: Some("Story".to_string()),
            prepared: prepared(),
            estimated_prompt_tokens: 100,
            calibration: calibration::Calibration::NEUTRAL,
            collect_reasoning: false,
            cleanup: Default::default(),
            continue_postfix: " ".to_string(),
            count_tokens: false,
            macros: None,
            render: None,
        }
    }

    /// A settings service on a real temporary directory: the only one there is.
    async fn settings_service() -> (Arc<SettingsService>, PathBuf) {
        let root = std::env::temp_dir().join(format!("tt-generation-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let repository = Arc::new(tt_adapter_storage_core_placeholder::settings_repository(root.clone()).await);
        let _ = repository;
        (todo!(), root)
    }

    use std::path::PathBuf;
    mod tt_adapter_storage_core_placeholder {}
}
