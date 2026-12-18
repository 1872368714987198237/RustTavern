//! The prompts of one assembly, in the order the preset gives them.
//!
//! This is the legacy `PromptCollection`: every enabled prompt of the order
//! that fits the generation type, with its content expanded; a switched-off
//! `main` stays in as an empty placeholder so the order keeps its shape.

use serde::Serialize;

use super::settings::{ChatCompletionSettings, GenerationType, PromptDefinition};

/// Where an extension prompt goes inside the main prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InjectAt {
    Start,
    End,
}

/// One prompt of the order, ready to be placed.
#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    pub definition: PromptDefinition,
    /// The content with its macros expanded; empty for a marker.
    pub content: String,
    /// Set for extension prompts, which go into `main` rather than their slot.
    pub position: Option<InjectAt>,
    /// From an extension, not from the preset.
    pub extension: bool,
}

impl Prompt {
    pub fn identifier(&self) -> &str {
        &self.definition.identifier
    }

    pub fn role(&self) -> &str {
        &self.definition.role
    }

    /// The role as the API spells it; anything else is `system`.
    pub fn api_role(&self) -> &str {
        match self.definition.role.as_str() {
            "user" => "user",
            "assistant" => "assistant",
            _ => "system",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PromptCollection {
    pub collection: Vec<Prompt>,
}

impl PromptCollection {
    /// `getPromptCollection`: the order, filtered and expanded.
    pub fn from_settings(
        settings: &ChatCompletionSettings,
        generation_type: GenerationType,
        expand: &dyn Fn(&str) -> String,
    ) -> Self {
        let mut collection = Vec::new();
        for entry in settings.order() {
            let Some(definition) = settings.find(&entry.identifier) else {
                continue;
            };
            let allowed = entry.enabled && definition.triggers_on(generation_type);
            let content = if allowed { expand(&definition.content) } else { String::new() };
            if allowed || entry.identifier == "main" {
                collection.push(Prompt {
                    definition: definition.clone(),
                    content,
                    position: None,
                    extension: false,
                });
            }
        }
        Self { collection }
    }

    pub fn has(&self, identifier: &str) -> bool {
        self.collection.iter().any(|prompt| prompt.identifier() == identifier)
    }

    pub fn get(&self, identifier: &str) -> Option<&Prompt> {
        self.collection.iter().find(|prompt| prompt.identifier() == identifier)
    }

    pub fn get_mut(&mut self, identifier: &str) -> Option<&mut Prompt> {
        self.collection.iter_mut().find(|prompt| prompt.identifier() == identifier)
    }

    pub fn index(&self, identifier: &str) -> Option<usize> {
        self.collection.iter().position(|prompt| prompt.identifier() == identifier)
    }

    /// Replaces the prompt of that identifier where it stands, or appends.
    pub fn set(&mut self, prompt: Prompt) {
        match self.index(prompt.identifier()) {
            Some(at) => self.collection[at] = prompt,
            None => self.collection.push(prompt),
        }
    }

    /// The prompts the user added, which are placed in the order like the
    /// built-in ones.
    pub fn user_relative(&self) -> impl Iterator<Item = &Prompt> {
        self.collection
            .iter()
            .filter(|prompt| !prompt.definition.system_prompt && prompt.definition.is_relative())
    }

    /// The prompts that go into the chat at their depth.
    pub fn absolute(&self) -> Vec<Prompt> {
        self.collection.iter().filter(|prompt| prompt.definition.is_absolute()).cloned().collect()
    }

    /// The prompts attached to an existing message of a role.
    pub fn attached(&self) -> Vec<Prompt> {
        self.collection.iter().filter(|prompt| prompt.definition.is_attached()).cloned().collect()
    }

    /// The relative prompt with that id, if it is one.
    pub fn relative(&self, identifier: &str) -> Option<&Prompt> {
        self.get(identifier).filter(|prompt| prompt.definition.is_relative())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn settings() -> ChatCompletionSettings {
        ChatCompletionSettings::from_documents(
            Some(&json!({
                "prompts": [
                    { "identifier": "main", "content": "Hi {{x}}" },
                    { "identifier": "hist", "marker": true },
                    { "identifier": "user1", "system_prompt": false, "content": "u" },
                    { "identifier": "swipeOnly", "content": "s", "injection_trigger": ["swipe"] },
                    { "identifier": "deep", "content": "d", "injection_position": 1, "injection_depth": 4 },
                ],
                "prompt_order": [{ "character_id": 100001, "order": [
                    { "identifier": "main", "enabled": false },
                    { "identifier": "hist" },
                    { "identifier": "user1" },
                    { "identifier": "swipeOnly" },
                    { "identifier": "deep" },
                    { "identifier": "missing" },
                ] }],
            })),
            &json!({}),
        )
    }

    #[test]
    fn the_order_is_kept_with_a_disabled_main_as_an_empty_placeholder() {
        let collection = PromptCollection::from_settings(&settings(), GenerationType::Normal, &|text| text.replace("{{x}}", "there"));
        let ids: Vec<&str> = collection.collection.iter().map(Prompt::identifier).collect();
        assert_eq!(ids, ["main", "hist", "user1", "deep"], "a prompt the list lacks is dropped, and one for other generation types too");
        assert_eq!(collection.get("main").unwrap().content, "", "disabled main stays in, empty");
        assert_eq!(collection.index("hist"), Some(1));
        assert_eq!(collection.user_relative().count(), 1);
        assert_eq!(collection.absolute().len(), 1);
        assert!(collection.relative("deep").is_none());
    }

    #[test]
    fn triggers_and_expansion_apply() {
        let collection = PromptCollection::from_settings(&settings(), GenerationType::Normal, &|text| format!("<{text}>"));
        assert_eq!(collection.get("user1").unwrap().content, "<u>");
        assert_eq!(collection.get("deep").unwrap().content, "<d>");
        let swipe = PromptCollection::from_settings(&settings(), GenerationType::Swipe, &|text| text.to_string());
        assert_eq!(swipe.get("swipeOnly").unwrap().content, "s", "its trigger names this type");
        assert_eq!(swipe.index("deep"), Some(4));
    }

    #[test]
    fn set_replaces_in_place_or_appends() {
        let mut collection = PromptCollection::from_settings(&settings(), GenerationType::Normal, &|text| text.to_string());
        let mut prompt = collection.get("hist").unwrap().clone();
        prompt.content = "filled".to_string();
        collection.set(prompt);
        assert_eq!(collection.index("hist"), Some(1));
        assert_eq!(collection.get("hist").unwrap().content, "filled");
        let extra = Prompt {
            definition: serde_json::from_value(json!({ "identifier": "worldInfoBefore", "marker": true })).unwrap(),
            content: "W".to_string(),
            position: None,
            extension: false,
        };
        collection.set(extra);
        assert_eq!(collection.index("worldInfoBefore"), Some(4));
    }
}
