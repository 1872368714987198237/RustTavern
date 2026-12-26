//! A world info entry as SillyTavern stores it, and the settings the
//! activation algorithm runs with.
//!
//! A book is a JSON file `{ "entries": { "0": {…}, "1": {…} } }`; every
//! field of an entry is optional in the file and has the default the legacy
//! editor gave it. The numbers are stored as JSON numbers and kept as `f64`,
//! because that is what the frontend compared.

use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

use crate::models::world_info::WorldInfo;

/// Where an activated entry goes. The numbers are the stored codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum EntryPosition {
    /// 0: before the character definitions.
    Before,
    /// 1: after them.
    After,
    /// 2: on top of the author's note.
    AuthorNoteTop,
    /// 3: at its bottom.
    AuthorNoteBottom,
    /// 4: at a depth in the chat, with a role.
    AtDepth,
    /// 5: before the example messages.
    ExampleMessagesTop,
    /// 6: after them.
    ExampleMessagesBottom,
    /// 7: into a named outlet.
    Outlet,
}

impl EntryPosition {
    pub fn from_code(code: f64) -> Option<Self> {
        Some(match code as i64 {
            0 => EntryPosition::Before,
            1 => EntryPosition::After,
            2 => EntryPosition::AuthorNoteTop,
            3 => EntryPosition::AuthorNoteBottom,
            4 => EntryPosition::AtDepth,
            5 => EntryPosition::ExampleMessagesTop,
            6 => EntryPosition::ExampleMessagesBottom,
            7 => EntryPosition::Outlet,
            _ => return None,
        })
    }
}

/// How the secondary keywords are combined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectiveLogic {
    /// 0: any secondary keyword that matches lets the entry through.
    AndAny,
    /// 1: at least one secondary keyword must not match.
    NotAll,
    /// 2: no secondary keyword may match.
    NotAny,
    /// 3: every secondary keyword must match.
    AndAll,
}

impl SelectiveLogic {
    pub fn from_code(code: f64) -> Self {
        match code as i64 {
            1 => SelectiveLogic::NotAll,
            2 => SelectiveLogic::NotAny,
            3 => SelectiveLogic::AndAll,
            _ => SelectiveLogic::AndAny,
        }
    }
}

/// The role an entry at a depth speaks with; the legacy `extension_prompt_roles`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum EntryRole {
    System,
    User,
    Assistant,
}

impl EntryRole {
    pub fn from_code(code: f64) -> Self {
        match code as i64 {
            1 => EntryRole::User,
            2 => EntryRole::Assistant,
            _ => EntryRole::System,
        }
    }
}

/// Which characters an entry is for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CharacterFilter {
    pub names: Vec<String>,
    pub tags: Vec<String>,
    /// `true`: the entry is for every character *except* those listed.
    pub is_exclude: bool,
}

impl CharacterFilter {
    fn from_stored(value: Option<&Value>) -> Option<Self> {
        let value = value?;
        let strings = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default()
        };
        let filter = Self {
            names: strings("names"),
            tags: strings("tags"),
            is_exclude: value.get("isExclude").and_then(Value::as_bool).unwrap_or(false),
        };
        (!filter.names.is_empty() || !filter.tags.is_empty()).then_some(filter)
    }
}

/// One entry of a book.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WorldInfoEntry {
    /// Its key in the book's `entries` object.
    pub uid: u64,
    /// The book it came from.
    pub world: String,
    pub key: Vec<String>,
    pub keysecondary: Vec<String>,
    pub comment: String,
    pub content: String,
    pub constant: bool,
    pub selective: bool,
    pub selective_logic: SelectiveLogic,
    pub order: f64,
    pub position: EntryPosition,
    pub disable: bool,
    pub ignore_budget: bool,
    pub exclude_recursion: bool,
    pub prevent_recursion: bool,
    pub match_persona_description: bool,
    pub match_character_description: bool,
    pub match_character_personality: bool,
    pub match_character_depth_prompt: bool,
    pub match_scenario: bool,
    pub match_creator_notes: bool,
    /// 0 (off), a level number, or `true` (which is 1).
    pub delay_until_recursion: f64,
    pub probability: f64,
    pub use_probability: bool,
    pub depth: f64,
    pub outlet_name: String,
    /// Comma-separated group names.
    pub group: String,
    pub group_override: bool,
    pub group_weight: f64,
    pub scan_depth: Option<f64>,
    pub case_sensitive: Option<bool>,
    pub match_whole_words: Option<bool>,
    pub use_group_scoring: Option<bool>,
    pub automation_id: String,
    pub role: EntryRole,
    /// For how many messages the entry stays activated once it fires.
    pub sticky: Option<f64>,
    /// For how many messages it stays off after its sticky ended.
    pub cooldown: Option<f64>,
    /// Not before the chat has this many messages.
    pub delay: Option<f64>,
    /// Only for these generation types; empty means every type.
    pub triggers: Vec<String>,
    pub character_filter: Option<CharacterFilter>,
    /// The name of the entry's uid in the book, as text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_index: Option<String>,
}

/// The legacy editor's defaults.
pub const DEFAULT_ORDER: f64 = 100.0;
pub const DEFAULT_DEPTH: f64 = 4.0;
pub const DEFAULT_WEIGHT: f64 = 100.0;
/// Generation types an entry's `triggers` may name.
pub const GENERATION_TYPE_TRIGGERS: [&str; 6] =
    ["normal", "continue", "impersonate", "swipe", "regenerate", "quiet"];

impl WorldInfoEntry {
    /// Reads one stored entry. Unknown fields are ignored; a field of the
    /// wrong shape is the default, as the frontend's loose reads were.
    pub fn from_stored(uid: u64, world: &str, stored: &Value) -> Self {
        let boolean = |key: &str, default: bool| stored.get(key).and_then(Value::as_bool).unwrap_or(default);
        let number = |key: &str, default: f64| {
            stored
                .get(key)
                .and_then(|value| match value {
                    Value::Number(number) => number.as_f64(),
                    Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
                    Value::String(text) => text.trim().parse().ok(),
                    _ => None,
                })
                .unwrap_or(default)
        };
        let optional_number = |key: &str| {
            stored.get(key).and_then(|value| match value {
                Value::Number(number) => number.as_f64(),
                _ => None,
            })
        };
        let strings = |key: &str| {
            stored
                .get(key)
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default()
        };
        let text = |key: &str| stored.get(key).and_then(Value::as_str).unwrap_or_default().to_string();

        Self {
            uid,
            world: world.to_string(),
            key: strings("key"),
            keysecondary: strings("keysecondary"),
            comment: text("comment"),
            content: text("content"),
            constant: boolean("constant", false),
            selective: boolean("selective", true),
            selective_logic: SelectiveLogic::from_code(number("selectiveLogic", 0.0)),
            order: number("order", DEFAULT_ORDER),
            position: EntryPosition::from_code(number("position", 0.0)).unwrap_or(EntryPosition::Before),
            disable: boolean("disable", false),
            ignore_budget: boolean("ignoreBudget", false),
            exclude_recursion: boolean("excludeRecursion", false),
            prevent_recursion: boolean("preventRecursion", false),
            match_persona_description: boolean("matchPersonaDescription", false),
            match_character_description: boolean("matchCharacterDescription", false),
            match_character_personality: boolean("matchCharacterPersonality", false),
            match_character_depth_prompt: boolean("matchCharacterDepthPrompt", false),
            match_scenario: boolean("matchScenario", false),
            match_creator_notes: boolean("matchCreatorNotes", false),
            delay_until_recursion: number("delayUntilRecursion", 0.0),
            probability: number("probability", 100.0),
            use_probability: boolean("useProbability", true),
            depth: number("depth", DEFAULT_DEPTH),
            outlet_name: text("outletName"),
            group: text("group"),
            group_override: boolean("groupOverride", false),
            group_weight: number("groupWeight", DEFAULT_WEIGHT),
            scan_depth: optional_number("scanDepth"),
            case_sensitive: stored.get("caseSensitive").and_then(Value::as_bool),
            match_whole_words: stored.get("matchWholeWords").and_then(Value::as_bool),
            use_group_scoring: stored.get("useGroupScoring").and_then(Value::as_bool),
            automation_id: text("automationId"),
            role: EntryRole::from_code(number("role", 0.0)),
            sticky: optional_number("sticky"),
            cooldown: optional_number("cooldown"),
            delay: optional_number("delay"),
            triggers: strings("triggers")
                .into_iter()
                .filter(|trigger| GENERATION_TYPE_TRIGGERS.contains(&trigger.as_str()))
                .collect(),
            character_filter: CharacterFilter::from_stored(stored.get("characterFilter")),
            display_index: stored.get("displayIndex").map(|value| match value {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            }),
        }
    }

    /// Every entry of a book, in the order its `entries` object lists them.
    pub fn from_book(world: &str, book: &WorldInfo) -> Vec<Self> {
        let Some(entries) = book.data.get("entries").and_then(Value::as_object) else {
            return Vec::new();
        };
        entries
            .iter()
            .filter_map(|(uid, stored)| uid.parse::<u64>().ok().map(|uid| Self::from_stored(uid, world, stored)))
            .collect()
    }

    /// The groups an entry belongs to: `group` is a comma-separated list.
    pub fn groups(&self) -> impl Iterator<Item = &str> {
        self.group
            .split(',')
            .map(str::trim)
            .filter(|group| !group.is_empty())
    }

    /// `world.uid`, the key timed effects are stored under.
    pub fn key(&self) -> String {
        format!("{}.{}", self.world, self.uid)
    }
}

/// The settings the activation runs with; the `world_info_*` keys of the
/// settings document.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct WorldInfoSettings {
    /// How many of the newest messages are scanned.
    pub depth: f64,
    /// Keep scanning deeper until this many entries are activated (0: off).
    pub min_activations: f64,
    /// How deep the minimum-activations scan may go (0: no limit).
    pub min_activations_depth_max: f64,
    /// The share of the context, in percent, entries may fill.
    pub budget_percent: f64,
    /// A fixed ceiling for the budget in tokens (0: none).
    pub budget_cap: f64,
    /// Scan `Name: message` instead of the message alone.
    pub include_names: bool,
    /// Activated entries are scanned for more entries.
    pub recursive: bool,
    pub case_sensitive: bool,
    pub match_whole_words: bool,
    pub use_group_scoring: bool,
    /// 0 evenly, 1 character first, 2 global first.
    pub character_strategy: u8,
    /// Stop recursing after this many loops (0: no limit).
    pub max_recursion_steps: f64,
}

impl Default for WorldInfoSettings {
    fn default() -> Self {
        Self {
            depth: 2.0,
            min_activations: 0.0,
            min_activations_depth_max: 0.0,
            budget_percent: 25.0,
            budget_cap: 0.0,
            include_names: true,
            recursive: false,
            case_sensitive: false,
            match_whole_words: false,
            use_group_scoring: false,
            character_strategy: 1,
            max_recursion_steps: 0.0,
        }
    }
}

impl WorldInfoSettings {
    pub fn from_document(document: &Value) -> Self {
        let number = |key: &str, default: f64| {
            document
                .get(key)
                .and_then(|value| match value {
                    Value::Number(number) => number.as_f64(),
                    Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
                    Value::String(text) => text.trim().parse().ok(),
                    _ => None,
                })
                .unwrap_or(default)
        };
        let boolean = |key: &str, default: bool| match document.get(key) {
            Some(Value::Bool(flag)) => *flag,
            Some(Value::String(text)) => matches!(text.trim().to_ascii_lowercase().as_str(), "true" | "1" | "on"),
            Some(Value::Number(number)) => number.as_f64().is_some_and(|number| number != 0.0),
            _ => default,
        };
        Self {
            depth: number("world_info_depth", 2.0),
            min_activations: number("world_info_min_activations", 0.0),
            min_activations_depth_max: number("world_info_min_activations_depth_max", 0.0),
            budget_percent: number("world_info_budget", 25.0),
            budget_cap: number("world_info_budget_cap", 0.0),
            include_names: boolean("world_info_include_names", true),
            recursive: boolean("world_info_recursive", false),
            case_sensitive: boolean("world_info_case_sensitive", false),
            match_whole_words: boolean("world_info_match_whole_words", false),
            use_group_scoring: boolean("world_info_use_group_scoring", false),
            character_strategy: number("world_info_character_strategy", 1.0) as u8,
            max_recursion_steps: number("world_info_max_recursion_steps", 0.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_entry_reads_with_the_legacy_defaults() {
        let entry = WorldInfoEntry::from_stored(3, "lore", &json!({ "key": ["sword"], "content": "A blade." }));
        assert_eq!(entry.uid, 3);
        assert_eq!(entry.world, "lore");
        assert_eq!(entry.key, ["sword"]);
        assert!(entry.keysecondary.is_empty());
        assert_eq!(entry.order, 100.0);
        assert_eq!(entry.depth, 4.0);
        assert_eq!(entry.group_weight, 100.0);
        assert_eq!(entry.position, EntryPosition::Before);
        assert_eq!(entry.role, EntryRole::System);
        assert_eq!(entry.selective_logic, SelectiveLogic::AndAny);
        assert!(!entry.constant && entry.selective && entry.use_probability);
        assert_eq!(entry.probability, 100.0);
        assert_eq!(entry.sticky, None);
        assert_eq!(entry.scan_depth, None);
        assert!(entry.character_filter.is_none());
    }

    #[test]
    fn every_stored_field_is_read() {
        let entry = WorldInfoEntry::from_stored(
            1,
            "book",
            &json!({
                "key": ["a", "b"], "keysecondary": ["c"], "comment": "note", "content": "text",
                "constant": true, "selective": false, "selectiveLogic": 3, "order": 5, "position": 4,
                "disable": true, "ignoreBudget": true, "excludeRecursion": true, "preventRecursion": true,
                "matchPersonaDescription": true, "matchScenario": true, "delayUntilRecursion": true,
                "probability": 50, "useProbability": true, "depth": 2, "outletName": "stats",
                "group": "weapons, armor", "groupOverride": true, "groupWeight": 20, "scanDepth": 7,
                "caseSensitive": true, "matchWholeWords": false, "useGroupScoring": true,
                "automationId": "auto", "role": 2, "sticky": 3, "cooldown": 2, "delay": 10,
                "triggers": ["swipe", "nonsense"], "characterFilter": { "names": ["Alice"], "isExclude": true },
                "displayIndex": "A1"
            }),
        );
        assert_eq!(entry.groups().collect::<Vec<_>>(), ["weapons", "armor"]);
        assert_eq!(entry.selective_logic, SelectiveLogic::AndAll);
        assert_eq!(entry.position, EntryPosition::AtDepth);
        assert_eq!(entry.role, EntryRole::Assistant);
        assert_eq!(entry.delay_until_recursion, 1.0, "`true` is level 1");
        assert_eq!(entry.scan_depth, Some(7.0));
        assert_eq!(entry.case_sensitive, Some(true));
        assert_eq!(entry.triggers, ["swipe"], "unknown triggers are dropped");
        let filter = entry.character_filter.clone().unwrap();
        assert!(filter.is_exclude && filter.names == ["Alice"]);
        assert_eq!(entry.display_index.as_deref(), Some("A1"));
        assert_eq!(entry.key(), "book.1");
    }

    #[test]
    fn a_book_yields_its_entries_in_file_order() {
        let book = WorldInfo {
            name: "lore".to_string(),
            data: json!({ "entries": { "10": { "content": "ten" }, "2": { "content": "two" }, "x": { "content": "ignored" } } }),
        };
        let entries = WorldInfoEntry::from_book("lore", &book);
        assert_eq!(entries.iter().map(|entry| entry.uid).collect::<Vec<_>>(), [10, 2]);
    }

    #[test]
    fn settings_come_from_the_document_with_the_legacy_defaults() {
        assert_eq!(WorldInfoSettings::from_document(&json!({})), WorldInfoSettings::default());
        let settings = WorldInfoSettings::from_document(&json!({
            "world_info_depth": "6", "world_info_recursive": true, "world_info_budget": 10,
            "world_info_character_strategy": 0, "world_info_min_activations": 2
        }));
        assert_eq!(settings.depth, 6.0);
        assert!(settings.recursive);
        assert_eq!(settings.budget_percent, 10.0);
        assert_eq!(settings.character_strategy, 0);
        assert_eq!(settings.min_activations, 2.0);
    }

    #[test]
    fn codes_map_to_names_and_back() {
        for code in 0..=7 {
            assert!(EntryPosition::from_code(code as f64).is_some());
        }
        assert!(EntryPosition::from_code(8.0).is_none());
        assert_eq!(EntryRole::from_code(1.0), EntryRole::User);
        assert_eq!(SelectiveLogic::from_code(2.0), SelectiveLogic::NotAny);
    }
}
