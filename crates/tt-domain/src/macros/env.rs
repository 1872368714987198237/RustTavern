//! Everything a macro may read or change while it runs.
//!
//! The legacy frontend reached into global state from its macros. Here the
//! caller collects the facts first — names, the character card, the chat, the
//! clock, the variables — and the macro engine is a pure function over them.
//! Variable macros change [`MacroEnv::variables`]; the caller decides what to
//! keep afterwards.

use std::collections::BTreeMap;

use chrono::{DateTime, Local};
use serde_json::Value;

/// Who is in the conversation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MacroNames {
    /// The user's persona name; `{{user}}`.
    pub user: String,
    /// The open character; `{{char}}`.
    pub character: String,
    /// `{{group}}`: every member of a group chat, or `None` in a one-on-one.
    pub group: Option<String>,
    /// `{{groupNotMuted}}`: the members that are not muted.
    pub group_not_muted: Option<String>,
    /// `{{notChar}}`: everyone except the current speaker (the character,
    /// in a group; otherwise `None`).
    pub not_character: Option<String>,
}

/// What a character card says, as far as macros are concerned.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CharacterFacts {
    pub description: String,
    pub personality: String,
    pub scenario: String,
    pub first_message: String,
    pub alternate_greetings: Vec<String>,
    pub mes_examples_raw: String,
    pub version: String,
    pub creator_notes: String,
    /// The card's override of the system prompt; `{{charPrompt}}`.
    pub char_prompt: String,
    /// The card's override of the post-history instructions;
    /// `{{charInstruction}}`.
    pub char_instruction: String,
    /// The card's "@ Depth" note; `{{charDepthPrompt}}`.
    pub char_depth_prompt: String,
}

/// The user's own persona description; `{{persona}}`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PersonaFacts {
    pub description: String,
}

/// Facts about the setup rather than the fiction.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemFacts {
    /// The model in use; `{{model}}`.
    pub model: String,
    pub max_context: Option<u32>,
    pub max_prompt: Option<u32>,
    pub max_response: Option<u32>,
    /// What sits in the send box; `{{input}}`.
    pub input: String,
    pub is_mobile: bool,
    pub last_generation_type: String,
    /// The message a prompt override stands in for. `{{original}}` yields it
    /// once and nothing after that.
    pub original: Option<String>,
}

/// One message of the chat, reduced to what macros look at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatMessageFacts {
    pub is_user: bool,
    pub is_system: bool,
    pub text: String,
    pub swipe_count: usize,
    /// 0-based.
    pub swipe_id: usize,
    pub sent_at: Option<DateTime<Local>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatFacts {
    pub messages: Vec<ChatMessageFacts>,
    /// The first message of the last prompt that was sent, if a generation
    /// happened in this chat; `{{firstIncludedMessageId}}`.
    pub first_included_message_id: Option<usize>,
    pub first_displayed_message_id: Option<usize>,
    /// Makes `{{pick}}` choose the same item for the same chat every time.
    pub pick_seed: u64,
}

impl ChatFacts {
    /// The last message that is not mid-swipe; the legacy `getLastMessageId`.
    pub fn last_message(&self) -> Option<usize> {
        (0..self.messages.len())
            .rev()
            .find(|&index| self.messages[index].swipe_id < self.messages[index].swipe_count.max(1))
    }

    pub fn last_message_text(&self) -> String {
        self.last_message()
            .map(|index| self.messages[index].text.clone())
            .unwrap_or_default()
    }

    pub fn last_message_id(&self) -> Option<usize> {
        self.last_message()
    }

    pub fn last_user_message_text(&self) -> String {
        self.messages
            .iter()
            .rev()
            .find(|message| message.is_user && !message.is_system)
            .map(|message| message.text.clone())
            .unwrap_or_default()
    }

    pub fn last_character_message_text(&self) -> String {
        self.messages
            .iter()
            .rev()
            .find(|message| !message.is_user && !message.is_system)
            .map(|message| message.text.clone())
            .unwrap_or_default()
    }
}

/// Local (per chat) and global variables, with the legacy semantics: a value
/// is stored as given and read back as a number when it looks like one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Variables {
    pub local: BTreeMap<String, Value>,
    pub global: BTreeMap<String, Value>,
}

/// Which of the two stores a macro means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Local,
    Global,
}

/// A variable as a macro sees it.
#[derive(Debug, Clone, PartialEq)]
pub enum VariableValue {
    /// A string that is not a number, or whitespace.
    Text(String),
    Number(f64),
    /// Something structured that was stored as JSON.
    Json(Value),
}

impl VariableValue {
    /// How the legacy `normalize` printed it.
    /// JavaScript's idea of a falsy value: `0`, `''`, `null`, `false`.
    fn is_falsy(&self) -> bool {
        match self {
            VariableValue::Number(number) => *number == 0.0 || number.is_nan(),
            VariableValue::Text(text) => text.is_empty(),
            VariableValue::Json(value) => value.is_null() || value == &Value::Bool(false),
        }
    }

    pub fn to_display(&self) -> String {
        match self {
            VariableValue::Text(text) => text.clone(),
            VariableValue::Number(number) => format_js_number(*number),
            VariableValue::Json(value) => value.to_string(),
        }
    }

    fn stored(&self) -> Value {
        match self {
            VariableValue::Text(text) => Value::String(text.clone()),
            VariableValue::Number(number) => Value::from(*number),
            VariableValue::Json(value) => Value::String(value.to_string()),
        }
    }

    /// `Number()` in JavaScript: `None` where it gives `NaN`.
    fn as_number(&self) -> Option<f64> {
        match self {
            VariableValue::Number(number) => Some(*number),
            VariableValue::Text(text) => js_number(text),
            VariableValue::Json(_) => None,
        }
    }
}

impl Variables {
    /// Reads a variable the way `getLocalVariable` does.
    pub fn get(&self, scope: Scope, name: &str) -> VariableValue {
        let stored = match scope {
            Scope::Local => self.local.get(name),
            Scope::Global => self.global.get(name),
        };
        match stored {
            None => VariableValue::Text(String::new()),
            Some(Value::String(text)) => {
                if text.trim().is_empty() {
                    VariableValue::Text(text.clone())
                } else {
                    match js_number(text) {
                        Some(number) => VariableValue::Number(number),
                        None => VariableValue::Text(text.clone()),
                    }
                }
            }
            Some(Value::Number(number)) => VariableValue::Number(number.as_f64().unwrap_or(f64::NAN)),
            Some(Value::Bool(value)) => VariableValue::Number(if *value { 1.0 } else { 0.0 }),
            Some(other) => VariableValue::Json(other.clone()),
        }
    }

    /// Stores a value as given; `setvar` and friends.
    pub fn set(&mut self, scope: Scope, name: &str, value: VariableValue) {
        let store = match scope {
            Scope::Local => &mut self.local,
            Scope::Global => &mut self.global,
        };
        store.insert(name.to_string(), value.stored());
    }

    pub fn has(&self, scope: Scope, name: &str) -> bool {
        match scope {
            Scope::Local => self.local.contains_key(name),
            Scope::Global => self.global.contains_key(name),
        }
    }

    pub fn delete(&mut self, scope: Scope, name: &str) {
        match scope {
            Scope::Local => {
                self.local.remove(name);
            }
            Scope::Global => {
                self.global.remove(name);
            }
        }
    }

    /// `addLocalVariable`: numbers add, an array takes the value as a new
    /// element, anything else is appended as text. Returns the new value.
    pub fn add(&mut self, scope: Scope, name: &str, value: &VariableValue) -> VariableValue {
        let current = self.get(scope, name);
        // `getLocalVariable(name) || 0`: an empty string counts as zero.
        let current = if current == VariableValue::Text(String::new()) {
            VariableValue::Number(0.0)
        } else {
            current
        };

        // A stored JSON array takes the value as a new element.
        if let VariableValue::Text(text) = &current
            && let Ok(Value::Array(mut items)) = serde_json::from_str::<Value>(text)
        {
            items.push(value.stored());
            let joined = VariableValue::Json(Value::Array(items));
            self.set(scope, name, joined.clone());
            return joined;
        }

        let increment = value.as_number();
        match (current.as_number(), increment) {
            (Some(left), Some(right)) => {
                let sum = VariableValue::Number(left + right);
                self.set(scope, name, sum.clone());
                sum
            }
            _ => {
                // `String(currentValue || '')`: a falsy current value adds nothing.
                let prefix = if current.is_falsy() { String::new() } else { current.to_display() };
                let appended = VariableValue::Text(format!("{prefix}{}", value.to_display()));
                self.set(scope, name, appended.clone());
                appended
            }
        }
    }
}

/// JavaScript's `Number()` for the strings that matter: decimal notation,
/// `Infinity`, and `NaN` for everything else.
pub fn js_number(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(0.0);
    }
    if trimmed == "Infinity" || trimmed == "+Infinity" {
        return Some(f64::INFINITY);
    }
    if trimmed == "-Infinity" {
        return Some(f64::NEG_INFINITY);
    }
    // Rust accepts `inf` and `NaN` spellings JavaScript does not; `e` is the
    // only letter a JavaScript number may contain.
    if trimmed
        .to_ascii_lowercase()
        .contains(|ch: char| ch.is_ascii_alphabetic() && ch != 'e')
    {
        return None;
    }
    trimmed.parse::<f64>().ok().filter(|number| number.is_finite())
}

/// JavaScript's `String()` for a number.
pub fn format_js_number(number: f64) -> String {
    if number.is_nan() {
        return "NaN".to_string();
    }
    if number.is_infinite() {
        return if number > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if number.fract() == 0.0 && number.abs() < 1e21 {
        return format!("{}", number as i128);
    }
    format!("{number}")
}

/// The world a macro expansion runs in.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MacroEnv {
    pub names: MacroNames,
    pub character: CharacterFacts,
    pub persona: PersonaFacts,
    pub system: SystemFacts,
    pub chat: ChatFacts,
    pub now: Option<DateTime<Local>>,
    pub variables: Variables,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn text(value: &str) -> VariableValue {
        VariableValue::Text(value.to_string())
    }

    #[test]
    fn a_number_looking_string_reads_as_a_number() {
        let mut variables = Variables::default();
        variables.set(Scope::Local, "a", text("3"));
        variables.set(Scope::Local, "b", text(" 3.5 "));
        variables.set(Scope::Local, "c", text(""));
        variables.set(Scope::Local, "d", text("  "));
        variables.set(Scope::Local, "e", text("3x"));
        assert_eq!(variables.get(Scope::Local, "a"), VariableValue::Number(3.0));
        assert_eq!(variables.get(Scope::Local, "b"), VariableValue::Number(3.5));
        assert_eq!(variables.get(Scope::Local, "c"), text(""));
        assert_eq!(variables.get(Scope::Local, "d"), text("  "), "whitespace is not an empty string");
        assert_eq!(variables.get(Scope::Local, "e"), text("3x"));
        assert_eq!(variables.get(Scope::Local, "missing"), text(""));
        assert_eq!(variables.get(Scope::Global, "a"), text(""), "the two stores are separate");
    }

    #[test]
    fn adding_follows_the_legacy_rules() {
        let mut variables = Variables::default();
        let sum = variables.add(Scope::Local, "n", &text("3"));
        assert_eq!(sum, VariableValue::Number(3.0), "a missing variable starts at 0");
        let sum = variables.add(Scope::Local, "n", &text("4"));
        assert_eq!(sum, VariableValue::Number(7.0));

        let joined = variables.add(Scope::Local, "s", &text("a"));
        assert_eq!(joined, text("a"));
        let joined = variables.add(Scope::Local, "s", &text("b"));
        assert_eq!(joined, text("ab"), "letters are appended");

        let mixed = variables.add(Scope::Local, "s", &text("1"));
        assert_eq!(mixed, text("ab1"), "the current value decides: text stays text");

        variables.set(Scope::Local, "list", VariableValue::Json(json!(["x"])));
        let pushed = variables.add(Scope::Local, "list", &text("y"));
        assert_eq!(pushed, VariableValue::Json(json!(["x", "y"])));
        assert_eq!(pushed.to_display(), "[\"x\",\"y\"]");

        let down = variables.add(Scope::Local, "n", &VariableValue::Number(-1.0));
        assert_eq!(down, VariableValue::Number(6.0));
    }

    #[test]
    fn set_has_and_delete_touch_the_right_store() {
        let mut variables = Variables::default();
        variables.set(Scope::Global, "g", text("v"));
        assert!(variables.has(Scope::Global, "g"));
        assert!(!variables.has(Scope::Local, "g"));
        variables.delete(Scope::Global, "g");
        assert!(!variables.has(Scope::Global, "g"));
    }

    #[test]
    fn js_number_accepts_what_javascript_accepts() {
        assert_eq!(js_number("12"), Some(12.0));
        assert_eq!(js_number("-3.5e2"), Some(-350.0));
        assert_eq!(js_number(".5"), Some(0.5));
        assert_eq!(js_number("Infinity"), Some(f64::INFINITY));
        assert_eq!(js_number(""), Some(0.0));
        assert_eq!(js_number("inf"), None);
        assert_eq!(js_number("NaN"), None);
        assert_eq!(js_number("12abc"), None);
        assert_eq!(js_number("3e"), None);
    }

    #[test]
    fn numbers_print_the_way_javascript_prints_them() {
        assert_eq!(format_js_number(3.0), "3");
        assert_eq!(format_js_number(-2.5), "-2.5");
        assert_eq!(format_js_number(f64::NAN), "NaN");
        assert_eq!(format_js_number(f64::INFINITY), "Infinity");
        assert_eq!(format_js_number(1e15), "1000000000000000");
    }

    #[test]
    fn chat_facts_find_the_last_messages() {
        let mut chat = ChatFacts::default();
        assert_eq!(chat.last_message_text(), "");
        chat.messages = vec![
            ChatMessageFacts { is_user: true, text: "hi".into(), swipe_count: 1, ..Default::default() },
            ChatMessageFacts { is_system: true, text: "note".into(), swipe_count: 1, ..Default::default() },
            ChatMessageFacts { is_user: false, text: "hello".into(), swipe_count: 2, swipe_id: 1, ..Default::default() },
        ];
        assert_eq!(chat.last_message_id(), Some(2));
        assert_eq!(chat.last_message_text(), "hello");
        assert_eq!(chat.last_user_message_text(), "hi");
        assert_eq!(chat.last_character_message_text(), "hello");

        // A swipe that is still being generated is skipped over.
        chat.messages[2].swipe_id = 2;
        assert_eq!(chat.last_message_id(), Some(1));
    }
}
