//! Turning message text into the HTML a chat page shows.
//!
//! Markdown rendering and HTML sanitising need libraries that belong behind
//! an adapter, so the application layer sees only this trait. The pipeline
//! around it — regex display rules before, code-block marking and caching —
//! is application logic and lives in `tt-application`.

/// Markdown with raw HTML in, safe HTML out.
pub trait MessageHtmlRenderer: Send + Sync {
    /// Renders one message. The result may contain raw HTML the user wrote
    /// (a card's formatting, a status block) but nothing that executes
    /// scripts, and every `fenced code block` that holds a whole HTML
    /// document carries `data-render="html"` so the frontend can run it.
    fn render(&self, markdown: &str) -> String;
}
