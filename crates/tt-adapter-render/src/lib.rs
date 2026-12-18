//! Markdown to safe HTML for chat messages, with the conventions the legacy
//! frontend's renderer had.
//!
//! The stages, in order:
//!
//! 1. [`prepare`]: text tweaks before Markdown — a scene break (`---`) that
//!    follows a paragraph stays a horizontal rule instead of turning the
//!    paragraph into a heading, `\\begin{align*}` / `\\end{align*}` become
//!    `$$`, and quoted speech is wrapped in `<q>` so the page can style it.
//! 2. [`markdown`]: CommonMark with tables, strikethrough, autolinks and a
//!    line break for every newline; raw HTML passes through.
//! 3. [`code_blocks`]: every fenced block that holds an HTML document gets
//!    `data-render="html"`, the mark the status-bar runtime keys on.
//! 4. [`sanitize`]: scripts, event handlers and the like are removed; inline
//!    SVG, `style` attributes and `<style>` blocks stay, because cards and
//!    status bars are written with them.

pub mod code_blocks;
pub mod markdown;
pub mod prepare;
pub mod quotes;
pub mod sanitize;

use tt_ports::rendering::MessageHtmlRenderer;

/// Stateless and cheap to share; hold one for the process.
#[derive(Debug, Clone, Copy, Default)]
pub struct MessageRenderer;

impl MessageHtmlRenderer for MessageRenderer {
    fn render(&self, markdown: &str) -> String {
        let prepared = prepare::prepare(markdown);
        let html = markdown::to_html(&prepared);
        let html = code_blocks::mark_html_blocks(&html);
        sanitize::sanitize(&html)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(markdown: &str) -> String {
        MessageRenderer.render(markdown)
    }

    #[test]
    fn markdown_basics_come_out_as_html() {
        let html = render("Hello **world**");
        assert!(html.contains("<strong>world</strong>"), "{html}");
        let html = render("a\nb");
        assert!(html.contains("<br />"), "every newline is a line break, as the legacy frontend rendered it: {html}");
        assert!(render("# Title").contains("<h1>Title</h1>"));
        let html = render("| a | b |\n| - | - |\n| 1 | 2 |");
        assert!(html.contains("<table>") && html.contains("<th>a</th>") && html.contains("<td>2</td>"), "{html}");
    }

    #[test]
    fn a_scene_break_stays_a_rule() {
        let html = render("The end.\n---\nLater");
        assert!(html.contains("<hr />") && !html.contains("<h2>"), "{html}");
    }

    #[test]
    fn quoted_speech_is_marked_and_code_is_left_alone() {
        let html = render("She said \"hello\".");
        assert!(html.contains("<q>&quot;hello&quot;</q>"), "{html}");
        let html = render("“curly” and 「corner」");
        assert!(html.contains("<q>“curly”</q>") && html.contains("<q>「corner」</q>"), "{html}");
        let html = render("`\"code\"`");
        assert!(html.contains("<code>&quot;code&quot;</code>") && !html.contains("<q>"), "{html}");
    }

    #[test]
    fn an_html_code_block_is_marked_and_its_source_kept() {
        let html = render("```html\n<!doctype html><html><body>Hi</body></html>\n```");
        assert!(html.contains("<pre lang=\"html\" data-render=\"html\"><code>"), "{html}");
        assert!(html.contains("&lt;!doctype html&gt;"), "the source stays escaped text: {html}");

        let untagged = render("```\n<html><body>Hi</body></html>\n```");
        assert!(untagged.contains("data-render=\"html\""), "{untagged}");

        let rust = render("```rust\nfn main() {}\n```");
        assert!(!rust.contains("data-render"), "{rust}");
    }

    #[test]
    fn scripts_never_survive_but_formatting_does() {
        let html = render("<div style=\"color:red\" class=\"card\" onclick=\"evil()\">Hi</div><script>evil()</script>");
        assert!(html.contains("<div style=\"color:red\" class=\"card\">Hi</div>"), "{html}");
        assert!(!html.contains("onclick"), "{html}");
        assert!(!html.contains("<script"), "{html}");
    }

    #[test]
    fn style_blocks_and_inline_svg_stay() {
        let html = render("<style>.card { color: red }</style><svg viewBox=\"0 0 10 10\"><circle cx=\"5\" cy=\"5\" r=\"4\" /></svg>");
        assert!(html.contains("<style>.card { color: red }</style>"), "{html}");
        assert!(html.contains("<svg"), "{html}");
        assert!(html.contains("<circle"), "{html}");
        assert!(html.contains("r=\"4\""), "{html}");
    }

    #[test]
    fn links_get_a_safe_rel() {
        let html = render("[site](https://example.com) ![pic](/img/a.png)");
        assert!(html.contains("href=\"https://example.com\"") && html.contains("rel=\"noopener noreferrer\""), "{html}");
        assert!(html.contains("src=\"/img/a.png\""), "{html}");
    }
}
