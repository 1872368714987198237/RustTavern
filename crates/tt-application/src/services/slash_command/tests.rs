use super::*;
use super::commands::{Operand, eval_boolean};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use tt_domain::models::settings::{
    ChatBackupSettings, RequestProxySettings, RustTavernSettings, SettingsSnapshot, UserSettings,
};
use tt_ports::repositories::chat_repository::{
    ChatExportFormat, ChatImportFormat, ChatMessageSearchHit, ChatMessageSearchQuery,
    ChatMessagesReadResult, ChatPayloadChunk, ChatPayloadCursor, ChatPayloadTail,
    ChatSearchResult, FindLastMessageQuery, LocatedChatMessage, PinnedCharacterChat,
};
use tt_ports::repositories::settings_repository::{
    SettingsAggregateSignature, SettingsRepository, UserSettingsRevision,
};
use tt_ports::settings::{
    ChatBackupRuntime, ChatBackupStorageStats, RequestProxyRuntime,
};

use crate::services::slash_command::parser::parse;
use tt_ports::generation_control::{GenerationKind, GenerationScope};

struct FakeChatRepository {
    state: Mutex<FakeChatState>,
}

struct FakeChatState {
    chat: Chat,
    saves: usize,
    variable_writes: Vec<Value>,
}

impl FakeChatRepository {
    fn new(chat: Chat) -> Self {
        Self {
            state: Mutex::new(FakeChatState {
                chat,
                saves: 0,
                variable_writes: Vec::new(),
            }),
        }
    }

    fn chat(&self) -> Chat {
        self.state.lock().unwrap().chat.clone()
    }

    fn chat_dto(&self) -> ChatDto {
        ChatDto::from(self.chat())
    }

    fn save_count(&self) -> usize {
        self.state.lock().unwrap().saves
    }

    fn variable_writes(&self) -> Vec<Value> {
        self.state.lock().unwrap().variable_writes.clone()
    }
}

#[async_trait]
impl ChatRepository for FakeChatRepository {
    async fn save(&self, chat: &Chat) -> Result<(), DomainError> {
        let mut state = self.state.lock().unwrap();
        state.chat = chat.clone();
        state.saves += 1;
        Ok(())
    }

    async fn get_chat(&self, _character_name: &str, _file_name: &str) -> Result<Chat, DomainError> {
        Ok(self.chat())
    }

    async fn get_character_chats(&self, _character_name: &str) -> Result<Vec<Chat>, DomainError> {
        Ok(vec![self.chat()])
    }

    async fn get_all_chats(&self) -> Result<Vec<Chat>, DomainError> {
        Ok(vec![self.chat()])
    }

    async fn delete_chat(&self, _character_name: &str, _file_name: &str) -> Result<(), DomainError> {
        Ok(())
    }

    async fn rename_chat(&self, _character_name: &str, _old: &str, new: &str) -> Result<String, DomainError> {
        Ok(new.to_string())
    }

    async fn add_message(&self, _character_name: &str, _file_name: &str, message: ChatMessage) -> Result<Chat, DomainError> {
        let mut state = self.state.lock().unwrap();
        state.chat.messages.push(message);
        Ok(state.chat.clone())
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

    async fn import_chat(&self, _character_name: &str, _file_path: &Path, _format: ChatImportFormat) -> Result<Chat, DomainError> {
        Ok(self.chat())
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
        Ok(PathBuf::new())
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
        Ok(PathBuf::new())
    }

    async fn get_chat_payload_tail_lines(&self, _character_name: &str, _file_name: &str, _max_lines: usize) -> Result<ChatPayloadTail, DomainError> {
        unimplemented!("not used by slash command tests")
    }

    async fn get_chat_payload_before_lines(&self, _character_name: &str, _file_name: &str, _cursor: ChatPayloadCursor, _max_lines: usize) -> Result<ChatPayloadChunk, DomainError> {
        unimplemented!("not used by slash command tests")
    }

    async fn import_chat_payload(&self, _character_name: &str, _character_display_name: &str, _user_name: &str, _file_path: &Path, _format: &str) -> Result<Vec<String>, DomainError> {
        Ok(Vec::new())
    }

    async fn get_character_chat_summary(&self, _character_name: &str, _file_name: &str, _include_metadata: bool) -> Result<ChatSearchResult, DomainError> {
        unimplemented!("not used by slash command tests")
    }

    async fn get_character_chat_metadata(&self, _character_name: &str, _file_name: &str) -> Result<Value, DomainError> {
        Ok(self.chat_dto().chat_metadata)
    }

    async fn set_character_chat_metadata_extension(&self, _character_name: &str, _file_name: &str, _namespace: &str, _value: Value) -> Result<(), DomainError> {
        Ok(())
    }

    async fn set_character_chat_metadata_variables(&self, _character_name: &str, _file_name: &str, variables: Value) -> Result<(), DomainError> {
        let mut state = self.state.lock().unwrap();
        if let Ok(map) = serde_json::from_value(variables.clone()) {
            state.chat.chat_metadata.variables = map;
        }
        state.variable_writes.push(variables);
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
        unimplemented!("not used by slash command tests")
    }

    async fn search_character_chat_messages(&self, _character_name: &str, _file_name: &str, _query: ChatMessageSearchQuery) -> Result<Vec<ChatMessageSearchHit>, DomainError> {
        Ok(Vec::new())
    }

    async fn clear_cache(&self) -> Result<(), DomainError> {
        Ok(())
    }
}

struct FakeGeneration {
    starts: Mutex<Vec<GenerationRequest>>,
    aborts: Mutex<Vec<Option<String>>>,
    waits: Mutex<Vec<String>>,
    next: AtomicU32,
    abort_result: AtomicBool,
}

impl Default for FakeGeneration {
    fn default() -> Self {
        Self {
            starts: Mutex::new(Vec::new()),
            aborts: Mutex::new(Vec::new()),
            waits: Mutex::new(Vec::new()),
            next: AtomicU32::new(0),
            abort_result: AtomicBool::new(true),
        }
    }
}

impl FakeGeneration {
    fn starts(&self) -> Vec<GenerationRequest> {
        self.starts.lock().unwrap().clone()
    }

    fn aborts(&self) -> Vec<Option<String>> {
        self.aborts.lock().unwrap().clone()
    }

    fn waits(&self) -> Vec<String> {
        self.waits.lock().unwrap().clone()
    }
}

#[async_trait]
impl GenerationControl for FakeGeneration {
    async fn start(&self, request: GenerationRequest) -> Result<String, DomainError> {
        self.starts.lock().unwrap().push(request);
        let id = self.next.fetch_add(1, Ordering::AcqRel) + 1;
        Ok(format!("gen-{id}"))
    }

    async fn abort(&self, id: Option<&str>) -> Result<bool, DomainError> {
        self.aborts.lock().unwrap().push(id.map(str::to_string));
        Ok(self.abort_result.load(Ordering::Acquire))
    }

    async fn wait(&self, id: &str) -> Result<String, DomainError> {
        self.waits.lock().unwrap().push(id.to_string());
        Ok("generated text".to_string())
    }
}

struct NoopProxy;

impl RequestProxyRuntime for NoopProxy {
    fn validate_request_proxy_settings(
        &self,
        _settings: &RequestProxySettings,
    ) -> Result<(), DomainError> {
        Ok(())
    }

    fn apply_request_proxy_settings(
        &self,
        _settings: &RequestProxySettings,
    ) -> Result<(), DomainError> {
        Ok(())
    }
}

struct NoopBackup;

#[async_trait]
impl ChatBackupRuntime for NoopBackup {
    async fn apply_chat_backup_settings(
        &self,
        _settings: ChatBackupSettings,
    ) -> Result<(), DomainError> {
        Ok(())
    }

    async fn reconcile_chat_backups(&self) -> Result<(), DomainError> {
        Ok(())
    }

    async fn get_chat_backup_storage_stats(
        &self,
    ) -> Result<Option<ChatBackupStorageStats>, DomainError> {
        Ok(None)
    }
}

struct FakeSettingsRepository {
    user_settings: Mutex<UserSettings>,
    user_settings_revision: Mutex<Option<UserSettingsRevision>>,
    saves: Mutex<u32>,
}

impl FakeSettingsRepository {
    fn new(data: Value) -> Self {
        Self {
            user_settings: Mutex::new(UserSettings { data }),
            user_settings_revision: Mutex::new(None),
            saves: Mutex::new(0),
        }
    }

    fn user_settings_data(&self) -> Value {
        self.user_settings.lock().unwrap().data.clone()
    }

    fn save_count(&self) -> u32 {
        *self.saves.lock().unwrap()
    }
}

#[async_trait]
impl SettingsRepository for FakeSettingsRepository {
    async fn save_tauritavern_settings(
        &self,
        _settings: &RustTavernSettings,
    ) -> Result<(), DomainError> {
        Ok(())
    }

    async fn load_tauritavern_settings(&self) -> Result<RustTavernSettings, DomainError> {
        Ok(RustTavernSettings::default())
    }

    async fn save_user_settings(&self, settings: &UserSettings) -> Result<(), DomainError> {
        *self.user_settings.lock().unwrap() = settings.clone();
        *self.saves.lock().unwrap() += 1;
        Ok(())
    }

    async fn load_user_settings(&self) -> Result<UserSettings, DomainError> {
        Ok(self.user_settings.lock().unwrap().clone())
    }

    async fn load_user_settings_revision(
        &self,
    ) -> Result<Option<UserSettingsRevision>, DomainError> {
        Ok(self.user_settings_revision.lock().unwrap().clone())
    }

    async fn save_user_settings_revision(
        &self,
        revision: &UserSettingsRevision,
    ) -> Result<(), DomainError> {
        *self.user_settings_revision.lock().unwrap() = Some(revision.clone());
        Ok(())
    }

    async fn create_snapshot(&self) -> Result<(), DomainError> {
        Ok(())
    }

    async fn get_snapshots(&self) -> Result<Vec<SettingsSnapshot>, DomainError> {
        Ok(Vec::new())
    }

    async fn load_snapshot(&self, _name: &str) -> Result<UserSettings, DomainError> {
        Err(DomainError::NotFound("not used by slash command tests".to_string()))
    }

    async fn restore_snapshot(&self, _name: &str) -> Result<(), DomainError> {
        Ok(())
    }

    async fn get_sillytavern_settings_signature(
        &self,
    ) -> Result<SettingsAggregateSignature, DomainError> {
        Ok(SettingsAggregateSignature::from_revision("slash-tests"))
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

fn settings_data() -> Value {
    json!({ "extension_settings": { "variables": { "global": {} } } })
}

fn settings_service(data: Value) -> (Arc<SettingsService>, Arc<FakeSettingsRepository>) {
    let repository = Arc::new(FakeSettingsRepository::new(data));
    let service = SettingsService::new(
        repository.clone(),
        Arc::new(NoopProxy),
        Arc::new(NoopBackup),
    );
    (Arc::new(service), repository)
}

fn sample_chat() -> Chat {
    let mut chat = Chat::new("Bob", "Alice");
    chat.file_name = Some("chat.jsonl".to_string());
    chat.messages.push(ChatMessage::user("Bob", "hello"));
    chat.messages.push(ChatMessage::character("Alice", "hi there"));
    chat.messages.push(ChatMessage::user("Bob", "third"));
    chat.messages.push(ChatMessage::character("Alice", "fourth"));
    chat
}

fn scope() -> SlashScope {
    SlashScope {
        character: Some("Alice".to_string()),
        chat: Some("chat.jsonl".to_string()),
        user_name: Some("Bob".to_string()),
        preset: None,
    }
}

struct Harness {
    service: SlashCommandService,
    chat_repo: Arc<FakeChatRepository>,
    settings_repo: Arc<FakeSettingsRepository>,
    generation: Arc<FakeGeneration>,
}

impl Harness {
    fn new(chat: Chat, settings: Value) -> Self {
        let chat_repo = Arc::new(FakeChatRepository::new(chat));
        let generation = Arc::new(FakeGeneration::default());
        let (settings, settings_repo) = settings_service(settings);
        let service = SlashCommandService::new(chat_repo.clone(), generation.clone(), settings);
        Self {
            service,
            chat_repo,
            settings_repo,
            generation,
        }
    }

    async fn execute(&self, command: &str) -> ExecuteResponse {
        self.service
            .execute(ExecuteRequest {
                scope: scope(),
                command: Some(command.to_string()),
                ..Default::default()
            })
            .await
            .expect("slash execute")
    }

    async fn execute_from_message(
        &self,
        command: &str,
        message: usize,
    ) -> ExecuteResponse {
        self.service
            .execute(ExecuteRequest {
                scope: scope(),
                command: Some(command.to_string()),
                source: ExecuteSource::Message,
                message_index: Some(message),
                ..Default::default()
            })
            .await
            .expect("embedded slash execute")
    }
}

#[test]
fn parser_splits_quoted_named_arguments_and_macros() {
    let closure = parse(r#"/echo title="Hi there" severity=warning hello {{user}}"#, &catalog::shape_of)
        .expect("parse");
    let executor = &closure.executors[0];
    assert_eq!(executor.name, "echo");
    assert_eq!(executor.named[0].name, "title");
    assert_eq!(executor.named[0].value.as_text(), "Hi there");
    assert_eq!(executor.named[1].name, "severity");
    assert_eq!(executor.named[1].value.as_text(), "warning");
    assert_eq!(executor.unnamed[0].as_text(), "hello {{user}}");

    let macro_pipe = parse(r#"/echo {{if::a|b}}"#, &catalog::shape_of).expect("parse");
    assert_eq!(macro_pipe.executors[0].unnamed[0].as_text(), "{{if::a|b}}");
}

#[test]
fn parser_splits_pipes_and_no_pipe_marker() {
    let closure = parse("/setvar key=a 1 | /getvar a", &catalog::shape_of).expect("parse");
    assert_eq!(closure.executors.len(), 2);
    assert_eq!(closure.executors[0].name, "setvar");
    assert_eq!(closure.executors[0].unnamed[0].as_text(), "1");
    assert_eq!(closure.executors[1].name, "getvar");
    assert_eq!(closure.executors[1].unnamed[0].as_text(), "a");

    let no_pipe = parse("/echo one || /echo", &catalog::shape_of).expect("parse");
    assert!(no_pipe.executors[0].inject_pipe);
    assert!(!no_pipe.executors[1].inject_pipe);
}

#[test]
fn parser_splits_closures_comments_and_break() {
    let closure = parse("/if left=1 right=1 {: /echo yes :}", &catalog::shape_of).expect("parse");
    let executor = &closure.executors[0];
    assert_eq!(executor.name, "if");
    let Argument::Closure { closure: inner } = &executor.unnamed[0] else {
        panic!("expected closure argument");
    };
    assert_eq!(inner.executors.len(), 1);
    assert_eq!(inner.executors[0].name, "echo");
    assert_eq!(inner.executors[0].unnamed[0].as_text(), "yes");

    let line_comment = parse("/echo one | // note | /echo two", &catalog::shape_of).expect("parse");
    assert_eq!(line_comment.executors.len(), 2);
    let block_comment = parse("/echo one | /* note *| /echo two", &catalog::shape_of).expect("parse");
    assert_eq!(block_comment.executors.len(), 2);

    let brk = parse("/break done", &catalog::shape_of).expect("parse");
    assert_eq!(brk.executors[0].name, "break");
    assert_eq!(brk.executors[0].unnamed[0].as_text(), "done");

    let error = parse("/nope", &catalog::shape_of).unwrap_err();
    assert!(error.message.contains("Unknown command"));
}

#[test]
fn evaluator_handles_rules_without_javascript() {
    assert!(eval_boolean(None, &Operand::Number(2.0), Some(&Operand::Number(2.0))).unwrap());
    assert!(eval_boolean(Some("neq"), &Operand::Number(2.0), Some(&Operand::Number(3.0))).unwrap());
    assert!(eval_boolean(Some("gt"), &Operand::Number(10.0), Some(&Operand::Number(2.0))).unwrap());
    assert!(
        eval_boolean(
            Some("in"),
            &Operand::Text("Hello World".to_string()),
            Some(&Operand::Text("world".to_string()))
        )
        .unwrap()
    );
    assert!(eval_boolean(Some("not"), &Operand::Text("false".to_string()), None).unwrap());
    assert!(eval_boolean(None, &Operand::Text("yes".to_string()), None).unwrap());
    assert!(eval_boolean(Some("gt"), &Operand::Text("1".to_string()), None).is_err());
}

#[tokio::test]
async fn non_generation_commands_change_messages() {
    let harness = Harness::new(sample_chat(), settings_data());
    let response = harness.execute("/hide id=1 | /pin 0").await;
    assert!(!response.result.is_error);
    let chat = harness.chat_repo.chat_dto();
    assert!(chat.messages[1].is_system);
    assert_eq!(chat.messages[0].extra.additional.get("isPinned"), Some(&json!(true)));
    assert!(response.result.effects.iter().any(|effect| matches!(
        effect,
        Effect::Hide { message: 1, hidden: true }
    )));
    assert!(response.result.effects.iter().any(|effect| matches!(
        effect,
        Effect::Pin { message: 0, pinned: true }
    )));

    let response = harness.execute("/unhide 1 | /unpin 0").await;
    assert!(!response.result.is_error);
    let chat = harness.chat_repo.chat_dto();
    assert!(!chat.messages[1].is_system);
    assert_eq!(chat.messages[0].extra.additional.get("isPinned"), Some(&json!(false)));

    let harness = Harness::new(sample_chat(), settings_data());
    let response = harness.execute("/del 1-2").await;
    assert!(!response.result.is_error);
    let chat = harness.chat_repo.chat();
    assert_eq!(chat.messages.len(), 2);
    assert_eq!(chat.messages[0].mes, "hello");
    assert_eq!(chat.messages[1].mes, "fourth");
    assert_eq!(
        response.result.effects,
        vec![Effect::Delete { message: 1 }, Effect::Delete { message: 2 }]
    );
}

#[tokio::test]
async fn adding_messages_and_injections_updates_the_chat() {
    let harness = Harness::new(sample_chat(), settings_data());
    let response = harness.execute("/send return=text hello there").await;
    assert_eq!(response.result.pipe, "hello there");
    let chat = harness.chat_repo.chat_dto();
    let sent = chat.messages.last().unwrap();
    assert_eq!(sent.name, "Bob");
    assert_eq!(sent.mes, "hello there");
    assert!(sent.is_user);

    let response = harness.execute("/sendas name=Chloe hi").await;
    assert_eq!(response.result.pipe, "");
    let chat = harness.chat_repo.chat_dto();
    assert_eq!(chat.messages.last().unwrap().name, "Chloe");
    assert!(!chat.messages.last().unwrap().is_user);

    let response = harness.execute("/sys narrator note").await;
    assert!(!response.result.is_error);
    let chat = harness.chat_repo.chat_dto();
    let narrator = chat.messages.last().unwrap();
    assert_eq!(narrator.name, "System");
    assert_eq!(narrator.mes, "narrator note");
    assert_eq!(narrator.extra.additional.get("type"), Some(&json!("narrator")));

    let response = harness
        .execute("/add role=narrator name=Note at=0 added line")
        .await;
    assert!(!response.result.is_error);
    let chat = harness.chat_repo.chat_dto();
    assert_eq!(chat.messages[0].name, "Note");
    assert_eq!(chat.messages[0].mes, "added line");
    assert_eq!(chat.messages[0].extra.additional.get("type"), Some(&json!("narrator")));

    let response = harness
        .execute("/inject id=greet position=chat depth=2 scan=true role=user hello")
        .await;
    assert_eq!(response.result.pipe, "greet");
    let chat = response.chat.expect("chat");
    let inject = chat
        .chat_metadata
        .pointer("/script_injects/greet")
        .expect("injection");
    assert_eq!(inject["value"], json!("hello"));
    assert_eq!(inject["position"], json!(1));
    assert_eq!(inject["depth"], json!(2));
    assert_eq!(inject["scan"], json!(true));
    assert_eq!(inject["role"], json!(1));

    let response = harness.execute("/inject id=greet").await;
    let chat = response.chat.expect("chat");
    assert!(chat.chat_metadata.pointer("/script_injects/greet").is_none());
}

#[tokio::test]
async fn if_and_echo_flow_commands() {
    let harness = Harness::new(sample_chat(), settings_data());
    let response = harness.execute("/if left=1 right=1 {: /echo yes :}").await;
    assert!(!response.result.is_error, "{:?}", response.result.error_message);
    assert_eq!(response.result.pipe, "yes");
    assert!(response.result.effects.iter().any(|effect| matches!(
        effect,
        Effect::Toast { text, .. } if text == "yes"
    )));

    let response = harness.execute(r#"/if left=1 right=2 else="/echo yes" "/echo no""#).await;
    assert_eq!(response.result.pipe, "yes");

    let response = harness
        .execute("/if left=Hello right=hello {: /echo same :}")
        .await;
    assert_eq!(response.result.pipe, "same");

    let response = harness
        .execute("/setvar key=n 5 | /if left=n right=5 rule=gte {: /echo five :}")
        .await;
    assert_eq!(response.result.pipe, "five");

    let response = harness.execute("/echo title=Hi severity=success done").await;
    assert_eq!(response.result.pipe, "done");
    assert!(response.result.effects.iter().any(|effect| matches!(
        effect,
        Effect::Toast { severity, title: Some(title), text } if severity == "success" && title == "Hi" && text == "done"
    )));
}

#[tokio::test]
async fn generation_commands_call_the_control_port() {
    let harness = Harness::new(sample_chat(), settings_data());
    let response = harness.execute("/trigger").await;
    assert!(!response.result.is_error);
    {
        let starts = harness.generation.starts();
        assert_eq!(starts.len(), 1);
        assert_eq!(
            starts[0],
            GenerationRequest::new(
                GenerationScope {
                    character: "Alice".to_string(),
                    chat: "chat.jsonl".to_string(),
                    user_name: Some("Bob".to_string()),
                    preset: None,
                },
                GenerationKind::Normal,
                ""
            )
        );
    }
    assert!(response.result.effects.iter().any(|effect| matches!(
        effect,
        Effect::Generation { id, generation_type: "normal", .. } if id == "gen-1"
    )));

    let response = harness.execute("/trigger await=true").await;
    assert!(!response.result.is_error);
    assert_eq!(harness.generation.waits(), ["gen-2"]);
    assert_eq!(harness.generation.starts().len(), 2);

    let response = harness.execute("/impersonate think hard").await;
    assert!(!response.result.is_error);
    let starts = harness.generation.starts();
    assert_eq!(starts.len(), 3);
    assert_eq!(starts[2].kind, GenerationKind::Impersonate);
    assert_eq!(starts[2].quiet_prompt.as_deref(), Some("think hard"));

    let response = harness.execute("/stop").await;
    assert_eq!(response.result.pipe, "true");
    assert_eq!(harness.generation.aborts(), [None::<String>]);
    assert!(response.result.effects.iter().any(|effect| matches!(
        effect,
        Effect::GenerationStopped { stopped: true }
    )));

    let stop_false = Harness::new(sample_chat(), settings_data());
    stop_false
        .generation
        .abort_result
        .store(false, Ordering::Release);
    let response = stop_false.execute("/stop").await;
    assert_eq!(response.result.pipe, "false");

    let response = harness.execute("/send hi | /trigger").await;
    assert!(!response.result.is_error);
    assert_eq!(harness.generation.starts().len(), 4);
    assert_eq!(
        harness.chat_repo.chat().messages.last().unwrap().mes,
        "hi"
    );

    let response = harness.execute("/echo before | /abort stop now | /echo after").await;
    assert!(response.result.is_aborted);
    assert_eq!(response.result.abort_reason.as_deref(), Some("stop now"));
    assert_eq!(harness.generation.aborts().len(), 1);
}

#[tokio::test]
async fn no_generation_port_fails_clearly() {
    let chat_repo = Arc::new(FakeChatRepository::new(sample_chat()));
    let (settings, _) = settings_service(settings_data());
    let service = SlashCommandService::new(chat_repo, Arc::new(NoGeneration), settings);
    let response = service
        .execute(ExecuteRequest {
            scope: scope(),
            command: Some("/trigger".to_string()),
            ..Default::default()
        })
        .await
        .expect("slash execute");
    assert!(response.result.is_error);
    assert!(
        response
            .result
            .error_message
            .as_deref()
            .is_some_and(|message| message.contains("generation is not wired"))
    );
}

#[tokio::test]
async fn message_scripts_only_run_the_embedded_whitelist() {
    let harness = Harness::new(sample_chat(), settings_data());
    let response = harness.execute_from_message("/hide | /del 0", 2).await;
    assert!(!response.result.is_error);
    assert_eq!(response.result.skipped, vec!["/del".to_string()]);
    assert!(
        !response
            .result
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::Delete { .. }))
    );
    let chat = harness.chat_repo.chat_dto();
    assert_eq!(chat.messages.len(), 4);
    assert!(chat.messages[2].is_system);

    let response = harness.execute_from_message("/del 0", 0).await;
    assert_eq!(response.result.skipped, vec!["/del".to_string()]);
    assert_eq!(harness.chat_repo.chat().messages.len(), 4);

    let response = harness
        .execute_from_message("/if left=1 right=1 {: /del 0 :}", 2)
        .await;
    assert_eq!(response.result.skipped, vec!["/del".to_string()]);
    assert_eq!(harness.chat_repo.chat().messages.len(), 4);

    let response = harness
        .execute_from_message("/setvar key=flag yes | /if left=flag {: /echo ok :} | /inject id=inj note", 2)
        .await;
    assert!(!response.result.is_error, "{:?}", response.result.error_message);
    assert!(response.result.skipped.is_empty());
    let chat = response.chat.expect("chat");
    assert_eq!(
        chat.chat_metadata
            .pointer("/variables/flag")
            .and_then(Value::as_str),
        Some("yes")
    );
    assert_eq!(
        chat.chat_metadata
            .pointer("/script_injects/inj/value")
            .and_then(Value::as_str),
        Some("note")
    );
}

#[tokio::test]
async fn variables_are_shared_and_persisted() {
    let harness = Harness::new(sample_chat(), settings_data());
    let response = harness
        .execute("/setvar key=color green | /getvar color")
        .await;
    assert!(!response.result.is_error, "{:?}", response.result.error_message);
    assert_eq!(response.result.pipe, "green");
    let chat = response.chat.expect("chat");
    assert_eq!(
        chat.chat_metadata
            .pointer("/variables/color")
            .and_then(Value::as_str),
        Some("green")
    );
    assert_eq!(harness.chat_repo.save_count(), 0);
    assert_eq!(harness.chat_repo.variable_writes().len(), 1);
    assert_eq!(
        harness.chat_repo.variable_writes()[0].get("color"),
        Some(&json!("green"))
    );

    let response = harness
        .execute("/setvar key=x 5 | /echo {{getvar::x}}")
        .await;
    assert_eq!(response.result.pipe, "5");

    let response = harness
        .execute("/setvar key=ages index=0 21 | /getvar index=0 ages")
        .await;
    assert_eq!(response.result.pipe, "21");

    let response = harness
        .execute("/setvar key=flag yes | /hide 0")
        .await;
    assert!(!response.result.is_error);
    assert_eq!(harness.chat_repo.save_count(), 1);
    assert_eq!(harness.chat_repo.variable_writes().len(), 4);
    let _ = response;
}

#[tokio::test]
async fn global_variables_share_the_macro_environment_and_patch_settings() {
    let harness = Harness::new(
        sample_chat(),
        json!({ "extension_settings": { "variables": { "global": { "greeting": "hi" } } } }),
    );
    let response = harness.execute("/getglobalvar greeting").await;
    assert_eq!(response.result.pipe, "hi");

    let response = harness
        .execute("/setglobalvar key=score 42 | /getglobalvar score")
        .await;
    assert!(!response.result.is_error, "{:?}", response.result.error_message);
    assert_eq!(response.result.pipe, "42");
    assert_eq!(harness.settings_repo.save_count(), 1);
    let saved = harness.settings_repo.user_settings_data();
    assert_eq!(
        saved.pointer("/extension_settings/variables/global/score"),
        Some(&json!("42"))
    );
}

#[tokio::test]
async fn dry_run_and_command_catalog() {
    let harness = Harness::new(sample_chat(), settings_data());
    let preview = harness.service.parse_preview("/echo hi | /hide 0");
    assert!(preview.is_valid);
    assert_eq!(preview.commands, vec!["/echo".to_string(), "/hide".to_string()]);
    assert!(preview.error.is_none());

    let response = harness
        .service
        .execute(ExecuteRequest {
            scope: scope(),
            command: Some("/hide 0".to_string()),
            dry_run: true,
            ..Default::default()
        })
        .await
        .expect("dry run");
    assert!(response.preview.is_some());
    assert!(response.result.effects.is_empty());
    assert_eq!(harness.chat_repo.save_count(), 0);
    assert!(!harness.chat_repo.chat().messages[0].is_system);

    let names: Vec<&str> = harness
        .service
        .commands()
        .iter()
        .map(|command| command.name)
        .collect();
    for required in [
        "hide", "unhide", "pin", "unpin", "del", "add", "inject", "send", "sendas", "sys",
        "impersonate", "trigger", "abort", "stop", "if", "echo", "setvar", "getvar",
        "setglobalvar", "getglobalvar",
    ] {
        assert!(names.contains(&required), "missing command /{required}");
    }
    assert!(catalog::lookup("nar").is_some());
    assert!(catalog::embedded_allowed("hide"));
    assert!(catalog::embedded_allowed("if"));
    assert!(catalog::embedded_allowed("inject"));
    assert!(!catalog::embedded_allowed("del"));
}
