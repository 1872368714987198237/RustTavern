//! 5-tab prompt & payload inspector: preset entries, world info, macro effects,
//! regex effects, prompt overrides and the sanitized wire payload preview.

use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use super::budget::{OutgoingMessage, TokenCounter};
use super::build::AssembledPrompt;
use super::settings::{ChatCompletionSettings, GenerationType};
use crate::services::generation::machine::Operation;
use crate::services::generation::request as generation_request;
use crate::services::macro_service::{MacroService, SharedMacros};
use crate::services::regex_service::{MacroContext, MacroExpander};
use crate::services::world_info_activation::{Activation, estimate_tokens};
use tt_domain::models::regex_script::RegexPlacement;
use tt_domain::models::world_info_entry::EntryPosition;

/// A per-character or per-chat toggle for a preset prompt entry stored in
/// `extensions.rusttavern.prompt_overrides` (character card) or
/// `chat_metadata.extensions.rusttavern.prompt_overrides` (chat).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
pub struct PromptOverride {
    pub identifier: String,
    pub enabled: bool,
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

pub struct RecordingMacroExpander {
    pub inner: Arc<SharedMacros>,
    pub effects: Arc<Mutex<Vec<MacroEffectInspect>>>,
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

pub fn truncate_preview(text: &str, max_chars: usize) -> String {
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

pub fn regex_placement_label(placement: RegexPlacement) -> &'static str {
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

pub async fn inspect_preset_entries(
    settings: &ChatCompletionSettings,
    generation_type: GenerationType,
    prompt: &AssembledPrompt,
    shared_macros: &Arc<SharedMacros>,
    counter: &dyn TokenCounter,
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

pub fn inspect_world_info(activation: &Activation) -> Vec<WorldInfoEntryInspector> {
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

pub fn build_wire_payload_preview(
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
    crate::services::chat_completion_service::preview_upstream_payload(&prepared.payload).unwrap_or_else(|_| {
        crate::services::chat_completion_service::sanitize_preview_payload(Value::Object(prepared.payload))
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
pub fn effective_prompt_overrides(card_extensions: Option<&Value>, chat_metadata: Option<&Value>) -> Vec<(String, bool)> {
    let mut overrides = prompt_overrides_from(
        card_extensions.and_then(|extensions| extensions.pointer("/rusttavern/prompt_overrides")),
    );
    overrides.extend(prompt_overrides_from(
        chat_metadata.and_then(|metadata| metadata.pointer("/extensions/rusttavern/prompt_overrides")),
    ));
    overrides
}
