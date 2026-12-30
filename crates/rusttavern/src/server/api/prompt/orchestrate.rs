//! Prompt-assembly orchestration: resolves the request scope, applies regex
//! rules and world info, and runs the prompt assembler with token calibration.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;
use tt_application::services::generation::calibration;
use tt_application::services::prompt_assembly::inspect::{
    MacroEffectInspect, PresetEntryInspector, RecordingMacroExpander, RegexEffectInspect, WorldInfoEntryInspector,
    build_wire_payload_preview, effective_prompt_overrides, inspect_preset_entries, inspect_world_info, regex_placement_label,
    truncate_preview,
};
use tt_application::services::prompt_assembly::{
    AssembleRequest, ChatCompletionSettings, ExampleLine, ExtensionPrompt, GenerationType, PromptAssembler, PromptInputs,
    SourceMessage, SourceRole,
};
use tt_application::services::regex_service::{MacroExpander, RegexRequest, RunState};
use tt_domain::models::preset::PresetType;
use tt_domain::models::regex_script::{RegexPlacement, RegexTarget};

use super::super::regex::resolve;
use super::super::worldinfo_activation::activation;
use super::counter::ModelTokenCounter;
use super::notes::{assistant_system_prompt_override, author_note, fold_attachments, message_attachments, role_code, to_application_error};
use super::{AssembleBody, AssembleResponse, PreparedAssembly};
use crate::app::AppState;
use crate::server::api::ApiError;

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
        .map(|chat| super::super::interactive::interactive_state_from_metadata(&chat.chat_metadata))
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
