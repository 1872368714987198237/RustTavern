//! Running a parsed script: the pipe, macros in arguments, closures, and
//! the commands' dispatch.
//!
//! A port of the legacy `SlashCommandClosure.execute`: each command's
//! arguments are resolved (closures with `()` run where they stand, text gets
//! `{{pipe}}` and the macros expanded), the command runs and whatever it
//! returns becomes the pipe the next command reads. A command that fails
//! stops the script with an error; `/abort` stops it on request; `/break`
//! leaves the closure it is in.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde::Serialize;
use serde_json::{Value, json};
use tt_domain::macros::{Scope, VariableValue, js_number};
use tt_ports::generation_control::{GenerationControl, GenerationKind, GenerationScope};

use crate::dto::chat_dto::{ChatMessageDto, ChatDto};
use crate::errors::ApplicationError;
use crate::services::character_service::CharacterService;
use crate::services::macro_service::SharedMacros;
use crate::services::regex_service::{MacroExpander, RegexRequest, RegexService};
use crate::services::slash_command::parser::{Argument, Closure, Executor};
use tt_domain::models::regex_script::{RegexPlacement, RegexStage, RegexTarget, RegexScript};

use super::SlashScope;

/// Where a script came from: typed in the input box (everything allowed), or
/// found in a message as it landed (only the embedded whitelist runs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "source", rename_all = "snake_case")]
pub enum CommandSource {
    ChatInput,
    /// `message` is the index of the message the commands were found in.
    Message { message: usize },
}

/// What a command changed; the display layer reads these, nothing else.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Effect {
    Hide { message: usize, hidden: bool },
    Pin { message: usize, pinned: bool },
    Delete { message: usize },
    Add { message: usize, role: &'static str, name: String },
    Inject { id: String, removed: bool },
    Variable { scope: &'static str, name: String, value: Value },
    Toast { severity: String, title: Option<String>, text: String },
    Generation { id: String, generation_type: &'static str, text: String, quiet_prompt: Option<String> },
    GenerationStopped { stopped: bool },
}

/// The outcome of a script, in the shape of the legacy
/// `SlashCommandClosureResult` plus what it did.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ExecutionResult {
    /// The last command's text.
    pub pipe: String,
    pub is_error: bool,
    pub error_message: Option<String>,
    pub is_aborted: bool,
    pub abort_reason: Option<String>,
    /// Every command that ran, in order, as it was written.
    pub commands: Vec<String>,
    /// Commands that were not allowed where they were found (a message), left as text.
    pub skipped: Vec<String>,
    /// What did not work and was skipped — the legacy `console.warn`s.
    pub warnings: Vec<String>,
    pub effects: Vec<Effect>,
}

/// What the next step of the script is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Flow {
    Continue,
    /// A `/break`: leave the closure.
    Break,
    /// An `/abort`: leave everything.
    Aborted,
}

/// An argument after resolution.
#[derive(Debug, Clone)]
pub(crate) enum ArgValue {
    Text(String),
    /// A closure without `()`: the command decides when it runs.
    Closure(Closure),
}

impl ArgValue {
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Text(text) => text,
            Self::Closure(closure) => &closure.raw_text,
        }
    }

    pub(crate) fn into_closure(self) -> Option<Closure> {
        match self {
            Self::Closure(closure) => Some(closure),
            Self::Text(_) => None,
        }
    }
}

/// A command's arguments, resolved.
#[derive(Debug, Clone, Default)]
pub(crate) struct Args {
    pub(crate) named: Vec<(String, ArgValue)>,
    pub(crate) unnamed: Vec<ArgValue>,
}

impl Args {
    /// The first named argument among `names`, in that order — the legacy
    /// `args.left ?? args.first` chain.
    pub(crate) fn get(&self, names: &[&str]) -> Option<&ArgValue> {
        names.iter().find_map(|name| self.named.iter().find(|(key, _)| key == name).map(|(_, value)| value))
    }

    pub(crate) fn text(&self, names: &[&str]) -> Option<String> {
        self.get(names).map(|value| value.text().to_string())
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        self.named.iter().any(|(key, _)| key == name)
    }

    pub(crate) fn boolean(&self, names: &[&str], default: bool) -> bool {
        match self.get(names) {
            None => default,
            Some(value) => is_true_boolean(value.text()),
        }
    }

    /// The unnamed argument as one text (an unsplit command reads it this way).
    pub(crate) fn unnamed_text(&self) -> String {
        self.unnamed.iter().map(|value| value.text()).collect()
    }
}

/// The legacy `isTrueBoolean`.
pub(crate) fn is_true_boolean(text: &str) -> bool {
    matches!(text.trim().to_ascii_lowercase().as_str(), "on" | "true" | "1")
}

/// JavaScript's `parseInt(s, 10)`: the leading integer, `None` for NaN.
pub(crate) fn parse_int(text: &str) -> Option<i64> {
    let text = text.trim_start();
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    if end == 0 {
        return None;
    }
    digits[..end].parse::<i64>().ok().map(|n| if negative { -n } else { n })
}

/// The legacy `stringToRange`: `3` or `1-5`, inclusive, inside `min..=max`.
pub(crate) fn string_to_range(text: &str, min: usize, max: usize) -> Option<(usize, usize)> {
    let (start, end) = match text.split_once('-') {
        Some((_, "")) | None => {
            let n = parse_int(text)?;
            (n, n)
        }
        Some((a, b)) => {
            if a.is_empty() {
                return None;
            }
            (parse_int(a)?, parse_int(b)?)
        }
    };
    let (start, end) = (usize::try_from(start).ok()?, usize::try_from(end).ok()?);
    (start <= end && start >= min && end <= max).then_some((start, end))
}

/// The script runner over one chat and one macro environment.
pub(crate) struct Runner<'a> {
    pub(crate) macros: Arc<SharedMacros>,
    pub(crate) generation: &'a GenerationControl,
    /// The regex rules of the request, for the texts `/send` and friends add.
    pub(crate) regex: Option<(&'a RegexService, &'a [RegexScript])>,
    pub(crate) characters: Option<&'a CharacterService>,
    pub(crate) scope: &'a SlashScope,
    pub(crate) source: CommandSource,
    /// The chat as it stands; changed by the commands that change it.
    pub(crate) chat: Option<ChatDto>,
    pipe: String,
    aborted: Option<String>,
    /// 0 in the script itself; a `/break` there only sets the pipe.
    depth: usize,
    result: ExecutionResult,
}

impl<'a> Runner<'a> {
    pub(crate) fn new(
        macros: Arc<SharedMacros>,
        generation: &'a GenerationControl,
        regex: Option<(&'a RegexService, &'a [RegexScript])>,
        characters: Option<&'a CharacterService>,
        scope: &'a SlashScope,
        source: CommandSource,
        chat: Option<ChatDto>,
    ) -> Self {
        Self {
            macros,
            generation,
            regex,
            characters,
            scope,
            source,
            chat,
            pipe: String::new(),
            aborted: None,
            depth: 0,
            result: ExecutionResult::default(),
        }
    }

    /// Runs a whole script.
    pub(crate) async fn run_script(&mut self, script: &Closure) -> Result<(), ApplicationError> {
        match self.run_closure(script).await? {
            Flow::Aborted => {
                self.result.is_aborted = true;
                self.result.abort_reason = self.aborted.clone();
            }
            Flow::Break | Flow::Continue => {}
        }
        Ok(())
    }

    /// Consumes the runner and hands over the outcome and the chat.
    pub(crate) fn finish(mut self) -> (ExecutionResult, Option<ChatDto>) {
        self.result.pipe = std::mem::take(&mut self.pipe);
        (self.result, self.chat)
    }

    /// Runs a closure's commands. Closures see the pipe of the script around
    /// them, as the legacy scope chain did; the pipe they leave is their result.
    pub(crate) fn run_closure(&mut self, closure: &Closure) -> Pin<Box<dyn Future<Output = Result<Flow, ApplicationError>> + Send + '_>> {
        Box::pin(async move {
            let outer_depth = self.depth;
            self.depth += 1;
            let mut flow = Flow::Continue;
            for (position, executor) in closure.executors.iter().enumerate() {
                flow = self.run_executor(executor, position == 0).await?;
                match flow {
                    Flow::Continue => {}
                    Flow::Break if self.depth == 1 => {}
                    _ => break,
                }
            }
            self.depth = outer_depth;
            Ok(flow)
        })
    }

    async fn run_executor(&mut self, executor: &Executor, first: bool) -> Result<Flow, ApplicationError> {
        if self.aborted.is_some() {
            return Ok(Flow::Aborted);
        }
        if executor.name != "break"
            && let CommandSource::Message { .. } = self.source
            && !super::catalog::embedded_allowed(&executor.name)
        {
            self.result.skipped.push(format!("/{}", executor.name));
            return Ok(Flow::Continue);
        }

        let mut args = Args::default();
        for assignment in &executor.named {
            let value = self.resolve_argument(&assignment.value).await?;
            args.named.push((assignment.name.clone(), value));
        }
        for value in &executor.unnamed {
            args.unnamed.push(self.resolve_argument(value).await?);
        }
        // A command without an unnamed argument takes the pipe — never the first one.
        if args.unnamed.is_empty() && executor.inject_pipe && !first && executor.name != "break" {
            args.unnamed.push(ArgValue::Text(self.pipe.clone()));
        }
        if executor.name != "break" {
            self.result.commands.push(format!("/{}", executor.name));
        }
        self.run_command(&executor.name, &args).await
    }

    /// A closure with `()` runs now and its pipe is the value; otherwise
    /// the text, with `{{pipe}}` and the macros expanded.
    async fn resolve_argument(&mut self, argument: &Argument) -> Result<ArgValue, ApplicationError> {
        Ok(match argument {
            Argument::Text { text } => ArgValue::Text(self.substitute(text)),
            Argument::Closure { closure } => {
                if closure.execute_now {
                    match self.run_closure(closure).await? {
                        Flow::Aborted => return Err(ApplicationError::Cancelled(self.aborted.clone().unwrap_or_default())),
                        Flow::Break | Flow::Continue => ArgValue::Text(self.pipe.clone()),
                    }
                } else {
                    ArgValue::Closure((**closure).clone())
                }
            }
        })
    }

    /// The legacy `substituteParams`: `{{pipe}}` first (the pipe is not
    /// expanded again), the macros on what lies between, then `\{` and `\}`
    /// lose their backslashes.
    fn substitute(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for (position, segment) in text.split("{{pipe}}").enumerate() {
            if position > 0 {
                out.push_str(&self.pipe);
            }
            out.push_str(&self.macros.expand(segment, None));
        }
        out.replace("\\{", "{").replace("\\}", "}")
    }

    /// A script from text (the `/if` "subcommand" form): the legacy
    /// `executeSubCommands`, which strips one pair of quotes.
    async fn run_text_script(&mut self, command: &str) -> Result<Flow, ApplicationError> {
        let command = command.trim();
        let command = command.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).unwrap_or(command);
        let script = super::parser::parse(command, &super::catalog::shape_of)
            .map_err(|error| ApplicationError::ValidationError(error.to_string()))?;
        self.run_closure(&script).await
    }

    /// Runs a closure or a command text — the two shapes `/if` takes.
    async fn run_branch(&mut self, value: ArgValue) -> Result<Flow, ApplicationError> {
        match value {
            ArgValue::Closure(closure) => self.run_closure(&closure).await,
            ArgValue::Text(text) => self.run_text_script(&text).await,
        }
    }

    pub(crate) fn fail(&mut self, message: impl Into<String>) -> Result<Flow, ApplicationError> {
        Err(ApplicationError::ValidationError(message.into()))
    }

    /// The chat the commands change; a command that needs one fails without.
    pub(crate) fn chat(&mut self) -> Result<&mut ChatDto, ApplicationError> {
        self.chat.as_mut().ok_or_else(|| ApplicationError::ValidationError("no chat in scope: give character and chat".to_string()))
    }

    /// The indices of the messages a range names — the landing message (or
    /// the last one) when the range is empty, filtered by `name=`. An invalid
    /// range warns and names nothing; without a chat it names nothing.
    pub(crate) fn message_range(&mut self, args: &Args) -> Vec<usize> {
        let Some(length) = self.chat.as_ref().map(|chat| chat.messages.len()) else {
            return Vec::new();
        };
        let last = length.checked_sub(1);
        let mut value = args.unnamed_text();
        if value.is_empty()
            && let Some(id) = args.text(&["id"])
        {
            value = id;
        }
        let range = if value.is_empty() {
            let index = match self.source {
                CommandSource::Message { message } => Some(message),
                CommandSource::ChatInput => last,
            };
            index.map(|index| (index, index))
        } else {
            last.and_then(|last| string_to_range(&value, 0, last))
        };
        let Some((start, end)) = range else {
            self.result.warnings.push(format!("Invalid range provided: {value}"));
            return Vec::new();
        };
        let name = args.text(&["name"]).map(|name| name.trim().to_string()).filter(|name| !name.is_empty());
        let Some(chat) = self.chat.as_ref() else {
            return Vec::new();
        };
        (start..=end)
            .filter(|&index| chat.messages.get(index).is_some_and(|message| name.as_deref().is_none_or(|name| message.name == name)))
            .collect()
    }

    /// Runs one command. Every return value becomes the pipe.
    async fn run_command(&mut self, name: &str, args: &Args) -> Result<Flow, ApplicationError> {
        match name {
            "break" => {
                let value = args.unnamed_text();
                if !value.is_empty() {
                    self.pipe = value;
                }
                Ok(Flow::Break)
            }
            "hide" => self.hide(args, true).await,
            "unhide" => self.hide(args, false).await,
            "pin" => self.pin(args, true).await,
            "unpin" => self.pin(args, false).await,
            "del" => self.delete(args).await,
            "add" => self.add_message(args, AddRole::Any).await,
            "send" => self.add_message(args, AddRole::User).await,
            "sendas" => self.add_message(args, AddRole::Character).await,
            "sys" => self.add_message(args, AddRole::Narrator).await,
            "inject" => self.inject(args).await,
            "trigger" => self.trigger(args).await,
            "impersonate" => self.impersonate(args).await,
            "stop" => self.stop().await,
            "abort" => self.abort(args).await,
            "if" => self.if_command(args).await,
            "echo" => self.echo(args).await,
            "setvar" => self.set_variable(args, Scope::Local).await,
            "getvar" => self.get_variable(args, Scope::Local).await,
            "setglobalvar" => self.set_variable(args, Scope::Global).await,
            "getglobalvar" => self.get_variable(args, Scope::Global).await,
            other => self.fail(format!("Unknown command: /{other}")),
        }
    }

    /// Inserts a message at `at` (negative: from the end), or appends it.
    pub(crate) fn insert_message(&mut self, message: ChatMessageDto, at: Option<&str>) -> usize {
        let chat = self.chat.as_mut().expect("the caller checked for a chat");
        let length = chat.messages.len();
        let index = at.and_then(js_number).map_or(length, |at| {
            let at = if at < 0.0 { length as f64 + at } else { at };
            if (0.0..=length as f64).contains(&at) { at as usize } else { length }
        });
        chat.messages.insert(index, message);
        if !chat.chat_metadata.is_object() {
            chat.chat_metadata = json!({});
        }
        chat.chat_metadata["tainted"] = json!(true);
        index
    }

    pub(crate) fn push_effect(&mut self, effect: Effect) {
        self.result.effects.push(effect);
    }

    pub(crate) fn set_pipe(&mut self, text: impl Into<String>) {
        self.pipe = text.into();
    }

    pub(crate) fn warn(&mut self, warning: impl Into<String>) {
        self.result.warnings.push(warning.into());
    }

    /// The generation scope of this request, when it names a chat.
    pub(crate) fn generation_scope(&self) -> Result<GenerationScope, ApplicationError> {
        let (character, chat) = match (&self.scope.character, &self.scope.chat) {
            (Some(character), Some(chat)) => (character.clone(), chat.clone()),
            _ => return Err(ApplicationError::ValidationError("no chat in scope: give character and chat".to_string())),
        };
        Ok(GenerationScope { character, chat, user_name: self.scope.user_name.clone(), preset: self.scope.preset.clone() })
    }

    /// The display rules of the request over a text — the legacy
    /// `getRegexedString` on a text's way into the chat.
    pub(crate) async fn regex(&self, text: &str, placement: RegexPlacement, author: Option<&str>) -> Result<String, ApplicationError> {
        let Some((service, scripts)) = self.regex else {
            return Ok(text.to_string());
        };
        let request = RegexRequest {
            text: text.to_string(),
            placement,
            target: RegexTarget::Display,
            stage: RegexStage::Text,
            depth: None,
            streaming: false,
            character_name: self.scope.character.clone(),
            user_name: self.scope.user_name.clone(),
            author_name: author.map(str::to_string),
            macros: Some(self.macros.clone() as Arc<dyn MacroExpander>),
        };
        let outcome = service.apply(Arc::new(scripts.to_vec()), request).await?;
        Ok(outcome.text)
    }

    pub(crate) fn variable(&self, scope: Scope, name: &str) -> VariableValue {
        self.macros.with_variables(|variables| variables.get(scope, name))
    }

    pub(crate) fn has_variable(&self, scope: Scope, name: &str) -> bool {
        self.macros.with_variables(|variables| variables.has(scope, name))
    }

    pub(crate) fn with_variables<R>(&self, action: impl FnOnce(&mut tt_domain::macros::Variables) -> R) -> R {
        self.macros.with_variables(action)
    }
}

/// Which message shape an "add" command writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AddRole {
    User,
    Character,
    Narrator,
    /// `/add`: by its `role` argument.
    Any,
}

impl Scope {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Global => "global",
        }
    }
}
