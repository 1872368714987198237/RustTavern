//! The assembly itself: the legacy `prepareOpenAIMessages` chain.
//!
//! 1. The prompts of the order, with the card, world info and persona put in
//!    where their markers stand (`preparePromptsForChatCompletion`).
//! 2. The mandatory parts placed in their slots, the extension prompts that go
//!    into the main prompt, the ones that go into the chat at a depth.
//! 3. The chat history, newest first, until the budget runs out; the examples.
//! 4. The control prompts at the end: impersonation, the quiet prompt, the
//!    prefill for a continuation.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::Serialize;
use ts_rs::TS;

use super::attachment::{ChatAttachment, image_token_estimate};
use super::budget::{BudgetExceeded, ChatCompletion, Insert, Message, MessageCollection, OutgoingMessage, TokenCounts, TokenCounter};
use super::collection::{InjectAt, Prompt, PromptCollection};
use super::settings::{ChatCompletionSettings, GenerationType, NamesBehavior, PromptDefinition, DEFAULT_ORDER};
use crate::services::regex_service::{MacroContext, MacroExpander};

/// The built-in prompts placed in their slots, in this order before the user's.
const RELATIVE_BUILTINS: [&str; 7] =
    ["worldInfoBefore", "main", "worldInfoAfter", "charDescription", "charPersonality", "scenario", "personaDescription"];
/// Extension prompts the legacy code knew by name; they go into `main`.
const KNOWN_EXTENSION_PROMPTS: [&str; 5] = ["summary", "authorsNote", "vectorsMemory", "vectorsDataBank", "smartContext"];
/// How much of the context the reply's priming takes.
const PRIMING_TOKENS: usize = 3;

/// What the card, the world info and the persona bring.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PromptInputs {
    pub char_description: String,
    pub char_personality: String,
    pub scenario: String,
    pub world_info_before: String,
    pub world_info_after: String,
    /// The preset's bias text, when there is one.
    pub bias: Option<String>,
    /// The instruction of a quiet generation.
    pub quiet_prompt: Option<String>,
    /// Continue: the message being continued.
    pub cycle_prompt: Option<String>,
    pub system_prompt_override: Option<String>,
    pub jailbreak_prompt_override: Option<String>,
    pub persona_description: Option<String>,
    /// Whether the persona's position is "in prompt"; at other positions it
    /// arrives as an extension prompt.
    pub persona_in_prompt: bool,
    pub is_group: bool,
}

/// Who wrote a message of the chat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceRole {
    #[default]
    User,
    Assistant,
    /// A system message that is sent (`NARRATOR`); it keeps the system role.
    Narrator,
}

impl SourceRole {
    fn api_role(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Narrator => "system",
        }
    }
}

/// A chat message on its way into the prompt: already through the prompt
/// regex rules, macros still to expand.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SourceMessage {
    pub role: SourceRole,
    pub content: String,
    pub name: Option<String>,
    /// Image attachments preserved into the outgoing message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<ChatAttachment>,
    /// Not sent at all (the legacy `IGNORE_SYMBOL`).
    #[serde(default)]
    pub ignored: bool,
    /// The character's name is forced in front of group members' text.
    #[serde(default)]
    pub force_name: bool,
}

/// One line of the character's examples.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExampleLine {
    pub name: Option<String>,
    pub content: String,
}

/// An extension prompt: the author's note, world info at a depth, the persona
/// at a depth, anything an extension adds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ExtensionPrompt {
    pub identifier: String,
    pub value: String,
    /// 0 at the end of the main prompt, 1 into the chat at `depth`, 2 before
    /// the main prompt (the legacy `extension_prompt_types`).
    pub position: i64,
    #[serde(default)]
    pub depth: Option<u32>,
    /// 0 system, 1 user, 2 assistant; for the chat injections. `None` fits
    /// every role.
    #[serde(default)]
    pub role: Option<i64>,
}

impl ExtensionPrompt {
    pub const IN_PROMPT: i64 = 0;
    pub const IN_CHAT: i64 = 1;
    pub const BEFORE_PROMPT: i64 = 2;

    fn inject_at(&self) -> Option<InjectAt> {
        match self.position {
            Self::BEFORE_PROMPT => Some(InjectAt::Start),
            Self::IN_PROMPT => Some(InjectAt::End),
            _ => None,
        }
    }

    fn role_code(role: &str) -> i64 {
        match role {
            "user" => 1,
            "assistant" => 2,
            _ => 0,
        }
    }

    fn api_role(&self) -> &'static str {
        match self.role {
            Some(1) => "user",
            Some(2) => "assistant",
            _ => "system",
        }
    }
}

/// What to assemble.
#[derive(Debug, Clone, PartialEq)]
pub struct AssembleRequest {
    pub settings: ChatCompletionSettings,
    pub generation_type: GenerationType,
    pub inputs: PromptInputs,
    /// Oldest first.
    pub messages: Vec<SourceMessage>,
    pub examples: Vec<Vec<ExampleLine>>,
    pub extension_prompts: Vec<ExtensionPrompt>,
    /// Overrides `openai_max_context`.
    pub max_context: Option<usize>,
    /// Overrides `openai_max_tokens`.
    pub max_reply: Option<usize>,
}

/// What came out of it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct AssembledPrompt {
    /// Oldest first, ready for the API.
    pub messages: Vec<OutgoingMessage>,
    pub token_counts: TokenCounts,
    pub total_tokens: usize,
    /// Tokens left of the budget after everything was placed.
    pub budget_left: i64,
    /// The slots that hold something, in order.
    pub parts: Vec<String>,
    /// How many chat messages were sent and how many did not fit.
    pub history_sent: usize,
    pub history_dropped: usize,
    /// How many example dialogues were sent.
    pub examples_sent: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum AssemblyError {
    #[error(transparent)]
    Budget(#[from] BudgetExceeded),
}

/// Assembles prompts with the macros and the token counter of the app.
pub struct PromptAssembler {
    macros: Arc<dyn MacroExpander>,
    counter: Arc<dyn TokenCounter>,
}

/// A message in flight: the legacy `messages` array item.
#[derive(Debug, Clone, PartialEq)]
struct Slot {
    role: String,
    content: String,
    name: Option<String>,
    attachments: Vec<ChatAttachment>,
    injected: bool,
}

impl Slot {
    fn from_source(message: &SourceMessage, settings: &ChatCompletionSettings, is_group: bool) -> Self {
        let mut content = message.content.replace('\r', "");
        let prefix = match settings.names_behavior {
            NamesBehavior::Default => {
                (is_group && message.role != SourceRole::User)
                    || (message.force_name && message.role != SourceRole::User)
                    || message.role == SourceRole::Narrator
            }
            NamesBehavior::Content => message.role != SourceRole::Narrator,
            NamesBehavior::None | NamesBehavior::Completion => false,
        };
        if prefix && let Some(name) = &message.name {
            content = format!("{name}: {content}");
        }
        Self {
            role: message.role.api_role().to_string(),
            content,
            name: message.name.clone(),
            attachments: message.attachments.clone(),
            injected: false,
        }
    }
}

/// `sanitizeName`: what the API accepts in a `name`.
fn sanitize_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|ch| if ch.is_ascii_alphanumeric() || ch == '_' { ch } else { '_' }).collect();
    cleaned.chars().take(64).collect()
}

/// An extension prompt's key as an identifier: anything but letters, digits
/// and underscores becomes one.
fn sanitize_identifier(key: &str) -> String {
    key.chars().map(|ch| if ch.is_alphanumeric() || ch == '_' { ch } else { '_' }).collect()
}

/// `stringFormat`: `{0}` and friends.
fn string_format(format: &str, value: &str) -> String {
    format.replace("{0}", value)
}

impl PromptAssembler {
    pub fn new(macros: Arc<dyn MacroExpander>, counter: Arc<dyn TokenCounter>) -> Self {
        Self { macros, counter }
    }

    fn expand(&self, text: &str) -> String {
        self.macros.expand(text, &MacroContext::default())
    }

    async fn count(&self, message: &Message) -> usize {
        if message.is_empty() {
            return 0;
        }
        // Count only the text part through the tokenizer; image bytes never
        // go through it and book a fixed per-image estimate instead.
        let text_only = OutgoingMessage {
            role: message.role.clone(),
            content: message.content.clone(),
            name: message.name.clone(),
            attachments: Vec::new(),
            source: message.identifier.clone(),
        };
        self.counter.count(&text_only).await + image_token_estimate(&message.attachments)
    }

    /// `preparePromptsForChatCompletion`: the collection, then the markers
    /// replaced by what this chat brings.
    fn prepare_prompts(&self, request: &AssembleRequest) -> PromptCollection {
        let settings = &request.settings;
        let inputs = &request.inputs;
        let mut prompts = PromptCollection::from_settings(settings, request.generation_type, &|text| self.expand(text));

        // `stringFormat` with the world info format; an empty format is the value.
        let world_info = |value: &str| -> String {
            if value.is_empty() {
                return String::new();
            }
            let format = settings.wi_format.trim();
            if format.is_empty() { value.to_string() } else { string_format(format, value) }
        };
        let through_format = |value: &str, format: &str| -> String {
            if value.is_empty() || format.is_empty() { value.to_string() } else { self.expand(format) }
        };
        let raw_or_expanded = |value: &str, expanded: String| if value.is_empty() { String::new() } else { expanded };

        let mut prepared: Vec<Prompt> = Vec::new();
        let mut push = |identifier: &str, role: &str, content: String, position: Option<InjectAt>, extension: bool| {
            prepared.push(Prompt {
                definition: PromptDefinition {
                    identifier: identifier.to_string(),
                    role: role.to_string(),
                    system_prompt: true,
                    ..Default::default()
                },
                content: self.expand(&content),
                position,
                extension,
            });
        };

        push("worldInfoBefore", "system", world_info(&inputs.world_info_before), None, false);
        push("worldInfoAfter", "system", world_info(&inputs.world_info_after), None, false);
        push("charDescription", "system", inputs.char_description.clone(), None, false);
        push("charPersonality", "system", through_format(&inputs.char_personality, &settings.personality_format), None, false);
        push("scenario", "system", through_format(&inputs.scenario, &settings.scenario_format), None, false);
        push("impersonate", "system", raw_or_expanded(&settings.impersonation_prompt, self.expand(&settings.impersonation_prompt)), None, false);
        push("quietPrompt", "system", inputs.quiet_prompt.clone().unwrap_or_default(), None, false);
        push("groupNudge", "system", raw_or_expanded(&settings.group_nudge_prompt, self.expand(&settings.group_nudge_prompt)), None, false);
        push("bias", "assistant", inputs.bias.clone().unwrap_or_default(), None, false);
        if inputs.persona_in_prompt && let Some(persona) = &inputs.persona_description {
            push("personaDescription", "system", persona.clone(), None, false);
        }

        // The extension prompts with a place in the main prompt. The ones the
        // legacy code knew by name keep that name; the rest are its guests.
        for prompt in &request.extension_prompts {
            if prompt.value.is_empty() {
                continue;
            }
            let Some(position) = prompt.inject_at() else {
                continue;
            };
            let (identifier, extension) = match prompt.identifier.as_str() {
                "1_memory" => ("summary".to_string(), false),
                "2_floating_prompt" => ("authorsNote".to_string(), false),
                "3_vectors" => ("vectorsMemory".to_string(), false),
                "4_vectors_data_bank" => ("vectorsDataBank".to_string(), false),
                "chromadb" => ("smartContext".to_string(), false),
                "PERSONA_DESCRIPTION" | "QUIET_PROMPT" | "DEPTH_PROMPT" => continue,
                other => (sanitize_identifier(other), true),
            };
            push(&identifier, prompt.api_role(), prompt.value.clone(), Some(position), extension);
        }

        // What the order says about a built-in wins over the defaults.
        for prompt in &mut prepared {
            if let Some(existing) = prompts.get(&prompt.definition.identifier).cloned() {
                prompt.definition.injection_position = existing.definition.injection_position;
                prompt.definition.injection_depth = existing.definition.injection_depth;
                prompt.definition.injection_order = existing.definition.injection_order;
                prompt.definition.attach_role = existing.definition.attach_role.clone();
                prompt.definition.attach_side = existing.definition.attach_side.clone();
                prompt.definition.attach_index = existing.definition.attach_index;
                prompt.definition.role = existing.definition.role.clone();
            }
        }
        for prompt in prepared {
            prompts.set(prompt);
        }

        // The system prompt and the post-history instructions can be replaced outright.
        for (identifier, override_with) in [
            ("main", inputs.system_prompt_override.as_deref()),
            ("jailbreak", inputs.jailbreak_prompt_override.as_deref()),
        ] {
            let Some(override_with) = override_with else { continue };
            if let Some(prompt) = prompts.get_mut(identifier)
                && !prompt.definition.forbid_overrides
                && !settings.is_disabled(identifier)
            {
                prompt.content = self.expand(override_with);
            }
        }
        prompts
    }

    async fn message_from_prompt(&self, prompt: &Prompt) -> Message {
        let mut message = Message::new(prompt.api_role(), prompt.content.clone(), prompt.identifier());
        message.tokens = self.count(&message).await;
        message
    }

    /// `addToChatCompletion`: a relative prompt into its slot, if it is in the
    /// order and switched on.
    async fn add_prompt(&self, completion: &mut ChatCompletion, prompts: &PromptCollection, settings: &ChatCompletionSettings, identifier: &str) -> Result<(), AssemblyError> {
        let Some(index) = prompts.index(identifier) else {
            return Ok(());
        };
        if identifier != "main" && settings.is_disabled(identifier) {
            return Ok(());
        }
        let Some(prompt) = prompts.relative(identifier) else {
            return Ok(());
        };
        let message = self.message_from_prompt(prompt).await;
        completion.add(MessageCollection::with(identifier, message), Some(index))?;
        Ok(())
    }

    /// `injectToMain`: an extension prompt at the start or end of `main`.
    async fn inject_into_main(&self, completion: &mut ChatCompletion, absolute: &mut Vec<Prompt>, prompt: &Prompt, position: InjectAt) -> Result<(), AssemblyError> {
        if !prompt.definition.is_relative() {
            return Ok(());
        }
        if completion.has("main") {
            let message = self.message_from_prompt(prompt).await;
            let insert = match position {
                InjectAt::Start => Insert::Start,
                InjectAt::End => Insert::End,
            };
            return completion.insert(message, "main", insert).map_err(AssemblyError::Budget);
        }
        if let Some(at) = absolute.iter().position(|candidate| candidate.identifier() == "main") {
            let main = absolute[at].clone();
            let mut copy = prompt.clone();
            copy.definition.role = main.definition.role.clone();
            copy.definition.injection_position = main.definition.injection_position;
            copy.definition.injection_depth = main.definition.injection_depth;
            copy.definition.injection_order = main.definition.injection_order;
            let index = if position == InjectAt::End { at + 1 } else { at };
            absolute.insert(index, copy);
        }
        Ok(())
    }

    /// `populationInjectionPrompts`: absolute prompts and in-chat extension
    /// prompts, at their depth from the end of the chat.
    fn population_injections(&self, absolute: Vec<Prompt>, mut newest_first: Vec<Slot>, extensions: &[ExtensionPrompt]) -> Vec<Slot> {
        let max_depth = absolute
            .iter()
            .map(|prompt| prompt.definition.injection_depth)
            .chain(extensions.iter().filter_map(|prompt| prompt.depth))
            .max()
            .unwrap_or(0);
        let mut inserted = 0usize;
        for depth in 0..=max_depth {
            let at_depth: Vec<&Prompt> = absolute.iter().filter(|prompt| prompt.definition.injection_depth == depth && !prompt.content.is_empty()).collect();
            let mut orders: BTreeSet<u32> = at_depth.iter().map(|prompt| prompt.definition.injection_order).collect();
            orders.insert(DEFAULT_ORDER);
            let mut role_messages: Vec<Slot> = Vec::new();
            for order in orders.iter().rev() {
                for role in ["system", "user", "assistant"] {
                    let mut parts: Vec<String> = at_depth
                        .iter()
                        .filter(|prompt| prompt.definition.injection_order == *order && prompt.definition.role == role)
                        .map(|prompt| prompt.content.clone())
                        .collect();
                    if *order == DEFAULT_ORDER {
                        let mut values: BTreeMap<&str, &ExtensionPrompt> = BTreeMap::new();
                        for prompt in extensions.iter().filter(|prompt| prompt.position == ExtensionPrompt::IN_CHAT && !prompt.value.is_empty()) {
                            let depth_matches = prompt.depth.is_none_or(|d| d == depth);
                            let role_matches = prompt.role.is_none_or(|code| code == ExtensionPrompt::role_code(role));
                            if depth_matches && role_matches {
                                values.insert(prompt.identifier.as_str(), prompt);
                            }
                        }
                        let joined = values.values().map(|prompt| prompt.value.trim()).collect::<Vec<_>>().join("\n");
                        if !joined.is_empty() {
                            parts.push(self.expand(&joined));
                        }
                    }
                    let joint = parts.into_iter().filter(|part| !part.trim().is_empty()).map(|part| part.trim().to_string()).collect::<Vec<_>>().join("\n");
                    if !joint.is_empty() {
                        role_messages.push(Slot {
                            role: role.to_string(),
                            content: joint,
                            name: None,
                            attachments: Vec::new(),
                            injected: true,
                        });
                    }
                }
            }
            if !role_messages.is_empty() {
                let at = (depth as usize + inserted).min(newest_first.len());
                let count = role_messages.len();
                newest_first.splice(at..at, role_messages);
                inserted += count;
            }
        }
        newest_first.reverse();
        newest_first
    }

    /// `applyAttachedPromptsToMessages`, on the newest-first messages.
    fn apply_attached(&self, attached: Vec<Prompt>, newest_first: &mut [Slot]) {
        for prompt in attached {
            let content = prompt.content.trim().to_string();
            if content.is_empty() {
                continue;
            }
            let Some(role) = prompt.definition.attach_role.as_deref().filter(|role| matches!(*role, "system" | "user" | "assistant")) else {
                continue;
            };
            let side = prompt.definition.attach_side.as_deref().filter(|side| matches!(*side, "start" | "end")).unwrap_or("end");
            let raw_index = prompt.definition.attach_index.unwrap_or(1) as i64;
            let index = if raw_index == 0 { 1 } else { raw_index };
            let matches: Vec<usize> = newest_first.iter().enumerate().filter(|(_, slot)| !slot.injected && slot.role == role).map(|(at, _)| at).collect();
            if matches.is_empty() {
                continue;
            }
            let target = if index > 0 {
                matches[(index as usize - 1).min(matches.len() - 1)]
            } else {
                matches[(matches.len() as i64 + index).max(0) as usize]
            };
            let current = newest_first[target].content.clone();
            newest_first[target].content = if side == "start" {
                [content, current].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n")
            } else {
                [current, content].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n")
            };
        }
    }

    /// `populateDialogueExamples`.
    async fn populate_examples(&self, completion: &mut ChatCompletion, prompts: &PromptCollection, settings: &ChatCompletionSettings, examples: &[Vec<ExampleLine>]) -> Result<usize, AssemblyError> {
        let Some(index) = prompts.index("dialogueExamples") else {
            return Ok(0);
        };
        completion.add(MessageCollection::new("dialogueExamples"), Some(index))?;
        if examples.is_empty() {
            return Ok(0);
        }
        let mut new_example = Message::new("system", self.expand(&settings.new_example_chat_prompt), "newChat");
        new_example.tokens = self.count(&new_example).await;
        let mut sent = 0usize;
        for (dialogue_index, dialogue) in examples.iter().enumerate() {
            let mut lines = Vec::with_capacity(dialogue.len());
            for (line_index, line) in dialogue.iter().enumerate() {
                let mut message = Message::new("system", line.content.clone(), format!("dialogueExamples {dialogue_index}-{line_index}"));
                message.name = line.name.clone();
                message.tokens = self.count(&message).await;
                lines.push(message);
            }
            let total: usize = new_example.tokens + lines.iter().map(|message| message.tokens).sum::<usize>();
            if !completion.can_afford_all([total]) {
                break;
            }
            completion.insert_at_end(new_example.clone(), "dialogueExamples")?;
            for message in lines {
                completion.insert_at_end(message, "dialogueExamples")?;
            }
            sent += 1;
        }
        Ok(sent)
    }

    /// `populateChatHistory`: newest first until the budget runs out.
    async fn populate_history(
        &self,
        completion: &mut ChatCompletion,
        prompts: &PromptCollection,
        request: &AssembleRequest,
        oldest_first: Vec<Slot>,
        stats: &mut HistoryStats,
    ) -> Result<(), AssemblyError> {
        let settings = &request.settings;
        let kind = request.generation_type;
        let Some(index) = prompts.index("chatHistory") else {
            return Ok(());
        };
        completion.add(MessageCollection::new("chatHistory"), Some(index))?;
        let new_chat_text = if request.inputs.is_group { &settings.new_group_chat_prompt } else { &settings.new_chat_prompt };
        let mut new_chat = Message::new("system", self.expand(new_chat_text), "newMainChat");
        new_chat.tokens = self.count(&new_chat).await;
        completion.reserve(new_chat.tokens);

        let mut group_nudge: Option<Message> = None;
        if request.inputs.is_group && kind != GenerationType::Impersonate && let Some(prompt) = prompts.relative("groupNudge") {
            let message = self.message_from_prompt(prompt).await;
            completion.reserve(message.tokens);
            group_nudge = Some(message);
        }

        let mut messages = oldest_first;
        let mut continue_collection: Option<MessageCollection> = None;
        if kind == GenerationType::Continue && !settings.continue_prefill && let Some(cycle) = &request.inputs.cycle_prompt {
            let mut collection = MessageCollection::new("continueNudge");
            if let Some(at) = messages.iter().rposition(|slot| !slot.injected) {
                let continued = messages.remove(at);
                let mut message = Message::new(&continued.role, self.expand(&continued.content), "continueNudge");
                message.name = continued.name.as_deref().map(sanitize_name);
                message.attachments = continued.attachments;
                message.tokens = self.count(&message).await;
                collection.push(message);
            }
            let nudge = settings.continue_nudge_prompt.replace("{{lastChatMessage}}", cycle.trim());
            let mut message = Message::new("system", self.expand(&nudge), "continueNudge");
            message.tokens = self.count(&message).await;
            collection.push(message);
            completion.reserve(collection.tokens());
            continue_collection = Some(collection);
        }

        // An assistant message ending the chat gets a user message after it,
        // so the model has something to answer.
        if messages.last().is_some_and(|slot| slot.role == "assistant") && !settings.send_if_empty.is_empty() {
            let mut message = Message::new("user", settings.send_if_empty.clone(), "emptyUserMessageReplacement");
            message.tokens = self.count(&message).await;
            if completion.can_afford(message.tokens) {
                completion.insert_at_end(message, "chatHistory")?;
            }
        }

        for slot in messages.into_iter().rev() {
            let mut message = Message::new(&slot.role, self.expand(&slot.content), format!("chatHistory-{}", stats.total - stats.sent));
            if settings.names_behavior == NamesBehavior::Completion && let Some(name) = &slot.name {
                message.name = Some(sanitize_name(name));
            }
            message.attachments = slot.attachments;
            message.tokens = self.count(&message).await;
            if completion.can_afford(message.tokens) {
                completion.insert_at_start(message, "chatHistory")?;
                if !slot.injected {
                    stats.sent += 1;
                }
            } else {
                break;
            }
        }

        completion.free(new_chat.tokens);
        completion.insert_at_start(new_chat, "chatHistory")?;
        if let Some(nudge) = group_nudge {
            completion.free(nudge.tokens);
            completion.insert_at_end(nudge, "chatHistory")?;
        }
        if let Some(collection) = continue_collection {
            completion.free(collection.tokens());
            completion.add(collection, None)?;
        }
        Ok(())
    }

    /// The whole chain.
    pub async fn assemble(&self, request: &AssembleRequest) -> Result<AssembledPrompt, AssemblyError> {
        let settings = &request.settings;
        let kind = request.generation_type;
        let prompts = self.prepare_prompts(request);
        let max_context = request.max_context.unwrap_or(settings.openai_max_context);
        let max_reply = request.max_reply.unwrap_or(settings.openai_max_tokens);
        let mut completion = ChatCompletion::new(max_context, max_reply);

        completion.reserve(PRIMING_TOKENS);
        for identifier in RELATIVE_BUILTINS {
            self.add_prompt(&mut completion, &prompts, settings, identifier).await?;
        }

        // Control prompts, which go at the very end.
        let mut controls = MessageCollection::new("controlPrompts");
        if kind == GenerationType::Impersonate && let Some(prompt) = prompts.relative("impersonate") {
            controls.push(self.message_from_prompt(prompt).await);
        }
        if let Some(prompt) = prompts.relative("quietPrompt") {
            let message = self.message_from_prompt(prompt).await;
            if !message.is_empty() {
                controls.push(message);
            }
        }

        let mut newest_first: Vec<Slot> = request.messages.iter().rev().filter(|message| !message.ignored).map(|message| Slot::from_source(message, settings, request.inputs.is_group)).collect();
        if kind == GenerationType::Continue && settings.continue_prefill && !newest_first.is_empty() {
            let continued = newest_first.remove(0);
            let prefill = if continued.role == "assistant" && settings.supports_assistant_prefill() { self.expand(&settings.assistant_prefill) } else { String::new() };
            let content = [prefill, continued.content].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
            let mut message = Message::new(&continued.role, self.expand(&content), "continuePrefill");
            if settings.names_behavior == NamesBehavior::Completion && let Some(name) = &continued.name {
                message.name = Some(sanitize_name(name));
            }
            message.attachments = continued.attachments;
            message.tokens = self.count(&message).await;
            controls.push(message);
        }
        completion.reserve(controls.tokens());

        let mut ordered: Vec<String> = vec!["nsfw".to_string(), "jailbreak".to_string()];
        ordered.extend(prompts.user_relative().map(|prompt| prompt.identifier().to_string()));
        for identifier in &ordered {
            self.add_prompt(&mut completion, &prompts, settings, identifier).await?;
        }
        if prompts.has("enhanceDefinitions") {
            self.add_prompt(&mut completion, &prompts, settings, "enhanceDefinitions").await?;
        }
        if request.inputs.bias.as_deref().is_some_and(|bias| !bias.trim().is_empty()) {
            self.add_prompt(&mut completion, &prompts, settings, "bias").await?;
        }

        // Extension prompts that go into the main prompt.
        let mut absolute = prompts.absolute();
        let mut into_main: Vec<(Prompt, InjectAt)> = Vec::new();
        for identifier in KNOWN_EXTENSION_PROMPTS {
            if let Some(prompt) = prompts.get(identifier) && let Some(position) = prompt.position {
                into_main.push((prompt.clone(), position));
            }
        }
        for prompt in prompts.collection.iter().filter(|prompt| prompt.extension) {
            if let Some(position) = prompt.position {
                into_main.push((prompt.clone(), position));
            }
        }
        for (prompt, position) in into_main {
            self.inject_into_main(&mut completion, &mut absolute, &prompt, position).await?;
        }

        // Attached prompts, then the injections at a depth.
        let attached = prompts.attached();
        if !attached.is_empty() {
            self.apply_attached(attached, &mut newest_first);
        }
        let oldest_first = self.population_injections(absolute, newest_first, &request.extension_prompts);

        let mut stats = HistoryStats {
            total: oldest_first.iter().filter(|slot| !slot.injected).count(),
            ..Default::default()
        };
        // Pinned examples are paid for before the history; otherwise the history wins.
        let examples_sent = if settings.pin_examples {
            let sent = self.populate_examples(&mut completion, &prompts, settings, &request.examples).await?;
            self.populate_history(&mut completion, &prompts, request, oldest_first, &mut stats).await?;
            sent
        } else {
            self.populate_history(&mut completion, &prompts, request, oldest_first, &mut stats).await?;
            self.populate_examples(&mut completion, &prompts, settings, &request.examples).await?
        };

        completion.free(controls.tokens());
        completion.add(controls, None)?;
        if settings.squash_system_messages {
            completion.squash_system_messages(self.counter.as_ref()).await;
        }

        let parts = completion
            .collections()
            .filter(|collection| collection.messages.iter().any(|message| !message.is_empty()))
            .map(|collection| collection.identifier.clone())
            .collect();
        Ok(AssembledPrompt {
            messages: completion.chat(),
            token_counts: completion.counts,
            total_tokens: completion.total_tokens(),
            budget_left: completion.budget,
            parts,
            history_sent: stats.sent,
            history_dropped: stats.total - stats.sent,
            examples_sent,
        })
    }
}

#[derive(Debug, Default)]
struct HistoryStats {
    /// Chat messages that were candidates, injections aside.
    total: usize,
    sent: usize,
}

/// `parseMesExamples` for chat completion: blocks between `<START>` lines,
/// each line `Name: text`.
pub fn parse_examples(raw: &str) -> Vec<Vec<ExampleLine>> {
    let mut dialogues: Vec<Vec<ExampleLine>> = Vec::new();
    let mut current: Vec<ExampleLine> = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.eq_ignore_ascii_case("<START>") {
            if !current.is_empty() {
                dialogues.push(std::mem::take(&mut current));
            }
            continue;
        }
        let (name, content) = match trimmed.split_once(':') {
            Some((name, content)) => (Some(name.trim().to_string()), content.trim().to_string()),
            None => (None, trimmed.to_string()),
        };
        current.push(ExampleLine { name, content });
    }
    if !current.is_empty() {
        dialogues.push(current);
    }
    dialogues
}

#[cfg(test)]
mod tests {
    use async_trait::async_trait;
    use serde_json::json;

    use super::*;

    /// Four tokens for the wrapper, one per character: predictable budgets.
    struct Chars;

    #[async_trait]
    impl TokenCounter for Chars {
        async fn count(&self, message: &OutgoingMessage) -> usize {
            if message.content.is_empty() {
                0
            } else {
                message.content.chars().count() + 4
            }
        }
    }

    fn assembler() -> PromptAssembler {
        PromptAssembler::new(Arc::new(crate::services::regex_service::BasicMacroExpander), Arc::new(Chars))
    }

    /// SillyTavern's default order, with the user's prompts left out.
    fn settings(extra: serde_json::Value) -> ChatCompletionSettings {
        let base = json!({
            "prompts": [
                { "identifier": "main", "content": "MAIN" },
                { "identifier": "worldInfoBefore", "marker": true },
                { "identifier": "personaDescription", "marker": true },
                { "identifier": "charDescription", "marker": true },
                { "identifier": "charPersonality", "marker": true },
                { "identifier": "scenario", "marker": true },
                { "identifier": "enhanceDefinitions", "content": "ENHANCE" },
                { "identifier": "nsfw", "content": "" },
                { "identifier": "worldInfoAfter", "marker": true },
                { "identifier": "dialogueExamples", "marker": true },
                { "identifier": "chatHistory", "marker": true },
                { "identifier": "jailbreak", "content": "JAIL" },
            ],
            "prompt_order": [{ "character_id": 100001, "order": [
                { "identifier": "main" },
                { "identifier": "worldInfoBefore" },
                { "identifier": "personaDescription" },
                { "identifier": "charDescription" },
                { "identifier": "charPersonality" },
                { "identifier": "scenario" },
                { "identifier": "enhanceDefinitions", "enabled": false },
                { "identifier": "nsfw" },
                { "identifier": "worldInfoAfter" },
                { "identifier": "dialogueExamples" },
                { "identifier": "chatHistory" },
                { "identifier": "jailbreak" },
            ] }],
        });
        let merged = match &extra {
            serde_json::Value::Object(map) => {
                let mut base = base;
                for (key, value) in map {
                    base[key] = value.clone();
                }
                base
            }
            _ => base,
        };
        ChatCompletionSettings::from_documents(Some(&merged), &merged)
    }

    fn history(count: usize) -> Vec<SourceMessage> {
        (0..count)
            .map(|index| SourceMessage {
                role: if index % 2 == 0 { SourceRole::Assistant } else { SourceRole::User },
                content: format!("m{index}"),
                name: Some(if index % 2 == 0 { "Alice".to_string() } else { "Bob".to_string() }),
                ..Default::default()
            })
            .collect()
    }

    fn request(settings: ChatCompletionSettings, messages: Vec<SourceMessage>) -> AssembleRequest {
        AssembleRequest {
            settings,
            generation_type: GenerationType::Normal,
            inputs: PromptInputs {
                char_description: "A doctor".to_string(),
                world_info_before: "sword".to_string(),
                world_info_after: "shield".to_string(),
                persona_description: Some("Bob the user".to_string()),
                persona_in_prompt: true,
                ..Default::default()
            },
            messages,
            examples: Vec::new(),
            extension_prompts: Vec::new(),
            max_context: Some(10_000),
            max_reply: Some(100),
        }
    }

    #[tokio::test]
    async fn the_parts_stand_in_the_orders_slots_with_the_card_filled_in() {
        let prompt = assembler().assemble(&request(settings(json!({})), history(3))).await.unwrap();
        let sources: Vec<&str> = prompt.messages.iter().map(|message| message.source.as_str()).collect();
        assert_eq!(sources, ["main", "worldInfoBefore", "personaDescription", "charDescription", "worldInfoAfter", "newMainChat", "chatHistory-1", "chatHistory-2", "chatHistory-3", "jailbreak"], "the newest message carries the highest number");
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(contents, ["MAIN", "sword", "Bob the user", "A doctor", "shield", "[Start a new Chat]", "m0", "m1", "m2", "JAIL"], "the default wi_format is {{0}} itself; empty parts vanish");
        assert_eq!(prompt.parts, ["main", "worldInfoBefore", "personaDescription", "charDescription", "worldInfoAfter", "chatHistory", "jailbreak"]);
        assert_eq!(prompt.history_sent, 3);
        assert_eq!(prompt.token_counts.conversation, 3 * 6);
        assert_eq!(prompt.budget_left, 10_000 - 100 - 3 - prompt.total_tokens as i64);
    }

    #[tokio::test]
    async fn history_is_cut_at_the_budget_from_the_oldest_end() {
        // Mandatory parts: 8 + 9 + 16 + 12 + 10 + 8 + 22 = 85, and 3 for priming. A message is 6.
        // With 106 the three newest fit exactly and the next one does not.
        let mut request = request(settings(json!({})), history(8));
        request.max_context = Some(106);
        request.max_reply = Some(0);
        let prompt = assembler().assemble(&request).await.unwrap();
        assert_eq!(prompt.history_sent, 3, "{:?}", prompt.messages.iter().map(|m| &m.content).collect::<Vec<_>>());
        assert_eq!(prompt.history_dropped, 5);
        assert_eq!(prompt.budget_left, 0);
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert!(contents.ends_with(&["[Start a new Chat]", "m5", "m6", "m7", "JAIL"]), "the new-chat marker leads what fits: {contents:?}");
    }

    #[tokio::test]
    async fn mandatory_parts_that_do_not_fit_are_an_error() {
        let mut request = request(settings(json!({})), history(2));
        request.max_reply = Some(0);
        // The world info before the main prompt is placed first, so it is what fails first.
        request.max_context = Some(11);
        let error = assembler().assemble(&request).await.unwrap_err();
        assert!(matches!(&error, AssemblyError::Budget(BudgetExceeded(id)) if id == "worldInfoBefore"), "{error:?}");
        request.max_context = Some(19);
        let error = assembler().assemble(&request).await.unwrap_err();
        assert!(matches!(&error, AssemblyError::Budget(BudgetExceeded(id)) if id == "main"), "{error:?}");
    }

    #[tokio::test]
    async fn depth_injections_merge_prompts_and_extensions_by_role() {
        let mut base = settings(json!({
            "prompts": [
                { "identifier": "main", "content": "MAIN" },
                { "identifier": "chatHistory", "marker": true },
                { "identifier": "deep", "content": "DEEP", "injection_position": 1, "injection_depth": 1, "injection_order": 50 },
                { "identifier": "deep2", "content": "DEEP2", "injection_position": 1, "injection_depth": 1, "role": "user" },
                { "identifier": "jailbreak", "content": "JAIL" },
            ],
            "prompt_order": [{ "character_id": 100001, "order": [
                { "identifier": "main" }, { "identifier": "chatHistory" }, { "identifier": "deep" }, { "identifier": "deep2" }, { "identifier": "jailbreak" },
            ] }],
        }));
        let mut request = request(base.clone(), history(4));
        request.inputs = PromptInputs::default();
        request.extension_prompts = vec![
            ExtensionPrompt { identifier: "customDepthWI_1_system".to_string(), value: "WI".to_string(), position: 1, depth: Some(1), role: Some(0) },
            ExtensionPrompt { identifier: "customDepthWI_0_user".to_string(), value: "AT END".to_string(), position: 1, depth: Some(0), role: Some(1) },
        ];
        base.prompt_order[0].order.retain(|entry| entry.identifier != "worldInfoBefore" && entry.identifier != "personaDescription" && entry.identifier != "charDescription");
        let prompt = assembler().assemble(&request).await.unwrap();
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        let roles: Vec<&str> = prompt.messages.iter().map(|message| message.role.as_str()).collect();
        // Depth 0 goes after the newest message; depth 1 before it. The higher order goes first,
        // and each (order, role) pair is its own message; the extension prompt joins order 100.
        assert_eq!(contents, ["MAIN", "[Start a new Chat]", "m0", "m1", "m2", "DEEP", "DEEP2", "WI", "m3", "AT END", "JAIL"], "{contents:?}");
        assert_eq!(roles, ["system", "system", "assistant", "user", "assistant", "system", "user", "system", "user", "user", "system"]);
        assert_eq!(prompt.history_sent, 4, "injections do not count as history");
        assert_eq!(prompt.history_dropped, 0);
    }

    #[tokio::test]
    async fn extension_prompts_go_into_main_and_the_author_note_into_the_chat() {
        let mut request = request(settings(json!({})), history(2));
        request.extension_prompts = vec![
            ExtensionPrompt { identifier: "1_memory".to_string(), value: "SUMMARY".to_string(), position: 2, depth: None, role: Some(0) },
            ExtensionPrompt { identifier: "custom_extra".to_string(), value: "EXTRA".to_string(), position: 0, depth: None, role: Some(0) },
            ExtensionPrompt { identifier: "2_floating_prompt".to_string(), value: "NOTE".to_string(), position: 1, depth: Some(0), role: Some(0) },
        ];
        let prompt = assembler().assemble(&request).await.unwrap();
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(contents, ["SUMMARY", "MAIN", "EXTRA", "sword", "Bob the user", "A doctor", "shield", "[Start a new Chat]", "m0", "m1", "NOTE", "JAIL"], "extension prompts sit inside main's slot as messages of their own unless squashed");
    }

    #[tokio::test]
    async fn examples_are_whole_dialogues_or_none_and_names_follow_the_setting() {
        let mut request = request(settings(json!({ "names_behavior": 2 })), vec![history(2)[1].clone()]);
        request.examples = parse_examples("<START>\n{{char}}: Hi.\n{{user}}: Hello.\n<START>\nAlice: Bye.");
        request.extension_prompts = Vec::new();
        let prompt = assembler().assemble(&request).await.unwrap();
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(&contents[5..9], ["[Example Chat]", "Hi.", "Hello.", "[Example Chat]"], "{contents:?}");
        assert_eq!(contents[11], "Bob: m1", "names_behavior 2 puts the name in front");
        assert_eq!(prompt.examples_sent, 2);

        // The second dialogue costs 18 + 8 = 26. With 25 tokens left when its turn comes it is left out whole.
        let mut tight = request.clone();
        tight.max_context = Some(prompt.total_tokens + 102);
        let tight = assembler().assemble(&tight).await.unwrap();
        assert_eq!(tight.examples_sent, 1, "{:?}", tight.messages.iter().map(|m| &m.content).collect::<Vec<_>>());
    }

    #[tokio::test]
    async fn impersonate_quiet_and_continue_place_their_control_prompts_last() {
        let mut request = request(settings(json!({})), history(2));
        request.generation_type = GenerationType::Impersonate;
        let prompt = assembler().assemble(&request).await.unwrap();
        let last = prompt.messages.last().unwrap();
        assert_eq!(last.source, "impersonate");
        assert!(last.content.starts_with("[Write your next reply from the point of view of"));

        let mut quiet = request.clone();
        quiet.generation_type = GenerationType::Quiet;
        quiet.inputs.quiet_prompt = Some("Summarize.".to_string());
        let prompt = assembler().assemble(&quiet).await.unwrap();
        assert_eq!(prompt.messages.last().unwrap().content, "Summarize.");

        let mut prefill = request.clone();
        prefill.generation_type = GenerationType::Continue;
        prefill.settings.continue_prefill = true;
        let prompt = assembler().assemble(&prefill).await.unwrap();
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(&contents[contents.len() - 3..], ["m0", "JAIL", "m1"], "the newest message becomes the prefill, after the jailbreak");
        assert_eq!(prompt.history_sent, 1);

        let mut nudge = request.clone();
        nudge.generation_type = GenerationType::Continue;
        nudge.inputs.cycle_prompt = Some("m0".to_string());
        let prompt = assembler().assemble(&nudge).await.unwrap();
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(&contents[contents.len() - 3..], ["JAIL", "m1", "[Continue your last message without repeating its original content.]"]);
    }

    #[tokio::test]
    async fn overrides_replace_main_and_jailbreak_and_squash_merges_system_runs() {
        let mut request = request(settings(json!({ "squash_system_messages": true })), history(2));
        request.inputs.system_prompt_override = Some("CUSTOM".to_string());
        request.inputs.jailbreak_prompt_override = Some("POST".to_string());
        let prompt = assembler().assemble(&request).await.unwrap();
        let contents: Vec<&str> = prompt.messages.iter().map(|message| message.content.as_str()).collect();
        assert_eq!(contents, ["CUSTOM\nsword\nBob the user\nA doctor\nshield", "[Start a new Chat]", "m0", "m1", "POST"], "{contents:?}");
        assert_eq!(prompt.messages[0].source, "main", "the merged message keeps the first one's identifier");
    }

    #[tokio::test]
    async fn image_attachments_survive_assembly_and_book_their_budget_estimate() {
        let mut messages = history(1);
        messages[0].role = SourceRole::User;
        messages[0].content.clear();
        messages[0].attachments = vec![ChatAttachment {
            id: "img-1".to_string(),
            kind: crate::services::prompt_assembly::AttachmentKind::Image,
            name: "screen.png".to_string(),
            mime_type: "image/png".to_string(),
            data_url: Some("data:image/png;base64,AAAA".to_string()),
            text_content: None,
        }];
        let prompt = assembler().assemble(&request(settings(json!({})), messages)).await.unwrap();
        let sent = prompt.messages.iter().find(|message| message.source.starts_with("chatHistory-")).expect("history message");
        assert!(sent.content.is_empty());
        assert_eq!(sent.attachments.len(), 1);
        assert_eq!(prompt.token_counts.conversation, 512, "the empty text costs nothing; the image books 512");
        assert_eq!(prompt.history_sent, 1);
    }

    #[tokio::test]
    async fn examples_parse_like_the_legacy_parser() {
        let dialogues = parse_examples("<START>\n{{char}}: Hi.\n{{user}}: Hello.\n\n<START>\nAlice: Bye\nno name line");
        assert_eq!(dialogues.len(), 2);
        assert_eq!(dialogues[0].len(), 2);
        assert_eq!(dialogues[0][0].name.as_deref(), Some("{{char}}"));
        assert_eq!(dialogues[1][1].name, None);
        assert!(parse_examples("").is_empty());
    }
}
