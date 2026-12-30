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
mod commands;
mod executor;
mod parser;

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use tt_domain::errors::DomainError;
use tt_domain::models::chat::{Chat, ChatMetadata, ChatMessage};
use tt_domain::models::regex_script::RegexScript;
use tt_ports::generation_control::{GenerationControl, GenerationRequest};
use tt_ports::repositories::chat_repository::ChatRepository;

use crate::dto::chat_dto::ChatDto;
use crate::dto::settings_dto::{UserSettingsPatchDto, UserSettingsPatchOpDto};
use crate::errors::ApplicationError;
use crate::services::character_service::CharacterService;
use crate::services::macro_service::{MacroService, SettingsFacts, SystemExtras};
use crate::services::regex_service::RegexService;
use crate::services::regex_service::sources::{CharacterRegex, RegexSettings, active_scripts};
use crate::services::settings_service::{SettingsService, USER_SETTINGS_HASH_ALGORITHM};
pub use crate::services::slash_command::catalog::{ArgType, CommandSpec, NamedSpec, Purpose, UnnamedSpec};
use crate::services::slash_command::executor::{CommandSource, Effect, ExecutionResult, Runner};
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


#[cfg(test)]
mod tests;
