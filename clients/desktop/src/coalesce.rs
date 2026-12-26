//! 60 Hz-capped coalescing for SSE generation streams.
//!
//! Tokens can arrive hundreds of times a second. Updating the in-memory reply
//! on every frame is cheap; asking GPUI to redraw on every frame is not. This
//! state machine allows at most one redraw request per [`FLUSH_INTERVAL_MS`]
//! (~30 fps, comfortably under the user's 60 Hz monitor) and stops as soon as
//! the generation ends. Nothing here runs while idle.

/// Minimum gap between two foreground redraw requests (≈30 fps).
pub const FLUSH_INTERVAL_MS: u64 = 33;

/// What the view should do after a coalescer step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Coalesce {
    /// Call `cx.notify()` now.
    NotifyNow,
    /// Data changed; arm one timer for `due_ms` (monotonic milliseconds).
    Wait { due_ms: u64 },
    /// Nothing active and nothing dirty.
    Idle,
}

#[derive(Debug, Default)]
pub struct StreamCoalescer {
    active: bool,
    dirty: bool,
    last_notify_ms: Option<u64>,
}

impl StreamCoalescer {
    pub fn new() -> Self {
        Self::default()
    }

    /// A stream frame landed at `now_ms`. Coalesces redraws to one per 33 ms.
    pub fn on_frame(&mut self, now_ms: u64) -> Coalesce {
        self.active = true;
        match self.last_notify_ms {
            Some(last) if now_ms.saturating_sub(last) < FLUSH_INTERVAL_MS => {
                self.dirty = true;
                Coalesce::Wait {
                    due_ms: last + FLUSH_INTERVAL_MS,
                }
            }
            _ => {
                self.last_notify_ms = Some(now_ms);
                self.dirty = false;
                Coalesce::NotifyNow
            }
        }
    }

    /// The flush timer fired at `now_ms`.
    pub fn on_timer(&mut self, now_ms: u64) -> Coalesce {
        if !self.active || !self.dirty {
            return Coalesce::Idle;
        }
        if let Some(last) = self.last_notify_ms
            && now_ms < last + FLUSH_INTERVAL_MS
        {
            return Coalesce::Wait {
                due_ms: last + FLUSH_INTERVAL_MS,
            };
        }
        self.last_notify_ms = Some(now_ms);
        self.dirty = false;
        Coalesce::NotifyNow
    }

    /// The generation ended: cancel any pending flush.
    pub fn stop(&mut self) {
        self.active = false;
        self.dirty = false;
        self.last_notify_ms = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_of_tokens_redraws_at_most_once_per_33ms() {
        let mut c = StreamCoalescer::new();
        // First frame draws immediately.
        assert_eq!(c.on_frame(1_000), Coalesce::NotifyNow);
        // The next 100 tokens inside the same 33 ms window only arm the timer.
        for ms in [1001, 1005, 1010, 1020, 1032] {
            assert_eq!(
                c.on_frame(ms),
                Coalesce::Wait { due_ms: 1_033 },
                "frame at {ms}ms must wait for the window"
            );
        }
        // The timer at the due time draws once.
        assert_eq!(c.on_timer(1_033), Coalesce::NotifyNow);
        // A timer with nothing dirty does nothing.
        assert_eq!(c.on_timer(1_040), Coalesce::Idle);
        // Frames inside the next window are throttled again.
        assert_eq!(c.on_frame(1_050), Coalesce::Wait { due_ms: 1_066 });
        assert_eq!(c.on_frame(1_065), Coalesce::Wait { due_ms: 1_066 });
        assert_eq!(c.on_timer(1_066), Coalesce::NotifyNow);
        // A window that has fully elapsed draws immediately.
        assert_eq!(c.on_frame(1_120), Coalesce::NotifyNow);
    }

    #[test]
    fn ending_a_stream_cancels_the_pending_flush() {
        let mut c = StreamCoalescer::new();
        assert_eq!(c.on_frame(500), Coalesce::NotifyNow);
        assert_eq!(c.on_frame(510), Coalesce::Wait { due_ms: 533 });
        c.stop();
        assert_eq!(c.on_timer(540), Coalesce::Idle);
        // A fresh stream starts a new window.
        assert_eq!(c.on_frame(600), Coalesce::NotifyNow);
    }
}
