//! `POST /api/v1/prompt/assemble` — the chat-completion prompt for a chat,
//! assembled the way the legacy frontend did it, shown message by message.
//!
//! Also the function the generation path calls: [`assemble_for`].

use std::sync::Arc;

use async_trait::async_trait;
use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tt_application::dto::tokenization_dto::OpenAiTokenCountRequestDto;
use tt_application::services::prompt_assembly::{
    AssembleRequest, AssembledPrompt, ChatCompletionSettings, ExampleLine, ExtensionPrompt, GenerationType, OutgoingMessage, PromptAssembler,
    PromptInputs, SourceMessage, SourceRole, TokenCounter, parse_examples,
};
use tt_application::services::regex_service::{MacroExpander, RegexRequest};
use tt_application::services::world_info_activation::estimate_tokens;
use tt_domain::models::preset::PresetType;
use tt_domain::models::world_info_entry::EntryRole;
use tt_domain::models::regex_script::{RegexPlacement, RegexTarget};

use super::regex::{ChatScope, body_error, resolve};
use super::worldinfo_activation::activation;
use crate::app::AppState;
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

#[derive(Debug, Deserialize)]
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

fn normal_type() -> String {
    "normal".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BodyMessage {
    #[serde(default = "assistant_role")]
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub name: Option<String>,
}

fn assistant_role() -> String {
    "assistant".to_string()
}

#[derive(Debug, Serialize)]
pub struct AssembleResponse {
    #[serde(flatten)]
    pub prompt: AssembledPrompt,
    /// `tokenizer` when the model's tokenizer counted, `estimate` when it
    /// could not be loaded and the character-based estimate stood in.
    pub counting: &'static str,
    pub preset: String,
    pub generation_type: String,
}

/// Counts with the app's tokenizer; the estimate when it is not available.
struct ModelTokenCounter {
    tokenization: Arc<tt_application::services::tokenization_service::TokenizationService>,
    model: String,
    estimated: std::sync::atomic::AtomicBool,
}

#[async_trait]
impl TokenCounter for ModelTokenCounter {
    async fn count(&self, message: &OutgoingMessage) -> usize {
        if message.content.is_empty() {
            return 0;
        }
        let mut value = json!({ "role": message.role, "content": message.content });
        if let Some(name) = &message.name {
            value["name"] = json!(name);
        }
        match self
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
        }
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

/// The assembly for one request.
pub(crate) async fn assemble_for(state: &AppState, body: &AssembleBody) -> Result<AssembleResponse, ApiError> {
    let resolved = resolve(state, &body.scope).await?;
    let document = state
        .services
        .settings_service
        .sillytavern_document()
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to read settings"))?;
    let generation_type = GenerationType::parse(&body.generation_type);

    // The preset: named, or the one the settings select.
    let preset_name = body
        .preset
        .clone()
        .or_else(|| document.get("preset_settings_openai").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_default();
    let preset = if preset_name.is_empty() {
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
    let settings = ChatCompletionSettings::from_documents(preset.as_ref().map(|preset| &preset.data), &document);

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
                messages.push(SourceMessage {
                    role,
                    content: message.mes.clone(),
                    name: Some(message.name.clone()),
                    ..Default::default()
                });
                lines.push(format!("{}: {}", message.name, message.mes));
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
    let mut regexed = Vec::with_capacity(messages.len());
    let count = messages.len();
    for (index, message) in messages.iter().enumerate() {
        let placement = if message.role == SourceRole::User { RegexPlacement::UserInput } else { RegexPlacement::AiOutput };
        let depth = if is_continue { count - index - 2 } else { count - index - 1 };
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
            macros: Some(Arc::clone(&resolved.macros) as Arc<dyn MacroExpander>),
        };
        let outcome = state
            .services
            .regex_service
            .apply(Arc::clone(&scripts), request)
            .await
            .map_err(ApiError::from)?;
        regexed.push(SourceMessage {
            content: outcome.text,
            ..message.clone()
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

    let inputs = PromptInputs {
        char_description: card.map(|card| card.description.clone()).unwrap_or_default(),
        char_personality: card.map(|card| card.personality.clone()).unwrap_or_default(),
        scenario: card.map(|card| card.scenario.clone()).unwrap_or_default(),
        world_info_before: world.before.join("\n"),
        world_info_after: world.after.join("\n"),
        bias: None,
        quiet_prompt: None,
        cycle_prompt: None,
        system_prompt_override: card.map(|card| card.system_prompt.trim()).filter(|text| !text.is_empty()).map(str::to_string),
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
    let model = document.get("custom_model").and_then(Value::as_str).unwrap_or("claude").to_string();
    let counter = Arc::new(ModelTokenCounter {
        tokenization: Arc::clone(&state.services.tokenization_service),
        model,
        estimated: Default::default(),
    });
    let assembler = PromptAssembler::new(Arc::clone(&resolved.macros) as Arc<dyn MacroExpander>, counter.clone() as Arc<dyn TokenCounter>);
    let prompt = assembler.assemble(&request).await.map_err(|error| ApiError::from(to_application_error(error)))?;
    let counting = if counter.estimated.load(std::sync::atomic::Ordering::Relaxed) { "estimate" } else { "tokenizer" };
    Ok(AssembleResponse {
        prompt,
        counting,
        preset: preset_name,
        generation_type: kind.as_str().to_string(),
    })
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

/// `setFloatingPrompt`: the note is due every `interval` user messages.
fn author_note(metadata: Option<&Value>, user_messages: usize) -> Option<Note> {
    let metadata = metadata?;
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
