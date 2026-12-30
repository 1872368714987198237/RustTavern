//! Host adapters for `/api/v1/generation/*`: the SSE/event sink and the
//! in-process Pi tool executor.

use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use serde_json::Value;
use tt_application::errors::ApplicationError;
use tt_application::services::chat_state_service::{self, ChatInteractiveState};
use tt_application::services::generation::{
    GenerationEvent, GenerationSink, ToolCall, ToolCallOutcome, ToolExecutor,
};
use tt_application::services::pi_tools::{self, PiToolContext};
use tt_domain::models::chat::ChatMessage;

use super::GenerationStartRequest;
use crate::app::AppState;
use crate::app::events::EventBus;
use crate::server::api::{interactive, sync_events};
use crate::server::router::ServerState;
use crate::server::stream::StreamSink;

/// One frame of the stream and the event feed: the registry carries the
/// pre-serialized frame, the bus the named event.
pub(super) struct HostGenerationSink {
    pub(super) stream: StreamSink,
    pub(super) events: Arc<EventBus>,
    pub(super) app_state: Option<Arc<AppState>>,
}

impl GenerationSink for HostGenerationSink {
    fn emit(&self, event: &GenerationEvent) {
        let _ = self.stream.send(event);
    }

    fn publish(&self, event: &str, payload: &Value) {
        self.events.publish(event, payload.clone());
    }

    fn resource_changed(&self, resource: &str, action: &str, target: Option<&str>, client_id: Option<&str>) {
        if let Some(state) = self.app_state.as_deref() {
            sync_events::publish_resource_changed_with_client(
                state,
                resource,
                action,
                target,
                client_id.map(str::to_string),
            );
        }
    }
}

/// Opens the SSE stream and event sink for one generation. Shared with the
/// side-by-side compare endpoint so its streams replay like any other.
pub(crate) async fn open_generation_sink(
    server: &ServerState,
    generation_id: &str,
) -> Arc<dyn GenerationSink> {
    Arc::new(HostGenerationSink {
        stream: server.streams.open(generation_id).await,
        events: Arc::clone(&server.events),
        app_state: None,
    })
}

/// Executes the built-in Pi tools against the chat's interactive state and
/// persists whatever they changed when the generation ends.
pub(super) struct HostPiToolExecutor {
    pub(super) interactive: Mutex<ChatInteractiveState>,
    /// Every `update_state` patch applied during the tool loop, replayed on
    /// the latest persisted state in `finish()`.
    pub(super) patch_log: Mutex<Vec<(Value, String)>>,
    /// Events that entered the prompt; consumed only after a successful reply.
    pub(super) pending_event_ids: Vec<String>,
    pub(super) messages: Vec<ChatMessage>,
    pub(super) state: Arc<AppState>,
    pub(super) events: Arc<EventBus>,
    pub(super) character: String,
    pub(super) chat: String,
    pub(super) enabled: Vec<String>,
}

impl HostPiToolExecutor {
    fn lock_interactive(&self) -> std::sync::MutexGuard<'_, ChatInteractiveState> {
        self.interactive.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl ToolExecutor for HostPiToolExecutor {
    fn tool_schemas(&self) -> Vec<Value> {
        pi_tools::openai_tool_schemas(&self.enabled)
    }

    fn is_local(&self, name: &str) -> bool {
        self.enabled.iter().any(|enabled| enabled == name)
    }

    async fn execute_local(&self, call: &ToolCall) -> ToolCallOutcome {
        let name = call.name.as_deref().unwrap_or_default();
        let arguments: Value = if call.arguments.trim().is_empty() {
            Value::Object(Default::default())
        } else {
            match serde_json::from_str(&call.arguments) {
                Ok(value) => value,
                Err(error) => {
                    return ToolCallOutcome {
                        ok: false,
                        content: format!("invalid tool arguments JSON: {error}"),
                        data: Value::Null,
                        card_kind: None,
                    };
                }
            }
        };
        let mut interactive = self.lock_interactive();
        let mut context = PiToolContext::new(&mut interactive, &self.messages);
        let output = pi_tools::execute_builtin(name, &arguments, &mut context);
        if output.ok
            && name == "update_state"
            && let Some(patch) = arguments.get("patch").filter(|value| value.is_object())
        {
            let reason = arguments
                .get("reason")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .unwrap_or("update_state")
                .to_string();
            self.patch_log
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((patch.clone(), reason));
        }
        ToolCallOutcome {
            ok: output.ok,
            content: output.content,
            data: output.data,
            card_kind: output.card_kind,
        }
    }

    async fn finish(&self) -> Result<(), ApplicationError> {
        let patches: Vec<(Value, String)> =
            std::mem::take(&mut *self.patch_log.lock().unwrap_or_else(PoisonError::into_inner));
        if patches.is_empty() && self.pending_event_ids.is_empty() {
            return Ok(());
        }
        // Re-read the latest chat and replay only our logged patches and
        // events onto it, so concurrent state updates are never overwritten.
        let metadata = self
            .state
            .services
            .chat_service
            .get_character_chat_metadata(&self.character, &self.chat)
            .await?;
        let mut interactive = interactive::interactive_state_from_metadata(&metadata);
        let mut changed = false;
        for (patch, reason) in patches {
            let before_version = interactive.version;
            chat_state_service::apply_state_patch(
                &mut interactive,
                &patch,
                reason,
                "pi_tool".to_string(),
            );
            changed |= interactive.version != before_version;
        }
        if !self.pending_event_ids.is_empty() {
            let consumed = chat_state_service::consume_widget_events(
                &mut interactive,
                Some(&self.pending_event_ids),
            );
            changed |= !consumed.is_empty();
        }
        if !changed {
            return Ok(());
        }
        interactive::persist_interactive_state(&self.state, &self.character, &self.chat, &interactive)
            .await?;
        interactive::publish_state_updated(
            &self.events,
            &self.character,
            &self.chat,
            &interactive,
        );
        Ok(())
    }
}

pub(super) fn pending_widget_event_ids(metadata: &Value) -> Vec<String> {
    interactive::interactive_state_from_metadata(metadata)
        .widget_events
        .into_iter()
        .filter(|event| !event.consumed)
        .map(|event| event.id)
        .collect()
}

/// The built-in tools a start request turns on.
pub(super) fn resolve_enabled_tools(request: &GenerationStartRequest) -> Vec<String> {
    if request.enable_tools == Some(false) {
        return Vec::new();
    }
    let requested: Vec<String> = request
        .enabled_tools
        .iter()
        .flatten()
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect();
    if requested.is_empty() {
        if request.enable_tools == Some(true) {
            return pi_tools::BUILTIN_TOOL_NAMES
                .iter()
                .map(|name| (*name).to_string())
                .collect();
        }
        return Vec::new();
    }
    requested
        .into_iter()
        .filter(|name| pi_tools::BUILTIN_TOOL_NAMES.contains(&name.as_str()))
        .collect()
}
