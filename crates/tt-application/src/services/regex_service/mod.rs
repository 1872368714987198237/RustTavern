//! The regex feature as one service: whose scripts apply, and running them
//! over a piece of text.
//!
//! - [`RegexSettings`] / [`active_scripts`] read the three storage places and
//!   apply the allow-lists (see [`sources`]).
//! - [`RegexService::apply`] runs the resulting list over one text on the
//!   blocking pool, under a wall-clock budget, and reports every script.
//!
//! Stored messages are never rewritten: callers send display text or prompt
//! text in and get the transformed text out.

pub mod engine;
pub mod js_regex;
pub mod sources;

use std::sync::Arc;
use std::time::Duration;

use tt_domain::models::regex_script::{RegexContext, RegexPlacement, RegexStage, RegexScript, RegexTarget};

use crate::errors::ApplicationError;
pub use engine::{BasicMacroExpander, MacroContext, MacroExpander, RegexEngine, RegexOutcome, RunState, ScriptRun};
pub use sources::{active_scripts, CharacterRegex, PresetRegex, RegexSettings, ScriptSet};

/// Wall-clock budget for one run. Patterns come from imported cards and
/// presets, so one crafted pattern must not be able to hang a request.
const RUN_TIME_BUDGET: Duration = Duration::from_secs(5);

pub struct RegexService {
    engine: Arc<RegexEngine>,
}

/// One text to transform, owned so it can move to the blocking pool.
#[derive(Debug, Clone, PartialEq)]
pub struct RegexRequest {
    pub text: String,
    pub placement: RegexPlacement,
    pub target: RegexTarget,
    /// Display rules run before Markdown (`Text`) or on the rendered HTML
    /// (`Html`); the other targets ignore it.
    pub stage: RegexStage,
    pub depth: Option<usize>,
    /// `true` while a reply is streaming into its final place.
    pub streaming: bool,
    /// The character whose chat is open; fills `{{char}}`.
    pub character_name: Option<String>,
    /// The user; fills `{{user}}`.
    pub user_name: Option<String>,
    /// Whose text this is. In a group chat it differs from the open
    /// character; it only reaches trim strings, as in the legacy frontend.
    pub author_name: Option<String>,
    /// The macros of this operation (the full engine, with variables);
    /// `None` falls back to the engine's two names.
    pub macros: Option<Arc<dyn MacroExpander>>,
}

impl RegexRequest {
    /// Display rules over a stored message. `depth` counts non-system
    /// messages from the newest (`0`); `None` when the message has no such
    /// position (system messages).
    pub fn display(text: impl Into<String>, placement: RegexPlacement, depth: Option<usize>) -> Self {
        Self {
            text: text.into(),
            placement,
            target: RegexTarget::Display,
            stage: RegexStage::Text,
            depth,
            streaming: false,
            character_name: None,
            user_name: None,
            author_name: None,
            macros: None,
        }
    }

    /// Prompt rules over a message on its way to the model. `depth` is the
    /// position in the list being sent, from the end (`0` = last).
    pub fn prompt(text: impl Into<String>, placement: RegexPlacement, depth: usize) -> Self {
        Self {
            text: text.into(),
            placement,
            target: RegexTarget::Prompt,
            stage: RegexStage::Text,
            depth: Some(depth),
            streaming: false,
            character_name: None,
            user_name: None,
            author_name: None,
            macros: None,
        }
    }

    /// Names the open character and the user for macros.
    pub fn named(mut self, character_name: Option<&str>, user_name: Option<&str>) -> Self {
        self.character_name = character_name.map(str::to_string);
        self.user_name = user_name.map(str::to_string);
        self
    }

    /// Marks the text as written by `author` (trim strings may name them).
    pub fn authored_by(mut self, author: Option<&str>) -> Self {
        self.author_name = author.map(str::to_string);
        self
    }

    /// Runs while a reply streams; scripts held back until it completes stay out.
    pub fn while_streaming(mut self) -> Self {
        self.streaming = true;
        self
    }

    /// Runs display rules on the rendered HTML instead of the raw text.
    pub fn at_stage(mut self, stage: RegexStage) -> Self {
        self.stage = stage;
        self
    }

    /// Expands macros with the engine of one operation.
    pub fn with_macros(mut self, macros: Option<Arc<dyn MacroExpander>>) -> Self {
        self.macros = macros;
        self
    }
}

impl RegexService {
    pub fn new(macros: Arc<dyn MacroExpander>) -> Self {
        Self {
            engine: Arc::new(RegexEngine::new(macros)),
        }
    }

    /// The synchronous engine, for callers already on the blocking pool.
    pub fn engine(&self) -> &RegexEngine {
        &self.engine
    }

    /// Runs `scripts` over `request.text`.
    pub async fn apply(
        &self,
        scripts: Arc<Vec<RegexScript>>,
        request: RegexRequest,
    ) -> Result<RegexOutcome, ApplicationError> {
        let engine = Arc::clone(&self.engine);
        // The permit-free form of the legacy budget: if the pattern outruns
        // the budget the worker thread finishes on its own; the caller is
        // answered either way.
        let job = tokio::task::spawn_blocking(move || {
            let context = RegexContext {
                placement: request.placement,
                target: request.target,
                stage: request.stage,
                depth: request.depth,
                streaming: request.streaming,
                character_name: request.author_name.as_deref(),
            };
            let names = MacroContext {
                character_name: request.character_name.as_deref(),
                user_name: request.user_name.as_deref(),
            };
            let default = engine.default_macros();
            engine.apply_with(
                &scripts,
                &request.text,
                &context,
                names,
                request.macros.as_deref().unwrap_or(default),
            )
        });

        match tokio::time::timeout(RUN_TIME_BUDGET, job).await {
            Ok(joined) => joined.map_err(|error| {
                ApplicationError::InternalError(format!("Regex task failed: {error}"))
            }),
            Err(_) => Err(ApplicationError::ValidationError(format!(
                "Regex run exceeded its {} second budget; check the script patterns for catastrophic backtracking",
                RUN_TIME_BUDGET.as_secs()
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service() -> RegexService {
        RegexService::new(Arc::new(BasicMacroExpander))
    }

    fn script(name: &str, find: &str, replace: &str) -> RegexScript {
        serde_json::from_value(serde_json::json!({
            "scriptName": name,
            "findRegex": find,
            "replaceString": replace,
            "placement": 2,
            "markdownOnly": true,
            "promptOnly": true
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn applies_the_scripts_and_reports_each_one() {
        let scripts = Arc::new(vec![
            script("swap", "/old/g", "new"),
            script("names", "/x/", "{{char}} greets {{user}}"),
        ]);
        let outcome = service()
            .apply(
                scripts,
                RegexRequest::display("old x old", RegexPlacement::AiOutput, Some(0))
                    .named(Some("Alice"), Some("Bob")),
            )
            .await
            .expect("run");
        assert_eq!(outcome.text, "new Alice greets Bob new");
        assert_eq!(outcome.runs.len(), 2);
        assert!(matches!(&outcome.runs[0].state, RunState::Applied { replacements: 2 }));
    }

    #[tokio::test]
    async fn prompt_requests_use_the_prompt_side_of_the_rules() {
        let mut only_display = script("display", "/a/", "b");
        only_display.prompt_only = false;
        let scripts = Arc::new(vec![only_display]);
        let outcome = service()
            .apply(Arc::clone(&scripts), RegexRequest::prompt("a", RegexPlacement::AiOutput, 0))
            .await
            .expect("run");
        assert_eq!(outcome.text, "a");
        assert!(matches!(&outcome.runs[0].state, RunState::NotActive { .. }));

        let outcome = service()
            .apply(scripts, RegexRequest::display("a", RegexPlacement::AiOutput, Some(0)))
            .await
            .expect("run");
        assert_eq!(outcome.text, "b");
    }
}
