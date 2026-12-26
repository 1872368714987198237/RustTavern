//! `POST /api/v1/prompt/assemble` — the chat-completion prompt for a chat,
//! assembled the way the legacy frontend did it, shown message by message.
//!
//! Also the function the generation path calls: [`assemble_for_generation`].

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use tt_application::dto::tokenization_dto::OpenAiTokenCountRequestDto;
use tt_application::services::generation::calibration::{self, Calibration};
use tt_application::services::generation::machine::Operation;
use tt_application::services::generation::request as generation_request;
use tt_application::services::macro_service::{MacroService, SharedMacros};
use tt_application::services::prompt_assembly::{
    AssembleRequest, AssembledPrompt, AttachmentKind, ChatAttachment, ChatCompletionSettings, ExampleLine, ExtensionPrompt, GenerationType,
    OutgoingMessage, PromptAssembler, PromptInputs, SourceMessage, SourceRole, TokenCounter, format_text_attachment, image_token_estimate,
    parse_examples, validate_attachments,
};
use tt_application::services::regex_service::{MacroContext, MacroExpander, RegexRequest, RunState};
use tt_application::services::world_info_activation::{Activation, estimate_tokens};
use tt_domain::models::preset::PresetType;
use tt_domain::models::world_info_entry::{EntryPosition, EntryRole};
use tt_domain::models::regex_script::{RegexPlacement, RegexTarget};

use super::regex::{ChatScope, Resolved, body_error, resolve};
use super::worldinfo_activation::activation;
use crate::app::AppState;
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Deserialize, TS)]
#[ts(as = "AssembleBodyShape")]
pub struct AssembleBody {
    #[serde(flatten)]
    pub scope: ChatScope,
    /// A chat-completion preset by name; the selected one when omitted.
    #[serde(default)]
    pub preset: Option<String>,
    #[serde(default = "normal_type")]
    pub generation_type: String,
    /// Messages in place of the chat's, oldest first.
    #[serde(default)]
    pub messages: Option<Vec<BodyMessage>>,
    #[serde(default)]
    pub max_context: Option<usize>,
    #[serde(default)]
    pub max_reply: Option<usize>,
}

/// TypeScript wire shape of [`AssembleBody`]. Its `preset` field wins over the
/// flattened [`ChatScope`]'s `preset` during deserialization, so the generated
/// type carries only one `preset` (and the remaining scope fields inlined).
// Only read by the derived `TS` impl, which `dead_code` does not count.
#[allow(dead_code)]
#[derive(TS)]
#[ts(optional_fields = nullable)]
struct AssembleBodyShape {
    character: Option<String>,
    user_name: Option<String>,
    preset: Option<String>,
    chat: Option<String>,
    #[ts(optional = nullable)]
    generation_type: String,
    messages: Option<Vec<BodyMessage>>,
    max_context: Option<usize>,
    max_reply: Option<usize>,
}

fn normal_type() -> String {
    "normal".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
#[ts(optional_fields = nullable)]
pub struct BodyMessage {
    #[serde(default = "assistant_role")]
    #[ts(optional = nullable)]
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub name: Option<String>,
}

fn assistant_role() -> String {
    "assistant".to_string()
}

/// A per-character or per-chat toggle for a preset prompt entry stored in
/// `extensions.rusttavern.prompt_overrides` (character card) or
/// `chat_metadata.extensions.rusttavern.prompt_overrides` (chat).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct PromptOverride {
    pub identifier: String,
    pub enabled: bool,
}

/// Where the assembled tokens went, computed from each outgoing message's
/// `source` (the prompt identifier that produced it).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, TS)]
pub struct PromptTokenBreakdown {
    /// System prompt and control messages.
    pub system: usize,
    /// Character card description, personality and scenario.
    pub character: usize,
    /// World info before/after and in-chat world info.
    pub world_info: usize,
    /// Sent chat history (and its framing messages).
    pub history: usize,
    /// Everything else: examples, bias, persona, author's note, ...
    pub other: usize,
    /// The same total as `total_tokens`.
    pub total: usize,
    /// The context window the prompt was budgeted against.
    pub max_context: usize,
}

#[derive(Debug, Serialize, TS)]
pub struct AssembleResponse {
    #[serde(flatten)]
    pub prompt: AssembledPrompt,
    /// `tokenizer` when the model's tokenizer counted, `estimate` when it
    /// could not be loaded and the character-based estimate stood in.
    pub counting: &'static str,
    pub preset: String,
    pub generation_type: String,
    /// The connection's token-usage calibration the counts were scaled by.
    pub calibration: Calibration,
    #[serde(default)]
    pub breakdown: PromptTokenBreakdown,
    #[serde(default)]
    pub preset_entries: Vec<PresetEntryInspector>,
    #[serde(default)]
    pub world_info_entries: Vec<WorldInfoEntryInspector>,
    #[serde(default)]
    pub macro_effects: Vec<MacroEffectInspect>,
    #[serde(default)]
    pub regex_effects: Vec<RegexEffectInspect>,
    #[serde(default)]
    pub wire_payload_preview: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct PresetEntryInspector {
    pub identifier: String,
    pub name: String,
    pub role: String,
    pub enabled: bool,
    pub activated: bool,
    pub skip_reason: Option<String>,
    pub injection_position: i64,
    pub injection_depth: u32,
    pub token_count: usize,
    pub content_preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct WorldInfoEntryInspector {
    pub uid: u64,
    pub comment: String,
    pub keys: Vec<String>,
    pub activated: bool,
    pub skip_reason: Option<String>,
    pub position: String,
    pub depth: u32,
    pub token_count: usize,
    pub content_preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct MacroEffectInspect {
    pub macro_name: String,
    pub raw: String,
    pub resolved: String,
    pub changed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct RegexEffectInspect {
    pub script_name: String,
    pub placement: String,
    pub matched: bool,
    pub before_preview: String,
    pub after_preview: String,
}

/// Counts with the app's tokenizer; the estimate when it is not available.
struct ModelTokenCounter {
    tokenization: Arc<tt_application::services::tokenization_service::TokenizationService>,
    model: String,
    /// The connection's calibration multiplier (1.0 while uncalibrated).
    multiplier: f64,
    estimated: std::sync::atomic::AtomicBool,
    /// The unscaled count of every message seen, keyed by what the API receives.
    raw: Mutex<HashMap<MessageKey, usize>>,
}

type MessageKey = (String, Option<String>, String);

fn message_key(message: &OutgoingMessage) -> MessageKey {
    (message.role.clone(), message.name.clone(), message.content.clone())
}

impl ModelTokenCounter {
    fn scale(&self, raw: usize) -> usize {
        calibration::scale(raw, self.multiplier)
    }

    /// The unscaled sum of the final prompt messages. Candidate messages that
    /// were dropped by the budget do not count because they are not in
    /// `messages`.
    fn raw_prompt_tokens(&self, messages: &[OutgoingMessage]) -> usize {
        let raw = self.raw.lock().unwrap_or_else(PoisonError::into_inner);
        messages
            .iter()
            .map(|message| raw.get(&message_key(message)).copied().unwrap_or(0) + image_token_estimate(&message.attachments))
            .sum()
    }

    /// The assembled prompt's tokens grouped by what produced each message.
    /// Uses the same scaled counts `count` returned, so the buckets add up to
    /// `prompt.total_tokens`.
    fn breakdown(&self, messages: &[OutgoingMessage], max_context: usize, total: usize) -> PromptTokenBreakdown {
        let raw = self.raw.lock().unwrap_or_else(PoisonError::into_inner);
        let mut breakdown = PromptTokenBreakdown { total, max_context, ..Default::default() };
        for message in messages {
            let unscaled = raw.get(&message_key(message)).copied().unwrap_or(0);
            let tokens = self.scale(unscaled) + image_token_estimate(&message.attachments);
            match token_bucket(&message.source, &message.role) {
                TokenBucket::System => breakdown.system += tokens,
                TokenBucket::Character => breakdown.character += tokens,
                TokenBucket::WorldInfo => breakdown.world_info += tokens,
                TokenBucket::History => breakdown.history += tokens,
                TokenBucket::Other => breakdown.other += tokens,
            }
        }
        breakdown
    }
}

enum TokenBucket {
    System,
    Character,
    WorldInfo,
    History,
    Other,
}

fn token_bucket(source: &str, role: &str) -> TokenBucket {
    match source {
        "charDescription" | "charPersonality" | "scenario" => TokenBucket::Character,
        _ if source.starts_with("worldInfo") || source.starts_with("customDepthWI") => TokenBucket::WorldInfo,
        "newMainChat" | "emptyUserMessageReplacement" | "groupNudge" | "continueNudge" | "continuePrefill" => TokenBucket::History,
        _ if source.starts_with("chatHistory") => TokenBucket::History,
        "main" | "nsfw" | "jailbreak" | "quietPrompt" | "impersonate" | "enhanceDefinitions" => TokenBucket::System,
        _ if role == "system" => TokenBucket::System,
        _ => TokenBucket::Other,
    }
}

#[async_trait]
impl TokenCounter for ModelTokenCounter {
    async fn count(&self, message: &OutgoingMessage) -> usize {
        let images = image_token_estimate(&message.attachments);
        if message.content.is_empty() {
            return images;
        }
        let mut value = json!({ "role": message.role, "content": message.content });
        if let Some(name) = &message.name {
            value["name"] = json!(name);
        }
        let raw = match self
            .tokenization
            .count_openai_tokens(OpenAiTokenCountRequestDto {
                model: self.model.clone(),
                messages: vec![value],
            })
            .await
        {
            Ok(count) => count.token_count,
            Err(error) => {
                self.estimated.store(true, std::sync::atomic::Ordering::Relaxed);
                tracing::warn!(%error, "token counting fell back to the estimate");
                estimate_tokens(&message.content) as usize + 4
            }
        };
        self.raw.lock().unwrap_or_else(PoisonError::into_inner).insert(message_key(message), raw);
        self.scale(raw) + images
    }
}

/// `POST /api/v1/prompt/assemble`
pub async fn assemble(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<AssembleBody>, JsonRejection>,
) -> Result<Json<AssembleResponse>, ApiError> {
    log_api("prompt_assemble");
    let Json(body) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let response = assemble_for(&state, &body).await?;
    Ok(Json(response))
}

/// Everything the generation path needs from one assembly: the prompt, the
/// resolved scope, the settings document, the chat-completion settings and the
/// calibration the counts used. Nothing is re-read twice.
// The generation path reads the remaining fields; this assembly only exposes them.
#[allow(dead_code)]
pub(crate) struct PreparedAssembly {
    pub response: AssembleResponse,
    pub resolved: Resolved,
    pub document: Value,
    pub chat_settings: ChatCompletionSettings,
    pub calibration: Calibration,
    /// The assembled prompt's unscaled token count: what calibration divides
    /// the API's reported usage by.
    pub raw_prompt_tokens: usize,
}

/// The assembly for one request.
pub(crate) async fn assemble_for(state: &AppState, body: &AssembleBody) -> Result<AssembleResponse, ApiError> {
    assemble_for_generation(state, body, None).await.map(|prepared| prepared.response)
}

/// The assembly for a generation request, with the quiet prompt it carries.
pub(crate) async fn assemble_for_generation(
    state: &AppState,
    body: &AssembleBody,
    quiet_prompt: Option<String>,
) -> Result<PreparedAssembly, ApiError> {
    let resolved = resolve(state, &body.scope).await?;
    let macro_effects = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::new(RecordingMacroExpander {
        inner: Arc::clone(&resolved.macros),
        effects: Arc::clone(&macro_effects),
    });
    let document = state
        .services
        .settings_service
        .sillytavern_document()
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;
    let generation_type = GenerationType::parse(&body.generation_type);

    // The preset: named, or the one the settings select; a fresh install with
    // no selection uses the bundled `Default` preset when it exists.
    let mut preset_name = body
        .preset
        .clone()
        .or_else(|| document.get("preset_settings_openai").and_then(Value::as_str).map(str::to_string))
        .or_else(|| document.pointer("/oai_settings/preset_settings_openai").and_then(Value::as_str).map(str::to_string))
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_default();
    let mut preset = if preset_name.is_empty() {
        None
    } else {
        state
            .services
            .preset_service
            .get_preset(&preset_name, &PresetType::OpenAI)
            .await
            .ok()
            .flatten()
    };
    if preset_name.is_empty()
        && let Some(default_preset) = state
            .services
            .preset_service
            .get_preset("Default", &PresetType::OpenAI)
            .await
            .ok()
            .flatten()
    {
        preset_name = "Default".to_string();
        preset = Some(default_preset);
    }
    let mut settings = ChatCompletionSettings::from_documents(preset.as_ref().map(|preset| &preset.data), &document);
    // Character overrides apply first; chat overrides win over them.
    let overrides = effective_prompt_overrides(
        resolved.card.as_ref().and_then(|card| card.extensions.as_ref()),
        resolved.chat.as_ref().map(|chat| &chat.chat_metadata),
    );
    settings.apply_prompt_overrides(&overrides);

    // The chat, through the prompt regex rules.
    let kind = generation_type;
    let is_continue = kind == GenerationType::Continue;
    let mut messages: Vec<SourceMessage> = Vec::new();
    let scan_lines: Vec<String> = match (&body.messages, resolved.chat.as_ref()) {
        (Some(given), _) => given.iter().map(|message| format!("{}: {}", message.name.clone().unwrap_or_default(), message.content)).collect(),
        (None, Some(chat)) => {
            let mut lines = Vec::new();
            for message in &chat.messages {
                let narrator = message.extra.additional.get("type").and_then(Value::as_str) == Some("narrator");
                if message.is_system && !narrator {
                    continue;
                }
                let role = if narrator {
                    SourceRole::Narrator
                } else if message.is_user {
                    SourceRole::User
                } else {
                    SourceRole::Assistant
                };
                let attachments = message_attachments(message.extra.additional.get("attachments"))?;
                let mut content = message.mes.clone();
                let images = fold_attachments(&mut content, attachments);
                lines.push(format!("{}: {}", message.name, content));
                messages.push(SourceMessage {
                    role,
                    content,
                    name: Some(message.name.clone()),
                    attachments: images,
                    ..Default::default()
                });
            }
            lines
        }
        (None, None) => Vec::new(),
    };
    if let Some(given) = &body.messages {
        messages = given
            .iter()
            .map(|message| SourceMessage {
                role: match message.role.as_str() {
                    "user" => SourceRole::User,
                    "system" => SourceRole::Narrator,
                    _ => SourceRole::Assistant,
                },
                content: message.content.clone(),
                name: message.name.clone(),
                ..Default::default()
            })
            .collect();
    }
    if kind == GenerationType::Swipe {
        messages.pop();
    }
    let scripts = Arc::new(resolved.scripts.clone().into_scripts());
    let mut regex_effects: BTreeMap<(String, String), RegexEffectInspect> = BTreeMap::new();
    let mut regexed = Vec::with_capacity(messages.len());
    let count = messages.len();
    for (index, message) in messages.into_iter().enumerate() {
        let placement = if message.role == SourceRole::User { RegexPlacement::UserInput } else { RegexPlacement::AiOutput };
        let depth = if is_continue { count - index - 2 } else { count - index - 1 };
        let original_content = message.content.clone();
        let request = RegexRequest {
            text: message.content.clone(),
            placement,
            target: RegexTarget::Prompt,
            stage: tt_domain::models::regex_script::RegexStage::Text,
            depth: Some(depth),
            streaming: false,
            character_name: body.scope.character.clone(),
            user_name: body.scope.user_name.clone(),
            author_name: None,
            macros: Some(Arc::clone(&recorder) as Arc<dyn MacroExpander>),
        };
        let outcome = state
            .services
            .regex_service
            .apply(Arc::clone(&scripts), request)
            .await
            .map_err(ApiError::from)?;
        let placement_label = regex_placement_label(placement);
        for run in &outcome.runs {
            if matches!(&run.state, RunState::Applied { replacements } if *replacements > 0) {
                let key = (run.name.clone(), placement_label.to_string());
                let effect = regex_effects.entry(key).or_insert_with(|| RegexEffectInspect {
                    script_name: run.name.clone(),
                    placement: placement_label.to_string(),
                    matched: false,
                    before_preview: truncate_preview(&original_content, 400),
                    after_preview: truncate_preview(&outcome.text, 400),
                });
                effect.matched = true;
            }
        }
        regexed.push(SourceMessage {
            role: message.role,
            content: outcome.text,
            name: message.name,
            attachments: message.attachments,
            ignored: message.ignored,
            force_name: message.force_name,
        });
    }
    let messages = regexed;

    // World info: what fires, and what it adds.
    let (world, _, _) =
        activation(state, &resolved, &document, Some(&scan_lines), kind.as_str(), body.max_context.map(|n| n as f64), true).await?;

    let card = resolved.card.as_ref();
    let mut examples: Vec<Vec<ExampleLine>> = card.map(|card| parse_examples(&card.mes_example)).unwrap_or_default();
    for (before, content) in &world.examples {
        let parsed = parse_examples(content);
        if *before {
            examples.splice(0..0, parsed);
        } else {
            examples.extend(parsed);
        }
    }
    if document.pointer("/power_user/strip_examples").and_then(Value::as_bool) == Some(true) {
        examples.clear();
    }

    // The author's note, due or not; the persona at its position.
    let chat = resolved.chat.as_ref();
    let user_messages = chat.map(|chat| chat.messages.iter().filter(|message| message.is_user).count()).unwrap_or(0);
    let note = author_note(chat.map(|chat| &chat.chat_metadata), user_messages);
    let persona = document.pointer("/power_user/persona_description").and_then(Value::as_str).unwrap_or_default().to_string();
    let persona_position = document.pointer("/power_user/persona_description_position").and_then(Value::as_i64).unwrap_or(0);
    let persona_depth = document.pointer("/power_user/persona_description_depth").and_then(Value::as_u64).unwrap_or(4) as u32;
    let mut extension_prompts: Vec<ExtensionPrompt> = Vec::new();
    for entry in &world.depth_entries {
        extension_prompts.push(ExtensionPrompt {
            identifier: format!("customDepthWI_{}_{}", entry.depth as u32, role_code(&entry.role)),
            value: entry.entries.join("\n"),
            position: ExtensionPrompt::IN_CHAT,
            depth: Some(entry.depth as u32),
            role: Some(role_code(&entry.role)),
        });
    }
    let interactive_state = chat
        .map(|chat| super::interactive::interactive_state_from_metadata(&chat.chat_metadata))
        .unwrap_or_default();
    if let Some(live_state) =
        tt_application::services::chat_state_service::format_live_state_for_prompt(&interactive_state)
    {
        extension_prompts.push(ExtensionPrompt {
            identifier: "rusttavern_live_state".to_string(),
            value: live_state,
            position: ExtensionPrompt::IN_CHAT,
            depth: Some(0),
            role: Some(0),
        });
    }
    let note_value = match (persona_position, note.as_ref()) {
        (2, Some(note)) => Some(format!("{persona}\n{}", note.value)),
        (3, Some(note)) => Some(format!("{}\n{persona}", note.value)),
        _ => note.as_ref().map(|note| note.value.clone()),
    };
    if let Some(note) = &note {
        extension_prompts.push(ExtensionPrompt {
            identifier: "2_floating_prompt".to_string(),
            value: note_value.unwrap_or_default(),
            position: note.position,
            depth: note.depth,
            role: Some(note.role),
        });
    }
    let persona_in_prompt = !persona.is_empty() && persona_position == 0;
    if !persona.is_empty() && persona_position == 4 {
        extension_prompts.push(ExtensionPrompt {
            identifier: "PERSONA_DESCRIPTION".to_string(),
            value: persona.clone(),
            position: ExtensionPrompt::IN_CHAT,
            depth: Some(persona_depth),
            role: Some(0),
        });
    }

    let assistant_override = assistant_system_prompt_override(chat);
    let main_can_override = settings.find("main").is_some_and(|definition| !definition.forbid_overrides)
        && !settings.is_disabled("main");
    let (char_description, system_prompt_override) = match assistant_override {
        Some(prompt) if main_can_override => (String::new(), Some(prompt)),
        Some(prompt) => (prompt, None),
        None => (
            card.map(|card| card.description.clone()).unwrap_or_default(),
            card.map(|card| card.system_prompt.trim()).filter(|text| !text.is_empty()).map(str::to_string),
        ),
    };
    let inputs = PromptInputs {
        char_description,
        char_personality: card.map(|card| card.personality.clone()).unwrap_or_default(),
        scenario: card.map(|card| card.scenario.clone()).unwrap_or_default(),
        world_info_before: world.before.join("\n"),
        world_info_after: world.after.join("\n"),
        bias: None,
        quiet_prompt,
        cycle_prompt: None,
        system_prompt_override,
        jailbreak_prompt_override: card.map(|card| card.post_history_instructions.trim()).filter(|text| !text.is_empty()).map(str::to_string),
        persona_description: Some(persona),
        persona_in_prompt,
        // Group chats come with the generation step.
        is_group: false,
    };

    let request = AssembleRequest {
        settings: settings.clone(),
        generation_type,
        inputs,
        messages,
        examples,
        extension_prompts,
        max_context: body.max_context,
        max_reply: body.max_reply,
    };
    let connection_key = calibration::connection_key(&document);
    let cal = calibration::from_document(&document, &connection_key);
    let model = document.get("custom_model").and_then(Value::as_str).unwrap_or("claude").to_string();
    let counter = Arc::new(ModelTokenCounter {
        tokenization: Arc::clone(&state.services.tokenization_service),
        model,
        multiplier: cal.multiplier(),
        estimated: Default::default(),
        raw: Default::default(),
    });
    let assembler = PromptAssembler::new(Arc::clone(&recorder) as Arc<dyn MacroExpander>, counter.clone() as Arc<dyn TokenCounter>);
    let prompt = assembler.assemble(&request).await.map_err(|error| ApiError::from(to_application_error(error)))?;
    let raw_prompt_tokens = counter.raw_prompt_tokens(&prompt.messages);
    let max_context = body.max_context.unwrap_or(settings.openai_max_context);
    let breakdown = counter.breakdown(&prompt.messages, max_context, prompt.total_tokens);
    let counting = if counter.estimated.load(std::sync::atomic::Ordering::Relaxed) { "estimate" } else { "tokenizer" };
    let preset_entries = inspect_preset_entries(&settings, kind, &prompt, &resolved.macros, counter.as_ref()).await;
    let world_info_entries = inspect_world_info(&world);
    let macro_effect_list = macro_effects.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let regex_effect_list: Vec<RegexEffectInspect> = regex_effects.into_values().collect();
    let wire_preview = build_wire_payload_preview(document.as_ref(), &settings, kind, &prompt, &resolved.macros);
    let response = AssembleResponse {
        prompt,
        counting,
        preset: preset_name,
        generation_type: kind.as_str().to_string(),
        calibration: cal,
        breakdown,
        preset_entries,
        world_info_entries,
        macro_effects: macro_effect_list,
        regex_effects: regex_effect_list,
        wire_payload_preview: wire_preview,
    };
    Ok(PreparedAssembly {
        response,
        resolved,
        document: document.as_ref().clone(),
        chat_settings: settings,
        calibration: cal,
        raw_prompt_tokens,
    })
}

struct RecordingMacroExpander {
    inner: Arc<SharedMacros>,
    effects: Arc<Mutex<Vec<MacroEffectInspect>>>,
}

impl RecordingMacroExpander {
    fn expand_text(&self, text: &str) -> String {
        let resolved = self.inner.expand(text, None);
        self.record(text, &resolved);
        resolved
    }

    fn record(&self, raw: &str, resolved: &str) {
        let changed = raw != resolved;
        let macro_name = first_macro_name(raw);
        if macro_name.is_none() && !changed {
            return;
        }
        let item = MacroEffectInspect {
            macro_name: macro_name.unwrap_or_else(|| "macro".to_string()),
            raw: truncate_preview(raw, 400),
            resolved: truncate_preview(resolved, 400),
            changed,
        };
        let mut effects = self.effects.lock().unwrap_or_else(PoisonError::into_inner);
        if effects.len() < 200
            && !effects
                .iter()
                .any(|existing| existing.macro_name == item.macro_name && existing.raw == item.raw && existing.resolved == item.resolved)
        {
            effects.push(item);
        }
    }
}

impl MacroExpander for RecordingMacroExpander {
    fn expand(&self, text: &str, _context: &MacroContext<'_>) -> String {
        self.expand_text(text)
    }

    fn expand_sanitized(&self, text: &str, _context: &MacroContext<'_>, sanitize: &dyn Fn(&str) -> String) -> String {
        let resolved = self.inner.expand(text, Some(sanitize));
        self.record(text, &resolved);
        resolved
    }
}

fn first_macro_name(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    for (tag, name) in [("<user>", "user"), ("<bot>", "char"), ("<char>", "char")] {
        if lower.contains(tag) {
            return Some(name.to_string());
        }
    }
    let start = raw.find("{{")?;
    let rest = &raw[start + 2..];
    let end = rest.find("}}")?;
    let inner = rest[..end].trim();
    let inner = inner.trim_start_matches(['!', '?', '~', '#']).trim();
    let name = inner
        .split([':', ' ', '\n', '\t', ','])
        .next()
        .unwrap_or_default()
        .trim();
    Some(if name.is_empty() { "macro".to_string() } else { name.to_string() })
}

fn truncate_preview(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut preview: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    preview.push('…');
    preview
}

fn source_matches_identifier(source: &str, identifier: &str) -> bool {
    if source == identifier {
        return true;
    }
    match identifier {
        "chatHistory" => {
            source.starts_with("chatHistory")
                || matches!(
                    source,
                    "newMainChat" | "continueNudge" | "emptyUserMessageReplacement" | "groupNudge"
                )
        }
        "dialogueExamples" => source.starts_with("dialogueExamples") || source == "newChat",
        _ => false,
    }
}

fn regex_placement_label(placement: RegexPlacement) -> &'static str {
    match placement {
        RegexPlacement::Display => "display",
        RegexPlacement::UserInput => "user_input",
        RegexPlacement::AiOutput => "ai_output",
        RegexPlacement::SlashCommand => "slash_command",
        RegexPlacement::WorldInfo => "world_info",
        RegexPlacement::Reasoning => "reasoning",
    }
}

fn entry_position_name(position: EntryPosition) -> String {
    match position {
        EntryPosition::Before => "before",
        EntryPosition::After => "after",
        EntryPosition::AuthorNoteTop => "author_note_top",
        EntryPosition::AuthorNoteBottom => "author_note_bottom",
        EntryPosition::AtDepth => "at_depth",
        EntryPosition::ExampleMessagesTop => "example_messages_top",
        EntryPosition::ExampleMessagesBottom => "example_messages_bottom",
        EntryPosition::Outlet => "outlet",
    }
    .to_string()
}

async fn inspect_preset_entries(
    settings: &ChatCompletionSettings,
    generation_type: GenerationType,
    prompt: &AssembledPrompt,
    shared_macros: &Arc<SharedMacros>,
    counter: &ModelTokenCounter,
) -> Vec<PresetEntryInspector> {
    let inspect_macros = MacroService::shared(shared_macros.environment());
    let mut entries = Vec::new();
    for order in settings.order() {
        let Some(definition) = settings.find(&order.identifier) else {
            entries.push(PresetEntryInspector {
                identifier: order.identifier.clone(),
                name: order.identifier.clone(),
                role: "system".to_string(),
                enabled: order.enabled,
                activated: false,
                skip_reason: Some("prompt definition missing".to_string()),
                injection_position: 0,
                injection_depth: 0,
                token_count: 0,
                content_preview: String::new(),
            });
            continue;
        };
        let expanded = if definition.content.is_empty() {
            String::new()
        } else {
            inspect_macros.expand(&definition.content, None)
        };
        let trimmed = expanded.trim();
        let matching: Vec<&OutgoingMessage> = prompt
            .messages
            .iter()
            .filter(|message| source_matches_identifier(&message.source, &order.identifier))
            .collect();
        let content_match = !trimmed.is_empty()
            && prompt
                .messages
                .iter()
                .any(|message| message.content.contains(trimmed));
        let allowed = order.enabled && definition.triggers_on(generation_type);
        let activated = allowed && (!matching.is_empty() || content_match);
        let skip_reason = if !order.enabled {
            Some("disabled in prompt order".to_string())
        } else if !definition.triggers_on(generation_type) {
            Some("generation type mismatch".to_string())
        } else if !activated {
            Some(if definition.marker && trimmed.is_empty() {
                "marker placeholder without content".to_string()
            } else if trimmed.is_empty() {
                "empty content".to_string()
            } else {
                "trimmed by context budget".to_string()
            })
        } else {
            None
        };
        let content = matching
            .first()
            .map(|message| message.content.clone())
            .unwrap_or_else(|| expanded.clone());
        let mut token_count = 0usize;
        if !matching.is_empty() {
            for message in &matching {
                token_count += counter.count(message).await;
            }
        } else if !expanded.is_empty() {
            let outgoing = OutgoingMessage {
                role: definition.role.clone(),
                content: expanded.clone(),
                name: None,
                attachments: Vec::new(),
                source: order.identifier.clone(),
            };
            token_count = counter.count(&outgoing).await;
        }
        entries.push(PresetEntryInspector {
            identifier: order.identifier.clone(),
            name: if definition.name.trim().is_empty() {
                definition.identifier.clone()
            } else {
                definition.name.clone()
            },
            role: definition.role.clone(),
            enabled: order.enabled,
            activated,
            skip_reason,
            injection_position: definition.injection_position,
            injection_depth: definition.injection_depth,
            token_count,
            content_preview: truncate_preview(&content, 400),
        });
    }
    entries
}

fn inspect_world_info(activation: &Activation) -> Vec<WorldInfoEntryInspector> {
    activation
        .entry_reports
        .iter()
        .map(|report| WorldInfoEntryInspector {
            uid: report.uid,
            comment: report.comment.clone(),
            keys: report.keys.clone(),
            activated: report.activated,
            skip_reason: report.skip_reason.clone(),
            position: entry_position_name(report.position),
            depth: report.depth,
            token_count: estimate_tokens(&report.content) as usize,
            content_preview: truncate_preview(&report.content, 400),
        })
        .collect()
}

fn build_wire_payload_preview(
    document: &Value,
    settings: &ChatCompletionSettings,
    generation_type: GenerationType,
    prompt: &AssembledPrompt,
    macros: &Arc<SharedMacros>,
) -> Value {
    let mut preview_document = document.clone();
    let Some(object) = preview_document.as_object_mut() else {
        return Value::Null;
    };
    let has_value = |object: &serde_json::Map<String, Value>, key: &str| {
        object
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|value| !value.trim().is_empty())
            || object
                .get("oai_settings")
                .and_then(Value::as_object)
                .and_then(|nested| nested.get(key))
                .and_then(Value::as_str)
                .is_some_and(|value| !value.trim().is_empty())
    };
    if !has_value(object, "custom_model") {
        object.insert("custom_model".to_string(), Value::String("<unconfigured-model>".to_string()));
    }
    if !has_value(object, "custom_url") && !has_value(object, "reverse_proxy") {
        object.insert(
            "custom_url".to_string(),
            Value::String("https://example.invalid/v1".to_string()),
        );
    }
    if !has_value(object, "custom_api_format") {
        object.insert("custom_api_format".to_string(), Value::String("openai_compat".to_string()));
    }
    let operation = Operation::parse(generation_type.as_str()).unwrap_or(Operation::Normal);
    let preview_macros = MacroService::shared(macros.environment());
    let expand = |text: &str| preview_macros.expand(text, None);
    let prepared = match generation_request::prepare(&preview_document, settings, operation, prompt.messages.clone(), &expand) {
        Ok(prepared) => prepared,
        Err(_) => return Value::Null,
    };
    tt_application::services::chat_completion_service::preview_upstream_payload(&prepared.payload)
        .unwrap_or_else(|_| {
            tt_application::services::chat_completion_service::sanitize_preview_payload(Value::Object(prepared.payload))
        })
}

fn prompt_overrides_from(value: Option<&Value>) -> Vec<(String, bool)> {
    let Some(entries) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            let parsed: PromptOverride = serde_json::from_value(entry.clone()).ok()?;
            let identifier = parsed.identifier.trim();
            if identifier.is_empty() {
                return None;
            }
            Some((identifier.to_string(), parsed.enabled))
        })
        .collect()
}

/// Character overrides first, chat overrides second, so chat wins.
fn effective_prompt_overrides(card_extensions: Option<&Value>, chat_metadata: Option<&Value>) -> Vec<(String, bool)> {
    let mut overrides = prompt_overrides_from(
        card_extensions.and_then(|extensions| extensions.pointer("/rusttavern/prompt_overrides")),
    );
    overrides.extend(prompt_overrides_from(
        chat_metadata.and_then(|metadata| metadata.pointer("/extensions/rusttavern/prompt_overrides")),
    ));
    overrides
}

/// The `assistant_system_prompt` of a quick-assistant topic, when set.
fn assistant_system_prompt_override(chat: Option<&tt_application::dto::chat_dto::ChatDto>) -> Option<String> {
    chat
        .and_then(|chat| chat.chat_metadata.pointer("/extensions/rusttavern/assistant_system_prompt"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// Decodes and validates the attachments persisted on a chat message.
fn message_attachments(value: Option<&Value>) -> Result<Vec<ChatAttachment>, ApiError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let attachments: Vec<ChatAttachment> = serde_json::from_value(value.clone())
        .map_err(|error| ApiError::bad_request(format!("Invalid message attachments: {error}")))?;
    validate_attachments(&attachments).map_err(ApiError::from)?;
    Ok(attachments)
}

/// Folds text attachments into the message text in order and returns the
/// images to preserve in the outgoing message.
fn fold_attachments(content: &mut String, attachments: Vec<ChatAttachment>) -> Vec<ChatAttachment> {
    let mut images = Vec::new();
    for attachment in attachments {
        match attachment.kind {
            AttachmentKind::Text => {
                if let Some(formatted) = format_text_attachment(&attachment) {
                    content.push_str(&formatted);
                }
            }
            AttachmentKind::Image => images.push(attachment),
        }
    }
    images
}

fn to_application_error(error: tt_application::services::prompt_assembly::AssemblyError) -> tt_application::errors::ApplicationError {
    tt_application::errors::ApplicationError::InternalError(error.to_string())
}

fn role_code(role: &EntryRole) -> i64 {
    match role {
        EntryRole::User => 1,
        EntryRole::Assistant => 2,
        EntryRole::System => 0,
    }
}

struct Note {
    value: String,
    position: i64,
    depth: Option<u32>,
    role: i64,
}

/// A chat-level author's note: `chat_metadata.extensions.rusttavern.author_note`
/// (`{ prompt, depth?, interval? }`). A non-empty prompt overrides the legacy
/// note and is injected in-chat; `interval` repeats it every N user messages
/// (omitted or `<= 1` means every message).
fn chat_author_note(metadata: &Value, user_messages: usize) -> Option<Note> {
    let custom = metadata.pointer("/extensions/rusttavern/author_note")?;
    let prompt = custom.get("prompt").and_then(Value::as_str).map(str::trim).unwrap_or_default();
    if prompt.is_empty() {
        return None;
    }
    let interval = custom.get("interval").and_then(Value::as_i64);
    let due = match interval {
        Some(interval) if interval > 1 => {
            user_messages > 0 && user_messages.is_multiple_of(interval as usize)
        }
        _ => true,
    };
    let depth = custom
        .get("depth")
        .and_then(Value::as_u64)
        .or_else(|| metadata.get("note_depth").and_then(Value::as_u64))
        .unwrap_or(4) as u32;
    Some(Note {
        value: if due { prompt.to_string() } else { String::new() },
        position: 1,
        depth: Some(depth),
        role: metadata.get("note_role").and_then(Value::as_i64).unwrap_or(0),
    })
}

/// `setFloatingPrompt`: the note is due every `interval` user messages.
fn author_note(metadata: Option<&Value>, user_messages: usize) -> Option<Note> {
    let metadata = metadata?;
    if let Some(note) = chat_author_note(metadata, user_messages) {
        return Some(note);
    }
    let interval = metadata.get("note_interval").and_then(Value::as_i64).unwrap_or(0);
    let last = if interval == 1 { 1 } else { user_messages as i64 };
    if last <= 0 || interval <= 0 {
        return Some(Note { value: String::new(), position: 0, depth: None, role: 0 });
    }
    let due = last % interval == 0;
    let value = if due { metadata.get("note_prompt").and_then(Value::as_str).unwrap_or_default().to_string() } else { String::new() };
    Some(Note {
        value,
        position: metadata.get("note_position").and_then(Value::as_i64).unwrap_or(0),
        depth: metadata.get("note_depth").and_then(Value::as_u64).map(|depth| depth as u32),
        role: metadata.get("note_role").and_then(Value::as_i64).unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;

    use async_trait::async_trait;
    use serde_json::{Value, json};
    use tt_application::services::prompt_assembly::{OutgoingMessage, TokenCounter};
    use tt_application::services::tokenization_service::TokenizationService;
    use tt_application::services::world_info_activation::estimate_tokens;
    use tt_domain::errors::DomainError;
    use tt_domain::models::world_info_entry::EntryRole;
    use tt_ports::repositories::tokenizer_repository::TokenizerRepository;

    use super::{
        Calibration, ChatCompletionSettings, ModelTokenCounter, PromptTokenBreakdown, TokenBucket,
        assistant_system_prompt_override, author_note, calibration, effective_prompt_overrides,
        fold_attachments, role_code, token_bucket,
    };

    /// Counts every message as a fixed number, or cannot load at all.
    struct FakeTokenizer {
        count: Option<usize>,
    }

    #[async_trait]
    impl TokenizerRepository for FakeTokenizer {
        async fn ensure_model_ready(&self, _model: &str) -> Result<(), DomainError> {
            match self.count {
                Some(_) => Ok(()),
                None => Err(DomainError::InternalError("no tokenizer in tests".to_string())),
            }
        }

        fn encode(&self, _model: &str, _text: &str) -> Result<Vec<u32>, DomainError> {
            Ok(Vec::new())
        }

        fn decode(&self, _model: &str, _token_ids: &[u32]) -> Result<String, DomainError> {
            Ok(String::new())
        }

        fn count_messages(&self, _model: &str, _messages: &[Value]) -> Result<usize, DomainError> {
            self.count.ok_or_else(|| DomainError::InternalError("no tokenizer in tests".to_string()))
        }
    }

    fn counter(count: Option<usize>, calibration: Calibration) -> ModelTokenCounter {
        ModelTokenCounter {
            tokenization: Arc::new(TokenizationService::new(Arc::new(FakeTokenizer { count }))),
            model: "claude".to_string(),
            multiplier: calibration.multiplier(),
            estimated: Default::default(),
            raw: Default::default(),
        }
    }

    fn message(content: &str) -> OutgoingMessage {
        OutgoingMessage {
            role: "user".to_string(),
            content: content.to_string(),
            name: None,
            attachments: Vec::new(),
            source: "test".to_string(),
        }
    }

    fn calibrated() -> Calibration {
        Calibration { ratio: 1.5, samples: 2 }
    }

    #[tokio::test]
    async fn model_token_counter_scales_the_tokenizer_count_by_the_calibration_multiplier() {
        let outgoing = message("hello");
        let neutral = counter(Some(100), Calibration::NEUTRAL);
        assert_eq!(neutral.multiplier, 1.0);
        assert_eq!(neutral.count(&outgoing).await, calibration::scale(100, 1.0));

        let adjusted = counter(Some(100), calibrated());
        assert_eq!(adjusted.multiplier, 1.5);
        assert_eq!(adjusted.count(&outgoing).await, calibration::scale(100, 1.5));
        assert_eq!(adjusted.count(&outgoing).await, 150);
        assert!(!adjusted.estimated.load(Ordering::Relaxed), "the tokenizer counted");
    }

    #[tokio::test]
    async fn model_token_counter_scales_the_fallback_estimate_too() {
        let outgoing = message("hello");
        let raw = estimate_tokens("hello") as usize + 4;
        let neutral = counter(None, Calibration::NEUTRAL);
        assert_eq!(neutral.count(&outgoing).await, raw);
        assert!(neutral.estimated.load(Ordering::Relaxed), "the estimate stood in");

        let adjusted = counter(None, calibrated());
        assert_eq!(adjusted.count(&outgoing).await, calibration::scale(raw, 1.5));
        assert!(adjusted.estimated.load(Ordering::Relaxed));
    }

    #[tokio::test]
    async fn model_token_counter_counts_an_empty_message_as_zero_without_scaling() {
        let outgoing = message("");
        let adjusted = counter(Some(100), calibrated());
        assert_eq!(adjusted.count(&outgoing).await, 0);
        assert!(!adjusted.estimated.load(Ordering::Relaxed));
    }

    #[tokio::test]
    async fn raw_prompt_tokens_sums_only_the_unscaled_final_messages() {
        let kept = message("kept");
        let dropped = message("dropped");
        let adjusted = counter(Some(100), calibrated());
        assert_eq!(adjusted.count(&kept).await, 150);
        assert_eq!(adjusted.count(&dropped).await, 150);
        assert_eq!(adjusted.raw_prompt_tokens(&[kept]), 100, "the kept message is unscaled; the dropped one is not summed");
    }

    #[tokio::test]
    async fn prompt_inspector_reports_entries_world_info_macros_regex_and_safe_wire_preview() {
        use axum::body::{Body, to_bytes};
        use axum::http::{Method, Request, StatusCode};
        use tower::ServiceExt;

        let (server, _state, root) = crate::server::api::slash::tests::test_state("prompt-inspector").await;
        let router = crate::server::api::routes().with_state(server);
        let call = |method: Method, uri: &'static str, body: Value| {
            let router = router.clone();
            async move {
                let response = router
                    .oneshot(
                        Request::builder()
                            .method(method)
                            .uri(uri)
                            .header("content-type", "application/json")
                            .body(Body::from(body.to_string()))
                            .expect("request"),
                    )
                    .await
                    .expect("response");
                let status = response.status();
                let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
                (status, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
            }
        };

        let (status, saved) = call(
            Method::PUT,
            "/api/v1/worldinfo/TestBook",
            json!({
                "entries": {
                    "0": {
                        "key": ["dragon"],
                        "comment": "dragon lore",
                        "constant": true,
                        "content": "Dragons are here",
                        "position": 0,
                        "order": 100
                    }
                }
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");

        let secret = "sk-super-secret-1234567890";
        let (status, patched) = call(
            Method::PATCH,
            "/api/v1/settings",
            json!({
                "patch": {
                    "name1": "Bob",
                    "world_info": ["TestBook"],
                    "custom_model": "",
                    "custom_url": "",
                    "custom_api_format": "claude_messages",
                    "secret_id": "sec-1234",
                    "api_key_custom": secret,
                    "custom_include_headers": format!("{{\"Authorization\":\"Bearer {secret}\"}}"),
                    "openai_max_tokens": 128,
                    "prompts": [
                        { "identifier": "main", "name": "Main", "content": "Hello {{user}}" },
                        { "identifier": "chatHistory", "marker": true },
                        { "identifier": "offEntry", "name": "Off", "content": "do not send" }
                    ],
                    "prompt_order": [{
                        "character_id": 100001,
                        "order": [
                            { "identifier": "main", "enabled": true },
                            { "identifier": "offEntry", "enabled": false },
                            { "identifier": "chatHistory", "enabled": true }
                        ]
                    }],
                    "extension_settings": {
                        "regex": [{
                            "scriptName": "DragonFix",
                            "findRegex": "/dragon/gi",
                            "replaceString": "wyvern",
                            "placement": "1,2",
                            "markdownOnly": false,
                            "promptOnly": true,
                            "disabled": false
                        }]
                    }
                }
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{patched}");

        let (status, response) = call(
            Method::POST,
            "/api/v1/prompt/assemble",
            json!({
                "user_name": "Bob",
                "generation_type": "normal",
                "messages": [
                    { "role": "assistant", "content": "dragon appears" },
                    { "role": "user", "content": "hello there" }
                ]
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{response}");

        let preset_entries = response["preset_entries"].as_array().expect("preset_entries");
        let main = preset_entries.iter().find(|entry| entry["identifier"] == "main").expect("main entry");
        assert_eq!(main["activated"], true);
        assert!(main["skip_reason"].is_null());
        assert_eq!(main["name"], "Main");
        assert_eq!(main["role"], "system");
        assert_eq!(main["enabled"], true);
        assert!(main["content_preview"].as_str().unwrap_or_default().contains("Hello Bob"), "{main}");
        assert!(main["token_count"].as_u64().unwrap_or_default() > 0);

        let off = preset_entries.iter().find(|entry| entry["identifier"] == "offEntry").expect("off entry");
        assert_eq!(off["enabled"], false);
        assert_eq!(off["activated"], false);
        assert!(off["skip_reason"].as_str().is_some_and(|reason| reason.contains("disabled")));

        let history = preset_entries.iter().find(|entry| entry["identifier"] == "chatHistory").expect("chatHistory entry");
        assert_eq!(history["activated"], true);

        let world_entries = response["world_info_entries"].as_array().expect("world_info_entries");
        let dragon = world_entries.iter().find(|entry| entry["uid"] == 0).expect("dragon entry");
        assert_eq!(dragon["comment"], "dragon lore");
        assert_eq!(dragon["keys"], json!(["dragon"]));
        assert_eq!(dragon["activated"], true);
        assert!(dragon["skip_reason"].is_null());
        assert_eq!(dragon["position"], "before");
        assert!(dragon["token_count"].as_u64().unwrap_or_default() > 0);
        assert_eq!(dragon["content_preview"], "Dragons are here");

        let macro_effects = response["macro_effects"].as_array().expect("macro_effects");
        assert!(
            macro_effects.iter().any(|effect| {
                effect["macro_name"] == "user"
                    && effect["changed"] == true
                    && effect["raw"].as_str().unwrap_or_default().contains("{{user}}")
                    && effect["resolved"].as_str().unwrap_or_default().contains("Bob")
            }),
            "{macro_effects:?}"
        );

        let regex_effects = response["regex_effects"].as_array().expect("regex_effects");
        let dragon_fix = regex_effects
            .iter()
            .find(|effect| effect["script_name"] == "DragonFix")
            .expect("DragonFix effect");
        assert_eq!(dragon_fix["matched"], true);
        assert_eq!(dragon_fix["placement"], "ai_output");
        assert!(dragon_fix["before_preview"].as_str().unwrap_or_default().contains("dragon"));
        assert!(dragon_fix["after_preview"].as_str().unwrap_or_default().contains("wyvern"));

        let wire = &response["wire_payload_preview"];
        assert!(wire.is_object(), "{wire}");
        assert_eq!(wire["model"], "<unconfigured-model>");
        assert!(wire["messages"].as_array().is_some_and(|messages| messages.len() >= 2), "{wire}");
        let wire_text = wire.to_string();
        assert!(!wire_text.contains(secret), "the preview leaks the API key: {wire_text}");
        assert!(!wire_text.contains("sec-1234"), "the preview leaks secret_id: {wire_text}");
        assert!(!wire_text.contains("sk-"), "the preview leaks a credential-looking value: {wire_text}");

        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn fresh_install_without_preset_keeps_character_description_and_chat_history() {
        use axum::body::{Body, to_bytes};
        use axum::http::{Method, Request, StatusCode};
        use tower::ServiceExt;

        let (server, _state, root) = crate::server::api::slash::tests::test_state("prompt-default-order").await;
        let router = crate::server::api::routes().with_state(server);
        let call = |method: Method, uri: &'static str, body: Value| {
            let router = router.clone();
            async move {
                let response = router
                    .oneshot(
                        Request::builder()
                            .method(method)
                            .uri(uri)
                            .header("content-type", "application/json")
                            .body(Body::from(body.to_string()))
                            .expect("request"),
                    )
                    .await
                    .expect("response");
                let status = response.status();
                let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
                (status, serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null))
            }
        };

        let (status, created) = call(
            Method::POST,
            "/api/v1/characters",
            json!({ "name": "Alice", "description": "A dragon doctor" }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{created}");

        let (status, response) = call(
            Method::POST,
            "/api/v1/prompt/assemble",
            json!({
                "character": "Alice",
                "user_name": "Bob",
                "generation_type": "normal",
                "messages": [
                    { "role": "user", "content": "hello doctor" },
                    { "role": "assistant", "content": "how can I help" }
                ]
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{response}");

        let parts: Vec<&str> = response["parts"]
            .as_array()
            .expect("parts")
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert!(parts.contains(&"charDescription"), "character description slot missing: {response}");
        assert!(parts.contains(&"chatHistory"), "chat history slot missing: {response}");
        let messages = response["messages"].as_array().expect("messages");
        assert!(
            messages.iter().any(|message| {
                message["role"] == json!("system")
                    && message["content"].as_str().is_some_and(|content| content.contains("A dragon doctor"))
            }),
            "character description missing: {response}"
        );
        assert!(
            messages
                .iter()
                .any(|message| message["role"] == json!("user") && message["content"] == json!("hello doctor")),
            "chat history missing: {response}"
        );
        assert!(
            messages
                .iter()
                .any(|message| message["role"] == json!("assistant") && message["content"] == json!("how can I help")),
            "chat history missing: {response}"
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn role_code_maps_entry_roles_to_legacy_codes() {
        assert_eq!(role_code(&EntryRole::System), 0);
        assert_eq!(role_code(&EntryRole::User), 1);
        assert_eq!(role_code(&EntryRole::Assistant), 2);
    }

    #[test]
    fn assistant_system_prompt_override_reads_only_the_non_empty_topic_prompt() {
        let chat: tt_application::dto::chat_dto::ChatDto = serde_json::from_value(json!({
            "character_name": "助手",
            "user_name": "User",
            "file_name": "topic.jsonl",
            "create_date": "2026-01-01",
            "chat_metadata": {
                "extensions": { "rusttavern": { "assistant_system_prompt": "  You are a tutor.  " } }
            },
            "messages": [],
            "message_count": 0,
            "chat_id": 1
        }))
        .expect("chat dto");
        assert_eq!(
            assistant_system_prompt_override(Some(&chat)).as_deref(),
            Some("You are a tutor.")
        );

        let mut blank = chat;
        blank.chat_metadata["extensions"]["rusttavern"]["assistant_system_prompt"] = json!("   ");
        assert!(assistant_system_prompt_override(Some(&blank)).is_none());
        assert!(assistant_system_prompt_override(None).is_none());
    }

    #[test]
    fn attachments_fold_text_into_content_and_keep_images() {
        use tt_application::services::prompt_assembly::{AttachmentKind, ChatAttachment};

        let text = ChatAttachment {
            id: "t".to_string(),
            kind: AttachmentKind::Text,
            name: "notes.md".to_string(),
            mime_type: "text/markdown".to_string(),
            data_url: None,
            text_content: Some("line one".to_string()),
        };
        let image = ChatAttachment {
            id: "i".to_string(),
            kind: AttachmentKind::Image,
            name: "screen.png".to_string(),
            mime_type: "image/png".to_string(),
            data_url: Some("data:image/png;base64,AAAA".to_string()),
            text_content: None,
        };
        let mut content = "hi".to_string();
        let images = fold_attachments(&mut content, vec![text, image]);
        assert_eq!(content, "hi\n\n[附件: notes.md]\n```\nline one\n```");
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].id, "i");
    }

    #[tokio::test]
    async fn model_token_counter_books_image_attachments_in_counts_and_raw_totals() {
        use tt_application::services::prompt_assembly::{AttachmentKind, ChatAttachment};

        let image = ChatAttachment {
            id: "i".to_string(),
            kind: AttachmentKind::Image,
            name: "screen.png".to_string(),
            mime_type: "image/png".to_string(),
            data_url: Some("data:image/png;base64,AAAA".to_string()),
            text_content: None,
        };
        let mut with_text = message("hello");
        with_text.attachments = vec![image.clone()];
        let adjusted = counter(Some(100), calibrated());
        assert_eq!(adjusted.count(&with_text).await, calibration::scale(100, 1.5) + 512);
        assert_eq!(adjusted.raw_prompt_tokens(&[with_text]), 100 + 512);

        let mut image_only = message("");
        image_only.attachments = vec![image];
        let neutral = counter(Some(100), Calibration::NEUTRAL);
        assert_eq!(neutral.count(&image_only).await, 512);
        assert_eq!(neutral.raw_prompt_tokens(&[image_only]), 512);
    }

    #[tokio::test]
    async fn token_breakdown_groups_sources_and_sums_to_the_total() {
        let mut system = message("sys");
        system.role = "system".to_string();
        system.source = "main".to_string();
        let mut character = message("char");
        character.role = "system".to_string();
        character.source = "charDescription".to_string();
        let mut world = message("world");
        world.role = "system".to_string();
        world.source = "worldInfoBefore".to_string();
        let mut history = message("hist");
        history.source = "chatHistory-1".to_string();
        let mut other = message("bias");
        other.role = "assistant".to_string();
        other.source = "bias".to_string();

        let messages = vec![system, character, world, history, other];
        let neutral = counter(Some(100), Calibration::NEUTRAL);
        for message in &messages {
            assert_eq!(neutral.count(message).await, 100);
        }
        let breakdown: PromptTokenBreakdown = neutral.breakdown(&messages, 8000, 500);
        assert_eq!(
            (breakdown.system, breakdown.character, breakdown.world_info, breakdown.history, breakdown.other),
            (100, 100, 100, 100, 100)
        );
        assert_eq!(breakdown.total, 500);
        assert_eq!(breakdown.max_context, 8000);
        assert_eq!(
            breakdown.system + breakdown.character + breakdown.world_info + breakdown.history + breakdown.other,
            breakdown.total
        );
    }

    #[test]
    fn token_buckets_classify_control_and_history_sources() {
        assert!(matches!(token_bucket("charPersonality", "system"), TokenBucket::Character));
        assert!(matches!(token_bucket("customDepthWI_4_0", "system"), TokenBucket::WorldInfo));
        assert!(matches!(token_bucket("worldInfoAfter", "system"), TokenBucket::WorldInfo));
        assert!(matches!(token_bucket("chatHistory-3", "user"), TokenBucket::History));
        assert!(matches!(token_bucket("newMainChat", "system"), TokenBucket::History));
        assert!(matches!(token_bucket("authorsNote", "system"), TokenBucket::System));
        assert!(matches!(token_bucket("dialogueExamples 0-1", "system"), TokenBucket::System));
        assert!(matches!(token_bucket("bias", "assistant"), TokenBucket::Other));
    }

    #[test]
    fn chat_level_author_note_overrides_the_legacy_note() {
        let metadata = json!({
            "note_interval": 4,
            "note_prompt": "legacy note",
            "extensions": {
                "rusttavern": {
                    "author_note": { "prompt": "  chat note  ", "depth": 2, "interval": 2 }
                }
            }
        });
        let due = author_note(Some(&metadata), 2).expect("a note");
        assert_eq!(due.value, "chat note");
        assert_eq!(due.position, 1);
        assert_eq!(due.depth, Some(2));
        assert_eq!(due.role, 0);

        let off = author_note(Some(&metadata), 3).expect("a note");
        assert_eq!(off.value, "", "not due between intervals");

        let always = json!({
            "extensions": { "rusttavern": { "author_note": { "prompt": "always here" } } }
        });
        let note = author_note(Some(&always), 0).expect("a note");
        assert_eq!(note.value, "always here");
        assert_eq!(note.depth, Some(4), "default in-chat depth");

        let blank = json!({
            "note_interval": 1,
            "note_prompt": "legacy note",
            "extensions": { "rusttavern": { "author_note": { "prompt": "  " } } }
        });
        assert_eq!(author_note(Some(&blank), 1).expect("legacy").value, "legacy note");
    }

    #[test]
    fn author_note_is_due_every_interval_and_carries_its_placement() {
        let metadata = json!({
            "note_interval": 2,
            "note_prompt": "remember this",
            "note_position": 1,
            "note_depth": 3,
            "note_role": 2,
        });
        let due = author_note(Some(&metadata), 2).expect("a note");
        assert_eq!(due.value, "remember this");
        assert_eq!(due.position, 1);
        assert_eq!(due.depth, Some(3));
        assert_eq!(due.role, 2);

        let off = author_note(Some(&metadata), 3).expect("a note");
        assert_eq!(off.value, "", "not due on an odd user count");

        let every_message = json!({ "note_interval": 1, "note_prompt": "always" });
        assert_eq!(author_note(Some(&every_message), 5).expect("a note").value, "always");

        let disabled = author_note(Some(&json!({ "note_interval": 0, "note_prompt": "never" })), 4).expect("a note");
        assert_eq!(disabled.value, "");

        assert!(author_note(None, 4).is_none(), "no chat metadata, no note");
    }

    #[test]
    fn prompt_overrides_apply_character_then_chat_without_mutating_the_preset() {
        let preset = json!({
            "prompts": [
                { "identifier": "main", "name": "Main", "content": "Main prompt" },
                { "identifier": "jailbreak", "name": "Jailbreak", "content": "Jailbreak prompt" },
                { "identifier": "extra", "name": "Extra", "content": "Extra prompt" },
            ],
            "prompt_order": [{
                "character_id": 100001,
                "order": [
                    { "identifier": "main", "enabled": true },
                    { "identifier": "jailbreak", "enabled": true },
                ]
            }]
        });
        let saved = preset.clone();
        let card_extensions = json!({
            "rusttavern": {
                "prompt_overrides": [
                    { "identifier": "main", "enabled": false },
                    { "identifier": "jailbreak", "enabled": false },
                    { "identifier": "extra", "enabled": true },
                ]
            }
        });
        let chat_metadata = json!({
            "extensions": {
                "rusttavern": {
                    "prompt_overrides": [
                        { "identifier": "main", "enabled": true },
                        { "identifier": "extra", "enabled": false },
                    ]
                }
            }
        });

        let overrides = effective_prompt_overrides(Some(&card_extensions), Some(&chat_metadata));
        let mut settings = ChatCompletionSettings::from_documents(Some(&preset), &json!({}));
        settings.apply_prompt_overrides(&overrides);

        assert!(!settings.is_disabled("main"), "chat override re-enables main");
        assert!(settings.is_disabled("jailbreak"), "character override disables jailbreak");
        assert!(settings.is_disabled("extra"), "chat override disables the appended extra prompt");
        assert_eq!(preset, saved, "the saved preset is untouched");
    }
}
