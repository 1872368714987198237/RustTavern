//! The first batch of slash commands: the service the API calls, the
//! embedded-message whitelist, and the commands' implementations over the
//! shared macro environment and chat repository.
//!
//! The parser lives in [`parser`], the command table in [`catalog`] and the
//! script runner in [`executor`]. This module wires them to a request scope:
//! it loads the chat, builds the macro environment, runs the script, and
//! persists what changed — messages in the chat file, local variables in
//! `chat_metadata.variables`, and global variables through a settings patch.

mod catalog;
mod executor;
mod parser;

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use tt_domain::errors::DomainError;
use tt_domain::macros::{Scope as VariableScope, VariableValue, format_js_number, js_number};
use tt_domain::models::chat::{Chat, ChatMetadata, ChatMessage, message_date_format};
use tt_domain::models::regex_script::{RegexPlacement, RegexScript};
use tt_ports::generation_control::{GenerationControl, GenerationKind, GenerationRequest};
use tt_ports::repositories::chat_repository::ChatRepository;

use crate::dto::chat_dto::{ChatDto, ChatMessageDto, MessageExtraDto};
use crate::dto::settings_dto::{UserSettingsPatchDto, UserSettingsPatchOpDto};
use crate::errors::ApplicationError;
use crate::services::character_service::CharacterService;
use crate::services::macro_service::{MacroService, SettingsFacts, SystemExtras};
use crate::services::regex_service::RegexService;
use crate::services::regex_service::sources::{CharacterRegex, RegexSettings, active_scripts};
use crate::services::settings_service::{SettingsService, USER_SETTINGS_HASH_ALGORITHM};
pub use crate::services::slash_command::catalog::{ArgType, CommandSpec, NamedSpec, Purpose, UnnamedSpec};
use crate::services::slash_command::executor::{
    AddRole, ArgValue, Args, CommandSource, Effect, ExecutionResult, Flow, Runner, is_true_boolean,
    parse_int,
};
use crate::services::slash_command::parser::{Argument, Closure};

/// The chat a slash command runs against, as an `/api/v1` request names it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlashScope {
    /// The character the chat belongs to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub character: Option<String>,
    /// The chat's file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// The user; fills `{{user}}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_name: Option<String>,
    /// The selected chat-completion preset, by file name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
}

/// Where a script came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecuteSource {
    /// Typed in the input box: everything is allowed.
    #[default]
    ChatInput,
    /// A command embedded in a message as it lands: only the embedded
    /// whitelist runs and destructive commands are skipped.
    Message,
}

/// One `/slash/execute` request.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExecuteRequest {
    #[serde(flatten)]
    pub scope: SlashScope,
    /// The script as typed, e.g. `"/hide id=2"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// One command by name, with [`Self::args`], instead of [`Self::command`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The raw arguments for [`Self::name`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    #[serde(default)]
    pub source: ExecuteSource,
    /// The message index the script was found in, for [`ExecuteSource::Message`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_index: Option<usize>,
    /// Parse only: return how the script splits without running it.
    #[serde(default)]
    pub dry_run: bool,
}

/// A parse error as the UI reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct ParseErrorInfo {
    pub message: String,
    pub position: usize,
    pub line: usize,
    pub column: usize,
}

/// How a script splits, for the input box's preview.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ParsePreview {
    pub input: String,
    pub is_valid: bool,
    /// Every command in the script, including those inside closures.
    pub commands: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub closure: Option<Closure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<ParseErrorInfo>,
}

/// What `/slash/execute` returns.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ExecuteResponse {
    pub result: ExecutionResult,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub preview: Option<ParsePreview>,
    /// The chat after the script ran, when the request named one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub chat: Option<ChatDto>,
}

/// The default [`GenerationControl`] until the generation step is wired:
/// commands that need generation fail with a clear message instead of
/// pretending to start one.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoGeneration;

const NO_GENERATION: &str =
    "generation is not wired: /trigger, /impersonate and /stop need a GenerationControl";

#[async_trait]
impl GenerationControl for NoGeneration {
    async fn start(&self, _request: GenerationRequest) -> Result<String, DomainError> {
        Err(DomainError::InvalidData(NO_GENERATION.to_string()))
    }

    async fn abort(&self, _id: Option<&str>) -> Result<bool, DomainError> {
        Err(DomainError::InvalidData(NO_GENERATION.to_string()))
    }

    async fn wait(&self, _id: &str) -> Result<String, DomainError> {
        Err(DomainError::InvalidData(NO_GENERATION.to_string()))
    }
}

/// The slash command service.
pub struct SlashCommandService {
    chat_repository: Arc<dyn ChatRepository>,
    generation: Arc<dyn GenerationControl>,
    settings: Arc<SettingsService>,
    regex: Option<Arc<RegexService>>,
    characters: Option<Arc<CharacterService>>,
}

impl SlashCommandService {
    pub fn new(
        chat_repository: Arc<dyn ChatRepository>,
        generation: Arc<dyn GenerationControl>,
        settings: Arc<SettingsService>,
    ) -> Self {
        Self {
            chat_repository,
            generation,
            settings,
            regex: None,
            characters: None,
        }
    }

    /// Applies the display regex rules of the request to texts `/send` and
    /// friends add to the chat.
    pub fn with_regex(mut self, regex: Arc<RegexService>) -> Self {
        self.regex = Some(regex);
        self
    }

    /// Resolves character names and avatars for `/sendas`.
    pub fn with_characters(mut self, characters: Arc<CharacterService>) -> Self {
        self.characters = Some(characters);
        self
    }

    /// Swaps the generation control, e.g. to bind the host's control for one
    /// request while sharing the other services.
    pub fn with_generation(&self, generation: Arc<dyn GenerationControl>) -> Self {
        Self {
            chat_repository: Arc::clone(&self.chat_repository),
            generation,
            settings: Arc::clone(&self.settings),
            regex: self.regex.as_ref().map(Arc::clone),
            characters: self.characters.as_ref().map(Arc::clone),
        }
    }

    /// The first batch's command table, for `GET /api/v1/slash/commands`.
    pub fn commands(&self) -> &'static [CommandSpec] {
        catalog::COMMANDS
    }

    /// Parses a command line and reports how it splits, without running it.
    pub fn parse_preview(&self, input: &str) -> ParsePreview {
        match parser::parse(input, &catalog::shape_of) {
            Ok(closure) => {
                let mut commands = Vec::new();
                collect_commands(&closure, &mut commands);
                ParsePreview {
                    input: input.to_string(),
                    is_valid: true,
                    commands,
                    closure: Some(closure),
                    error: None,
                }
            }
            Err(error) => ParsePreview {
                input: input.to_string(),
                is_valid: false,
                commands: Vec::new(),
                closure: None,
                error: Some(ParseErrorInfo {
                    message: error.message,
                    position: error.position,
                    line: error.line,
                    column: error.column,
                }),
            },
        }
    }

    pub async fn execute(
        &self,
        request: ExecuteRequest,
    ) -> Result<ExecuteResponse, ApplicationError> {
        let input = Self::script_text(&request)?;
        if request.dry_run {
            let preview = self.parse_preview(&input);
            let result = match &preview.error {
                Some(error) => ExecutionResult {
                    is_error: true,
                    error_message: Some(format!(
                        "{} (line {}, column {})",
                        error.message,
                        error.line + 1,
                        error.column + 1
                    )),
                    ..Default::default()
                },
                None => ExecutionResult::default(),
            };
            return Ok(ExecuteResponse {
                result,
                preview: Some(preview),
                chat: None,
            });
        }

        let source = match request.source {
            ExecuteSource::ChatInput => CommandSource::ChatInput,
            ExecuteSource::Message => CommandSource::Message {
                message: request.message_index.ok_or_else(|| {
                    ApplicationError::ValidationError(
                        "message_index is required for message scripts".to_string(),
                    )
                })?,
            },
        };
        match (&request.scope.character, &request.scope.chat) {
            (Some(_), None) | (None, Some(_)) => {
                return Err(ApplicationError::ValidationError(
                    "give both character and chat".to_string(),
                ));
            }
            _ => {}
        }

        let mut chat = match (&request.scope.character, &request.scope.chat) {
            (Some(character), Some(file_name)) => Some(ChatDto::from(
                self.chat_repository.get_chat(character, file_name).await?,
            )),
            _ => None,
        };
        let document = self.settings.sillytavern_document().await?;
        let settings_facts = SettingsFacts::from_document(&document);
        let character = match (&self.characters, &request.scope.character) {
            (Some(service), Some(name)) => Some(service.get_character(name).await?),
            _ => None,
        };
        let environment = MacroService::environment(
            &settings_facts,
            character.as_ref(),
            chat.as_ref(),
            MacroService::now(),
            SystemExtras::default(),
        );
        let macros = MacroService::shared(environment);
        let initial_local = macros.with_variables(|variables| variables.local.clone());
        let initial_global = macros.with_variables(|variables| variables.global.clone());

        let regex_scripts: Vec<RegexScript> = if self.regex.is_some() {
            let regex_settings = RegexSettings::from_document(&document);
            let card: Option<Value> = character
                .as_ref()
                .and_then(|card| card.json_data.as_deref())
                .and_then(|json| serde_json::from_str(json).ok());
            let character_regex = character
                .as_ref()
                .zip(card.as_ref())
                .map(|(card, card_value)| CharacterRegex {
                    avatar: &card.avatar,
                    card: card_value,
                });
            active_scripts(&regex_settings, character_regex, None)
        } else {
            Vec::new()
        };
        let regex = self
            .regex
            .as_deref()
            .map(|service| (service, regex_scripts.as_slice()));

        let script = match parser::parse(&input, &catalog::shape_of) {
            Ok(script) => script,
            Err(error) => {
                let mut result = ExecutionResult::default();
                if matches!(source, CommandSource::Message { .. }) {
                    result.warnings.push(error.to_string());
                } else {
                    result.is_error = true;
                    result.error_message = Some(error.to_string());
                }
                return Ok(ExecuteResponse {
                    result,
                    preview: None,
                    chat,
                });
            }
        };

        let mut runner = Runner::new(
            macros.clone(),
            self.generation.as_ref(),
            regex,
            self.characters.as_deref(),
            &request.scope,
            source,
            chat.take(),
        );
        let outcome = runner.run_script(&script).await;
        let (mut result, chat_after) = runner.finish();
        if let Err(error) = outcome
            && !result.is_error
        {
            result.is_error = true;
            result.error_message = Some(error.to_string());
        }

        let local_after = macros.with_variables(|variables| variables.local.clone());
        let global_after = macros.with_variables(|variables| variables.global.clone());
        let local_changed = local_after != initial_local;
        let global_changed = global_after != initial_global;
        let local_json = serde_json::to_value(&local_after).map_err(|error| {
            ApplicationError::InternalError(format!("Failed to serialize local variables: {error}"))
        })?;

        if let Some(mut updated) = chat_after {
            if !updated.chat_metadata.is_object() {
                updated.chat_metadata = json!({});
            }
            updated.chat_metadata["variables"] = local_json.clone();
            updated.message_count = updated.messages.len();

            let chat_changed = result.effects.iter().any(|effect| {
                matches!(
                    effect,
                    Effect::Hide { .. }
                        | Effect::Pin { .. }
                        | Effect::Delete { .. }
                        | Effect::Add { .. }
                        | Effect::Inject { .. }
                )
            });
            let (character_name, file_name) = match (
                request.scope.character.as_deref(),
                request.scope.chat.as_deref(),
            ) {
                (Some(character), Some(file_name)) => (character, file_name),
                _ => {
                    return Err(ApplicationError::ValidationError(
                        "no chat in scope: give character and chat".to_string(),
                    ));
                }
            };
            if chat_changed {
                let domain_chat = chat_dto_to_domain(updated.clone())?;
                self.chat_repository.save(&domain_chat).await?;
            }
            if local_changed {
                self.chat_repository
                    .set_character_chat_metadata_variables(
                        character_name,
                        file_name,
                        local_json.clone(),
                    )
                    .await?;
            }
            chat = Some(updated);
        } else if local_changed {
            return Err(ApplicationError::ValidationError(format!(
                "local variables changed without a chat in scope: {}",
                local_after.keys().cloned().collect::<Vec<_>>().join(", ")
            )));
        }

        if global_changed {
            let response = self.settings.get_sillytavern_settings().await?;
            let base_hash = response.rusttavern_settings_revision.settings_hash;
            let path = global_variables_patch_path(&document);
            let global_json = serde_json::to_value(&global_after).map_err(|error| {
                ApplicationError::InternalError(format!(
                    "Failed to serialize global variables: {error}"
                ))
            })?;
            let value = match path.len() {
                3 => global_json,
                2 => json!({ "global": global_json }),
                _ => json!({ "variables": { "global": global_json } }),
            };
            self.settings
                .save_user_settings_patch(UserSettingsPatchDto {
                    hash_algorithm: USER_SETTINGS_HASH_ALGORITHM.to_string(),
                    base_hash,
                    ops: vec![UserSettingsPatchOpDto::Set {
                        path: path.into_iter().map(str::to_string).collect(),
                        value,
                    }],
                })
                .await?;
        }

        Ok(ExecuteResponse {
            result,
            preview: None,
            chat,
        })
    }

    fn script_text(request: &ExecuteRequest) -> Result<String, ApplicationError> {
        if let Some(command) = request.command.as_deref()
            && !command.trim().is_empty()
        {
            return Ok(command.to_string());
        }
        if let Some(name) = request.name.as_deref() {
            let name = name.trim().trim_start_matches('/');
            if name.is_empty() {
                return Err(ApplicationError::ValidationError(
                    "slash command name cannot be empty".to_string(),
                ));
            }
            let args = request.args.as_deref().map(str::trim).unwrap_or_default();
            return Ok(if args.is_empty() {
                format!("/{name}")
            } else {
                format!("/{name} {args}")
            });
        }
        Err(ApplicationError::ValidationError(
            "give command text or name + args".to_string(),
        ))
    }
}

fn collect_commands(closure: &Closure, out: &mut Vec<String>) {
    for executor in &closure.executors {
        out.push(format!("/{}", executor.name));
        for assignment in &executor.named {
            collect_argument(&assignment.value, out);
        }
        for argument in &executor.unnamed {
            collect_argument(argument, out);
        }
    }
}

fn collect_argument(argument: &Argument, out: &mut Vec<String>) {
    if let Argument::Closure { closure } = argument {
        collect_commands(closure, out);
    }
}

fn chat_dto_to_domain(chat: ChatDto) -> Result<Chat, ApplicationError> {
    let ChatDto {
        character_name,
        user_name,
        file_name,
        create_date,
        chat_metadata,
        messages,
        ..
    } = chat;
    let chat_metadata: ChatMetadata = serde_json::from_value(chat_metadata).map_err(|error| {
        ApplicationError::InternalError(format!("Invalid chat metadata: {error}"))
    })?;
    Ok(Chat {
        character_name,
        user_name,
        create_date,
        chat_metadata,
        messages: messages.into_iter().map(ChatMessage::from).collect(),
        file_name: Some(file_name),
    })
}

fn global_variables_patch_path(document: &Value) -> Vec<&'static str> {
    if document
        .pointer("/extension_settings/variables")
        .is_some_and(Value::is_object)
    {
        vec!["extension_settings", "variables", "global"]
    } else if document
        .pointer("/extension_settings")
        .is_some_and(Value::is_object)
    {
        vec!["extension_settings", "variables"]
    } else {
        vec!["extension_settings"]
    }
}

/// A resolved `/if` operand.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Operand {
    Number(f64),
    Text(String),
}

fn operand_from_variable(value: &VariableValue) -> Operand {
    match value {
        VariableValue::Number(number) => Operand::Number(*number),
        VariableValue::Text(text) => {
            if !text.trim().is_empty()
                && let Some(number) = js_number(text)
            {
                Operand::Number(number)
            } else {
                Operand::Text(text.clone())
            }
        }
        VariableValue::Json(value) => Operand::Text(value.to_string()),
    }
}

/// The legacy `evalBoolean`, without JavaScript evaluation.
pub(crate) fn eval_boolean(
    rule: Option<&str>,
    left: &Operand,
    right: Option<&Operand>,
) -> Result<bool, String> {
    let Some(right) = right else {
        let Some(rule) = rule else {
            return Ok(operand_truthy(left));
        };
        if rule != "not" {
            return Err(format!(
                "Unknown boolean comparison rule for truthy check. If right operand is not provided, the rule must not provided or be 'not'. Provided: {rule}"
            ));
        }
        return Ok(!operand_truthy(left));
    };
    let rule = rule.unwrap_or("eq");
    if let (Operand::Number(left), Operand::Number(right)) = (left, right) {
        match rule {
            "gt" => return Ok(left > right),
            "gte" => return Ok(left >= right),
            "lt" => return Ok(left < right),
            "lte" => return Ok(left <= right),
            "eq" => return Ok(left == right),
            "neq" => return Ok(left != right),
            "in" | "nin" => {}
            other => {
                return Err(format!(
                    "Unknown boolean comparison rule for type number. Accepted: gt, gte, lt, lte, eq, neq. Provided: {other}"
                ));
            }
        }
    }
    let left_text = operand_string(left);
    let right_text = operand_string(right);
    match rule {
        "in" => Ok(left_text.contains(&right_text)),
        "nin" => Ok(!left_text.contains(&right_text)),
        "eq" => Ok(left_text == right_text),
        "neq" => Ok(left_text != right_text),
        other => Err(format!(
            "Unknown boolean comparison rule for type string. Accepted: in, nin, eq, neq. Provided: {other}"
        )),
    }
}

fn operand_truthy(operand: &Operand) -> bool {
    match operand {
        Operand::Number(number) => *number != 0.0 && !number.is_nan(),
        Operand::Text(text) => {
            let lowered = text.trim().to_ascii_lowercase();
            if matches!(lowered.as_str(), "on" | "true" | "1") {
                true
            } else if matches!(lowered.as_str(), "off" | "false" | "0") {
                false
            } else {
                !text.is_empty()
            }
        }
    }
}

fn variable_scope_name(scope: VariableScope) -> &'static str {
    match scope {
        VariableScope::Local => "local",
        VariableScope::Global => "global",
    }
}

fn operand_string(operand: &Operand) -> String {
    match operand {
        Operand::Number(number) => format_js_number(*number),
        Operand::Text(text) => text.to_lowercase(),
    }
}

fn convert_value_type(value: &str, as_type: Option<&str>) -> Value {
    let kind = as_type.map(|kind| kind.trim().to_ascii_lowercase());
    match kind.as_deref() {
        None | Some("string") | Some("str") => Value::String(value.to_string()),
        Some("null") | Some("undefined") | Some("none") => Value::Null,
        Some("number") | Some("float") => js_number(value)
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        Some("int") => parse_int(value).map(Value::from).unwrap_or(Value::Null),
        Some("boolean") | Some("bool") => Value::Bool(is_true_boolean(value)),
        Some("list") | Some("array") => serde_json::from_str::<Value>(value)
            .ok()
            .filter(Value::is_array)
            .unwrap_or_else(|| json!([])),
        Some("object") | Some("dict") | Some("dictionary") => serde_json::from_str::<Value>(value)
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({})),
        Some(_) => Value::String(value.to_string()),
    }
}

fn json_value_to_display(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(true) => "1".to_string(),
        Value::Bool(false) => "0".to_string(),
        Value::Number(number) => number
            .as_i64()
            .map(|value| value.to_string())
            .or_else(|| number.as_f64().map(format_js_number))
            .unwrap_or_else(|| number.to_string()),
        Value::String(text) => {
            if text.trim().is_empty() {
                text.clone()
            } else if let Some(number) = js_number(text) {
                format_js_number(number)
            } else {
                text.clone()
            }
        }
        Value::Array(_) | Value::Object(_) => {
            serde_json::to_string(value).unwrap_or_default()
        }
    }
}

fn stored_variable(variables: &tt_domain::macros::Variables, name: &str) -> Option<Value> {
    variables.local.get(name).cloned()
}

fn stored_global_variable(variables: &tt_domain::macros::Variables, name: &str) -> Option<Value> {
    variables.global.get(name).cloned()
}

impl<'a> Runner<'a> {
    pub(crate) async fn hide(
        &mut self,
        args: &Args,
        hidden: bool,
    ) -> Result<Flow, ApplicationError> {
        let indices = self.message_range(args);
        let mut changed = Vec::new();
        {
            let chat = self.chat()?;
            for index in indices {
                if let Some(message) = chat.messages.get_mut(index) {
                    message.is_system = hidden;
                    changed.push(index);
                }
            }
        }
        for index in changed {
            self.push_effect(Effect::Hide {
                message: index,
                hidden,
            });
        }
        self.set_pipe(String::new());
        Ok(Flow::Continue)
    }

    pub(crate) async fn pin(
        &mut self,
        args: &Args,
        pinned: bool,
    ) -> Result<Flow, ApplicationError> {
        let indices = self.message_range(args);
        let mut changed = Vec::new();
        {
            let chat = self.chat()?;
            for index in indices {
                if let Some(message) = chat.messages.get_mut(index) {
                    message
                        .extra
                        .additional
                        .insert("isPinned".to_string(), Value::Bool(pinned));
                    changed.push(index);
                }
            }
        }
        for index in changed {
            self.push_effect(Effect::Pin {
                message: index,
                pinned,
            });
        }
        self.set_pipe(String::new());
        Ok(Flow::Continue)
    }

    pub(crate) async fn delete(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        let indices = self.message_range(args);
        {
            let chat = self.chat()?;
            for index in indices.iter().rev() {
                if *index < chat.messages.len() {
                    chat.messages.remove(*index);
                }
            }
            if !indices.is_empty() {
                if !chat.chat_metadata.is_object() {
                    chat.chat_metadata = json!({});
                }
                chat.chat_metadata["tainted"] = json!(true);
            }
        }
        for index in indices {
            self.push_effect(Effect::Delete { message: index });
        }
        self.set_pipe(String::new());
        Ok(Flow::Continue)
    }

    pub(crate) async fn add_message(
        &mut self,
        args: &Args,
        requested: AddRole,
    ) -> Result<Flow, ApplicationError> {
        let (role, role_name) = match requested {
            AddRole::Any => match args
                .text(&["role"])
                .map(|role| role.trim().to_ascii_lowercase())
                .as_deref()
            {
                None | Some("") | Some("character") | Some("char") | Some("assistant") => {
                    (AddRole::Character, "character")
                }
                Some("user") => (AddRole::User, "user"),
                Some("narrator") | Some("nar") | Some("system") => (AddRole::Narrator, "narrator"),
                Some(other) => return self.fail(format!("Unknown role for /add: {other}")),
            },
            AddRole::User => (AddRole::User, "user"),
            AddRole::Character => (AddRole::Character, "character"),
            AddRole::Narrator => (AddRole::Narrator, "narrator"),
        };
        let text = args.unnamed_text().trim().to_string();
        if text.is_empty() {
            return self.fail("message text cannot be empty");
        }
        let (default_user, default_character) = match self.chat.as_ref() {
            Some(chat) => (chat.user_name.clone(), chat.character_name.clone()),
            None => (String::new(), String::new()),
        };
        let scope_user = self
            .scope
            .user_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(default_user);
        let scope_character = self
            .scope
            .character
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(default_character);
        let mut name = match role {
            AddRole::User => args.text(&["name"]).unwrap_or(scope_user),
            AddRole::Character => args
                .text(&["name"])
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(scope_character),
            AddRole::Narrator => args
                .text(&["name"])
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| "System".to_string()),
            AddRole::Any => args.text(&["name"]).unwrap_or(scope_character),
        };
        if matches!(role, AddRole::Character)
            && let Some(service) = self.characters
        {
            let query = args
                .text(&["avatar"])
                .filter(|query| !query.trim().is_empty())
                .or_else(|| args.text(&["name"]).filter(|query| !query.trim().is_empty()));
            if let Some(query) = query {
                match service.get_character(query.trim()).await {
                    Ok(card) => {
                        if args.text(&["name"]).is_none() && !card.name.trim().is_empty() {
                            name = card.name;
                        }
                    }
                    Err(error) => {
                        if args.text(&["avatar"]).is_some() {
                            self.warn(format!(
                                "Character for avatar {query} not found: {error}"
                            ));
                        }
                    }
                }
            }
        }
        let placement = match role {
            AddRole::User | AddRole::Any => RegexPlacement::UserInput,
            AddRole::Character => RegexPlacement::AiOutput,
            AddRole::Narrator => RegexPlacement::SlashCommand,
        };
        let mes = self.regex(&text, placement, Some(&name)).await?;
        let compact = args.boolean(&["compact"], false);
        let is_user = matches!(role, AddRole::User);
        let mut extra = MessageExtraDto {
            api: None,
            model: None,
            reasoning: None,
            reasoning_duration: None,
            token_count: None,
            is_small_sys: Some(compact),
            gen_started: None,
            gen_finished: None,
            swipe_id: None,
            swipes: None,
            swipe_info: None,
            title: None,
            force_avatar: None,
            additional: HashMap::new(),
        };
        match role {
            AddRole::User | AddRole::Any => {}
            AddRole::Character => {
                extra.api = Some("manual".to_string());
                extra.model = Some("slash command".to_string());
            }
            AddRole::Narrator => {
                extra.api = Some("manual".to_string());
                extra.model = Some("slash command".to_string());
                extra
                    .additional
                    .insert("type".to_string(), json!("narrator"));
            }
        }
        let message = ChatMessageDto {
            name: name.clone(),
            is_user,
            is_system: false,
            send_date: message_date_format(Utc::now()),
            mes: mes.clone(),
            extra,
            additional: HashMap::new(),
        };
        let at = args.text(&["at"]);
        let index = self.insert_message(message, at.as_deref());
        self.push_effect(Effect::Add {
            message: index,
            role: role_name,
            name,
        });
        let returns_text = args
            .text(&["return"])
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("text"));
        self.set_pipe(if returns_text { mes } else { String::new() });
        Ok(Flow::Continue)
    }

    pub(crate) async fn inject(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        let id = args
            .text(&["id"])
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| {
                uuid::Uuid::new_v4()
                    .simple()
                    .to_string()
                    .chars()
                    .take(10)
                    .collect()
            });
        let value = args.unnamed_text();
        let filter = match args.get(&["filter"]) {
            Some(ArgValue::Closure(closure)) => {
                if closure.raw_text.trim().is_empty() {
                    return self.fail(
                        "Failed to parse the filter argument. Make sure it is a valid non-empty closure.",
                    );
                }
                Some(closure.raw_text.clone())
            }
            Some(ArgValue::Text(text)) if !text.trim().is_empty() => {
                return self.fail(
                    "Failed to parse the filter argument. Make sure it is a valid non-empty closure.",
                );
            }
            _ => None,
        };
        let removed = value.is_empty();
        {
            let chat = self.chat()?;
            if !chat.chat_metadata.is_object() {
                chat.chat_metadata = json!({});
            }
            let metadata = chat
                .chat_metadata
                .as_object_mut()
                .ok_or_else(|| ApplicationError::InternalError("chat metadata is not an object".to_string()))?;
            let injects = metadata
                .entry("script_injects".to_string())
                .or_insert_with(|| json!({}));
            if !injects.is_object() {
                *injects = json!({});
            }
            let map = injects.as_object_mut().ok_or_else(|| {
                ApplicationError::InternalError("script_injects is not an object".to_string())
            })?;
            if removed {
                map.remove(&id);
            } else {
                let position = match args
                    .text(&["position"])
                    .as_deref()
                    .map(str::trim)
                {
                    Some("before") => 2,
                    Some("chat") => 1,
                    Some("none") => -1,
                    Some("after") | Some(_) | None => 0,
                };
                let depth = args
                    .text(&["depth"])
                    .and_then(|depth| parse_int(&depth))
                    .unwrap_or(4);
                let scan = args.boolean(&["scan"], false);
                let role = match args
                    .text(&["role"])
                    .as_deref()
                    .map(|role| role.trim().to_ascii_lowercase())
                    .as_deref()
                {
                    Some("user") => 1,
                    Some("assistant") => 2,
                    _ => 0,
                };
                map.insert(
                    id.clone(),
                    json!({
                        "value": value,
                        "position": position,
                        "depth": depth,
                        "scan": scan,
                        "role": role,
                        "filter": filter,
                    }),
                );
            }
        }
        self.push_effect(Effect::Inject {
            id: id.clone(),
            removed,
        });
        self.set_pipe(id);
        Ok(Flow::Continue)
    }

    pub(crate) async fn trigger(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        if !args.unnamed_text().trim().is_empty() {
            self.warn("group member selection is not supported for /trigger");
        }
        let scope = self.generation_scope()?;
        let request = GenerationRequest::new(scope, GenerationKind::Normal, "");
        let id = self.generation.start(request).await?;
        self.push_effect(Effect::Generation {
            id: id.clone(),
            generation_type: GenerationKind::Normal.as_str(),
            text: String::new(),
            quiet_prompt: None,
        });
        if args.boolean(&["await"], false) {
            self.generation.wait(&id).await?;
        }
        self.set_pipe(String::new());
        Ok(Flow::Continue)
    }

    pub(crate) async fn impersonate(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        let prompt = args.unnamed_text().trim().to_string();
        let quiet_prompt = if prompt.is_empty() {
            None
        } else {
            Some(prompt)
        };
        let scope = self.generation_scope()?;
        let mut request =
            GenerationRequest::new(scope, GenerationKind::Impersonate, String::new());
        request.quiet_prompt = quiet_prompt.clone();
        let id = self.generation.start(request).await?;
        self.push_effect(Effect::Generation {
            id: id.clone(),
            generation_type: GenerationKind::Impersonate.as_str(),
            text: String::new(),
            quiet_prompt,
        });
        if args.boolean(&["await"], false) {
            self.generation.wait(&id).await?;
        }
        self.set_pipe(String::new());
        Ok(Flow::Continue)
    }

    pub(crate) async fn stop(&mut self) -> Result<Flow, ApplicationError> {
        let stopped = self.generation.abort(None).await?;
        self.push_effect(Effect::GenerationStopped { stopped });
        self.set_pipe(stopped.to_string());
        Ok(Flow::Continue)
    }

    pub(crate) async fn abort(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        let reason = args.unnamed_text();
        let reason = reason.trim();
        self.aborted = Some(if reason.is_empty() {
            "/abort command executed".to_string()
        } else {
            reason.to_string()
        });
        Ok(Flow::Aborted)
    }

    fn operand(&self, text: &str) -> Operand {
        if text.is_empty() {
            return Operand::Text(String::new());
        }
        let trimmed = text.trim();
        if !trimmed.is_empty()
            && let Some(number) = js_number(trimmed)
        {
            return Operand::Number(number);
        }
        if self.has_variable(VariableScope::Local, text) {
            return operand_from_variable(&self.variable(VariableScope::Local, text));
        }
        if self.has_variable(VariableScope::Global, text) {
            return operand_from_variable(&self.variable(VariableScope::Global, text));
        }
        Operand::Text(text.to_string())
    }

    pub(crate) async fn if_command(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        let Some(left_text) = args.text(&["left", "a", "first", "x"]) else {
            return self.fail("Left operand is not provided");
        };
        let left = self.operand(&left_text);
        let right = args
            .text(&["right", "b", "second", "y"])
            .map(|text| self.operand(&text));
        let rule = args
            .text(&["rule"])
            .map(|rule| rule.trim().to_string())
            .filter(|rule| !rule.is_empty());
        let outcome = eval_boolean(rule.as_deref(), &left, right.as_ref())
            .map_err(ApplicationError::ValidationError)?;
        let then_branch = match args.unnamed.first() {
            Some(ArgValue::Closure(closure)) => Some(ArgValue::Closure(closure.clone())),
            Some(_) => Some(ArgValue::Text(
                args.unnamed
                    .iter()
                    .map(|value| value.text().to_string())
                    .collect::<Vec<_>>()
                    .join(" "),
            )),
            None => None,
        };
        let else_branch = args.get(&["else"]).cloned().filter(|value| match value {
            ArgValue::Text(text) => !text.trim().is_empty(),
            ArgValue::Closure(_) => true,
        });
        let branch = if outcome { then_branch } else { else_branch };
        match branch {
            Some(branch) => self.run_branch(branch).await,
            None => {
                self.set_pipe(String::new());
                Ok(Flow::Continue)
            }
        }
    }

    pub(crate) async fn echo(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        let text = args.unnamed_text();
        if text.is_empty() {
            self.warn("No argument provided for /echo command");
            self.set_pipe(String::new());
            return Ok(Flow::Continue);
        }
        let severity = match args.text(&["severity"]) {
            Some(raw) => {
                let value = raw.trim().to_ascii_lowercase();
                if matches!(value.as_str(), "info" | "warning" | "error" | "success") {
                    value
                } else {
                    self.warn(format!(
                        "Invalid severity provided for /echo command: {raw}"
                    ));
                    "info".to_string()
                }
            }
            None => "info".to_string(),
        };
        let title = args.text(&["title"]).filter(|title| !title.is_empty());
        self.push_effect(Effect::Toast {
            severity,
            title,
            text: text.clone(),
        });
        self.set_pipe(text);
        Ok(Flow::Continue)
    }

    pub(crate) async fn set_variable(
        &mut self,
        args: &Args,
        scope: VariableScope,
    ) -> Result<Flow, ApplicationError> {
        if scope == VariableScope::Local {
            let _ = self.chat()?;
        }
        let key = args
            .text(&["key", "name"])
            .map(|key| key.trim().to_string())
            .unwrap_or_default();
        if key.is_empty() {
            return self.fail("Variable name cannot be empty or undefined.");
        }
        let value = args.unnamed_text();
        let index = args.text(&["index"]);
        let as_type = args.text(&["as"]);
        let stored = self.with_variables(|variables| -> Result<Value, ApplicationError> {
            if let Some(index) = index.as_deref() {
                let existing = match scope {
                    VariableScope::Local => stored_variable(variables, &key),
                    VariableScope::Global => stored_global_variable(variables, &key),
                };
                let parsed = match existing {
                    Some(Value::String(text)) => {
                        serde_json::from_str::<Value>(&text).unwrap_or(Value::Null)
                    }
                    Some(value @ Value::Array(_)) => value,
                    Some(value @ Value::Object(_)) => value,
                    _ => Value::Null,
                };
                let converted = convert_value_type(&value, as_type.as_deref());
                let container = if let Some(number) = js_number(index).filter(|n| n.is_finite()) {
                    let mut items = match parsed {
                        Value::Array(items) => items,
                        _ => Vec::new(),
                    };
                    let position = number as isize;
                    if position >= 0 {
                        let position = position as usize;
                        if items.len() <= position {
                            items.resize(position + 1, Value::Null);
                        }
                        items[position] = converted;
                    }
                    Value::Array(items)
                } else {
                    let mut object = match parsed {
                        Value::Object(map) => map,
                        _ => serde_json::Map::new(),
                    };
                    object.insert(index.to_string(), converted);
                    Value::Object(object)
                };
                let serialized = serde_json::to_string(&container).map_err(|error| {
                    ApplicationError::InternalError(format!(
                        "Failed to serialize variable container: {error}"
                    ))
                })?;
                variables.set(scope, &key, VariableValue::Text(serialized.clone()));
                Ok(Value::String(serialized))
            } else {
                variables.set(scope, &key, VariableValue::Text(value.clone()));
                Ok(Value::String(value.clone()))
            }
        })?;
        self.push_effect(Effect::Variable {
            scope: variable_scope_name(scope),
            name: key,
            value: stored,
        });
        self.set_pipe(value);
        Ok(Flow::Continue)
    }

    pub(crate) async fn get_variable(
        &mut self,
        args: &Args,
        scope: VariableScope,
    ) -> Result<Flow, ApplicationError> {
        let key = match args.text(&["key"]) {
            Some(key) if !key.trim().is_empty() => key.trim().to_string(),
            _ => args.unnamed_text().trim().to_string(),
        };
        if key.is_empty() {
            self.set_pipe(String::new());
            return Ok(Flow::Continue);
        }
        let index = args.text(&["index"]);
        let result = self.with_variables(|variables| {
            if let Some(index) = index.as_deref() {
                let display = variables.get(scope, &key).to_display();
                let parsed = serde_json::from_str::<Value>(&display).unwrap_or(Value::Null);
                let selected = if let Some(number) = js_number(index).filter(|n| n.is_finite()) {
                    let position = number as isize;
                    if position < 0 {
                        None
                    } else {
                        parsed
                            .as_array()
                            .and_then(|items| items.get(position as usize))
                            .cloned()
                    }
                } else {
                    parsed
                        .as_object()
                        .and_then(|object| object.get(index))
                        .cloned()
                };
                selected
                    .as_ref()
                    .map(json_value_to_display)
                    .unwrap_or_default()
            } else {
                variables.get(scope, &key).to_display()
            }
        });
        self.set_pipe(result);
        Ok(Flow::Continue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    use tt_ports::generation_control::GenerationScope;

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
}
