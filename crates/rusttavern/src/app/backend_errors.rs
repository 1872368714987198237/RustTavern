use serde::Serialize;

use crate::app::events::EventBus;

pub const BACKEND_ERROR_EVENT: &str = "rusttavern-backend-error";

#[derive(Clone, Serialize)]
struct BackendErrorEventPayload {
    message: String,
}

pub struct BackendErrorHub {
    events: std::sync::Arc<EventBus>,
}

impl BackendErrorHub {
    pub fn new(events: std::sync::Arc<EventBus>) -> Self {
        Self { events }
    }

    pub fn emit_or_queue(&self, message: String) {
        let normalized = message.trim();
        if normalized.is_empty() {
            return;
        }
        self.events.publish(
            BACKEND_ERROR_EVENT,
            BackendErrorEventPayload {
                message: normalized.to_string(),
            },
        );
    }
}
