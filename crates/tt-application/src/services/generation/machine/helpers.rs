//! Presentation helpers around a generation: legacy timestamp formatting,
//! HTML render throttling, and the last-render cache.

use std::time::Instant;

use tt_domain::models::chat::message_date_format;

use super::GenerationResult;

impl GenerationResult {
    /// SillyTavern's `gen_started` / `gen_finished`: a Date, serialised.
    pub fn gen_started(&self) -> String {
        self.started.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    }

    pub fn gen_finished(&self) -> String {
        self.finished.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    }

    /// The `send_date` of the reply, in SillyTavern's format.
    pub fn send_date(&self) -> String {
        message_date_format(self.finished)
    }
}

/// Renders at most one `html` frame per interval, plus the final one.
///
/// Chunks arrive at network pace; re-rendering a whole message per chunk is
/// wasted work nobody sees. The shell asks [`Self::due`] on every delta and
/// renders when it says so, and always renders once more at the end.
#[derive(Debug)]
pub struct HtmlThrottle {
    interval: std::time::Duration,
    last_render: Option<Instant>,
}

impl HtmlThrottle {
    pub fn new(interval: std::time::Duration) -> Self {
        Self { interval, last_render: None }
    }

    pub fn due(&self, now: Instant) -> bool {
        self.last_render.is_none_or(|last| now.duration_since(last) >= self.interval)
    }

    pub fn rendered(&mut self, now: Instant) {
        self.last_render = Some(now);
    }
}

/// The last render, so a tick whose text did not change reuses the HTML.
///
/// Streaming text only grows by appending, so the cached prefix is either
/// the whole text (a tick without new text) or no match at all.
#[derive(Debug, Default)]
pub struct RenderCache {
    text: String,
    html: String,
}

impl RenderCache {
    pub fn get(&self, text: &str) -> Option<&str> {
        (self.text == text).then_some(self.html.as_str())
    }

    pub fn put(&mut self, text: &str, html: String) {
        self.text = text.to_string();
        self.html = html;
    }
}
