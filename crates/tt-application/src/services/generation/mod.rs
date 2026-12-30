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
mod retry;
mod runner;

pub use machine::{
    CalibrationReport, GenerationError, GenerationEvent, GenerationMachine, GenerationResult, GenerationSnapshot, HtmlThrottle, MachineOptions,
    Operation, PersistedMessage, Phase, RenderCache, StreamItem, TokenUsage, ToolCall,
};
pub use persist::{PersistError, PersistSettings};
pub use request::PreparedRequest;
pub use retry::AutoRetryConfig;
pub use stream::{StreamError, WireFormat};
pub use tools::{ToolCallOutcome, ToolExecutor, ToolRunRecord};

use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{broadcast, oneshot, watch};
use tt_domain::models::chat::Chat;
use tt_domain::models::regex_script::RegexScript;
use tt_ports::repositories::chat_repository::ChatRepository;

use crate::dto::chat_completion_dto::ChatCompletionGenerateRequestDto;
use crate::errors::ApplicationError;
use crate::services::chat_completion_service::ChatCompletionService;
use crate::services::chat_history_coordinator::ChatHistoryCoordinator;
use crate::services::macro_service::SharedMacros;
use crate::services::message_renderer::MessageRenderer;
use crate::services::settings_service::SettingsService;
use crate::services::tokenization_service::TokenizationService;

use runner::RunDropGuard;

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
}

fn persist_error(error: PersistError) -> ApplicationError {
    ApplicationError::ValidationError(error.to_string())
}

#[cfg(test)]
mod tests;
