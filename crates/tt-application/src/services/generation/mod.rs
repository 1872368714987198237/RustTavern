//! Generation: one request from prompt to saved reply.
//!
//! - [`machine`]: the state machine, pure and synchronous.
//! - [`stream`]: the upstream chunks read into items.
//! - [`persist`]: what the reply does to the chat; branches.
//! - [`cleanup`]: the stored text's rules.
//! - [`request`]: the gateway payload from the settings.
//! - [`calibration`]: token usage against the estimate (§11.7).
//! - [`tools`]: local and delegated tool execution for multi-turn streams.
//!
//! [`GenerationService`] is the async shell around them: it registers the
//! generation, runs the gateway, feeds the machine, buffers every frame for
//! `GET /api/v1/stream/{id}` replay, and when the stream ends it saves the
//! reply, the variables the macros changed and the calibration. The logic is
//! in the modules above; the shell only sequences I/O.

pub mod calibration;
pub mod cleanup;
pub mod machine;
pub mod persist;
pub mod request;
pub mod stream;
pub mod tools;

pub use machine::{
    CalibrationReport, GenerationError, GenerationEvent, GenerationMachine, GenerationResult, GenerationSnapshot, HtmlThrottle, MachineOptions,
    Operation, PersistedMessage, Phase, RenderCache, StreamItem, TokenUsage, ToolCall,
};
pub use persist::{PersistError, PersistSettings};
pub use request::PreparedRequest;
pub use stream::{StreamError, WireFormat};
pub use tools::{ToolCallOutcome, ToolExecutor, ToolRunRecord};

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::{broadcast, oneshot, watch};
use tt_domain::models::chat::Chat;
use tt_domain::models::regex_script::{RegexPlacement, RegexScript};
use tt_ports::repositories::chat_repository::ChatRepository;

use crate::dto::chat_completion_dto::ChatCompletionGenerateRequestDto;
use crate::dto::chat_history_dto::{ChatHistoryLocator, CurrentCommitReason};
use crate::dto::settings_dto::{UserSettingsPatchDto, UserSettingsPatchOpDto};
use crate::dto::tokenization_dto::OpenAiTokenCountRequestDto;
use crate::errors::ApplicationError;
use crate::services::chat_completion_service::ChatCompletionService;
use crate::services::chat_history_coordinator::ChatHistoryCoordinator;
use crate::services::macro_service::SharedMacros;
use crate::services::message_renderer::{MessageRenderer, RenderRequest};
use crate::services::settings_service::SettingsService;
use crate::services::tokenization_service::TokenizationService;

/// How often the message is re-rendered while it streams.
pub const RENDER_INTERVAL: Duration = Duration::from_millis(250);
/// The most tool rounds one generation may run before the model must answer.
pub const MAX_TOOL_ROUNDS: usize = 8;
/// How long a finished generation stays visible to `status` and `subscribe`.
const FINISHED_TTL: Duration = Duration::from_secs(600);
/// How many live frames a streaming subscriber may lag before it has to
/// resynchronize from the replay buffer.
const EVENT_BUFFER: usize = 1024;

/// A settings key, at the top level or under `oai_settings` (the legacy
/// keeps both, depending on the age of the file).
pub(crate) fn setting<'a>(document: &'a Value, key: &str) -> Option<&'a Value> {
    document.get(key).or_else(|| document.get("oai_settings").and_then(|nested| nested.get(key)))
}

/// Controllable retry policy for one generation (`rusttavern_auto_retry`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(default)]
pub struct AutoRetryConfig {
    pub enabled: bool,
    pub max_retries: u32,
    pub min_tokens: u32,
    pub retry_on_error: bool,
    pub retry_on_empty: bool,
    pub retry_delay_ms: u64,
    pub backoff_multiplier: f64,
}

impl Default for AutoRetryConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_retries: 3,
            min_tokens: 0,
            retry_on_error: true,
            retry_on_empty: true,
            retry_delay_ms: 1500,
            backoff_multiplier: 1.5,
        }
    }
}

impl AutoRetryConfig {
    /// Clamps the numeric fields to their supported ranges.
    pub fn normalized(&self) -> Self {
        Self {
            enabled: self.enabled,
            max_retries: self.max_retries.min(10),
            min_tokens: self.min_tokens,
            retry_on_error: self.retry_on_error,
            retry_on_empty: self.retry_on_empty,
            retry_delay_ms: self.retry_delay_ms.clamp(200, 30_000),
            backoff_multiplier: if self.backoff_multiplier.is_finite() {
                self.backoff_multiplier.clamp(1.0, 3.0)
            } else {
                AutoRetryConfig::default().backoff_multiplier
            },
        }
    }
}

/// Fallback completion-token estimate when the provider omits `usage`:
/// non-ASCII (CJK/Kana/Hangul) characters count as about one token each and
/// ASCII characters as about four per token.
fn estimated_fallback_tokens(text: &str) -> u32 {
    let mut ascii = 0usize;
    let mut non_ascii = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
    }
    u32::try_from(ascii.div_ceil(4).saturating_add(non_ascii)).unwrap_or(u32::MAX)
}

fn observed_completion_tokens(usage: Option<TokenUsage>, text: &str) -> u32 {
    usage
        .map(|usage| usage.completion_tokens)
        .filter(|tokens| *tokens > 0)
        .unwrap_or_else(|| estimated_fallback_tokens(text))
}

fn is_retryable_error_code(code: &str) -> bool {
    matches!(code, "upstream_failure" | "invalid_stream" | "too_many_requests" | "internal")
}

/// Where the frames of one generation go.
///
/// The host implements it with the stream registry and the event bus; tests
/// collect into a vector. Frames buffered by the service are also broadcast
/// through [`GenerationService::subscribe`].
pub trait GenerationSink: Send + Sync {
    /// One frame of `GET /api/v1/stream/{id}`.
    fn emit(&self, event: &GenerationEvent);
    /// An event for the global feed (`GET /api/v1/events`).
    fn publish(&self, event: &str, payload: &Value);
    /// A committed resource invalidation for multi-client sync.
    fn resource_changed(&self, _resource: &str, _action: &str, _target: Option<&str>, _client_id: Option<&str>) {}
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
#[derive(Clone)]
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
    /// The prompt's unscaled token estimate: what [`calibration::Calibration::observe`]
    /// divides the API's reported usage by.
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
    /// Runs local tool calls and persists the chat state they changed.
    pub tool_executor: Option<Arc<dyn ToolExecutor>>,
    /// OpenAI-format tools from the client/host extension; calls that are
    /// not local are delegated back to the host.
    pub delegated_tools: Vec<Value>,
    /// How many tool rounds may run before the final answer; capped at
    /// [`MAX_TOOL_ROUNDS`].
    pub max_tool_rounds: usize,
    /// How long a delegated tool call waits for its host result.
    pub tool_timeout: Duration,
    /// Retry policy for this generation (`AutoRetryConfig::default()` = off).
    pub auto_retry: AutoRetryConfig,
    /// The client that started this generation, echoed in sync events.
    pub client_id: Option<String>,
}

/// What `status` answers: which chat, and the machine's state.
#[derive(Debug, Clone, Serialize, TS)]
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
    /// When the entry was registered; [`GenerationService::abort_active`]
    /// picks the newest active entry.
    started_at: Instant,
    /// Registration order tiebreaker for [`Self::started_at`].
    seq: u64,
    /// When the run ended, for the sweep.
    finished_at: Mutex<Option<Instant>>,
    /// Every frame emitted so far, for late SSE subscribers.
    history: Mutex<Vec<GenerationEvent>>,
    /// Live frames for subscribers already watching.
    events: broadcast::Sender<GenerationEvent>,
    /// Flipped once the run (including persistence and the `done` frame) ended.
    done: watch::Sender<bool>,
    /// Flips when the user aborts, so a delegated tool wait can stop.
    abort_watch: watch::Sender<bool>,
    /// Delegated calls waiting for the host's result, by call id.
    pending_tools: Mutex<HashMap<String, oneshot::Sender<ToolCallOutcome>>>,
    /// The stored text after cleanup, for [`GenerationService::wait`].
    final_text: Mutex<Option<String>>,
}

impl InFlight {
    fn lock(&self) -> std::sync::MutexGuard<'_, GenerationMachine> {
        self.machine.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records a frame for replay and broadcasts it, then hands it to the sink.
    ///
    /// The history push and the broadcast happen under one lock, and
    /// [`Self::subscribe`] takes its snapshot and subscribes under the same
    /// lock: a subscriber sees every frame either in the replay or live,
    /// never both and never neither.
    fn emit(&self, sink: &dyn GenerationSink, event: &GenerationEvent) {
        {
            let mut history = self.history.lock().unwrap_or_else(PoisonError::into_inner);
            history.push(event.clone());
            let _ = self.events.send(event.clone());
        }
        sink.emit(event);
    }

    fn subscribe(&self) -> (Vec<GenerationEvent>, broadcast::Receiver<GenerationEvent>) {
        let history = self.history.lock().unwrap_or_else(PoisonError::into_inner);
        let receiver = self.events.subscribe();
        (history.clone(), receiver)
    }
}

/// Marks a generation failed if its spawned task panics before reaching a
/// terminal phase, so `has_active_for_chat`, `wait` and subscribers never hang.
struct RunDropGuard {
    entry: Option<Arc<InFlight>>,
}

impl RunDropGuard {
    fn new(entry: Arc<InFlight>) -> Self {
        Self { entry: Some(entry) }
    }

    fn disarm(&mut self) {
        self.entry = None;
    }
}

impl Drop for RunDropGuard {
    fn drop(&mut self) {
        let Some(entry) = self.entry.take() else {
            return;
        };
        entry.pending_tools.lock().unwrap_or_else(PoisonError::into_inner).clear();
        {
            let mut machine = entry.lock();
            if !machine.is_terminal() {
                let _ = machine.fail("internal", "generation task panicked");
            }
        }
        // Unwinding skips the normal completion path: always mark the entry
        // ended so `has_active_for_chat` and `wait` cannot hang.
        *entry.finished_at.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        entry.done.send_replace(true);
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
    next_seq: AtomicU64,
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
            next_seq: AtomicU64::new(0),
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
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        let (done, _) = watch::channel(false);
        let (abort_watch, _) = watch::channel(false);

        let mut in_flight = self.lock_registry();
        Self::sweep(&mut in_flight);
        if in_flight.contains_key(&request.id) {
            return Err(ApplicationError::Conflict(format!("Generation id already in use: {}", request.id)));
        }
        if Self::has_active_locked(&in_flight, &request.character, request.chat.as_deref()) {
            return Err(ApplicationError::Conflict(format!(
                "A generation is already running on {}/{}",
                request.character,
                request.chat.clone().unwrap_or_default()
            )));
        }
        let started_at = Instant::now();
        let seq = self.next_seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let machine = GenerationMachine::new(&request.id, request.operation, options, chrono::Utc::now());
        let entry = Arc::new(InFlight {
            machine: Mutex::new(machine),
            character: request.character.clone(),
            chat: request.chat.clone(),
            started_at,
            seq,
            finished_at: Mutex::new(None),
            history: Mutex::new(Vec::new()),
            events,
            done,
            abort_watch,
            pending_tools: Mutex::new(HashMap::new()),
            final_text: Mutex::new(None),
        });
        in_flight.insert(request.id.clone(), Arc::clone(&entry));
        drop(in_flight);

        let service = Arc::clone(self);
        tokio::spawn(async move {
            let mut guard = RunDropGuard::new(Arc::clone(&entry));
            service.run(request, entry, sink).await;
            guard.disarm();
        });
        Ok(())
    }

    /// Whether a generation is currently streaming for this chat.
    pub fn has_active_for_chat(&self, character: &str, chat: Option<&str>) -> bool {
        let in_flight = self.lock_registry();
        Self::has_active_locked(&in_flight, character, chat)
    }

    /// Whether a generation with this id is still registered (running, or
    /// finished within [`FINISHED_TTL`]).
    pub fn has_generation(&self, id: &str) -> bool {
        self.lock_registry().contains_key(id)
    }

    /// The user's stop. The text so far is kept; `done` follows with
    /// `status: "aborted"`. `false` when the id is unknown or already ended.
    pub fn abort(&self, id: &str) -> bool {
        let Some(entry) = self.find(id) else {
            return false;
        };
        let aborted = entry.lock().abort();
        if aborted {
            entry.abort_watch.send_replace(true);
            self.gateway.cancel(id);
        }
        aborted
    }

    /// Delivers the host's result for a delegated tool call. Returns
    /// `Ok(false)` when the call already settled or timed out.
    pub fn submit_tool_result(&self, generation_id: &str, call_id: &str, outcome: ToolCallOutcome) -> Result<bool, ApplicationError> {
        let Some(entry) = self.find(generation_id) else {
            return Err(ApplicationError::NotFound(format!("Generation not found: {generation_id}")));
        };
        let sender = entry.pending_tools.lock().unwrap_or_else(PoisonError::into_inner).remove(call_id);
        Ok(sender.is_some_and(|sender| sender.send(outcome).is_ok()))
    }

    /// Aborts the most recently started active generation (or returns `None`
    /// if none is active).
    pub fn abort_active(&self) -> Option<String> {
        let id = {
            let in_flight = self.lock_registry();
            in_flight
                .iter()
                .filter(|(_, entry)| !entry.lock().is_terminal())
                .max_by_key(|(_, entry)| (entry.started_at, entry.seq))
                .map(|(id, _)| id.clone())?
        };
        if self.abort(&id) { Some(id) } else { None }
    }

    /// The ids of the generations that have not reached a terminal phase.
    pub fn active_ids(&self) -> Vec<String> {
        let in_flight = self.lock_registry();
        let mut ids: Vec<String> = in_flight
            .iter()
            .filter(|(_, entry)| !entry.lock().is_terminal())
            .map(|(id, _)| id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// Replays the frames emitted so far for `id` and returns a receiver for
    /// the frames still to come. `None` when the id is unknown (or swept).
    pub fn subscribe(&self, id: &str) -> Option<(Vec<GenerationEvent>, broadcast::Receiver<GenerationEvent>)> {
        let entry = self.find(id)?;
        Some(entry.subscribe())
    }

    /// Waits until generation `id` reaches a terminal phase and returns its
    /// final text (or error if failed / unknown).
    pub async fn wait(&self, id: &str) -> Result<String, ApplicationError> {
        let Some(entry) = self.find(id) else {
            return Err(ApplicationError::NotFound(format!("Generation not found: {id}")));
        };
        let mut done = entry.done.subscribe();
        loop {
            if *done.borrow() {
                break;
            }
            if done.changed().await.is_err() {
                break;
            }
        }
        let machine = entry.lock();
        // A finished or aborted generation can still carry an error recorded
        // by persistence or variable saving; `wait` reports it as a failure.
        if let Some(error) = machine.error() {
            let (code, message) = (error.code.clone(), error.message.clone());
            return Err(ApplicationError::InternalError(format!("{code}: {message}")));
        }
        match machine.phase() {
            Phase::Finished | Phase::Aborted => {
                drop(machine);
                if let Some(text) = entry.final_text.lock().unwrap_or_else(PoisonError::into_inner).clone() {
                    return Ok(text);
                }
                let machine = entry.lock();
                Ok(match machine.done_event() {
                    Some(GenerationEvent::Done { message_text, text, .. }) => message_text.unwrap_or(text),
                    _ => machine.text().to_string(),
                })
            }
            Phase::Failed => Err(ApplicationError::InternalError(format!("Generation {id} failed"))),
            Phase::Starting | Phase::Streaming => Err(ApplicationError::InternalError(format!("Generation {id} ended without a terminal phase"))),
        }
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

    /// Whether `in_flight` holds a non-terminal generation that will write to
    /// `character/chat`. Non-persisting operations (`Quiet`, `Impersonate`)
    /// never touch the chat file, so they do not block one another.
    fn has_active_locked(in_flight: &HashMap<String, Arc<InFlight>>, character: &str, chat: Option<&str>) -> bool {
        in_flight.values().any(|entry| {
            let machine = entry.lock();
            !machine.is_terminal()
                && machine.operation().persists()
                && entry.character == character
                && entry.chat.as_deref() == chat
        })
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
        let sink: &dyn GenerationSink = sink.as_ref();
        let id = request.id.clone();
        let operation = request.operation;
        let scope = json!({ "generation_id": id, "operation": operation, "character": request.character, "chat": request.chat });
        for event in entry.lock().begin() {
            entry.emit(sink, &event);
        }
        sink.publish("generation_started", &scope);

        let mut base_payload = request.prepared.payload.clone();
        let local_schemas = request.tool_executor.as_ref().map(|executor| executor.tool_schemas()).unwrap_or_default();
        let schemas = combine_tool_schemas(local_schemas, request.delegated_tools.clone());
        request::attach_tools(&mut base_payload, schemas);
        let delegated_tool_names: HashSet<String> = request.delegated_tools.iter().filter_map(tool_function_name).map(str::to_string).collect();

        let max_tool_rounds = request.max_tool_rounds.min(MAX_TOOL_ROUNDS);
        let auto_retry = request.auto_retry.normalized();
        let mut throttle = HtmlThrottle::new(RENDER_INTERVAL);
        let mut cache = RenderCache::default();
        let mut tool_runs: Vec<ToolRunRecord> = Vec::new();
        let mut first_prompt_tokens: Option<u32> = None;
        let mut aborted = false;
        let mut failed = false;
        let mut attempt: u32 = 0;

        'attempts: loop {
            if entry.lock().is_aborted() {
                aborted = true;
                break 'attempts;
            }
            let mut payload = base_payload.clone();
            let mut round: usize = 0;
            let mut attempt_error: Option<(String, String)> = None;
            tool_runs.clear();

        'rounds: loop {
            if entry.lock().is_aborted() {
                aborted = true;
                break;
            }

            let (sender, mut receiver) = unbounded_channel::<String>();
            let gateway_task = {
                let gateway = Arc::clone(&self.gateway);
                let gateway_id = id.clone();
                let payload = ChatCompletionGenerateRequestDto { payload: payload.clone() };
                Some(tokio::spawn(async move { gateway.stream(payload, &gateway_id, sender).await }))
            };

            let mut stream_error: Option<StreamError> = None;
            let mut stopped_by_marker = false;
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
                    entry.emit(sink, event);
                }
                let (stopped, aborted_now, display_text) = {
                    let machine = entry.lock();
                    (machine.is_stopped(), machine.is_aborted(), machine.display_text().to_string())
                };
                if stopped || aborted_now {
                    self.gateway.cancel(&id);
                    stopped_by_marker = stopped;
                    break;
                }
                if dirty
                    && throttle.due(Instant::now())
                    && cache.get(&display_text).is_none()
                    && let Some(render) = &request.render
                {
                    let html = self.render(render, &display_text, true).await;
                    cache.put(&display_text, html.clone());
                    throttle.rendered(Instant::now());
                    let event = GenerationEvent::Html { html, text: display_text.clone(), is_final: false };
                    entry.emit(sink, &event);
                    sink.publish("message_updated", &json!({ "generation_id": id, "character": request.character, "chat": request.chat, "text": display_text, "is_final": false }));
                }
            }

            let outcome = match gateway_task {
                Some(task) => task.await.unwrap_or_else(|error| Err(ApplicationError::InternalError(format!("Stream task join failed: {error}")))),
                None => Ok(()),
            };
            if round == 0 && first_prompt_tokens.is_none() {
                first_prompt_tokens = entry.lock().usage().map(|usage| usage.prompt_tokens).filter(|prompt| *prompt > 0);
            }
            let phase = entry.lock().phase();
            if phase == Phase::Aborted {
                aborted = true;
                break 'attempts;
            }
            if let Some(error) = stream_error {
                attempt_error = Some(stream_failure(&error));
                break 'rounds;
            }
            if !stopped_by_marker && let Err(error) = outcome {
                attempt_error = Some(failure(&error));
                break 'rounds;
            }

            let (round_text, mut calls) = {
                let machine = entry.lock();
                (machine.text().to_string(), machine.tool_calls().to_vec())
            };
            calls.retain(|call| call.id.is_some() || call.name.is_some() || !call.arguments.is_empty());

            if round < max_tool_rounds && !calls.is_empty() && !stopped_by_marker {
                let mut round_results: Vec<(String, String, String)> = Vec::with_capacity(calls.len());
                let mut aborted_mid_round = false;
                for (index, call) in calls.iter_mut().enumerate() {
                    if entry.lock().is_aborted() {
                        aborted_mid_round = true;
                        break;
                    }
                    if call.id.as_deref().is_none_or(|call_id| call_id.trim().is_empty()) {
                        call.id = Some(format!("call_{round}_{index}"));
                    }
                    let call_id = call.id.clone().unwrap_or_else(|| format!("call_{round}_{index}"));
                    let name = call.name.clone().unwrap_or_default();
                    let arguments = call.arguments.clone();
                    let local_executor = request.tool_executor.as_ref().filter(|executor| executor.is_local(&name));
                    let delegated = local_executor.is_none() && delegated_tool_names.contains(&name);
                    // Register the pending call BEFORE emitting the request:
                    // a fast host may answer synchronously from the frame.
                    let mut pending_receiver = None;
                    if delegated {
                        let (sender, receiver) = oneshot::channel();
                        entry.pending_tools.lock().unwrap_or_else(PoisonError::into_inner).insert(call_id.clone(), sender);
                        pending_receiver = Some(receiver);
                    }
                    entry.emit(
                        sink,
                        &GenerationEvent::ToolCallRequest {
                            call_id: call_id.clone(),
                            name: name.clone(),
                            arguments: arguments.clone(),
                            delegated,
                        },
                    );

                    let outcome = match local_executor {
                        Some(executor) => Some(executor.execute_local(call).await),
                        None if !delegated => Some(ToolCallOutcome {
                            ok: false,
                            content: format!("Unknown tool: {name}"),
                            data: Value::Null,
                            card_kind: None,
                        }),
                        None => {
                            let receiver = pending_receiver.expect("a delegated call registered its receiver");
                            let abort_watch = entry.abort_watch.subscribe();
                            let outcome = tokio::select! {
                                biased;
                                () = wait_for_abort(abort_watch) => None,
                                result = receiver => Some(result.unwrap_or_else(|_| ToolCallOutcome {
                                    ok: false,
                                    content: "Tool execution was cancelled".to_string(),
                                    data: Value::Null,
                                    card_kind: None,
                                })),
                                () = tokio::time::sleep(request.tool_timeout) => Some(ToolCallOutcome {
                                    ok: false,
                                    content: "Tool execution timed out".to_string(),
                                    data: Value::Null,
                                    card_kind: None,
                                }),
                            };
                            entry.pending_tools.lock().unwrap_or_else(PoisonError::into_inner).remove(&call_id);
                            if outcome.is_none() || entry.lock().is_aborted() {
                                aborted_mid_round = true;
                                break;
                            }
                            outcome
                        }
                    };
                    let Some(outcome) = outcome else {
                        aborted_mid_round = true;
                        break;
                    };

                    entry.emit(
                        sink,
                        &GenerationEvent::ToolResult {
                            call_id: call_id.clone(),
                            name: name.clone(),
                            ok: outcome.ok,
                            content: outcome.content.clone(),
                            data: outcome.data.clone(),
                            card_kind: outcome.card_kind.clone(),
                        },
                    );
                    tool_runs.push(ToolRunRecord {
                        call_id: call_id.clone(),
                        name: name.clone(),
                        arguments,
                        ok: outcome.ok,
                        content: outcome.content.clone(),
                        data: outcome.data,
                        card_kind: outcome.card_kind,
                    });
                    round_results.push((call_id, name, outcome.content));
                    if entry.lock().is_aborted() {
                        aborted_mid_round = true;
                        break;
                    }
                }
                if aborted_mid_round || entry.lock().is_aborted() {
                    aborted = true;
                    break 'rounds;
                }
                request::append_tool_round_messages(&mut payload, &round_text, &calls, &round_results);
                entry.lock().start_next_round();
                round += 1;
                continue 'rounds;
            }
            break 'rounds;
        }

            if aborted || entry.lock().is_aborted() {
                aborted = true;
                break 'attempts;
            }

            let allow_retry = auto_retry.enabled && attempt < auto_retry.max_retries;
            let retry_reason = if let Some((code, message)) = attempt_error {
                if allow_retry && auto_retry.retry_on_error && is_retryable_error_code(&code) {
                    Some(format!("API 错误: {message}"))
                } else {
                    self.fail(&entry, sink, &scope, code, message);
                    failed = true;
                    break 'attempts;
                }
            } else {
                let (text, usage) = {
                    let machine = entry.lock();
                    (machine.text().to_string(), machine.usage())
                };
                if allow_retry && auto_retry.retry_on_empty && text.trim().is_empty() {
                    Some("输出为空".to_string())
                } else if allow_retry && auto_retry.min_tokens > 0 {
                    let observed = observed_completion_tokens(usage, &text);
                    if observed < auto_retry.min_tokens {
                        Some(format!("输出不足 {} tokens（实得 {}）", auto_retry.min_tokens, observed))
                    } else {
                        None
                    }
                } else {
                    None
                }
            };

            let Some(reason) = retry_reason else {
                break 'attempts;
            };
            let delay_ms = (auto_retry.retry_delay_ms as f64 * auto_retry.backoff_multiplier.powi(attempt as i32))
                .clamp(200.0, 60_000.0) as u64;
            let event = GenerationEvent::RetryScheduled {
                attempt: attempt + 1,
                max_retries: auto_retry.max_retries,
                delay_ms,
                reason,
            };
            entry.emit(sink, &event);
            let abort_wait = wait_for_abort(entry.abort_watch.subscribe());
            tokio::pin!(abort_wait);
            tokio::select! {
                biased;
                () = &mut abort_wait => {
                    aborted = true;
                }
                () = tokio::time::sleep(Duration::from_millis(delay_ms)) => {}
            }
            if aborted || entry.lock().is_aborted() {
                aborted = true;
                break 'attempts;
            }
            entry.lock().reset_for_retry(chrono::Utc::now());
            attempt += 1;
        }

        if failed {
            *entry.finished_at.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
            entry.done.send_replace(true);
            return;
        }
        entry.lock().set_tool_runs(tool_runs);
        let finished = entry.lock().finish(chrono::Utc::now());
        for event in &finished {
            entry.emit(sink, event);
        }
        let was_aborted = aborted || entry.lock().is_aborted();
        if !was_aborted
            && let Some(executor) = &request.tool_executor
            && let Err(error) = executor.finish().await
        {
            let (code, message) = failure(&error);
            tracing::error!(generation_id = %id, code = %code, "the tool executor could not finish: {message}");
            entry.lock().record_error(code, message);
        }
        self.complete(&request, &entry, sink, &mut cache, was_aborted, first_prompt_tokens).await;
        *entry.finished_at.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        // `send_replace`, not `send`: a `wait` subscriber may subscribe after
        // the run ended, and must still observe the terminal value.
        entry.done.send_replace(true);
    }

    /// The stream ended: save the reply, the variables and the calibration,
    /// send the final `html` and `done`.
    async fn complete(
        self: &Arc<Self>,
        request: &GenerationRequest,
        entry: &InFlight,
        sink: &dyn GenerationSink,
        cache: &mut RenderCache,
        aborted: bool,
        calibration_prompt_tokens: Option<u32>,
    ) {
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
                    if let Some(chat_file) = request.chat.as_deref() {
                        let target = format!("{}/{}", request.character, chat_file);
                        sink.resource_changed("chat", "updated", Some(&target), request.client_id.as_deref());
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    // The reply failed to save, but the generation itself
                    // finished: record the error for `status`/`wait` instead
                    // of emitting an `error` frame, so the stream ends with
                    // the single terminal `done` (with `persisted: false`).
                    let (code, message) = failure(&error);
                    tracing::error!(generation_id = %id, code = %code, "the reply could not be saved: {message}");
                    entry.lock().record_error(code, message);
                }
            }
        } else {
            final_text = request.cleanup.clean(&result.text, true);
        }
        *entry.final_text.lock().unwrap_or_else(PoisonError::into_inner) = Some(final_text.clone());
        if let Err(error) = self.save_variables(request).await {
            let (code, message) = failure(&error);
            tracing::warn!(generation_id = %id, code = %code, "the variables could not be saved: {message}");
            entry.lock().record_error(code, message);
        }
        let local_schemas = request.tool_executor.as_ref().map(|executor| executor.tool_schemas()).unwrap_or_default();
        let has_tools = !local_schemas.is_empty() || !request.delegated_tools.is_empty();
        if !has_tools
            && let Some(report) = self.record_calibration(request, calibration_prompt_tokens).await
        {
            entry.lock().record_calibration(report);
        }

        if let Some(render) = &request.render {
            let text = entry.lock().display_text().to_string();
            let text = if final_text.starts_with(&text) { final_text } else { text };
            let html = match cache.get(&text) {
                Some(html) => html.to_string(),
                None => self.render(render, &text, false).await,
            };
            entry.emit(sink, &GenerationEvent::Html { html, text: text.clone(), is_final: true });
            sink.publish("message_updated", &json!({ "generation_id": id, "character": request.character, "chat": request.chat, "text": text, "is_final": true }));
        }
        if let Some(done) = entry.lock().done_event() {
            entry.emit(sink, &done);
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
        // Count before reading the chat: no `.await` between the read and the
        // write, so a concurrent edit cannot slip in during token counting.
        let token_count = match (&self.tokenization, request.count_tokens) {
            (Some(tokenization), true) => count_tokens(tokenization, &request.prepared.model, result).await,
            _ => None,
        };
        let mut chat: Chat = self.chats.get_chat(&request.character, chat_file).await?;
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
        // Compare with what is stored even when the map is now empty: deleting
        // the last variable must persist `{}`.
        if let Some(chat_file) = request.chat.as_deref() {
            let stored = self.chats.get_character_chat_metadata(&request.character, chat_file).await?;
            let stored = object_of(stored.get("variables"));
            let local = serde_json::to_value(&variables.local)
                .map_err(|error| ApplicationError::InternalError(format!("Could not serialize local variables: {error}")))?;
            if Value::Object(stored) != local {
                self.chats.set_character_chat_metadata_variables(&request.character, chat_file, local).await?;
            }
        }
        let document = self.settings.sillytavern_document().await?;
        let stored = object_of(document.pointer("/extension_settings/variables/global"));
        let global = serde_json::to_value(&variables.global)
            .map_err(|error| ApplicationError::InternalError(format!("Could not serialize global variables: {error}")))?;
        if Value::Object(stored) != global {
            let ops = calibration::set_nested(&document, &["extension_settings", "variables", "global"], global);
            self.save_settings(ops).await?;
        }
        Ok(())
    }

    /// The usage against the estimate, stored for the next request.
    async fn record_calibration(
        &self,
        request: &GenerationRequest,
        calibration_prompt_tokens: Option<u32>,
    ) -> Option<CalibrationReport> {
        // Round 0's prompt usage only: an accumulated multi-round total or a
        // prompt with attached tool schemas would skew the multiplier.
        let reported = calibration_prompt_tokens?;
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
    async fn save_settings(&self, ops: Vec<UserSettingsPatchOpDto>) -> Result<(), ApplicationError> {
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

    fn fail(&self, entry: &InFlight, sink: &dyn GenerationSink, scope: &Value, code: String, message: String) {
        let events = entry.lock().fail(code, message);
        for event in &events {
            entry.emit(sink, event);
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
        Ok(count) => u32::try_from(count.token_count).ok(),
        Err(error) => {
            tracing::warn!(%error, "the reply's token count fell back to nothing");
            None
        }
    }
}

/// The variables object of a settings or metadata value; `{}` when absent.
fn object_of(value: Option<&Value>) -> serde_json::Map<String, Value> {
    value.and_then(Value::as_object).cloned().unwrap_or_default()
}

/// After a conflict, the same write against the document as it is now.
fn rebase_ops(ops: &[UserSettingsPatchOpDto], document: &Value) -> Vec<UserSettingsPatchOpDto> {
    ops.iter()
        .map(|op| match op {
            UserSettingsPatchOpDto::Set { path, value } => {
                let merged = merge_with_document(value, document, path);
                UserSettingsPatchOpDto::Set { path: path.clone(), value: merged }
            }
            other => other.clone(),
        })
        .collect()
}

/// The leaf keys of `value` written over what the document has at `path`.
fn merge_with_document(value: &Value, document: &Value, path: &[String]) -> Value {
    let current = path.iter().try_fold(document, |cursor, segment| cursor.get(segment).filter(|found| found.is_object()));
    let (Some(current), Some(incoming)) = (current.and_then(Value::as_object), value.as_object()) else {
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

/// The OpenAI tool name of a function definition, if it has one.
fn tool_function_name(tool: &Value) -> Option<&str> {
    tool.get("function")
        .and_then(|function| function.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

/// Combines local and delegated tool definitions; local definitions win a
/// collision on the same function name.
fn combine_tool_schemas(local: Vec<Value>, delegated: Vec<Value>) -> Vec<Value> {
    let mut seen = HashSet::new();
    let mut tools = Vec::new();
    for tool in local.into_iter().chain(delegated) {
        if let Some(name) = tool_function_name(&tool)
            && !seen.insert(name.to_string())
        {
            continue;
        }
        tools.push(tool);
    }
    tools
}

/// Resolves as soon as the generation is aborted.
async fn wait_for_abort(mut receiver: watch::Receiver<bool>) {
    let _ = receiver.wait_for(|aborted| *aborted).await;
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, HashMap};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use async_trait::async_trait;
    use serde_json::Value;
    use tokio::sync::Mutex as AsyncMutex;
    use tt_domain::errors::DomainError;
    use tt_domain::macros::{MacroEnv, Variables};
    use tt_domain::models::chat::ChatMessage;
    use tt_domain::models::settings::{ChatBackupSettings, RequestProxySettings, RustTavernSettings, SettingsSnapshot, UserSettings};
    use tt_domain::models::upstream_failure::UpstreamFailure;
    use tt_ports::rendering::MessageHtmlRenderer;
    use tt_ports::repositories::chat_repository::{
        ChatExportFormat, ChatImportFormat, ChatMessageSearchHit, ChatMessageSearchQuery, ChatMessagesReadResult, ChatPayloadChunk,
        ChatPayloadCursor, ChatPayloadTail, ChatSearchResult, FindLastMessageQuery, LocatedChatMessage, PinnedCharacterChat,
    };
    use tt_ports::repositories::settings_repository::{SettingsAggregateSignature, SettingsRepository, UserSettingsRevision};
    use tt_ports::settings::{ChatBackupRuntime, ChatBackupStorageStats, RequestProxyRuntime};

    use crate::dto::chat_completion_dto::ChatCompletionGenerateRequestDto;
    use crate::services::macro_service::MacroService;
    use crate::services::regex_service::{BasicMacroExpander, RegexService};

    use super::*;

    /// A gateway that replays scripted chunks.
    struct ScriptedGateway {
        chunks: Vec<Result<String, &'static str>>,
        streams: AtomicUsize,
        cancels: AtomicUsize,
    }

    impl ScriptedGateway {
        fn ok(chunks: Vec<String>) -> Arc<Self> {
            Arc::new(Self { chunks: chunks.into_iter().map(Ok).collect(), streams: AtomicUsize::new(0), cancels: AtomicUsize::new(0) })
        }

        fn failing(chunks: Vec<String>, error: &'static str) -> Arc<Self> {
            let mut script: Vec<Result<String, &'static str>> = chunks.into_iter().map(Ok).collect();
            script.push(Err(error));
            Arc::new(Self { chunks: script, streams: AtomicUsize::new(0), cancels: AtomicUsize::new(0) })
        }
    }

    /// A gateway that replays one script per stream call; each script may end
    /// in an upstream error.
    struct ScriptedAttemptGateway {
        scripts: Vec<Vec<Result<String, &'static str>>>,
        streams: AtomicUsize,
        cancels: AtomicUsize,
    }

    impl ScriptedAttemptGateway {
        fn new(scripts: Vec<Vec<Result<String, &'static str>>>) -> Arc<Self> {
            Arc::new(Self { scripts, streams: AtomicUsize::new(0), cancels: AtomicUsize::new(0) })
        }

        fn ok(text: &str) -> Vec<Result<String, &'static str>> {
            vec![Ok(content_chunk(text)), Ok("[DONE]".to_string())]
        }

        fn empty() -> Vec<Result<String, &'static str>> {
            vec![Ok("[DONE]".to_string())]
        }

        fn err(message: &'static str) -> Vec<Result<String, &'static str>> {
            vec![Err(message)]
        }
    }

    #[async_trait]
    impl CompletionGateway for ScriptedAttemptGateway {
        async fn stream(&self, _payload: ChatCompletionGenerateRequestDto, _stream_id: &str, sender: UnboundedSender<String>) -> Result<(), ApplicationError> {
            let index = self.streams.fetch_add(1, Ordering::SeqCst);
            let script = self.scripts.get(index).or_else(|| self.scripts.last()).cloned().unwrap_or_default();
            for chunk in script {
                match chunk {
                    Ok(chunk) => {
                        if sender.send(chunk).is_err() {
                            return Err(ApplicationError::Cancelled("gone".to_string()));
                        }
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                    Err(message) => return Err(ApplicationError::UpstreamFailure(UpstreamFailure::network("boom", None, message))),
                }
            }
            Ok(())
        }

        fn cancel(&self, _stream_id: &str) -> bool {
            self.cancels.fetch_add(1, Ordering::SeqCst);
            true
        }
    }

    #[async_trait]
    impl CompletionGateway for ScriptedGateway {
        async fn stream(&self, _payload: ChatCompletionGenerateRequestDto, _stream_id: &str, sender: UnboundedSender<String>) -> Result<(), ApplicationError> {
            self.streams.fetch_add(1, Ordering::SeqCst);
            for chunk in &self.chunks {
                match chunk {
                    Ok(chunk) => {
                        if sender.send(chunk.clone()).is_err() {
                            return Err(ApplicationError::Cancelled("gone".to_string()));
                        }
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                    Err(error) => return Err(ApplicationError::UpstreamFailure(UpstreamFailure::network("boom", None, *error))),
                }
            }
            Ok(())
        }

        fn cancel(&self, _stream_id: &str) -> bool {
            self.cancels.fetch_add(1, Ordering::SeqCst);
            true
        }
    }

    /// A gateway that replays one chunk script per stream call, repeating the
    /// last script once exhausted, and records every payload it received.
    struct ScriptedRoundGateway {
        rounds: Vec<Vec<String>>,
        payloads: Mutex<Vec<Value>>,
        streams: AtomicUsize,
        cancels: AtomicUsize,
    }

    impl ScriptedRoundGateway {
        fn new(rounds: Vec<Vec<String>>) -> Arc<Self> {
            Arc::new(Self { rounds, payloads: Mutex::new(Vec::new()), streams: AtomicUsize::new(0), cancels: AtomicUsize::new(0) })
        }

        fn payloads(&self) -> Vec<Value> {
            self.payloads.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl CompletionGateway for ScriptedRoundGateway {
        async fn stream(&self, payload: ChatCompletionGenerateRequestDto, _stream_id: &str, sender: UnboundedSender<String>) -> Result<(), ApplicationError> {
            let index = self.streams.fetch_add(1, Ordering::SeqCst);
            self.payloads.lock().unwrap().push(Value::Object(payload.payload));
            let chunks = self.rounds.get(index).or_else(|| self.rounds.last()).cloned().unwrap_or_default();
            for chunk in chunks {
                if sender.send(chunk).is_err() {
                    return Err(ApplicationError::Cancelled("gone".to_string()));
                }
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            Ok(())
        }

        fn cancel(&self, _stream_id: &str) -> bool {
            self.cancels.fetch_add(1, Ordering::SeqCst);
            true
        }
    }

    /// Local dice tool for the multi-round tests.
    struct LocalDice {
        calls: Mutex<Vec<ToolCall>>,
        finished: AtomicUsize,
    }

    impl LocalDice {
        fn new() -> Arc<Self> {
            Arc::new(Self { calls: Mutex::new(Vec::new()), finished: AtomicUsize::new(0) })
        }
    }

    #[async_trait]
    impl ToolExecutor for LocalDice {
        fn tool_schemas(&self) -> Vec<Value> {
            vec![json!({
                "type": "function",
                "function": {
                    "name": "roll_dice",
                    "description": "Roll dice",
                    "parameters": { "type": "object", "properties": { "sides": { "type": "integer" } } }
                }
            })]
        }

        fn is_local(&self, name: &str) -> bool {
            name == "roll_dice"
        }

        async fn execute_local(&self, call: &ToolCall) -> ToolCallOutcome {
            self.calls.lock().unwrap().push(call.clone());
            ToolCallOutcome { ok: true, content: "15".to_string(), data: json!({ "total": 15 }), card_kind: Some("dice".to_string()) }
        }

        async fn finish(&self) -> Result<(), ApplicationError> {
            self.finished.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
    }

    /// A local tool that panics inside the spawned run task.
    struct PanickingTool;

    #[async_trait]
    impl ToolExecutor for PanickingTool {
        fn tool_schemas(&self) -> Vec<Value> {
            vec![json!({
                "type": "function",
                "function": { "name": "roll_dice", "description": "panic", "parameters": { "type": "object" } }
            })]
        }

        fn is_local(&self, name: &str) -> bool {
            name == "roll_dice"
        }

        async fn execute_local(&self, _call: &ToolCall) -> ToolCallOutcome {
            panic!("tool executor panicked");
        }
    }

    /// A tool executor whose persistence hook fails after a successful reply.
    struct FailingFinishTool;

    #[async_trait]
    impl ToolExecutor for FailingFinishTool {
        fn tool_schemas(&self) -> Vec<Value> {
            Vec::new()
        }

        fn is_local(&self, _name: &str) -> bool {
            false
        }

        async fn execute_local(&self, _call: &ToolCall) -> ToolCallOutcome {
            unreachable!("no tools are offered")
        }

        async fn finish(&self) -> Result<(), ApplicationError> {
            Err(ApplicationError::InternalError("state persist failed".to_string()))
        }
    }

    /// A sink that answers delegated tool calls synchronously from the frame.
    struct InstantDelegatedSink {
        service: Arc<GenerationService>,
        generation_id: String,
        outcome: ToolCallOutcome,
        accepted: AtomicBool,
        frames: Mutex<Vec<GenerationEvent>>,
    }

    impl GenerationSink for InstantDelegatedSink {
        fn emit(&self, event: &GenerationEvent) {
            self.frames.lock().unwrap().push(event.clone());
            if let GenerationEvent::ToolCallRequest { call_id, delegated: true, .. } = event
                && let Ok(true) = self.service.submit_tool_result(&self.generation_id, call_id, self.outcome.clone())
            {
                self.accepted.store(true, Ordering::SeqCst);
            }
        }

        fn publish(&self, _event: &str, _payload: &Value) {}
    }

    /// A gateway that sends one chunk and then waits until it is cancelled.
    struct BlockingGateway {
        first_chunk: String,
        cancel: watch::Sender<bool>,
        cancels: AtomicUsize,
    }

    impl BlockingGateway {
        fn new(first_chunk: impl Into<String>) -> Arc<Self> {
            let (cancel, _) = watch::channel(false);
            Arc::new(Self { first_chunk: first_chunk.into(), cancel, cancels: AtomicUsize::new(0) })
        }
    }

    #[async_trait]
    impl CompletionGateway for BlockingGateway {
        async fn stream(&self, _payload: ChatCompletionGenerateRequestDto, _stream_id: &str, sender: UnboundedSender<String>) -> Result<(), ApplicationError> {
            let _ = sender.send(self.first_chunk.clone());
            let mut cancel = self.cancel.subscribe();
            if *cancel.borrow() {
                return Err(ApplicationError::Cancelled("cancelled".to_string()));
            }
            loop {
                match cancel.changed().await {
                    Ok(()) if *cancel.borrow() => return Err(ApplicationError::Cancelled("cancelled".to_string())),
                    Ok(()) => {}
                    Err(_) => return Ok(()),
                }
            }
        }

        fn cancel(&self, _stream_id: &str) -> bool {
            self.cancels.fetch_add(1, Ordering::SeqCst);
            let _ = self.cancel.send(true);
            true
        }
    }

    /// Like [`BlockingGateway`], but each stream has its own cancel switch so
    /// cancelling one stream never disturbs another.
    struct PerStreamBlockingGateway {
        first_chunk: String,
        cancels: Mutex<HashMap<String, watch::Sender<bool>>>,
        cancels_seen: AtomicUsize,
    }

    impl PerStreamBlockingGateway {
        fn new(first_chunk: impl Into<String>) -> Arc<Self> {
            Arc::new(Self {
                first_chunk: first_chunk.into(),
                cancels: Mutex::new(HashMap::new()),
                cancels_seen: AtomicUsize::new(0),
            })
        }
    }

    #[async_trait]
    impl CompletionGateway for PerStreamBlockingGateway {
        async fn stream(&self, _payload: ChatCompletionGenerateRequestDto, stream_id: &str, sender: UnboundedSender<String>) -> Result<(), ApplicationError> {
            let (cancel, mut cancelled) = watch::channel(false);
            self.cancels.lock().unwrap().insert(stream_id.to_string(), cancel);
            let _ = sender.send(self.first_chunk.clone());
            loop {
                if *cancelled.borrow() {
                    return Err(ApplicationError::Cancelled("cancelled".to_string()));
                }
                match cancelled.changed().await {
                    Ok(()) if *cancelled.borrow() => return Err(ApplicationError::Cancelled("cancelled".to_string())),
                    Ok(()) => {}
                    Err(_) => return Ok(()),
                }
            }
        }

        fn cancel(&self, stream_id: &str) -> bool {
            self.cancels_seen.fetch_add(1, Ordering::SeqCst);
            let cancels = self.cancels.lock().unwrap();
            match cancels.get(stream_id) {
                Some(cancel) => cancel.send(true).is_ok(),
                None => false,
            }
        }
    }

    /// A chat repository that keeps everything in memory and counts writes.
    struct MemoryChats {
        chats: Mutex<HashMap<String, Chat>>,
        saves: AtomicUsize,
        variables_writes: Mutex<Vec<Value>>,
    }

    impl MemoryChats {
        fn of(chats: Vec<Chat>) -> Arc<Self> {
            let map = chats
                .into_iter()
                .map(|chat| (chat.file_name.clone().unwrap_or_else(|| "Story".to_string()), chat))
                .collect();
            Arc::new(Self { chats: Mutex::new(map), saves: AtomicUsize::new(0), variables_writes: Mutex::new(Vec::new()) })
        }

        fn saved(&self, file_name: &str) -> Chat {
            self.chats.lock().unwrap().get(file_name).cloned().expect("saved chat")
        }

        fn saves(&self) -> usize {
            self.saves.load(Ordering::SeqCst)
        }

        fn variables_writes(&self) -> Vec<Value> {
            self.variables_writes.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl ChatRepository for MemoryChats {
        async fn save(&self, chat: &Chat) -> Result<(), DomainError> {
            let key = chat.file_name.clone().unwrap_or_else(|| "Story".to_string());
            self.chats.lock().unwrap().insert(key, chat.clone());
            self.saves.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        async fn get_chat(&self, _character_name: &str, file_name: &str) -> Result<Chat, DomainError> {
            self.chats
                .lock()
                .unwrap()
                .get(file_name)
                .cloned()
                .ok_or_else(|| DomainError::NotFound(format!("chat {file_name}")) )
        }

        async fn get_character_chats(&self, _character_name: &str) -> Result<Vec<Chat>, DomainError> {
            let mut chats: Vec<Chat> = self.chats.lock().unwrap().values().cloned().collect();
            chats.sort_by(|left, right| left.file_name.cmp(&right.file_name));
            Ok(chats)
        }

        async fn get_all_chats(&self) -> Result<Vec<Chat>, DomainError> {
            self.get_character_chats("").await
        }

        async fn delete_chat(&self, _character_name: &str, file_name: &str) -> Result<(), DomainError> {
            self.chats.lock().unwrap().remove(file_name);
            Ok(())
        }

        async fn rename_chat(&self, _character_name: &str, _old_file_name: &str, _new_file_name: &str) -> Result<String, DomainError> {
            Ok(String::new())
        }

        async fn add_message(&self, _character_name: &str, file_name: &str, message: ChatMessage) -> Result<Chat, DomainError> {
            let mut chats = self.chats.lock().unwrap();
            let chat = chats.get_mut(file_name).ok_or_else(|| DomainError::NotFound(format!("chat {file_name}")))?;
            chat.add_message(message);
            Ok(chat.clone())
        }

        async fn search_chats(&self, _query: &str, _character_filter: Option<&str>) -> Result<Vec<ChatSearchResult>, DomainError> {
            Ok(Vec::new())
        }

        async fn list_chat_summaries(&self, _character_filter: Option<&str>, _include_metadata: bool) -> Result<Vec<ChatSearchResult>, DomainError> {
            Ok(Vec::new())
        }

        async fn list_recent_chat_summaries(
            &self,
            _character_filter: Option<&str>,
            _include_metadata: bool,
            _max_entries: usize,
            _pinned: &[PinnedCharacterChat],
        ) -> Result<Vec<ChatSearchResult>, DomainError> {
            Ok(Vec::new())
        }

        async fn import_chat(&self, _character_name: &str, _file_path: &Path, _format: ChatImportFormat) -> Result<Chat, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }

        async fn export_chat(&self, _character_name: &str, _file_name: &str, _target_path: &Path, _format: ChatExportFormat) -> Result<(), DomainError> {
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

        async fn materialize_chat_backup(&self, _backup_file_name: &str) -> Result<PathBuf, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }

        async fn discard_chat_backup_materialization(&self, _path: &Path) -> Result<(), DomainError> {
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

        async fn get_chat_payload_path(&self, _character_name: &str, _file_name: &str) -> Result<PathBuf, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }

        async fn get_chat_payload_tail_lines(&self, _character_name: &str, _file_name: &str, _max_lines: usize) -> Result<ChatPayloadTail, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }

        async fn get_chat_payload_before_lines(
            &self,
            _character_name: &str,
            _file_name: &str,
            _cursor: ChatPayloadCursor,
            _max_lines: usize,
        ) -> Result<ChatPayloadChunk, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }

        async fn import_chat_payload(
            &self,
            _character_name: &str,
            _character_display_name: &str,
            _user_name: &str,
            _file_path: &Path,
            _format: &str,
        ) -> Result<Vec<String>, DomainError> {
            Ok(Vec::new())
        }

        async fn get_character_chat_summary(&self, _character_name: &str, _file_name: &str, _include_metadata: bool) -> Result<ChatSearchResult, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }

        async fn get_character_chat_metadata(&self, _character_name: &str, _file_name: &str) -> Result<Value, DomainError> {
            let chat = self.chats.lock().unwrap();
            let chat = chat.get(_file_name).ok_or_else(|| DomainError::NotFound(format!("chat {_file_name}")))?;
            Ok(serde_json::to_value(&chat.chat_metadata).unwrap_or_else(|_| json!({})))
        }

        async fn set_character_chat_metadata_extension(&self, _character_name: &str, _file_name: &str, _namespace: &str, _value: Value) -> Result<(), DomainError> {
            Ok(())
        }

        async fn set_character_chat_metadata_variables(&self, _character_name: &str, file_name: &str, variables: Value) -> Result<(), DomainError> {
            self.variables_writes.lock().unwrap().push(variables.clone());
            let map = variables.as_object().cloned().unwrap_or_default();
            let mut chats = self.chats.lock().unwrap();
            let chat = chats.get_mut(file_name).ok_or_else(|| DomainError::NotFound(format!("chat {file_name}")))?;
            chat.chat_metadata.variables = map.into_iter().collect();
            Ok(())
        }

        async fn get_character_chat_store_json(&self, _character_name: &str, _file_name: &str, _namespace: &str, _key: &str) -> Result<Value, DomainError> {
            Ok(Value::Null)
        }

        async fn set_character_chat_store_json(
            &self,
            _character_name: &str,
            _file_name: &str,
            _namespace: &str,
            _key: &str,
            _value: Value,
        ) -> Result<(), DomainError> {
            Ok(())
        }

        async fn update_character_chat_store_json(
            &self,
            _character_name: &str,
            _file_name: &str,
            _namespace: &str,
            _key: &str,
            _value: Value,
        ) -> Result<(), DomainError> {
            Ok(())
        }

        async fn rename_character_chat_store_key(
            &self,
            _character_name: &str,
            _file_name: &str,
            _namespace: &str,
            _key: &str,
            _new_key: &str,
        ) -> Result<(), DomainError> {
            Ok(())
        }

        async fn delete_character_chat_store_json(&self, _character_name: &str, _file_name: &str, _namespace: &str, _key: &str) -> Result<(), DomainError> {
            Ok(())
        }

        async fn list_character_chat_store_keys(&self, _character_name: &str, _file_name: &str, _namespace: &str) -> Result<Vec<String>, DomainError> {
            Ok(Vec::new())
        }

        async fn find_last_character_chat_message(
            &self,
            _character_name: &str,
            _file_name: &str,
            _query: FindLastMessageQuery,
        ) -> Result<Option<LocatedChatMessage>, DomainError> {
            Ok(None)
        }

        async fn read_character_chat_messages(&self, _character_name: &str, _file_name: &str, _indices: &[usize]) -> Result<ChatMessagesReadResult, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }

        async fn search_character_chat_messages(
            &self,
            _character_name: &str,
            _file_name: &str,
            _query: ChatMessageSearchQuery,
        ) -> Result<Vec<ChatMessageSearchHit>, DomainError> {
            Ok(Vec::new())
        }

        async fn clear_cache(&self) -> Result<(), DomainError> {
            Ok(())
        }
    }

    /// An in-memory settings repository; only `user_settings` carries data.
    struct MemorySettings {
        user_settings: AsyncMutex<UserSettings>,
        revision: AsyncMutex<Option<UserSettingsRevision>>,
    }

    impl MemorySettings {
        fn new(document: Value) -> Arc<Self> {
            Arc::new(Self { user_settings: AsyncMutex::new(UserSettings { data: document }), revision: AsyncMutex::new(None) })
        }

        async fn document(&self) -> Value {
            self.user_settings.lock().await.data.clone()
        }
    }

    #[async_trait]
    impl SettingsRepository for MemorySettings {
        async fn save_tauritavern_settings(&self, _settings: &RustTavernSettings) -> Result<(), DomainError> {
            Ok(())
        }

        async fn load_tauritavern_settings(&self) -> Result<RustTavernSettings, DomainError> {
            Ok(RustTavernSettings::default())
        }

        async fn save_user_settings(&self, settings: &UserSettings) -> Result<(), DomainError> {
            *self.user_settings.lock().await = settings.clone();
            Ok(())
        }

        async fn load_user_settings(&self) -> Result<UserSettings, DomainError> {
            Ok(self.user_settings.lock().await.clone())
        }

        async fn load_user_settings_revision(&self) -> Result<Option<UserSettingsRevision>, DomainError> {
            Ok(self.revision.lock().await.clone())
        }

        async fn save_user_settings_revision(&self, revision: &UserSettingsRevision) -> Result<(), DomainError> {
            *self.revision.lock().await = Some(revision.clone());
            Ok(())
        }

        async fn create_snapshot(&self) -> Result<(), DomainError> {
            Ok(())
        }

        async fn get_snapshots(&self) -> Result<Vec<SettingsSnapshot>, DomainError> {
            Ok(Vec::new())
        }

        async fn load_snapshot(&self, _name: &str) -> Result<UserSettings, DomainError> {
            Err(DomainError::NotFound("no".into()))
        }

        async fn restore_snapshot(&self, _name: &str) -> Result<(), DomainError> {
            Ok(())
        }

        async fn get_sillytavern_settings_signature(&self) -> Result<SettingsAggregateSignature, DomainError> {
            Ok(SettingsAggregateSignature::from_revision("memory"))
        }

        async fn get_themes(&self) -> Result<Vec<UserSettings>, DomainError> {
            Ok(Vec::new())
        }

        async fn get_moving_ui_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
            Ok(Vec::new())
        }

        async fn get_quick_reply_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
            Ok(Vec::new())
        }

        async fn get_instruct_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
            Ok(Vec::new())
        }

        async fn get_context_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
            Ok(Vec::new())
        }

        async fn get_sysprompt_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
            Ok(Vec::new())
        }

        async fn get_reasoning_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
            Ok(Vec::new())
        }

        async fn get_koboldai_settings(&self) -> Result<(Vec<String>, Vec<String>), DomainError> {
            Ok((Vec::new(), Vec::new()))
        }

        async fn get_novelai_settings(&self) -> Result<(Vec<String>, Vec<String>), DomainError> {
            Ok((Vec::new(), Vec::new()))
        }

        async fn get_openai_settings(&self) -> Result<(Vec<String>, Vec<String>), DomainError> {
            Ok((Vec::new(), Vec::new()))
        }

        async fn get_textgen_settings(&self) -> Result<(Vec<String>, Vec<String>), DomainError> {
            Ok((Vec::new(), Vec::new()))
        }

        async fn get_world_names(&self) -> Result<Vec<String>, DomainError> {
            Ok(Vec::new())
        }
    }

    struct NoopProxy;

    impl RequestProxyRuntime for NoopProxy {
        fn validate_request_proxy_settings(&self, _settings: &RequestProxySettings) -> Result<(), DomainError> {
            Ok(())
        }

        fn apply_request_proxy_settings(&self, _settings: &RequestProxySettings) -> Result<(), DomainError> {
            Ok(())
        }
    }

    struct NoopBackup;

    #[async_trait]
    impl ChatBackupRuntime for NoopBackup {
        async fn apply_chat_backup_settings(&self, _settings: ChatBackupSettings) -> Result<(), DomainError> {
            Ok(())
        }

        async fn reconcile_chat_backups(&self) -> Result<(), DomainError> {
            Ok(())
        }

        async fn get_chat_backup_storage_stats(&self) -> Result<Option<ChatBackupStorageStats>, DomainError> {
            Ok(None)
        }
    }

    struct FakeHtml;

    impl MessageHtmlRenderer for FakeHtml {
        fn render(&self, markdown: &str) -> String {
            format!("<p>{markdown}</p>")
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

        fn published(&self) -> Vec<(String, Value)> {
            self.published.lock().unwrap().clone()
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

    async fn settings_with(document: Value) -> (Arc<SettingsService>, Arc<MemorySettings>) {
        let repository = MemorySettings::new(document);
        let service = Arc::new(SettingsService::new(
            Arc::clone(&repository) as Arc<dyn SettingsRepository>,
            Arc::new(NoopProxy),
            Arc::new(NoopBackup),
        ));
        (service, repository)
    }

    fn service(gateway: Arc<dyn CompletionGateway>, chats: Arc<MemoryChats>, settings: Arc<SettingsService>) -> Arc<GenerationService> {
        let regex = Arc::new(RegexService::new(Arc::new(BasicMacroExpander)));
        let renderer = Arc::new(MessageRenderer::new(regex, Arc::new(FakeHtml)));
        Arc::new(GenerationService::new(gateway, chats, None, settings, renderer, None))
    }

    fn sample_chat() -> Chat {
        Chat {
            user_name: "Bob".to_string(),
            character_name: "Alice".to_string(),
            create_date: "d".to_string(),
            chat_metadata: Default::default(),
            messages: vec![ChatMessage::user("Bob", "Hello there")],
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
            estimated_prompt_tokens: 0,
            calibration: calibration::Calibration::NEUTRAL,
            collect_reasoning: false,
            cleanup: Default::default(),
            continue_postfix: " ".to_string(),
            count_tokens: false,
            macros: None,
            render: None,
            tool_executor: None,
            delegated_tools: Vec::new(),
            max_tool_rounds: 0,
            tool_timeout: Duration::from_secs(30),
            auto_retry: AutoRetryConfig::default(),
            client_id: None,
        }
    }

    fn render_context() -> RenderContext {
        RenderContext {
            scripts: Arc::new(Vec::new()),
            character_name: Some("Alice".to_string()),
            user_name: Some("Bob".to_string()),
            author_name: Some("Alice".to_string()),
            is_first: false,
            macros: None,
        }
    }

    fn content_chunk(text: &str) -> String {
        json!({ "choices": [{ "delta": { "content": text } }] }).to_string()
    }

    fn usage_chunk(prompt_tokens: u32, completion_tokens: u32) -> String {
        json!({ "choices": [], "usage": { "prompt_tokens": prompt_tokens, "completion_tokens": completion_tokens } }).to_string()
    }

    fn tool_call_chunk(index: usize, id: Option<&str>, name: &str, arguments: &str) -> String {
        let call = match id {
            Some(id) => json!({ "index": index, "id": id, "type": "function", "function": { "name": name, "arguments": arguments } }),
            None => json!({ "index": index, "function": { "name": name, "arguments": arguments } }),
        };
        json!({ "choices": [{ "delta": { "tool_calls": [call] } }] }).to_string()
    }

    fn macro_env(global: BTreeMap<String, Value>) -> MacroEnv {
        MacroEnv {
            names: Default::default(),
            character: Default::default(),
            persona: Default::default(),
            system: Default::default(),
            chat: Default::default(),
            now: None,
            variables: Variables { local: BTreeMap::new(), global },
        }
    }

    /// Waits until `id` emits a frame matching `predicate`, checking the
    /// replay first and then the live broadcast.
    async fn await_event(service: &GenerationService, id: &str, predicate: impl Fn(&GenerationEvent) -> bool) {
        let (history, mut receiver) = service.subscribe(id).expect("generation is registered");
        if history.iter().any(&predicate) {
            return;
        }
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                match receiver.recv().await {
                    Ok(event) if predicate(&event) => return,
                    Ok(_) => {}
                    Err(error) => panic!("subscription ended before the expected event: {error}"),
                }
            }
        })
        .await
        .expect("the expected event arrives promptly");
    }

    /// Waits until `id` has emitted its first delta, replaying what came before
    /// the subscription and reading live frames after it.
    async fn await_first_delta(service: &GenerationService, id: &str) -> (Vec<GenerationEvent>, broadcast::Receiver<GenerationEvent>) {
        let (history, mut receiver) = service.subscribe(id).expect("generation is registered");
        if history.iter().any(|event| matches!(event, GenerationEvent::Delta { .. })) {
            return (history, receiver);
        }
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                match receiver.recv().await {
                    Ok(GenerationEvent::Delta { .. }) => break,
                    Ok(_) => {}
                    Err(error) => panic!("subscription ended before a delta: {error}"),
                }
            }
        })
        .await
        .expect("a delta arrives promptly");
        (history, receiver)
    }

    fn retry_config() -> AutoRetryConfig {
        AutoRetryConfig {
            enabled: true,
            max_retries: 2,
            min_tokens: 0,
            retry_on_error: true,
            retry_on_empty: true,
            retry_delay_ms: 200,
            backoff_multiplier: 1.0,
        }
    }

    #[test]
    fn fallback_completion_token_estimate_is_cjk_aware() {
        assert_eq!(observed_completion_tokens(None, "你好世界"), 4);
        assert_eq!(observed_completion_tokens(None, "こんにちは"), 5);
        assert_eq!(observed_completion_tokens(None, "안녕하세요"), 5);
        assert_eq!(observed_completion_tokens(None, "hello world!"), 3);
        assert_eq!(observed_completion_tokens(None, "你好 world"), 4);
        assert_eq!(
            observed_completion_tokens(
                Some(TokenUsage {
                    prompt_tokens: 10,
                    completion_tokens: 7,
                    cached_tokens: None,
                }),
                "你好"
            ),
            7,
            "provider usage wins over the estimate"
        );
    }

    #[test]
    fn auto_retry_config_has_the_documented_defaults_and_clamps_ranges() {
        let default = AutoRetryConfig::default();
        assert!(!default.enabled);
        assert_eq!((default.max_retries, default.min_tokens), (3, 0));
        assert!(default.retry_on_error && default.retry_on_empty);
        assert_eq!((default.retry_delay_ms, default.backoff_multiplier), (1500, 1.5));

        let high = AutoRetryConfig { max_retries: 99, retry_delay_ms: 5, backoff_multiplier: 9.0, ..default.clone() }.normalized();
        assert_eq!(high.max_retries, 10);
        assert_eq!(high.retry_delay_ms, 200);
        assert_eq!(high.backoff_multiplier, 3.0);
        let low = AutoRetryConfig { max_retries: 0, retry_delay_ms: 99_999, backoff_multiplier: 0.1, ..default }.normalized();
        assert_eq!(low.retry_delay_ms, 30_000);
        assert_eq!(low.backoff_multiplier, 1.0);
    }

    #[tokio::test]
    async fn auto_retry_reschedules_api_errors_and_succeeds() {
        let gateway = ScriptedAttemptGateway::new(vec![
            ScriptedAttemptGateway::err("connection reset"),
            ScriptedAttemptGateway::ok("Recovered"),
        ]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-retry-error", Operation::Normal);
        generation.auto_retry = retry_config();

        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert_eq!(service.wait("g-retry-error").await.expect("wait"), "Recovered");
        assert_eq!(gateway.streams.load(Ordering::SeqCst), 2);

        let events = sink.events();
        let retry = events.iter().find(|event| matches!(event, GenerationEvent::RetryScheduled { .. })).expect("retry frame");
        assert_eq!(retry.kind(), "retry_scheduled");
        match retry {
            GenerationEvent::RetryScheduled { attempt, max_retries, delay_ms, reason } => {
                assert_eq!((*attempt, *max_retries, *delay_ms), (1, 2, 200));
                assert!(reason.starts_with("API 错误: "), "{reason}");
                assert!(reason.len() > "API 错误: ".len(), "{reason}");
            }
            other => panic!("expected retry_scheduled, got {other:?}"),
        }
        assert!(events.iter().all(|event| !matches!(event, GenerationEvent::Error { .. })), "a retried error is not terminal");
        assert_eq!(chats.saved("Story").messages.last().expect("reply").mes, "Recovered");
        assert_eq!(sink.published().iter().filter(|(name, _)| name == "generation_started").count(), 1);
    }

    #[tokio::test]
    async fn auto_retry_reschedules_empty_output() {
        let gateway = ScriptedAttemptGateway::new(vec![
            ScriptedAttemptGateway::empty(),
            ScriptedAttemptGateway::ok("Hello"),
        ]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-retry-empty", Operation::Normal);
        generation.auto_retry = retry_config();

        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert_eq!(service.wait("g-retry-empty").await.expect("wait"), "Hello");
        assert_eq!(gateway.streams.load(Ordering::SeqCst), 2);
        let events = sink.events();
        assert!(events.iter().any(|event| matches!(event, GenerationEvent::RetryScheduled { reason, .. } if reason == "输出为空")));
        assert_eq!(chats.saved("Story").messages.last().expect("reply").mes, "Hello");
    }

    #[tokio::test]
    async fn auto_retry_reschedules_output_below_min_tokens() {
        let gateway = ScriptedAttemptGateway::new(vec![
            ScriptedAttemptGateway::ok("Hi"),
            ScriptedAttemptGateway::ok("This reply is long enough to pass the minimum"),
        ]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-retry-min", Operation::Normal);
        generation.auto_retry = AutoRetryConfig { min_tokens: 5, ..retry_config() };

        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert_eq!(
            service.wait("g-retry-min").await.expect("wait"),
            "This reply is long enough to pass the minimum"
        );
        assert_eq!(gateway.streams.load(Ordering::SeqCst), 2);
        let events = sink.events();
        assert!(
            events.iter().any(|event| matches!(
                event,
                GenerationEvent::RetryScheduled { reason, .. }
                    if reason.contains("输出不足 5 tokens") && reason.contains("实得 1")
            )),
            "{events:?}"
        );
    }

    #[tokio::test]
    async fn auto_retry_respects_max_retries() {
        let gateway = ScriptedAttemptGateway::new(vec![ScriptedAttemptGateway::empty()]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service_first = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-retry-cap", Operation::Normal);
        generation.auto_retry = AutoRetryConfig { max_retries: 1, ..retry_config() };

        service_first.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert_eq!(service_first.wait("g-retry-cap").await.expect("final empty attempt completes"), "");
        assert_eq!(gateway.streams.load(Ordering::SeqCst), 2, "initial attempt plus one retry");
        let retries = sink
            .events()
            .into_iter()
            .filter(|event| matches!(event, GenerationEvent::RetryScheduled { .. }))
            .count();
        assert_eq!(retries, 1);

        let gateway = ScriptedAttemptGateway::new(vec![ScriptedAttemptGateway::err("boom")]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service_again = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, chats, settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-retry-cap-err", Operation::Normal);
        generation.auto_retry = AutoRetryConfig { max_retries: 1, ..retry_config() };
        service_again.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert!(service_again.wait("g-retry-cap-err").await.is_err());
        assert_eq!(gateway.streams.load(Ordering::SeqCst), 2);
        assert!(sink.events().iter().any(|event| matches!(event, GenerationEvent::Error { .. })));
    }

    #[tokio::test]
    async fn aborting_during_the_retry_delay_stops_immediately() {
        let gateway = ScriptedAttemptGateway::new(vec![ScriptedAttemptGateway::err("boom")]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, chats, settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-retry-abort", Operation::Normal);
        generation.auto_retry = AutoRetryConfig { retry_delay_ms: 30_000, max_retries: 3, ..retry_config() };

        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        await_event(&service, "g-retry-abort", |event| matches!(event, GenerationEvent::RetryScheduled { .. })).await;
        assert!(service.abort("g-retry-abort"));
        let result = tokio::time::timeout(Duration::from_secs(2), service.wait("g-retry-abort"))
            .await
            .expect("abort cancels the retry delay immediately");
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(gateway.streams.load(Ordering::SeqCst), 1, "the aborted generation never retries");
        let status = service.status("g-retry-abort").expect("status");
        assert_eq!(status.snapshot.phase, Phase::Aborted);
        assert!(sink.events().iter().any(|event| matches!(event, GenerationEvent::Done { status: Phase::Aborted, .. })));
    }

    #[tokio::test]
    async fn a_normal_generation_streams_persists_and_publishes_events() {
        let first = content_chunk("Hel");
        let second = content_chunk("lo");
        let usage = usage_chunk(10, 5);
        let gateway = ScriptedGateway::ok(vec![first, second, usage, "[DONE]".to_string()]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-normal", Operation::Normal);
        generation.render = Some(render_context());

        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        let text = service.wait("g-normal").await.expect("wait");
        assert_eq!(text, "Hello");
        assert_eq!(gateway.streams.load(Ordering::SeqCst), 1);

        let events = sink.events();
        let kinds: Vec<&str> = events.iter().map(GenerationEvent::kind).collect();
        assert_eq!(kinds, vec!["started", "delta", "html", "delta", "usage", "html", "done"]);
        assert_eq!(events[1], GenerationEvent::Delta { text: "Hel".to_string(), reasoning: String::new() });
        assert_eq!(events[3], GenerationEvent::Delta { text: "lo".to_string(), reasoning: String::new() });
        match &events[2] {
            GenerationEvent::Html { html, text, is_final } => {
                assert_eq!(html, "<p>Hel</p>");
                assert_eq!(text, "Hel");
                assert!(!is_final);
            }
            other => panic!("expected html, got {other:?}"),
        }
        assert_eq!(events[4], GenerationEvent::Usage { usage: TokenUsage { prompt_tokens: 10, completion_tokens: 5, cached_tokens: None } });
        match &events[5] {
            GenerationEvent::Html { html, text, is_final } => {
                assert_eq!(html, "<p>Hello</p>");
                assert_eq!(text, "Hello");
                assert!(*is_final);
            }
            other => panic!("expected final html, got {other:?}"),
        }
        match &events[6] {
            GenerationEvent::Done { generation_id, status, operation, text, message_index, swipe_id, persisted, message_text, usage, calibration, .. } => {
                assert_eq!(generation_id, "g-normal");
                assert_eq!(*status, Phase::Finished);
                assert_eq!(*operation, Operation::Normal);
                assert_eq!(text, "Hello");
                assert_eq!((*message_index, *swipe_id), (Some(1), Some(0)));
                assert!(*persisted);
                assert_eq!(message_text.as_deref(), Some("Hello"));
                assert_eq!(usage.unwrap().prompt_tokens, 10);
                assert!(calibration.is_none(), "no estimate to calibrate against");
            }
            other => panic!("expected done, got {other:?}"),
        }

        let saved = chats.saved("Story");
        assert_eq!(saved.messages.len(), 2);
        let reply = &saved.messages[1];
        assert_eq!(reply.mes, "Hello");
        assert_eq!(reply.extra.api.as_deref(), Some("custom"));
        assert_eq!(reply.extra.model.as_deref(), Some("gpt"));
        assert_eq!(saved.messages[0].mes, "Hello there", "the existing chat is kept");

        let published = sink.published();
        assert_eq!(
            published.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(),
            vec!["generation_started", "message_updated", "message_updated", "generation_done"]
        );
        assert_eq!(published[0].1["generation_id"], "g-normal");
        assert_eq!(published[0].1["operation"], "normal");
        assert_eq!(published[1].1["is_final"], json!(false));
        assert_eq!(published[2].1["is_final"], json!(true));
        assert_eq!(published[2].1["text"], "Hello");
        assert_eq!(published[3].1["status"], "finished");
        assert_eq!(published[3].1["aborted"], json!(false));
        assert_eq!(published[3].1["persisted"], json!(true));
        assert_eq!(published[3].1["message_index"], 1);
        assert_eq!(published[3].1["swipe_id"], 0);

        let status = service.status("g-normal").expect("status");
        assert_eq!(status.snapshot.phase, Phase::Finished);
        assert_eq!(status.snapshot.text, "Hello");
        assert_eq!(status.character, "Alice");
        assert_eq!(status.chat.as_deref(), Some("Story"));
    }

    #[tokio::test]
    async fn a_mid_stream_gateway_error_fails_without_persisting() {
        let part = content_chunk("part");
        let gateway = ScriptedGateway::failing(vec![part], "connection reset");
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());

        service.start(request("g-fail", Operation::Normal), Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        let error = service.wait("g-fail").await.expect_err("a failed generation is not a text");
        assert!(matches!(error, ApplicationError::InternalError(_)), "got {error:?}");

        let events = sink.events();
        let kinds: Vec<&str> = events.iter().map(GenerationEvent::kind).collect();
        assert_eq!(kinds, vec!["started", "delta", "error"]);
        match &events[2] {
            GenerationEvent::Error { code, message } => {
                assert_eq!(code, "upstream_failure");
                assert!(!message.is_empty());
            }
            other => panic!("expected error, got {other:?}"),
        }
        assert_eq!(chats.saves(), 0, "nothing is persisted after a failure");
        let status = service.status("g-fail").expect("status");
        assert_eq!(status.snapshot.phase, Phase::Failed);
        assert_eq!(status.snapshot.error.as_ref().map(|error| error.code.as_str()), Some("upstream_failure"));
        let published = sink.published();
        assert_eq!(published.last().map(|(name, _)| name.as_str()), Some("generation_done"));
        assert_eq!(published.last().unwrap().1["status"], "failed");
        assert_eq!(published.last().unwrap().1["persisted"], json!(false));
    }

    #[tokio::test]
    async fn an_invalid_stream_chunk_fails_with_invalid_stream() {
        let part = content_chunk("x");
        let gateway = ScriptedGateway::ok(vec![part, "not json".to_string()]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());

        service.start(request("g-bad-stream", Operation::Normal), Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert!(service.wait("g-bad-stream").await.is_err());
        let events = sink.events();
        let error = events.iter().find_map(|event| match event {
            GenerationEvent::Error { code, message } => Some((code.as_str(), message.as_str())),
            _ => None,
        });
        assert_eq!(error.map(|(code, _)| code), Some("invalid_stream"));
        assert!(events.iter().all(|event| !matches!(event, GenerationEvent::Done { .. })), "a failed stream has no done");
        assert!(gateway.cancels.load(Ordering::SeqCst) >= 1, "the upstream stream is cancelled");
    }

    #[tokio::test]
    async fn aborting_mid_stream_keeps_the_partial_reply() {
        let first = content_chunk("partial");
        let gateway = BlockingGateway::new(first.as_str());
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());

        service.start(request("g-abort", Operation::Normal), Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        let _ = await_first_delta(&service, "g-abort").await;
        assert_eq!(service.active_ids(), vec!["g-abort".to_string()]);
        assert!(service.abort("g-abort"), "the running generation is aborted");
        assert!(!service.abort("g-abort"), "an already aborted generation cannot be aborted again");

        let text = service.wait("g-abort").await.expect("aborted generation keeps its text");
        assert_eq!(text, "partial");
        assert!(service.active_ids().is_empty());

        let events = sink.events();
        let done = events.iter().find(|event| matches!(event, GenerationEvent::Done { .. })).expect("done frame");
        match done {
            GenerationEvent::Done { status, text, persisted, message_index, message_text, .. } => {
                assert_eq!(*status, Phase::Aborted);
                assert_eq!(text, "partial");
                assert!(*persisted);
                assert_eq!(*message_index, Some(1));
                assert_eq!(message_text.as_deref(), Some("partial"));
            }
            other => panic!("expected done, got {other:?}"),
        }
        assert!(events.iter().all(|event| !matches!(event, GenerationEvent::Error { .. })), "a user stop is not an error");
        let saved = chats.saved("Story");
        assert_eq!(saved.messages.len(), 2);
        assert_eq!(saved.messages[1].mes, "partial");
        let published = sink.published();
        assert_eq!(published.last().map(|(name, _)| name.as_str()), Some("generation_done"));
        assert_eq!(published.last().unwrap().1["status"], "aborted");
        assert_eq!(published.last().unwrap().1["aborted"], json!(true));
    }

    #[tokio::test]
    async fn abort_active_aborts_the_running_generation() {
        let first = content_chunk("half");
        let gateway = BlockingGateway::new(first.as_str());
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());

        assert_eq!(service.abort_active(), None, "nothing is running");
        service.start(request("g-active", Operation::Normal), Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        let _ = await_first_delta(&service, "g-active").await;
        assert_eq!(service.abort_active(), Some("g-active".to_string()));
        assert_eq!(service.wait("g-active").await.expect("wait"), "half");
        assert_eq!(service.abort_active(), None, "the generation ended");
        assert_eq!(chats.saved("Story").messages[1].mes, "half");
    }

    #[tokio::test]
    async fn a_late_subscriber_replays_every_frame_including_done() {
        let hello = content_chunk("Hello");
        let usage = usage_chunk(3, 2);
        let gateway = ScriptedGateway::ok(vec![hello, usage, "[DONE]".to_string()]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(gateway, chats, settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-replay", Operation::Normal);
        generation.render = Some(render_context());

        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert_eq!(service.wait("g-replay").await.expect("wait"), "Hello");

        let (history, mut receiver) = service.subscribe("g-replay").expect("finished generation stays subscribable");
        assert_eq!(history, sink.events(), "the replay is exactly what was emitted");
        assert!(matches!(history.first(), Some(GenerationEvent::Started { .. })));
        assert!(matches!(history.last(), Some(GenerationEvent::Done { .. })));
        assert!(history.iter().any(|event| matches!(event, GenerationEvent::Usage { .. })));
        assert!(history.iter().any(|event| matches!(event, GenerationEvent::Html { is_final: true, .. })));
        assert!(receiver.try_recv().is_err(), "nothing arrives live after done");
        assert!(service.subscribe("g-unknown").is_none());
        assert!(matches!(service.wait("g-unknown").await, Err(ApplicationError::NotFound(_))));
    }

    #[tokio::test]
    async fn macro_variables_are_saved_to_chat_metadata_and_settings() {
        let done_chunk = content_chunk("Done");
        let gateway = ScriptedGateway::ok(vec![done_chunk, "[DONE]".to_string()]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, settings_repo) = settings_with(json!({
            "extension_settings": { "variables": { "global": { "keep": 1 } } }
        }))
        .await;
        let service = service(gateway, Arc::clone(&chats), settings);

        let mut global = BTreeMap::new();
        global.insert("keep".to_string(), json!(1));
        let macros = MacroService::shared(macro_env(global));
        assert_eq!(macros.expand("{{setvar::hp::10}}{{setglobalvar::gold::3}}", None), "");

        let mut generation = request("g-vars", Operation::Normal);
        generation.macros = Some(macros);
        let sink = Arc::new(CollectingSink::default());
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert_eq!(service.wait("g-vars").await.expect("wait"), "Done");

        let saved = chats.saved("Story");
        assert_eq!(saved.messages.last().expect("reply").mes, "Done");
        assert_eq!(saved.chat_metadata.variables.get("hp"), Some(&json!("10")));
        assert_eq!(chats.variables_writes(), vec![json!({ "hp": "10" })]);

        let document = settings_repo.document().await;
        assert_eq!(document.pointer("/extension_settings/variables/global/gold"), Some(&json!("3")));
        assert_eq!(document.pointer("/extension_settings/variables/global/keep"), Some(&json!(1)));
    }

    #[tokio::test]
    async fn api_usage_updates_token_calibration_for_a_url_connection_key() {
        let url = "https://api.example.com/v1";
        let key = format!("custom|gpt|{url}");
        let hi = content_chunk("Hi");
        let usage = usage_chunk(150, 10);
        let gateway = ScriptedGateway::ok(vec![hi, usage, "[DONE]".to_string()]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, settings_repo) = settings_with(json!({ "custom_model": "gpt", "custom_url": url })).await;
        let service = service(gateway, chats, settings);

        let mut generation = request("g-calibration", Operation::Normal);
        generation.prepared.connection_key = key.clone();
        generation.estimated_prompt_tokens = 100;
        let sink = Arc::new(CollectingSink::default());
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert_eq!(service.wait("g-calibration").await.expect("wait"), "Hi");

        let document = settings_repo.document().await;
        let table = document.pointer("/xTauritavern/tokenCalibration").and_then(Value::as_object).expect("calibration table");
        let entry = table.get(&key).expect("entry under the connection key with slashes");
        assert_eq!(entry["ratio"], json!(1.5));
        assert_eq!(entry["samples"], json!(1));

        let done = sink.events().into_iter().find(|event| matches!(event, GenerationEvent::Done { .. })).expect("done frame");
        match &done {
            GenerationEvent::Done { calibration, .. } => {
                assert_eq!(calibration, &Some(CalibrationReport { applied: 1.0, updated: 1.5, samples: 1 }));
            }
            other => panic!("expected done, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn branch_for_unknown_chat_returns_not_found() {
        let gateway = ScriptedGateway::ok(Vec::new());
        let chats = MemoryChats::of(Vec::<Chat>::new());
        let (settings, _) = settings_with(json!({})).await;
        let service = service(gateway, chats, settings);

        let error = service
            .branch("Alice", "Missing", None, None)
            .await
            .expect_err("missing chat must be NotFound");
        assert!(matches!(error, ApplicationError::NotFound(_)));
    }

    #[tokio::test]
    async fn branch_creates_a_new_chat_up_to_the_given_index() {
        let gateway = ScriptedGateway::ok(Vec::new());
        let mut chat = sample_chat();
        chat.messages.push(ChatMessage::character("Alice", "Second reply."));
        let chats = MemoryChats::of(vec![chat]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(gateway, Arc::clone(&chats), settings);

        let name = service.branch("Alice", "Story", Some(1), None).await.expect("branch");
        assert_eq!(name, "Story - Branch #1");
        let branch = chats.saved("Story - Branch #1");
        assert_eq!(branch.file_name.as_deref(), Some("Story - Branch #1"));
        assert_eq!(branch.messages.len(), 2);
        assert_eq!(branch.messages[1].mes, "Second reply.");
        assert_eq!(branch.chat_metadata.additional.get("main_chat"), Some(&json!("Story")));

        let source = chats.saved("Story");
        assert_eq!(source.messages[1].extra.additional.get("branches"), Some(&json!(["Story - Branch #1"])));

        let second = service.branch("Alice", "Story", Some(0), None).await.expect("second branch");
        assert_eq!(second, "Story - Branch #2");
        let second_branch = chats.saved("Story - Branch #2");
        assert_eq!(second_branch.messages.len(), 1);
        assert_eq!(second_branch.messages[0].mes, "Hello there");
    }

    #[tokio::test]
    async fn a_second_generation_on_the_same_chat_conflicts() {
        let first = content_chunk("one");
        let gateway = BlockingGateway::new(first.as_str());
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(gateway, chats, settings);
        let sink = Arc::new(CollectingSink::default());

        service.start(request("g-one", Operation::Normal), Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("first starts");
        let error = service
            .start(request("g-two", Operation::Normal), Arc::clone(&sink) as Arc<dyn GenerationSink>)
            .expect_err("the same chat cannot run two generations");
        assert!(matches!(error, ApplicationError::Conflict(_)));
        let _ = await_first_delta(&service, "g-one").await;
        assert!(service.abort_active().is_some());
        assert_eq!(service.wait("g-one").await.expect("wait"), "one");
    }

    #[tokio::test]
    async fn has_active_for_chat_matches_the_running_chat_only() {
        let first = content_chunk("half");
        let gateway = BlockingGateway::new(first.as_str());
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, chats, settings);
        let sink = Arc::new(CollectingSink::default());

        assert!(!service.has_active_for_chat("Alice", Some("Story")));
        service.start(request("g-chat", Operation::Normal), Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        let _ = await_first_delta(&service, "g-chat").await;

        assert!(service.has_active_for_chat("Alice", Some("Story")));
        assert!(!service.has_active_for_chat("Alice", Some("Other")));
        assert!(!service.has_active_for_chat("Bob", Some("Story")));
        assert!(!service.has_active_for_chat("Alice", None));
        assert!(service.has_generation("g-chat"));
        assert!(!service.has_generation("g-unknown"));

        assert!(service.abort("g-chat"));
        assert_eq!(service.wait("g-chat").await.expect("wait"), "half");
        assert!(!service.has_active_for_chat("Alice", Some("Story")), "the aborted generation is no longer active");
        assert!(service.has_generation("g-chat"), "a finished entry stays for replay until swept");
    }

    #[tokio::test]
    async fn concurrent_quiet_generations_on_the_same_chat_do_not_conflict() {
        let first = content_chunk("half");
        let gateway = PerStreamBlockingGateway::new(first.as_str());
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());

        service.start(request("q-one", Operation::Quiet), Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("first quiet starts");
        let mut second = request("q-two", Operation::Quiet);
        second.chat = None;
        service.start(second, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("second quiet starts while the first is active");
        let _ = await_first_delta(&service, "q-one").await;
        let _ = await_first_delta(&service, "q-two").await;
        assert_eq!(service.active_ids().len(), 2, "both quiet streams run concurrently");

        assert!(service.abort("q-one"));
        assert!(service.abort("q-two"));
        assert_eq!(service.wait("q-one").await.expect("wait"), "half");
        assert_eq!(service.wait("q-two").await.expect("wait"), "half");
        assert_eq!(chats.saves(), 0, "quiet generations never persist the chat");
    }

    #[tokio::test]
    async fn reusing_a_generation_id_conflicts() {
        let first = content_chunk("one");
        let gateway = BlockingGateway::new(first.as_str());
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, chats, settings);
        let sink = Arc::new(CollectingSink::default());

        service.start(request("g-dup", Operation::Normal), Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("first starts");
        let mut other_chat = request("g-dup", Operation::Impersonate);
        other_chat.chat = Some("Other".to_string());
        let error = service
            .start(other_chat, Arc::clone(&sink) as Arc<dyn GenerationSink>)
            .expect_err("a reused id conflicts even on another chat");
        assert!(matches!(&error, ApplicationError::Conflict(message) if message.contains("already in use")), "got {error:?}");

        let _ = await_first_delta(&service, "g-dup").await;
        assert!(service.abort("g-dup"));
        assert_eq!(service.wait("g-dup").await.expect("wait"), "one");

        let mut again = request("g-dup", Operation::Impersonate);
        again.chat = Some("Other".to_string());
        let error = service
            .start(again, Arc::clone(&sink) as Arc<dyn GenerationSink>)
            .expect_err("a finished id stays in use while retained for replay");
        assert!(matches!(&error, ApplicationError::Conflict(_)), "got {error:?}");
    }

    #[tokio::test]
    async fn abort_active_picks_the_most_recently_started_generation() {
        let first = content_chunk("half");
        let gateway = BlockingGateway::new(first.as_str());
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, chats, settings);
        let sink = Arc::new(CollectingSink::default());

        let mut older = request("g-z-older", Operation::Impersonate);
        older.chat = Some("Older".to_string());
        service.start(older, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("older starts");
        let mut newer = request("g-a-newer", Operation::Impersonate);
        newer.chat = Some("Newer".to_string());
        service.start(newer, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("newer starts");

        let _ = await_first_delta(&service, "g-z-older").await;
        let _ = await_first_delta(&service, "g-a-newer").await;
        assert_eq!(service.abort_active(), Some("g-a-newer".to_string()), "the newest start wins, not the smallest id");

        tokio::time::timeout(Duration::from_secs(2), async {
            let _ = service.wait("g-a-newer").await;
            let _ = service.wait("g-z-older").await;
        })
        .await
        .expect("both streams end after the shared gateway cancel");
        assert_eq!(service.abort_active(), None, "nothing is active anymore");
    }

    #[tokio::test]
    async fn a_persistence_failure_records_the_error_and_ends_with_one_done() {
        let reply = content_chunk("Hi");
        let gateway = ScriptedGateway::ok(vec![reply, "[DONE]".to_string()]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(gateway, chats, settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-save-fail", Operation::Normal);
        generation.chat = Some("Missing".to_string());

        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        let error = service.wait("g-save-fail").await.expect_err("a failed save is reported by wait");
        assert!(matches!(error, ApplicationError::InternalError(_)), "got {error:?}");

        let events = sink.events();
        let terminal: Vec<&GenerationEvent> = events
            .iter()
            .filter(|event| matches!(event, GenerationEvent::Done { .. } | GenerationEvent::Error { .. }))
            .collect();
        assert_eq!(terminal.len(), 1, "exactly one terminal frame: {events:?}");
        match terminal[0] {
            GenerationEvent::Done { persisted, status, .. } => {
                assert!(!persisted, "nothing was saved");
                assert_eq!(*status, Phase::Finished);
            }
            other => panic!("expected done, got {other:?}"),
        }
        let status = service.status("g-save-fail").expect("status");
        assert_eq!(status.snapshot.phase, Phase::Finished);
        assert_eq!(status.snapshot.error.as_ref().map(|error| error.code.as_str()), Some("not_found"));
    }

    #[tokio::test]
    async fn deleting_the_last_variable_persists_the_empty_maps() {
        let done_chunk = content_chunk("Done");
        let gateway = ScriptedGateway::ok(vec![done_chunk, "[DONE]".to_string()]);
        let mut chat = sample_chat();
        chat.chat_metadata.variables.insert("hp".to_string(), json!("10"));
        let chats = MemoryChats::of(vec![chat]);
        let (settings, settings_repo) = settings_with(json!({
            "extension_settings": { "variables": { "global": { "gold": 3 } } }
        }))
        .await;
        let service = service(gateway, Arc::clone(&chats), settings);

        let mut env = macro_env(BTreeMap::from([("gold".to_string(), json!(3))]));
        env.variables.local.insert("hp".to_string(), json!("10"));
        let macros = MacroService::shared(env);
        assert_eq!(macros.expand("{{deletevar::hp}}{{deleteglobalvar::gold}}", None), "");

        let mut generation = request("g-vars-empty", Operation::Normal);
        generation.macros = Some(macros);
        let sink = Arc::new(CollectingSink::default());
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert_eq!(service.wait("g-vars-empty").await.expect("wait"), "Done");

        assert_eq!(chats.variables_writes(), vec![json!({})], "the emptied local map is persisted");
        assert!(chats.saved("Story").chat_metadata.variables.is_empty());
        let document = settings_repo.document().await;
        assert_eq!(document.pointer("/extension_settings/variables/global"), Some(&json!({})));
    }

    #[test]
    fn local_tool_schemas_win_over_delegated_collisions() {
        let local = vec![json!({ "type": "function", "function": { "name": "roll_dice", "description": "local" } })];
        let delegated = vec![
            json!({ "type": "function", "function": { "name": "roll_dice", "description": "delegated" } }),
            json!({ "type": "function", "function": { "name": "poker_bet", "description": "host" } }),
        ];
        let combined = combine_tool_schemas(local, delegated);
        assert_eq!(combined.len(), 2);
        assert_eq!(combined[0]["function"]["description"], "local");
        assert_eq!(combined[1]["function"]["name"], "poker_bet");
    }

    #[tokio::test]
    async fn a_local_tool_loop_runs_the_tool_and_continues_to_the_narration() {
        let first_round = vec![
            tool_call_chunk(0, Some("call_roll"), "roll_dice", "{\"sides\":20}"),
            usage_chunk(100, 10),
            "[DONE]".to_string(),
        ];
        let second_round = vec![content_chunk("You rolled a "), content_chunk("15."), usage_chunk(150, 5), "[DONE]".to_string()];
        let gateway = ScriptedRoundGateway::new(vec![first_round, second_round]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, settings_repo) = settings_with(json!({ "custom_model": "gpt", "custom_url": "http://x" })).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let tools = LocalDice::new();
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-tool-local", Operation::Normal);
        generation.tool_executor = Some(Arc::clone(&tools) as Arc<dyn ToolExecutor>);
        generation.max_tool_rounds = 4;
        generation.tool_timeout = Duration::from_secs(1);
        generation.estimated_prompt_tokens = 100;
        generation.prepared.connection_key = "custom|gpt|http://x".to_string();

        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert_eq!(service.wait("g-tool-local").await.expect("wait"), "You rolled a 15.");
        assert_eq!(gateway.streams.load(Ordering::SeqCst), 2);
        assert_eq!(tools.calls.lock().unwrap().len(), 1);
        assert_eq!(tools.finished.load(Ordering::SeqCst), 1);

        let payloads = gateway.payloads();
        assert_eq!(payloads.len(), 2);
        assert_eq!(payloads[0]["tools"][0]["function"]["name"], "roll_dice");
        assert_eq!(payloads[1]["tools"][0]["function"]["name"], "roll_dice", "tools stay attached on later rounds");
        let messages = payloads[1]["messages"].as_array().expect("messages");
        assert_eq!(messages.len(), 2, "the assistant tool turn and the tool result were appended");
        assert_eq!(messages[0]["role"], "assistant");
        assert_eq!(messages[0]["content"], "");
        assert_eq!(messages[0]["tool_calls"][0]["id"], "call_roll");
        assert_eq!(messages[0]["tool_calls"][0]["type"], "function");
        assert_eq!(messages[0]["tool_calls"][0]["function"]["name"], "roll_dice");
        assert_eq!(messages[0]["tool_calls"][0]["function"]["arguments"], "{\"sides\":20}");
        assert_eq!(messages[1]["role"], "tool");
        assert_eq!(messages[1]["tool_call_id"], "call_roll");
        assert_eq!(messages[1]["name"], "roll_dice");
        assert_eq!(messages[1]["content"], "15");

        let events = sink.events();
        let request_index = events
            .iter()
            .position(|event| {
                *event
                    == GenerationEvent::ToolCallRequest {
                        call_id: "call_roll".into(),
                        name: "roll_dice".into(),
                        arguments: "{\"sides\":20}".into(),
                        delegated: false,
                    }
            })
            .expect("tool_call_request frame");
        let result_index = events
            .iter()
            .position(|event| {
                *event
                    == GenerationEvent::ToolResult {
                        call_id: "call_roll".into(),
                        name: "roll_dice".into(),
                        ok: true,
                        content: "15".into(),
                        data: json!({ "total": 15 }),
                        card_kind: Some("dice".into()),
                    }
            })
            .expect("tool_result frame");
        let delta_index = events.iter().position(|event| matches!(event, GenerationEvent::Delta { text, .. } if text == "You rolled a ")).expect("round 2 delta");
        assert!(request_index < result_index && result_index < delta_index, "frames are in loop order: {events:?}");
        assert!(events.iter().all(|event| !matches!(event, GenerationEvent::ToolCall { .. })), "consumed tool calls are not repeated as final tool_call frames");

        let done = events.iter().find(|event| matches!(event, GenerationEvent::Done { .. })).expect("done frame");
        assert!(
            matches!(
                done,
                GenerationEvent::Done {
                    usage: Some(TokenUsage { prompt_tokens: 250, completion_tokens: 15, cached_tokens: None }),
                    ..
                }
            ),
            "usage accumulates across rounds: {done:?}"
        );

        let saved = chats.saved("Story");
        let reply = saved.messages.last().expect("reply");
        assert_eq!(reply.mes, "You rolled a 15.");
        assert_eq!(
            reply.extra.additional.get("tool_runs"),
            Some(&json!([{
                "call_id": "call_roll",
                "name": "roll_dice",
                "arguments": "{\"sides\":20}",
                "ok": true,
                "content": "15",
                "data": { "total": 15 },
                "card_kind": "dice"
            }]))
        );

        assert!(
            matches!(done, GenerationEvent::Done { calibration: None, .. }),
            "attached tool schemas make prompt usage incomparable: {done:?}"
        );
        let document = settings_repo.document().await;
        assert!(
            document.pointer("/xTauritavern/tokenCalibration").is_none(),
            "calibration is skipped when tools are attached"
        );
    }

    #[tokio::test]
    async fn a_delegated_tool_waits_for_the_host_result_and_continues() {
        let delegated = json!({
            "type": "function",
            "function": {
                "name": "poker_bet",
                "description": "Place a bet",
                "parameters": { "type": "object", "properties": { "amount": { "type": "integer" } } }
            }
        });
        let gateway = ScriptedRoundGateway::new(vec![
            vec![tool_call_chunk(0, Some("call_bet"), "poker_bet", "{\"amount\":5}"), "[DONE]".to_string()],
            vec![content_chunk("Bet placed."), "[DONE]".to_string()],
        ]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-tool-delegated", Operation::Normal);
        generation.delegated_tools = vec![delegated];
        generation.max_tool_rounds = 3;
        generation.tool_timeout = Duration::from_secs(5);
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");

        await_event(&service, "g-tool-delegated", |event| {
            matches!(
                event,
                GenerationEvent::ToolCallRequest { call_id, name, delegated, .. }
                    if call_id == "call_bet" && name == "poker_bet" && *delegated
            )
        })
        .await;

        let outcome = ToolCallOutcome {
            ok: true,
            content: "10 chips".to_string(),
            data: json!({ "pot": 10 }),
            card_kind: Some("poker".to_string()),
        };
        assert!(service.submit_tool_result("g-tool-delegated", "call_bet", outcome.clone()).expect("submitted"), "the pending call receives the result");
        assert_eq!(service.wait("g-tool-delegated").await.expect("wait"), "Bet placed.");
        assert_eq!(gateway.streams.load(Ordering::SeqCst), 2);

        let payloads = gateway.payloads();
        assert_eq!(payloads[0]["tools"][0]["function"]["name"], "poker_bet");
        assert_eq!(payloads[1]["messages"][1]["content"], "10 chips");

        let events = sink.events();
        assert!(events.contains(&GenerationEvent::ToolResult {
            call_id: "call_bet".into(),
            name: "poker_bet".into(),
            ok: true,
            content: "10 chips".into(),
            data: json!({ "pot": 10 }),
            card_kind: Some("poker".into()),
        }));
        assert_eq!(
            chats.saved("Story").messages.last().expect("reply").extra.additional.get("tool_runs"),
            Some(&json!([{
                "call_id": "call_bet",
                "name": "poker_bet",
                "arguments": "{\"amount\":5}",
                "ok": true,
                "content": "10 chips",
                "data": { "pot": 10 },
                "card_kind": "poker"
            }]))
        );

        assert!(
            !service.submit_tool_result("g-tool-delegated", "call_bet", outcome.clone()).expect("registered generation"),
            "an already resolved call is not delivered twice"
        );
        assert!(matches!(service.submit_tool_result("g-missing", "call_bet", outcome), Err(ApplicationError::NotFound(_))));
    }

    #[tokio::test]
    async fn abort_while_waiting_for_a_delegated_tool_settles_as_aborted() {
        let delegated = json!({
            "type": "function",
            "function": { "name": "poker_bet", "parameters": { "type": "object" } }
        });
        let gateway = ScriptedRoundGateway::new(vec![
            vec![content_chunk("Thinking"), tool_call_chunk(0, Some("call_bet"), "poker_bet", "{}"), "[DONE]".to_string()],
            vec![content_chunk("never"), "[DONE]".to_string()],
        ]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, chats, settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-tool-abort", Operation::Normal);
        generation.delegated_tools = vec![delegated];
        generation.max_tool_rounds = 3;
        generation.tool_timeout = Duration::from_secs(30);
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");

        await_event(&service, "g-tool-abort", |event| {
            matches!(event, GenerationEvent::ToolCallRequest { call_id, delegated, .. } if call_id == "call_bet" && *delegated)
        })
        .await;
        assert!(service.abort("g-tool-abort"), "the waiting generation can be aborted");

        let text = tokio::time::timeout(Duration::from_secs(2), service.wait("g-tool-abort"))
            .await
            .expect("abort does not hang")
            .expect("aborted wait");
        assert_eq!(text, "Thinking");
        assert!(service.active_ids().is_empty());
        let events = sink.events();
        let done = events.iter().find(|event| matches!(event, GenerationEvent::Done { .. })).expect("done frame");
        assert!(matches!(done, GenerationEvent::Done { status: Phase::Aborted, text, .. } if text == "Thinking"), "done reports aborted: {done:?}");
        assert!(!events.iter().any(|event| matches!(event, GenerationEvent::ToolResult { .. })), "no tool result is emitted for the cancelled call");
        let late = ToolCallOutcome { ok: true, content: "late".to_string(), data: Value::Null, card_kind: None };
        assert!(!service.submit_tool_result("g-tool-abort", "call_bet", late).expect("registered generation"), "the pending call was cleared");
    }

    #[tokio::test]
    async fn max_tool_rounds_clamps_and_stops_the_loop_safely() {
        let script = vec![content_chunk("x"), tool_call_chunk(0, None, "roll_dice", "{}"), "[DONE]".to_string()];
        let gateway = ScriptedRoundGateway::new(vec![script]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let tools = LocalDice::new();
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-tool-cap", Operation::Normal);
        generation.tool_executor = Some(Arc::clone(&tools) as Arc<dyn ToolExecutor>);
        generation.max_tool_rounds = 99;
        generation.tool_timeout = Duration::from_secs(1);
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert_eq!(service.wait("g-tool-cap").await.expect("wait"), "x");

        assert_eq!(gateway.streams.load(Ordering::SeqCst), MAX_TOOL_ROUNDS + 1, "the loop stops after eight tool rounds");
        assert_eq!(tools.calls.lock().unwrap().len(), MAX_TOOL_ROUNDS, "only the allowed rounds execute tools");
        let events = sink.events();
        let call_ids: Vec<&str> = events
            .iter()
            .filter_map(|event| match event {
                GenerationEvent::ToolCallRequest { call_id, .. } => Some(call_id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(call_ids.len(), MAX_TOOL_ROUNDS);
        assert_eq!(call_ids.first(), Some(&"call_0_0"), "a missing upstream id is synthesized");
        assert_eq!(call_ids.last(), Some(&"call_7_0"));
        assert_eq!(events.iter().filter(|event| matches!(event, GenerationEvent::ToolResult { .. })).count(), MAX_TOOL_ROUNDS);
        let done = events.iter().find(|event| matches!(event, GenerationEvent::Done { .. })).expect("done frame");
        match done {
            GenerationEvent::Done { tool_calls, .. } => assert_eq!(tool_calls.len(), 1, "the unexecuted final tool call is reported"),
            other => panic!("expected done, got {other:?}"),
        }
        let saved = chats.saved("Story");
        let runs = saved.messages.last().expect("reply").extra.additional.get("tool_runs").and_then(Value::as_array).expect("tool_runs");
        assert_eq!(runs.len(), MAX_TOOL_ROUNDS);
        let payloads = gateway.payloads();
        assert_eq!(payloads.len(), MAX_TOOL_ROUNDS + 1);
        assert_eq!(
            payloads[MAX_TOOL_ROUNDS]["messages"].as_array().expect("messages").len(),
            MAX_TOOL_ROUNDS * 2,
            "every executed round is replayed to the next request"
        );
    }

    #[tokio::test]
    async fn a_delegated_tool_timeout_reports_an_error_result_and_continues() {
        let delegated = json!({
            "type": "function",
            "function": { "name": "poker_bet", "parameters": { "type": "object" } }
        });
        let gateway = ScriptedRoundGateway::new(vec![
            vec![tool_call_chunk(0, Some("call_bet"), "poker_bet", "{}"), "[DONE]".to_string()],
            vec![content_chunk("Timed out, moving on."), "[DONE]".to_string()],
        ]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-tool-timeout", Operation::Normal);
        generation.delegated_tools = vec![delegated];
        generation.max_tool_rounds = 2;
        generation.tool_timeout = Duration::from_millis(20);
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert_eq!(service.wait("g-tool-timeout").await.expect("wait"), "Timed out, moving on.");
        let events = sink.events();
        assert!(events.contains(&GenerationEvent::ToolResult {
            call_id: "call_bet".into(),
            name: "poker_bet".into(),
            ok: false,
            content: "Tool execution timed out".into(),
            data: Value::Null,
            card_kind: None,
        }));
        let saved = chats.saved("Story");
        let runs = saved.messages.last().expect("reply").extra.additional.get("tool_runs").and_then(Value::as_array).expect("tool_runs");
        assert_eq!(runs[0]["ok"], false);
        assert_eq!(runs[0]["content"], "Tool execution timed out");
    }

    #[tokio::test]
    async fn a_panicking_tool_task_marks_the_generation_failed_and_unblocks_wait() {
        let first_round = vec![tool_call_chunk(0, Some("call_panic"), "roll_dice", "{}"), "[DONE]".to_string()];
        let gateway = ScriptedRoundGateway::new(vec![first_round]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(gateway, chats, settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-panic", Operation::Normal);
        generation.tool_executor = Some(Arc::new(PanickingTool) as Arc<dyn ToolExecutor>);
        generation.max_tool_rounds = 2;
        generation.tool_timeout = Duration::from_secs(5);
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");

        let result = tokio::time::timeout(Duration::from_secs(2), service.wait("g-panic"))
            .await
            .expect("a panic must not hang wait");
        assert!(matches!(result, Err(ApplicationError::InternalError(_))), "got {result:?}");
        assert!(!service.has_active_for_chat("Alice", Some("Story")));
        assert!(service.active_ids().is_empty());
        let status = service.status("g-panic").expect("status");
        assert_eq!(status.snapshot.phase, Phase::Failed);
        assert_eq!(status.snapshot.error.as_ref().map(|error| error.code.as_str()), Some("internal"));
    }

    #[test]
    fn the_panic_guard_fails_the_machine_and_clears_pending_tools() {
        let (events, _) = broadcast::channel(EVENT_BUFFER);
        let (done, _) = watch::channel(false);
        let (abort_watch, _) = watch::channel(false);
        let entry = Arc::new(InFlight {
            machine: Mutex::new(GenerationMachine::new("g-guard", Operation::Normal, MachineOptions::default(), chrono::Utc::now())),
            character: "Alice".to_string(),
            chat: Some("Story".to_string()),
            started_at: Instant::now(),
            seq: 0,
            finished_at: Mutex::new(None),
            history: Mutex::new(Vec::new()),
            events,
            done,
            abort_watch,
            pending_tools: Mutex::new(HashMap::new()),
            final_text: Mutex::new(None),
        });
        let mut done_rx = entry.done.subscribe();
        let (sender, mut receiver) = oneshot::channel();
        entry.pending_tools.lock().unwrap().insert("call_1".to_string(), sender);
        let guard = RunDropGuard::new(Arc::clone(&entry));
        drop(guard);

        assert!(entry.pending_tools.lock().unwrap().is_empty());
        assert!(receiver.try_recv().is_err(), "the waiting caller channel is closed");
        let machine = entry.lock();
        assert_eq!(machine.phase(), Phase::Failed);
        assert_eq!(machine.error().map(|error| error.code.as_str()), Some("internal"));
        drop(machine);
        assert!(entry.finished_at.lock().unwrap().is_some());
        assert!(*done_rx.borrow_and_update());
    }

    #[tokio::test]
    async fn tool_executor_finish_runs_only_on_success() {
        let gateway = ScriptedGateway::failing(vec![content_chunk("part")], "boom");
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let failure_service = service(gateway, Arc::clone(&chats), settings);
        let tools = LocalDice::new();
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-finish-fail", Operation::Normal);
        generation.tool_executor = Some(Arc::clone(&tools) as Arc<dyn ToolExecutor>);
        failure_service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert!(failure_service.wait("g-finish-fail").await.is_err());
        assert_eq!(tools.finished.load(Ordering::SeqCst), 0, "a failed generation does not finish the tool executor");

        let first = content_chunk("partial");
        let gateway = BlockingGateway::new(first.as_str());
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(gateway, chats, settings);
        let tools = LocalDice::new();
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-finish-abort", Operation::Normal);
        generation.tool_executor = Some(Arc::clone(&tools) as Arc<dyn ToolExecutor>);
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        let _ = await_first_delta(&service, "g-finish-abort").await;
        assert!(service.abort("g-finish-abort"));
        assert_eq!(service.wait("g-finish-abort").await.expect("wait"), "partial");
        assert_eq!(tools.finished.load(Ordering::SeqCst), 0, "an aborted generation does not finish the tool executor");
    }

    #[tokio::test]
    async fn a_tool_executor_finish_error_is_recorded_without_losing_the_reply() {
        let gateway = ScriptedGateway::ok(vec![content_chunk("Saved"), "[DONE]".to_string()]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(gateway, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-finish-err", Operation::Normal);
        generation.tool_executor = Some(Arc::new(FailingFinishTool) as Arc<dyn ToolExecutor>);
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");

        let error = service.wait("g-finish-err").await.expect_err("finish errors surface");
        assert!(matches!(error, ApplicationError::InternalError(_)), "got {error:?}");
        let status = service.status("g-finish-err").expect("status");
        assert_eq!(status.snapshot.phase, Phase::Finished);
        assert_eq!(status.snapshot.error.as_ref().map(|error| error.code.as_str()), Some("internal"));
        assert_eq!(chats.saved("Story").messages.last().expect("reply").mes, "Saved");
        let events = sink.events();
        assert!(events.iter().any(|event| matches!(event, GenerationEvent::Done { persisted: true, .. })));
    }

    #[tokio::test]
    async fn calibration_never_falls_back_to_accumulated_multi_round_usage() {
        let first_round = vec![tool_call_chunk(0, Some("call_ghost"), "ghost_tool", "{}"), "[DONE]".to_string()];
        let second_round = vec![content_chunk("Done"), usage_chunk(150, 5), "[DONE]".to_string()];
        let gateway = ScriptedRoundGateway::new(vec![first_round, second_round]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, settings_repo) = settings_with(json!({ "custom_model": "gpt", "custom_url": "http://x" })).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-calibration-no-tools", Operation::Normal);
        generation.max_tool_rounds = 2;
        generation.tool_timeout = Duration::from_secs(1);
        generation.estimated_prompt_tokens = 100;
        generation.prepared.connection_key = "custom|gpt|http://x".to_string();
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");
        assert_eq!(service.wait("g-calibration-no-tools").await.expect("wait"), "Done");
        assert_eq!(gateway.streams.load(Ordering::SeqCst), 2);

        let done = sink.events().into_iter().find(|event| matches!(event, GenerationEvent::Done { .. })).expect("done frame");
        assert!(matches!(done, GenerationEvent::Done { calibration: None, .. }), "no round-0 prompt usage means no calibration: {done:?}");
        let document = settings_repo.document().await;
        assert!(
            document.pointer("/xTauritavern/tokenCalibration").is_none(),
            "later-round usage is accumulated and must not calibrate the prompt estimate"
        );
    }

    #[tokio::test]
    async fn an_unknown_tool_fails_fast_instead_of_waiting_for_the_host() {
        let delegated = json!({
            "type": "function",
            "function": { "name": "poker_bet", "parameters": { "type": "object" } }
        });
        let gateway = ScriptedRoundGateway::new(vec![
            vec![tool_call_chunk(0, Some("call_ghost"), "hallucinated_tool", "{}"), "[DONE]".to_string()],
            vec![content_chunk("Recovered."), "[DONE]".to_string()],
        ]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(CollectingSink::default());
        let mut generation = request("g-tool-unknown", Operation::Normal);
        generation.delegated_tools = vec![delegated];
        generation.max_tool_rounds = 2;
        generation.tool_timeout = Duration::from_secs(30);
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");

        let text = tokio::time::timeout(Duration::from_secs(2), service.wait("g-tool-unknown"))
            .await
            .expect("an unknown tool must not wait for the tool timeout")
            .expect("wait");
        assert_eq!(text, "Recovered.");
        let events = sink.events();
        assert!(events.contains(&GenerationEvent::ToolCallRequest {
            call_id: "call_ghost".into(),
            name: "hallucinated_tool".into(),
            arguments: "{}".into(),
            delegated: false,
        }));
        assert!(events.contains(&GenerationEvent::ToolResult {
            call_id: "call_ghost".into(),
            name: "hallucinated_tool".into(),
            ok: false,
            content: "Unknown tool: hallucinated_tool".into(),
            data: Value::Null,
            card_kind: None,
        }));
        let payloads = gateway.payloads();
        assert_eq!(payloads[1]["messages"][1]["content"], "Unknown tool: hallucinated_tool");
    }

    #[tokio::test]
    async fn a_fast_delegated_tool_result_cannot_race_pending_registration() {
        let delegated = json!({
            "type": "function",
            "function": { "name": "poker_bet", "parameters": { "type": "object" } }
        });
        let gateway = ScriptedRoundGateway::new(vec![
            vec![tool_call_chunk(0, Some("call_bet"), "poker_bet", "{}"), "[DONE]".to_string()],
            vec![content_chunk("Instant."), "[DONE]".to_string()],
        ]);
        let chats = MemoryChats::of(vec![sample_chat()]);
        let (settings, _) = settings_with(json!({})).await;
        let service = service(Arc::clone(&gateway) as Arc<dyn CompletionGateway>, Arc::clone(&chats), settings);
        let sink = Arc::new(InstantDelegatedSink {
            service: Arc::clone(&service),
            generation_id: "g-tool-race".to_string(),
            outcome: ToolCallOutcome {
                ok: true,
                content: "instant".to_string(),
                data: json!({ "ok": true }),
                card_kind: None,
            },
            accepted: AtomicBool::new(false),
            frames: Mutex::new(Vec::new()),
        });
        let mut generation = request("g-tool-race", Operation::Normal);
        generation.delegated_tools = vec![delegated];
        generation.max_tool_rounds = 2;
        generation.tool_timeout = Duration::from_secs(30);
        service.start(generation, Arc::clone(&sink) as Arc<dyn GenerationSink>).expect("start");

        let text = tokio::time::timeout(Duration::from_secs(2), service.wait("g-tool-race"))
            .await
            .expect("the call is registered before its request frame")
            .expect("wait");
        assert_eq!(text, "Instant.");
        assert!(sink.accepted.load(Ordering::SeqCst), "the synchronous host result was accepted");
        assert_eq!(gateway.payloads()[1]["messages"][1]["content"], "instant");
    }
}
