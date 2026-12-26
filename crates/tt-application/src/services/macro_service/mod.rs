//! Macros for the rest of the application: read the legacy data shapes into
//! a macro environment, expand with it, and hand it to the regex engine as
//! its macro expander.
//!
//! The engine itself is `tt_domain::macros`; everything here is reading —
//! the settings document, a character card, a chat — and the shared,
//! lockable environment one operation expands with.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use serde_json::Value;
use tt_domain::macros::{
    CharacterFacts, ChatFacts, ChatMessageFacts, MacroEnv, MacroNames, PersonaFacts, SystemFacts,
    Variables, expand_with,
};

use crate::dto::character_dto::CharacterDto;
use crate::dto::chat_dto::ChatDto;
use crate::services::regex_service::{MacroContext, MacroExpander};

/// What in the settings document a macro may see.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsFacts {
    /// `name1`: the user's persona name.
    pub user_name: String,
    /// The user's persona description.
    pub persona_description: String,
    /// `oai_settings.custom_model`.
    pub model: String,
    /// `oai_settings.openai_max_context`.
    pub max_context: Option<u32>,
    /// `oai_settings.openai_max_tokens`.
    pub max_response: Option<u32>,
    /// `extension_settings.variables.global`.
    pub global_variables: BTreeMap<String, Value>,
}

impl SettingsFacts {
    pub fn from_document(document: &Value) -> Self {
        let text = |pointer: &str| {
            document
                .pointer(pointer)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let number = |pointer: &str| {
            document
                .pointer(pointer)
                .and_then(|value| match value {
                    Value::Number(number) => number.as_u64(),
                    Value::String(text) => text.trim().parse().ok(),
                    _ => None,
                })
                .and_then(|number| u32::try_from(number).ok())
        };
        Self {
            user_name: text("/name1"),
            // The description moved from the top level into `power_user` over the years.
            persona_description: {
                let current = text("/power_user/persona_description");
                if current.is_empty() {
                    text("/persona_description")
                } else {
                    current
                }
            },
            model: text("/oai_settings/custom_model"),
            max_context: number("/oai_settings/openai_max_context"),
            max_response: number("/oai_settings/openai_max_tokens"),
            global_variables: object(document.pointer("/extension_settings/variables/global")),
        }
    }
}

/// The parts of the system facts only the caller knows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SystemExtras {
    /// What sits in the send box; `{{input}}`.
    pub input: String,
    /// What `{{original}}` stands in for, if anything.
    pub original: Option<String>,
}

/// Reads a character card, a chat and the settings into a macro environment.
#[derive(Debug, Clone, Copy, Default)]
pub struct MacroService;

impl MacroService {
    /// Now, in the device's zone — what the time macros read.
    pub fn now() -> DateTime<Local> {
        Local::now()
    }

    /// The environment of one operation. `chat` supplies the local
    /// variables; `character` the card; `settings` the names and limits.
    pub fn environment(
        settings: &SettingsFacts,
        character: Option<&CharacterDto>,
        chat: Option<&ChatDto>,
        now: DateTime<Local>,
        extra: SystemExtras,
    ) -> MacroEnv {
        let chat_facts = chat.map(ChatFacts::from).unwrap_or_default();
        MacroEnv {
            names: MacroNames {
                user: settings.user_name.clone(),
                character: character.map(|card| card.name.clone()).unwrap_or_default(),
                group: None,
                group_not_muted: None,
                not_character: None,
            },
            character: character.map(CharacterFacts::from).unwrap_or_default(),
            persona: PersonaFacts {
                description: settings.persona_description.clone(),
            },
            system: SystemFacts {
                model: settings.model.clone(),
                max_context: settings.max_context,
                max_prompt: None,
                max_response: settings.max_response,
                input: extra.input,
                is_mobile: false,
                last_generation_type: String::new(),
                original: extra.original,
            },
            chat: chat_facts,
            now: Some(now),
            variables: Variables {
                local: object(chat.and_then(|chat| chat.chat_metadata.get("variables"))),
                global: settings.global_variables.clone(),
            },
        }
    }

    /// Wraps an environment for sharing: every expansion of one operation
    /// sees the variables the previous ones set.
    pub fn shared(environment: MacroEnv) -> Arc<SharedMacros> {
        Arc::new(SharedMacros {
            env: Mutex::new(environment),
        })
    }
}

/// An environment behind a lock, handed to the regex engine as its
/// `MacroExpander`.
pub struct SharedMacros {
    env: Mutex<MacroEnv>,
}

impl SharedMacros {
    /// Expands `text`; every macro value goes through `sanitize` when given.
    pub fn expand(&self, text: &str, sanitize: Option<&dyn Fn(&str) -> String>) -> String {
        let mut env = self.env.lock().unwrap_or_else(PoisonError::into_inner);
        expand_with(text, &mut env, sanitize)
    }

    /// The environment as it stands, with whatever the macros changed.
    pub fn environment(&self) -> MacroEnv {
        self.env.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Reaches into the variable store the macros read and write — for the
    /// slash commands that set or get a variable, so they share it with
    /// `{{setvar}}` and `{{getvar}}` of the same request.
    pub fn with_variables<R>(&self, action: impl FnOnce(&mut Variables) -> R) -> R {
        let mut env = self.env.lock().unwrap_or_else(PoisonError::into_inner);
        action(&mut env.variables)
    }
}

// The regex engine passes the names it knows; the environment already has
// richer ones, so those are ignored on purpose.
impl MacroExpander for SharedMacros {
    fn expand(&self, text: &str, _context: &MacroContext<'_>) -> String {
        self.expand(text, None)
    }

    fn expand_sanitized(
        &self,
        text: &str,
        _context: &MacroContext<'_>,
        sanitize: &dyn Fn(&str) -> String,
    ) -> String {
        self.expand(text, Some(sanitize))
    }
}

impl From<&CharacterDto> for CharacterFacts {
    fn from(card: &CharacterDto) -> Self {
        Self {
            description: card.description.clone(),
            personality: card.personality.clone(),
            scenario: card.scenario.clone(),
            first_message: card.first_mes.clone(),
            alternate_greetings: card.alternate_greetings.clone(),
            mes_examples_raw: card.mes_example.clone(),
            version: card.character_version.clone(),
            creator_notes: card.creator_notes.clone(),
            char_prompt: card.system_prompt.clone(),
            char_instruction: card.post_history_instructions.clone(),
            char_depth_prompt: card
                .extensions
                .as_ref()
                .and_then(|extensions| extensions.get("depth_prompt"))
                .and_then(|depth| depth.get("prompt"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        }
    }
}

impl From<&ChatDto> for ChatFacts {
    fn from(chat: &ChatDto) -> Self {
        ChatFacts {
            messages: chat
                .messages
                .iter()
                .map(|message| ChatMessageFacts {
                    is_user: message.is_user,
                    is_system: message.is_system,
                    text: message.mes.clone(),
                    swipe_count: message.extra.swipes.as_ref().map(Vec::len).unwrap_or(0),
                    swipe_id: message.extra.swipe_id.unwrap_or(0) as usize,
                    sent_at: parse_send_date(&message.send_date),
                })
                .collect(),
            first_included_message_id: chat
                .chat_metadata
                .get("lastInContextMessageId")
                .and_then(Value::as_u64)
                .and_then(|index| usize::try_from(index).ok()),
            first_displayed_message_id: None,
            pick_seed: chat.chat_id,
        }
    }
}

/// The legacy `send_date` spellings: ISO, `2025-9-4@15h5m9s500ms`, and the
/// old `September 4, 2025 3:05pm`.
pub fn parse_send_date(text: &str) -> Option<DateTime<Local>> {
    let text = text.trim();
    if let Ok(parsed) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(parsed.with_timezone(&Local));
    }
    const PATTERNS: [&str; 6] = [
        "%Y-%m-%d@%Hh%Mm%Ss%3fms",
        "%Y-%m-%d@%Hh%Mm%Ss",
        "%B %e, %Y %I:%M%P",
        "%B %e, %Y %H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S%.f",
    ];
    let naive = PATTERNS
        .iter()
        .find_map(|pattern| NaiveDateTime::parse_from_str(text, pattern).ok())?;
    Local.from_local_datetime(&naive).single()
}

/// A JSON object as a map; anything else as nothing.
pub fn object(value: Option<&Value>) -> BTreeMap<String, Value> {
    match value {
        Some(Value::Object(map)) => map.iter().map(|(key, value)| (key.clone(), value.clone())).collect(),
        _ => BTreeMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn settings_facts_come_from_the_legacy_keys() {
        let document = json!({
            "name1": "Bob",
            "power_user": { "persona_description": "tall" },
            "oai_settings": { "custom_model": "gpt-x", "openai_max_context": "8000", "openai_max_tokens": 512 },
            "extension_settings": { "variables": { "global": { "gold": 3 } } }
        });
        let facts = SettingsFacts::from_document(&document);
        assert_eq!(facts.user_name, "Bob");
        assert_eq!(facts.persona_description, "tall");
        assert_eq!(facts.model, "gpt-x");
        assert_eq!(facts.max_context, Some(8000), "a numeric string counts");
        assert_eq!(facts.max_response, Some(512));
        assert_eq!(facts.global_variables.get("gold"), Some(&json!(3)));

        let legacy = SettingsFacts::from_document(&json!({ "persona_description": "short" }));
        assert_eq!(legacy.persona_description, "short", "the old top-level key");
        assert_eq!(SettingsFacts::from_document(&json!({})), SettingsFacts::default());
    }

    #[test]
    fn a_card_and_a_chat_become_facts() {
        // Every field of the DTO: it has no defaults.
        let card: CharacterDto = serde_json::from_value(json!({
            "shallow": false, "name": "Alice", "description": "a doctor", "personality": "kind", "scenario": "a clinic",
            "first_mes": "Hello.", "mes_example": "<START>\n{{char}}: Hi", "avatar": "Alice.png", "chat": "c",
            "creator": "someone", "creator_notes": "notes", "character_version": "1.0", "tags": [], "create_date": "",
            "talkativeness": 0.5, "fav": false, "chat_size": 0, "data_size": 0, "date_added": 0, "date_last_chat": 0,
            "alternate_greetings": ["Second."], "system_prompt": "main", "post_history_instructions": "after",
            "extensions": { "depth_prompt": { "prompt": "at depth", "depth": 4 } }, "character_book": null, "json_data": null
        }))
        .unwrap();
        let facts = CharacterFacts::from(&card);
        assert_eq!(facts.char_prompt, "main");
        assert_eq!(facts.char_instruction, "after");
        assert_eq!(facts.char_depth_prompt, "at depth");
        assert_eq!(facts.alternate_greetings, ["Second."]);

        let chat: ChatDto = serde_json::from_value(json!({
            "character_name": "Alice", "user_name": "Bob", "file_name": "c.jsonl", "create_date": "",
            "chat_id": 42, "message_count": 2,
            "chat_metadata": { "variables": { "hp": "10" }, "lastInContextMessageId": 2 },
            "messages": [
                { "name": "Alice", "is_user": false, "is_system": false, "send_date": "2025-9-4@15h5m9s500ms", "mes": "Hello.",
                  "extra": { "swipe_id": 1, "swipes": ["a", "b", "c"] } },
                { "name": "Bob", "is_user": true, "is_system": false, "send_date": "nonsense", "mes": "Hi", "extra": {} }
            ]
        }))
        .unwrap();
        let facts = ChatFacts::from(&chat);
        assert_eq!(facts.pick_seed, 42);
        assert_eq!(facts.first_included_message_id, Some(2));
        assert_eq!(facts.messages.len(), 2);
        assert_eq!(facts.messages[0].swipe_count, 3);
        assert_eq!(facts.messages[0].swipe_id, 1);
        assert!(facts.messages[0].sent_at.is_some());
        assert!(facts.messages[1].sent_at.is_none());
        assert_eq!(facts.last_user_message_text(), "Hi");
    }

    #[test]
    fn the_environment_carries_names_cards_and_variables() {
        let settings = SettingsFacts {
            user_name: "Bob".to_string(),
            global_variables: object(Some(&json!({ "gold": 3 }))),
            ..Default::default()
        };
        let chat: ChatDto = serde_json::from_value(json!({
            "character_name": "Alice", "user_name": "Bob", "file_name": "c.jsonl", "create_date": "", "chat_id": 1, "message_count": 0,
            "chat_metadata": { "variables": { "hp": "10" } }, "messages": []
        }))
        .unwrap();
        let now = Local.with_ymd_and_hms(2025, 9, 4, 15, 5, 9).unwrap();
        let env = MacroService::environment(&settings, None, Some(&chat), now, SystemExtras::default());
        assert_eq!(env.names.user, "Bob");
        assert!(env.variables.has(tt_domain::macros::Scope::Local, "hp"));
        assert!(env.variables.has(tt_domain::macros::Scope::Global, "gold"));

        let shared = MacroService::shared(env);
        assert_eq!(
            shared.expand("{{user}} has {{getglobalvar::gold}}", None),
            "Bob has 3"
        );
        assert_eq!(shared.expand("{{setvar::x::1}}{{getvar::x}}", None), "1");
        assert_eq!(shared.environment().variables.get(tt_domain::macros::Scope::Local, "x").to_display(), "1");
    }

    #[test]
    fn send_dates_in_the_legacy_spellings_parse() {
        let parsed = parse_send_date("2025-9-4@15h5m9s500ms").unwrap();
        assert_eq!(parsed.format("%Y-%m-%d %H:%M:%S").to_string(), "2025-09-04 15:05:09");
        let parsed = parse_send_date("September 4, 2025 3:05pm").unwrap();
        assert_eq!(parsed.format("%Y-%m-%d %H:%M").to_string(), "2025-09-04 15:05");
        assert_eq!(parse_send_date("not a date"), None);
        assert_eq!(parse_send_date(""), None);
    }
}
