//! One stored message becomes the HTML the page shows — and the text it
//! shows, which the regex rules may have changed.
//!
//! The order is the one the legacy frontend used, because a rule that turns
//! model output into an HTML block has to run before Markdown:
//!
//! 1. Display rules, on the raw text.
//! 2. Markdown to safe HTML, through the rendering port.
//! 3. Display rules that asked for the HTML stage (this backend's extension).
//!
//! The first message of a chat and system messages skip the rules, as they
//! always did. Nothing here writes: the stored message stays as it is.

use std::sync::Arc;

use serde::Serialize;
use tt_domain::models::regex_script::{RegexPlacement, RegexScript, RegexStage, RegexTarget};
use tt_ports::rendering::MessageHtmlRenderer;

use crate::errors::ApplicationError;
use crate::services::regex_service::{MacroExpander, RegexRequest, RegexService, ScriptRun};

pub struct MessageRenderer {
    regex: Arc<RegexService>,
    html: Arc<dyn MessageHtmlRenderer>,
}

/// One message to render.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderRequest {
    /// What the message says: its display text when it has one, else its text.
    pub text: String,
    pub placement: RegexPlacement,
    /// Distance from the newest message that is not a system message (`0` is
    /// that newest one). `None` for system messages: no depth window.
    pub depth: Option<usize>,
    /// The first message of the chat, which skips the rules.
    pub is_first: bool,
    /// System messages skip the rules too.
    pub is_system: bool,
    /// `true` while the reply streams into its final place.
    pub streaming: bool,
    /// The open character; fills `{{char}}`.
    pub character_name: Option<String>,
    pub user_name: Option<String>,
    /// Who wrote this message; only trim strings may name them.
    pub author_name: Option<String>,
    /// The macros of this operation, shared with the regex rules.
    pub macros: Option<Arc<dyn MacroExpander>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RenderedMessage {
    /// Safe HTML for the page. HTML documents in code blocks carry
    /// `data-render="html"`.
    pub html: String,
    /// The text after the rules ran; what the page shows, before Markdown.
    pub text: String,
    /// What each rule did, in order.
    pub runs: Vec<ScriptRun>,
    /// `false` when the message skipped the rules (first message or system
    /// message). An empty rule set still counts as running the rules pass.
    pub rules_applied: bool,
}

/// What both passes of the rules share.
struct Names {
    character_name: Option<String>,
    user_name: Option<String>,
    author_name: Option<String>,
    macros: Option<Arc<dyn MacroExpander>>,
}

impl Names {
    fn request(&self, text: String, stage: RegexStage, shape: RequestShape) -> RegexRequest {
        RegexRequest {
            text,
            placement: shape.placement,
            target: RegexTarget::Display,
            stage,
            depth: shape.depth,
            streaming: shape.streaming,
            character_name: self.character_name.clone(),
            user_name: self.user_name.clone(),
            author_name: self.author_name.clone(),
            macros: self.macros.clone(),
        }
    }
}

/// The parts of a request that are plain values.
#[derive(Debug, Clone, Copy)]
struct RequestShape {
    placement: RegexPlacement,
    depth: Option<usize>,
    streaming: bool,
}

impl MessageRenderer {
    pub fn new(regex: Arc<RegexService>, html: Arc<dyn MessageHtmlRenderer>) -> Self {
        Self { regex, html }
    }

    /// Renders one message under the scripts that apply to its chat.
    pub async fn render(
        &self,
        scripts: Arc<Vec<RegexScript>>,
        request: RenderRequest,
    ) -> Result<RenderedMessage, ApplicationError> {
        if request.is_first || request.is_system {
            let html = self.html.render(&request.text);
            return Ok(RenderedMessage {
                html,
                text: request.text,
                runs: Vec::new(),
                rules_applied: false,
            });
        }

        if scripts.is_empty() {
            let html = self.html.render(&request.text);
            return Ok(RenderedMessage {
                html,
                text: request.text,
                runs: Vec::new(),
                rules_applied: true,
            });
        }

        let RenderRequest {
            text,
            placement,
            depth,
            is_first: _,
            is_system: _,
            streaming,
            character_name,
            user_name,
            author_name,
            macros,
        } = request;
        let names = Names {
            character_name,
            user_name,
            author_name,
            macros,
        };
        let shape = RequestShape {
            placement,
            depth,
            streaming,
        };

        // Rules written for the text stage; the HTML-stage ones wait for the
        // rendered fragment below, and are reported once, there.
        let text_scripts: Vec<RegexScript> = scripts
            .iter()
            .filter(|script| script.x_tauritavern.stage == RegexStage::Text)
            .cloned()
            .collect();
        let outcome = self
            .regex
            .apply(Arc::new(text_scripts), names.request(text, RegexStage::Text, shape))
            .await?;
        let mut html = self.html.render(&outcome.text);

        // Rules written for the HTML stage see the rendered page fragment.
        let html_scripts: Vec<RegexScript> = scripts
            .iter()
            .filter(|script| script.markdown_only && script.x_tauritavern.stage == RegexStage::Html)
            .cloned()
            .collect();
        let mut runs = outcome.runs;
        if !html_scripts.is_empty() {
            let html_outcome = self
                .regex
                .apply(Arc::new(html_scripts), names.request(html, RegexStage::Html, shape))
                .await?;
            html = html_outcome.text;
            runs.extend(html_outcome.runs);
        }

        Ok(RenderedMessage {
            html,
            text: outcome.text,
            runs,
            rules_applied: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::services::regex_service::{BasicMacroExpander, RunState};

    use super::*;

    /// Stands in for the Markdown adapter: wraps the text, so tests can see
    /// what reached it.
    struct FakeHtml;

    impl MessageHtmlRenderer for FakeHtml {
        fn render(&self, markdown: &str) -> String {
            format!("<p>{markdown}</p>")
        }
    }

    fn renderer() -> MessageRenderer {
        let regex = Arc::new(RegexService::new(Arc::new(BasicMacroExpander)));
        MessageRenderer::new(regex, Arc::new(FakeHtml))
    }

    fn script(name: &str, find: &str, replace: &str, stage: Option<RegexStage>) -> RegexScript {
        let mut value = serde_json::json!({
            "scriptName": name,
            "findRegex": find,
            "replaceString": replace,
            "placement": 2,
            "markdownOnly": true
        });
        if let Some(stage) = stage {
            value["xTauritavern"] = serde_json::json!({ "stage": stage });
        }
        serde_json::from_value(value).unwrap()
    }

    fn request(text: &str) -> RenderRequest {
        RenderRequest {
            text: text.to_string(),
            placement: RegexPlacement::AiOutput,
            depth: Some(0),
            is_first: false,
            is_system: false,
            streaming: false,
            character_name: None,
            user_name: None,
            author_name: None,
            macros: None,
        }
    }

    #[tokio::test]
    async fn display_rules_run_before_markdown() {
        let scripts = Arc::new(vec![script("wrap", "/hi/", "<b>hi</b>", None)]);
        let rendered = renderer().render(scripts, request("hi there")).await.unwrap();
        assert_eq!(rendered.html, "<p><b>hi</b> there</p>");
        assert_eq!(rendered.text, "<b>hi</b> there");
        assert!(rendered.rules_applied);
        assert_eq!(rendered.runs.len(), 1);
    }

    #[tokio::test]
    async fn html_stage_rules_see_the_rendered_fragment() {
        let scripts = Arc::new(vec![
            script("text", "/hi/", "bye", None),
            script("html", "/<p>/", "<div>", Some(RegexStage::Html)),
        ]);
        let rendered = renderer().render(scripts, request("hi")).await.unwrap();
        assert_eq!(rendered.text, "bye");
        assert_eq!(rendered.html, "<div>bye</p>");
        let names: Vec<&str> = rendered.runs.iter().map(|run| run.name.as_str()).collect();
        assert_eq!(names, ["text", "html"]);
    }

    #[tokio::test]
    async fn the_first_message_and_system_messages_skip_the_rules() {
        let scripts = Arc::new(vec![script("wrap", "/hi/", "<b>hi</b>", None)]);
        let mut first = request("hi");
        first.is_first = true;
        let rendered = renderer().render(Arc::clone(&scripts), first).await.unwrap();
        assert_eq!(rendered.html, "<p>hi</p>");
        assert!(!rendered.rules_applied);

        let mut system = request("hi");
        system.is_system = true;
        system.depth = None;
        let rendered = renderer().render(Arc::clone(&scripts), system).await.unwrap();
        assert_eq!(rendered.html, "<p>hi</p>");
        assert!(!rendered.rules_applied);
    }

    #[tokio::test]
    async fn an_empty_rule_set_still_counts_as_a_rules_pass() {
        let rendered = renderer().render(Arc::new(Vec::new()), request("hi")).await.unwrap();
        assert_eq!(rendered.html, "<p>hi</p>");
        assert_eq!(rendered.text, "hi");
        assert!(rendered.runs.is_empty());
        assert!(rendered.rules_applied);
    }

    #[tokio::test]
    async fn what_the_rules_did_is_reported_with_the_message() {
        let scripts = Arc::new(vec![script("quiet", "/zzz/", "x", None)]);
        let rendered = renderer().render(scripts, request("hi")).await.unwrap();
        assert_eq!(rendered.runs[0].name, "quiet");
        assert!(matches!(&rendered.runs[0].state, RunState::Unmatched));
        let json = serde_json::to_value(&rendered).unwrap();
        assert_eq!(json["rules_applied"], serde_json::json!(true));
    }

    #[test]
    fn both_passes_carry_the_same_names_and_shape() {
        let names = Names {
            character_name: Some("Alice".to_string()),
            user_name: Some("Bob".to_string()),
            author_name: None,
            macros: None,
        };
        let shape = RequestShape {
            placement: RegexPlacement::UserInput,
            depth: Some(3),
            streaming: true,
        };
        let first = names.request("a".to_string(), RegexStage::Text, shape);
        let second = names.request("<p>a</p>".to_string(), RegexStage::Html, shape);
        assert_eq!(first.stage, RegexStage::Text);
        assert_eq!(second.stage, RegexStage::Html);
        assert_eq!(second.text, "<p>a</p>");
        assert_eq!(second.placement, RegexPlacement::UserInput);
        assert_eq!((second.depth, second.streaming), (Some(3), true));
        assert_eq!(second.character_name.as_deref(), Some("Alice"));
        assert_eq!(second.user_name.as_deref(), Some("Bob"));
        assert_eq!(first.target, RegexTarget::Display);
    }
}
