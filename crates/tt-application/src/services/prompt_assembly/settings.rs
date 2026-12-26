//! The chat-completion settings the assembler reads: the prompt list and
//! its order, and the handful of `oai_settings` fields that shape the prompt.
//!
//! The values come from SillyTavern's settings document (top level, or under
//! `oai_settings`) and from the selected chat-completion preset, which carries
//! `prompts` and `prompt_order`. Defaults are SillyTavern's.

use serde::{Deserialize, Serialize};
use serde_json::Value;


/// The id the prompt order is kept under for every character alike
/// (the manager's `dummyId`; its strategy is `global`).
pub const DUMMY_CHARACTER_ID: i64 = 100_001;
/// What an injection order is when the prompt does not say.
pub const DEFAULT_ORDER: u32 = 100;
/// SillyTavern's default prompt order, used when neither the preset nor the
/// settings document carries one (fresh installs, Cherry Studio imports).
const DEFAULT_PROMPT_ORDER: [&str; 10] = [
    "main",
    "worldInfoBefore",
    "personaDescription",
    "charDescription",
    "charPersonality",
    "scenario",
    "worldInfoAfter",
    "dialogueExamples",
    "chatHistory",
    "jailbreak",
];

/// The kinds of generation, as the legacy `GENERATION_TYPE_TRIGGERS` name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GenerationType {
    #[default]
    Normal,
    Continue,
    Impersonate,
    Swipe,
    Regenerate,
    Quiet,
}

impl GenerationType {
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "continue" => Self::Continue,
            "impersonate" => Self::Impersonate,
            "swipe" => Self::Swipe,
            "regenerate" => Self::Regenerate,
            "quiet" => Self::Quiet,
            _ => Self::Normal,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Continue => "continue",
            Self::Impersonate => "impersonate",
            Self::Swipe => "swipe",
            Self::Regenerate => "regenerate",
            Self::Quiet => "quiet",
        }
    }
}

/// How message authors reach the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NamesBehavior {
    /// Nowhere.
    None,
    /// `Name: text` for group members and narrator messages.
    #[default]
    Default,
    /// `Name: text` for every message but a narrator's.
    Content,
    /// The message's `name` field.
    Completion,
}

impl NamesBehavior {
    fn from_code(code: i64) -> Self {
        match code {
            -1 => Self::None,
            1 => Self::Completion,
            2 => Self::Content,
            _ => Self::Default,
        }
    }
}

/// One line of the preset's `prompts` list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PromptDefinition {
    pub identifier: String,
    #[serde(default)]
    pub name: String,
    /// `false` for prompts the user added themselves.
    #[serde(default = "yes")]
    pub system_prompt: bool,
    #[serde(default = "system_role")]
    pub role: String,
    #[serde(default)]
    pub content: String,
    /// Stands for a place something else fills in.
    #[serde(default)]
    pub marker: bool,
    /// 0 in the order, 1 at a depth in the chat, 2 attached to a message.
    #[serde(default)]
    pub injection_position: i64,
    #[serde(default)]
    pub injection_depth: u32,
    #[serde(default = "default_order")]
    pub injection_order: u32,
    /// Generation types this prompt is for; empty for all of them.
    #[serde(default)]
    pub injection_trigger: Vec<String>,
    #[serde(default)]
    pub forbid_overrides: bool,
    #[serde(default)]
    pub attach_role: Option<String>,
    #[serde(default)]
    pub attach_side: Option<String>,
    #[serde(default)]
    pub attach_index: Option<u32>,
}

fn yes() -> bool {
    true
}

fn system_role() -> String {
    "system".to_string()
}

fn default_order() -> u32 {
    DEFAULT_ORDER
}

fn default_prompt_order() -> Vec<PromptOrderList> {
    vec![PromptOrderList {
        character_id: DUMMY_CHARACTER_ID,
        order: DEFAULT_PROMPT_ORDER
            .iter()
            .map(|identifier| PromptOrderEntry {
                identifier: (*identifier).to_string(),
                enabled: true,
            })
            .collect(),
    }]
}

fn default_prompt_definition(identifier: &str) -> PromptDefinition {
    let (name, marker) = match identifier {
        "main" => ("Main Prompt", false),
        "worldInfoBefore" => ("World Info (before)", true),
        "personaDescription" => ("Persona Description", true),
        "charDescription" => ("Char Description", true),
        "charPersonality" => ("Char Personality", true),
        "scenario" => ("Scenario", true),
        "worldInfoAfter" => ("World Info (after)", true),
        "dialogueExamples" => ("Chat Examples", true),
        "chatHistory" => ("Chat History", true),
        "jailbreak" => ("Post-History Instructions", false),
        _ => (identifier, false),
    };
    PromptDefinition {
        identifier: identifier.to_string(),
        name: name.to_string(),
        system_prompt: true,
        role: system_role(),
        marker,
        ..Default::default()
    }
}

impl PromptDefinition {
    pub fn is_relative(&self) -> bool {
        !matches!(self.injection_position, 1 | 2)
    }

    pub fn is_absolute(&self) -> bool {
        self.injection_position == 1
    }

    pub fn is_attached(&self) -> bool {
        self.injection_position == 2
    }

    /// Whether an entry of the order is used for this generation type.
    pub fn triggers_on(&self, generation_type: GenerationType) -> bool {
        self.injection_trigger.is_empty() || self.injection_trigger.iter().any(|trigger| trigger == generation_type.as_str())
    }
}

/// One line of a `prompt_order` list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptOrderEntry {
    pub identifier: String,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// The order for one character; the dummy id's list serves everyone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptOrderList {
    #[serde(default)]
    pub character_id: i64,
    #[serde(default)]
    pub order: Vec<PromptOrderEntry>,
}

/// Everything the assembler reads out of the settings and the preset.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChatCompletionSettings {
    pub prompts: Vec<PromptDefinition>,
    pub prompt_order: Vec<PromptOrderList>,
    pub openai_max_context: usize,
    pub openai_max_tokens: usize,
    pub names_behavior: NamesBehavior,
    pub squash_system_messages: bool,
    pub pin_examples: bool,
    pub continue_prefill: bool,
    pub assistant_prefill: String,
    pub send_if_empty: String,
    pub impersonation_prompt: String,
    pub new_chat_prompt: String,
    pub new_group_chat_prompt: String,
    pub new_example_chat_prompt: String,
    pub continue_nudge_prompt: String,
    pub wi_format: String,
    pub scenario_format: String,
    pub personality_format: String,
    pub group_nudge_prompt: String,
    pub chat_completion_source: String,
    pub custom_api_format: String,
}

fn text(value: Option<&Value>, key: &str, fallback: &str) -> String {
    lookup(value, key)
        .and_then(Value::as_str)
        .unwrap_or(fallback)
        .to_string()
}

fn number(value: Option<&Value>, key: &str, fallback: i64) -> i64 {
    lookup(value, key)
        .and_then(|found| found.as_i64().or_else(|| found.as_str().and_then(|text| text.trim().parse().ok())))
        .unwrap_or(fallback)
}

fn flag(value: Option<&Value>, key: &str, fallback: bool) -> bool {
    lookup(value, key)
        .and_then(|found| found.as_bool().or_else(|| found.as_i64().map(|number| number != 0)))
        .unwrap_or(fallback)
}

/// A settings key, at the top level or under `oai_settings`.
fn lookup<'a>(value: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    let value = value?;
    value.get(key).or_else(|| value.get("oai_settings").and_then(|nested| nested.get(key)))
}

impl Default for ChatCompletionSettings {
    fn default() -> Self {
        Self::from_documents(None, &Value::Object(Default::default()))
    }
}

impl ChatCompletionSettings {
    /// Reads the preset (`prompts`, `prompt_order`) and the settings document
    /// (everything else). A preset that lacks the lists leaves the document's.
    pub fn from_documents(preset: Option<&Value>, settings: &Value) -> Self {
        let lists = |key: &str| -> Option<Vec<Value>> {
            preset.and_then(|preset| preset.get(key)).or_else(|| settings.get(key)).and_then(Value::as_array).cloned()
        };
        let parse = |values: Option<Vec<Value>>| -> Option<Vec<PromptDefinition>> {
            values.map(|list| list.into_iter().filter_map(|value| serde_json::from_value(value).ok()).collect())
        };
        let mut prompts = parse(lists("prompts")).unwrap_or_default();
        let mut prompt_order: Vec<PromptOrderList> = lists("prompt_order")
            .map(|list| list.into_iter().filter_map(|value| serde_json::from_value(value).ok()).collect())
            .unwrap_or_default();
        if prompt_order.iter().all(|list| list.order.is_empty()) {
            prompt_order = default_prompt_order();
            for identifier in DEFAULT_PROMPT_ORDER {
                if !prompts.iter().any(|prompt| prompt.identifier == identifier) {
                    prompts.push(default_prompt_definition(identifier));
                }
            }
        }
        let document = Some(settings);
        Self {
            prompts,
            prompt_order,
            openai_max_context: number(document, "openai_max_context", 4095).max(0) as usize,
            openai_max_tokens: number(document, "openai_max_tokens", 300).max(0) as usize,
            names_behavior: NamesBehavior::from_code(number(document, "names_behavior", 0)),
            squash_system_messages: flag(document, "squash_system_messages", false),
            pin_examples: settings
                .pointer("/power_user/pin_examples")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            continue_prefill: flag(document, "continue_prefill", false),
            assistant_prefill: text(document, "assistant_prefill", ""),
            send_if_empty: text(document, "send_if_empty", ""),
            impersonation_prompt: text(
                document,
                "impersonation_prompt",
                "[Write your next reply from the point of view of {{user}}, using the chat history so far as a guideline for the writing style of {{user}}. Don't write as {{char}} or system. Don't describe actions of {{char}}.]",
            ),
            new_chat_prompt: text(document, "new_chat_prompt", "[Start a new Chat]"),
            new_group_chat_prompt: text(document, "new_group_chat_prompt", "[Start a new group chat. Group members: {{group}}]"),
            new_example_chat_prompt: text(document, "new_example_chat_prompt", "[Example Chat]"),
            continue_nudge_prompt: text(document, "continue_nudge_prompt", "[Continue your last message without repeating its original content.]"),
            wi_format: text(document, "wi_format", "{0}"),
            scenario_format: text(document, "scenario_format", "{{scenario}}"),
            personality_format: text(document, "personality_format", "{{personality}}"),
            group_nudge_prompt: text(document, "group_nudge_prompt", "[Write the next reply only as {{char}}.]"),
            chat_completion_source: text(document, "chat_completion_source", ""),
            custom_api_format: text(document, "custom_api_format", "openai_compat"),
        }
    }

    /// The order every character is assembled by.
    pub fn order(&self) -> &[PromptOrderEntry] {
        self.prompt_order
            .iter()
            .find(|list| list.character_id == DUMMY_CHARACTER_ID)
            .or_else(|| self.prompt_order.first())
            .map(|list| list.order.as_slice())
            .unwrap_or(&[])
    }

    pub fn find(&self, identifier: &str) -> Option<&PromptDefinition> {
        self.prompts.iter().find(|prompt| prompt.identifier == identifier)
    }

    /// Applies per-character or per-chat prompt toggles over the preset's
    /// effective order. Later entries win; an enabled prompt that exists in
    /// `prompts` but is missing from the order is appended to it.
    pub fn apply_prompt_overrides(&mut self, overrides: &[(String, bool)]) {
        if overrides.is_empty() {
            return;
        }
        let list_index = self
            .prompt_order
            .iter()
            .position(|list| list.character_id == DUMMY_CHARACTER_ID)
            .or_else(|| (!self.prompt_order.is_empty()).then_some(0));
        let list = if let Some(index) = list_index {
            &mut self.prompt_order[index]
        } else {
            self.prompt_order.push(PromptOrderList {
                character_id: DUMMY_CHARACTER_ID,
                order: Vec::new(),
            });
            let Some(list) = self.prompt_order.last_mut() else {
                return;
            };
            list
        };
        for (identifier, enabled) in overrides {
            if let Some(entry) = list.order.iter_mut().find(|entry| entry.identifier == *identifier) {
                entry.enabled = *enabled;
            } else if *enabled && self.prompts.iter().any(|prompt| prompt.identifier == *identifier) {
                list.order.push(PromptOrderEntry {
                    identifier: identifier.clone(),
                    enabled: true,
                });
            }
        }
    }

    /// Whether the order has the prompt switched off.
    pub fn is_disabled(&self, identifier: &str) -> bool {
        self.order()
            .iter()
            .find(|entry| entry.identifier == identifier)
            .is_some_and(|entry| !entry.enabled)
    }

    /// Whether the assistant prefill text is used for this API: Claude's
    /// APIs take an assistant message at the end as the start of the reply.
    pub fn supports_assistant_prefill(&self) -> bool {
        self.chat_completion_source == "claude"
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn settings_come_from_the_document_with_sillytaverns_defaults() {
        let settings = ChatCompletionSettings::from_documents(
            None,
            &json!({ "openai_max_context": 8000, "names_behavior": 2, "oai_settings": { "wi_format": "[{{0}}]" } }),
        );
        assert_eq!(settings.openai_max_context, 8000);
        assert_eq!(settings.names_behavior, NamesBehavior::Content);
        assert_eq!(settings.wi_format, "[{{0}}]", "a key under oai_settings counts too");
        assert_eq!(settings.new_chat_prompt, "[Start a new Chat]");
        let order: Vec<&str> = settings.order().iter().map(|entry| entry.identifier.as_str()).collect();
        assert_eq!(
            order,
            [
                "main",
                "worldInfoBefore",
                "personaDescription",
                "charDescription",
                "charPersonality",
                "scenario",
                "worldInfoAfter",
                "dialogueExamples",
                "chatHistory",
                "jailbreak",
            ],
            "a fresh install falls back to SillyTavern's default prompt order"
        );
        assert!(settings.order().iter().all(|entry| entry.enabled));
        assert_eq!(settings.prompt_order[0].character_id, DUMMY_CHARACTER_ID);
        assert!(settings.find("charDescription").is_some_and(|prompt| prompt.marker));
        assert!(settings.find("chatHistory").is_some_and(|prompt| prompt.marker));
    }

    #[test]
    fn the_preset_carries_the_lists_and_the_dummy_order_wins() {
        let preset = json!({
            "prompts": [{ "identifier": "main", "name": "Main", "content": "x" }],
            "prompt_order": [
                { "character_id": 7, "order": [{ "identifier": "main", "enabled": false }] },
                { "character_id": 100001, "order": [{ "identifier": "main", "enabled": true }, { "identifier": "gone" }] },
            ],
        });
        let settings = ChatCompletionSettings::from_documents(Some(&preset), &json!({}));
        assert_eq!(settings.prompts.len(), 1);
        assert_eq!(settings.order().len(), 2);
        assert!(!settings.is_disabled("main"));
        assert!(!settings.is_disabled("unknown"), "a prompt not in the order counts as on");
        assert!(settings.find("main").unwrap().triggers_on(GenerationType::Normal));
    }

    #[test]
    fn an_empty_order_keeps_existing_prompts_and_fills_in_the_defaults() {
        let settings = ChatCompletionSettings::from_documents(
            None,
            &json!({ "prompts": [{ "identifier": "main", "content": "Custom" }] }),
        );
        assert_eq!(settings.find("main").unwrap().content, "Custom");
        assert_eq!(settings.order().len(), DEFAULT_PROMPT_ORDER.len());
        assert!(settings.find("chatHistory").is_some_and(|prompt| prompt.marker));
    }

    #[test]
    fn a_disabled_main_is_off_but_kept_and_triggers_filter_types() {
        let prompt = PromptDefinition {
            identifier: "x".to_string(),
            injection_trigger: vec!["swipe".to_string()],
            ..serde_json::from_value(json!({ "identifier": "x" })).unwrap()
        };
        assert!(prompt.triggers_on(GenerationType::Swipe));
        assert!(!prompt.triggers_on(GenerationType::Normal));
        assert!(prompt.is_relative() && prompt.injection_order == DEFAULT_ORDER && prompt.role == "system");
        assert_eq!(GenerationType::parse("Continue"), GenerationType::Continue);
    }

    #[test]
    fn prompt_overrides_toggle_entries_and_append_enabled_prompts_missing_from_the_order() {
        let preset = json!({
            "prompts": [
                { "identifier": "main", "content": "Main" },
                { "identifier": "jailbreak", "content": "Jailbreak" },
                { "identifier": "custom", "content": "Custom" },
            ],
            "prompt_order": [{
                "character_id": 100001,
                "order": [
                    { "identifier": "main", "enabled": true },
                    { "identifier": "jailbreak", "enabled": true },
                ]
            }]
        });
        let before = preset.clone();
        let mut settings = ChatCompletionSettings::from_documents(Some(&preset), &json!({}));
        settings.apply_prompt_overrides(&[
            ("main".to_string(), false),
            ("custom".to_string(), true),
            ("unknown".to_string(), true),
        ]);
        assert!(settings.is_disabled("main"));
        assert!(!settings.is_disabled("jailbreak"));
        assert!(
            settings
                .order()
                .iter()
                .find(|entry| entry.identifier == "custom")
                .is_some_and(|entry| entry.enabled),
            "an enabled prompt missing from the order is appended"
        );
        assert!(
            !settings.order().iter().any(|entry| entry.identifier == "unknown"),
            "unknown identifiers are ignored"
        );

        // Later overrides win, matching chat over character precedence.
        settings.apply_prompt_overrides(&[
            ("main".to_string(), true),
            ("custom".to_string(), false),
        ]);
        assert!(!settings.is_disabled("main"));
        assert!(settings.is_disabled("custom"));
        assert_eq!(preset, before, "overrides never mutate the saved preset");
    }
}
