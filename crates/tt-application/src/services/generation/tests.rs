use super::retry::observed_completion_tokens;
use super::runner::{RunDropGuard, combine_tool_schemas};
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
