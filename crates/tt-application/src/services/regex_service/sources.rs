//! Where scripts come from, and which of them apply to a chat.
//!
//! Three places hold scripts, applied in this order: the global list in
//! `settings.json`, the selected preset's own scripts, then the open
//! character card's. A preset's or a character's scripts only count when the
//! settings document names that preset / character on its allow-list — the
//! legacy "allow preset scripts" / "allow scoped scripts" switches.
//!
//! Nothing here writes: the stored documents are read as they are.

use std::collections::HashMap;

use serde_json::Value;
use tt_domain::models::regex_script::RegexScript;

/// The regex-relevant parts of the settings document.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RegexSettings {
    /// `extension_settings.regex`.
    pub global: Vec<RegexScript>,
    /// `extension_settings.character_allowed_regex`: avatars whose card
    /// scripts may run.
    pub character_allowed: Vec<String>,
    /// `extension_settings.preset_allowed_regex`: per API id, the preset
    /// names whose scripts may run.
    pub preset_allowed: HashMap<String, Vec<String>>,
    /// `extension_settings.disabledExtensions` contains `"regex"`.
    pub disabled: bool,
    /// Stored entries that could not be read and were skipped.
    pub malformed: usize,
}

impl RegexSettings {
    pub fn from_document(document: &Value) -> Self {
        let settings = document.get("extension_settings");
        let (global, malformed) = parse_scripts(settings.and_then(|settings| settings.get("regex")));
        let preset_allowed = settings
            .and_then(|settings| settings.get("preset_allowed_regex"))
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .map(|(api_id, names)| (api_id.clone(), strings(Some(names))))
                    .collect()
            })
            .unwrap_or_default();

        Self {
            global,
            character_allowed: strings(settings.and_then(|settings| settings.get("character_allowed_regex"))),
            preset_allowed,
            disabled: settings
                .and_then(|settings| settings.get("disabledExtensions"))
                .and_then(Value::as_array)
                .is_some_and(|list| list.iter().any(|item| item.as_str() == Some("regex"))),
            malformed,
        }
    }

    fn is_preset_allowed(&self, api_id: &str, name: &str) -> bool {
        self.preset_allowed
            .get(api_id)
            .is_some_and(|names| names.iter().any(|allowed| allowed == name))
    }

    fn is_character_allowed(&self, avatar: &str) -> bool {
        self.character_allowed.iter().any(|allowed| allowed == avatar)
    }
}

/// The open character card: its avatar file name (what the allow-list stores)
/// and its raw card JSON.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterRegex<'a> {
    pub avatar: &'a str,
    pub card: &'a Value,
}

/// The selected preset: the API id its allow-list is keyed by, its file name,
/// and its raw JSON.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresetRegex<'a> {
    pub api_id: &'a str,
    pub name: &'a str,
    pub preset: &'a Value,
}

/// The scripts that apply to a chat, by where they came from. Empty when
/// the feature is switched off or a source is not on its allow-list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScriptSet {
    pub global: Vec<RegexScript>,
    pub preset: Vec<RegexScript>,
    pub character: Vec<RegexScript>,
}

impl ScriptSet {
    /// Collects the scripts of every allowed source for the open chat.
    pub fn collect(
        settings: &RegexSettings,
        character: Option<CharacterRegex<'_>>,
        preset: Option<PresetRegex<'_>>,
    ) -> Self {
        let mut set = Self::default();
        if settings.disabled {
            return set;
        }

        set.global = settings.global.clone();
        if let Some(preset) = preset
            && settings.is_preset_allowed(preset.api_id, preset.name)
        {
            let (own, _) = parse_scripts(
                preset.preset.get("extensions").and_then(|extensions| extensions.get("regex_scripts")),
            );
            set.preset = own;
        }
        if let Some(character) = character
            && settings.is_character_allowed(character.avatar)
        {
            let (own, _) = parse_scripts(character.card.get("data").and_then(|data| data.get("extensions")).and_then(|extensions| extensions.get("regex_scripts")));
            set.character = own;
        }
        set
    }

    pub fn len(&self) -> usize {
        self.global.len() + self.preset.len() + self.character.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every script in the order they run: global, preset, character.
    pub fn into_scripts(self) -> Vec<RegexScript> {
        let mut scripts = self.global;
        scripts.extend(self.preset);
        scripts.extend(self.character);
        scripts
    }
}

/// The scripts that apply to a chat, in the order they run.
pub fn active_scripts(
    settings: &RegexSettings,
    character: Option<CharacterRegex<'_>>,
    preset: Option<PresetRegex<'_>>,
) -> Vec<RegexScript> {
    ScriptSet::collect(settings, character, preset).into_scripts()
}

/// Reads a stored script list. Entries that do not parse are counted, not
/// fatal: one broken rule must not switch the whole feature off.
fn parse_scripts(value: Option<&Value>) -> (Vec<RegexScript>, usize) {
    let Some(list) = value.and_then(Value::as_array) else {
        return (Vec::new(), 0);
    };
    let mut scripts = Vec::with_capacity(list.len());
    let mut malformed = 0;
    for entry in list {
        match serde_json::from_value::<RegexScript>(entry.clone()) {
            Ok(script) => scripts.push(script),
            Err(_) => malformed += 1,
        }
    }
    (scripts, malformed)
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn settings(document: Value) -> RegexSettings {
        RegexSettings::from_document(&document)
    }

    fn global_script(name: &str) -> Value {
        json!({ "scriptName": name, "findRegex": "/a/g", "replaceString": "b", "placement": 2 })
    }

    #[test]
    fn reads_the_global_list_and_both_allow_lists() {
        let settings = settings(json!({
            "extension_settings": {
                "regex": [global_script("one")],
                "character_allowed_regex": ["Alice.png"],
                "preset_allowed_regex": { "openai": ["Default", "TGV"] },
                "disabledExtensions": ["tts"]
            }
        }));
        assert_eq!(settings.global.len(), 1);
        assert_eq!(settings.global[0].script_name, "one");
        assert_eq!(settings.character_allowed, ["Alice.png"]);
        assert_eq!(settings.preset_allowed.get("openai").unwrap(), &["Default", "TGV"][..]);
        assert!(!settings.disabled);
        assert_eq!(settings.malformed, 0);
    }

    #[test]
    fn a_document_without_regex_settings_is_empty_not_an_error() {
        let settings = settings(json!({}));
        assert_eq!(settings, RegexSettings::default());

        let disabled = settings(json!({ "extension_settings": { "disabledExtensions": ["regex"] } }));
        assert!(disabled.disabled);
    }

    #[test]
    fn a_broken_entry_is_skipped_and_counted() {
        let settings = settings(json!({
            "extension_settings": { "regex": [global_script("fine"), { "placement": "nope" }, "not even an object"] }
        }));
        assert_eq!(settings.global.len(), 1);
        assert_eq!(settings.malformed, 2);
    }

    #[test]
    fn scripts_run_global_then_preset_then_character() {
        let settings = settings(json!({
            "extension_settings": {
                "regex": [global_script("global")],
                "character_allowed_regex": ["Alice.png"],
                "preset_allowed_regex": { "openai": ["Default"] }
            }
        }));
        let card = json!({ "data": { "extensions": { "regex_scripts": [global_script("card")] } } });
        let preset = json!({ "extensions": { "regex_scripts": [global_script("preset")] } });

        let names: Vec<String> = active_scripts(
            &settings,
            Some(CharacterRegex { avatar: "Alice.png", card: &card }),
            Some(PresetRegex { api_id: "openai", name: "Default", preset: &preset }),
        )
        .into_iter()
        .map(|script| script.script_name)
        .collect();
        assert_eq!(names, ["global", "preset", "card"]);
    }

    #[test]
    fn scoped_scripts_stay_out_until_the_allow_list_names_them() {
        let mut settings = settings(json!({
            "extension_settings": {
                "regex": [global_script("global")],
                "preset_allowed_regex": { "openai": ["Default"] }
            }
        }));
        let card = json!({ "data": { "extensions": { "regex_scripts": [global_script("card")] } } });
        let preset = json!({ "extensions": { "regex_scripts": [global_script("preset")] } });

        let only_global = active_scripts(&settings, Some(CharacterRegex { avatar: "Alice.png", card: &card }), None);
        assert_eq!(only_global.len(), 1, "the character is not on its allow-list");

        let other_preset = active_scripts(&settings, None, Some(PresetRegex { api_id: "openai", name: "Other", preset: &preset }));
        assert_eq!(other_preset.len(), 1, "a preset is allowed by name");

        settings.character_allowed.push("Alice.png".to_string());
        let both = active_scripts(
            &settings,
            Some(CharacterRegex { avatar: "Alice.png", card: &card }),
            Some(PresetRegex { api_id: "openai", name: "Default", preset: &preset }),
        );
        assert_eq!(both.len(), 3);
    }

    #[test]
    fn a_disabled_feature_runs_nothing() {
        let settings = settings(json!({ "extension_settings": { "regex": [global_script("one")], "disabledExtensions": ["regex"] } }));
        assert!(active_scripts(&settings, None, None).is_empty());
    }

    #[test]
    fn the_set_keeps_the_sources_apart() {
        let settings = settings(json!({
            "extension_settings": {
                "regex": [global_script("global")],
                "character_allowed_regex": ["Alice.png"],
                "preset_allowed_regex": { "openai": ["Default"] }
            }
        }));
        let card = json!({ "data": { "extensions": { "regex_scripts": [global_script("card"), global_script("card 2")] } } });
        let preset = json!({ "extensions": { "regex_scripts": [global_script("preset")] } });

        let set = ScriptSet::collect(
            &settings,
            Some(CharacterRegex { avatar: "Alice.png", card: &card }),
            Some(PresetRegex { api_id: "openai", name: "Default", preset: &preset }),
        );
        assert_eq!(set.global.len(), 1);
        assert_eq!(set.preset.len(), 1);
        assert_eq!(set.character.len(), 2);
        assert_eq!(set.len(), 4);
        assert!(!set.is_empty());
        let order: Vec<String> = set.into_scripts().into_iter().map(|script| script.script_name).collect();
        assert_eq!(order, ["global", "preset", "card", "card 2"]);
        assert!(ScriptSet::default().is_empty());
    }
}
