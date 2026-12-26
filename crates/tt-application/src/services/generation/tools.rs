//! Tool calls during a streaming generation: local executors and delegated
//! host extensions.
//!
//! A [`ToolExecutor`] advertises its local tools, runs the calls that are
//! local to the backend, and persists whatever those calls changed when the
//! generation ends. Calls that are not local are delegated to the host: the
//! generation emits [`super::machine::GenerationEvent::ToolCallRequest`] and
//! waits for [`super::GenerationService::submit_tool_result`] to settle it.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use super::machine::ToolCall;
use crate::errors::ApplicationError;

/// The result of one executed tool call.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ToolCallOutcome {
    pub ok: bool,
    pub content: String,
    pub data: Value,
    pub card_kind: Option<String>,
}

/// One tool call and its result, stored with the reply.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ToolRunRecord {
    pub call_id: String,
    pub name: String,
    pub arguments: String,
    pub ok: bool,
    pub content: String,
    pub data: Value,
    pub card_kind: Option<String>,
}

/// The tool runner a generation asks before and during its stream.
#[async_trait]
pub trait ToolExecutor: Send + Sync {
    /// OpenAI-format function tools the executor offers locally.
    fn tool_schemas(&self) -> Vec<Value>;

    /// Whether the executor handles a call with this name itself. Anything
    /// else is delegated to the host.
    fn is_local(&self, name: &str) -> bool;

    /// Executes one local call.
    async fn execute_local(&self, call: &ToolCall) -> ToolCallOutcome;

    /// Persists whatever the local calls changed in the chat state.
    async fn finish(&self) -> Result<(), ApplicationError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn tool_types_round_trip_as_json() {
        let outcome = ToolCallOutcome {
            ok: true,
            content: "15".to_string(),
            data: json!({ "total": 15 }),
            card_kind: Some("dice".to_string()),
        };
        let encoded = serde_json::to_value(&outcome).expect("outcome serializes");
        assert_eq!(
            encoded,
            json!({
                "ok": true,
                "content": "15",
                "data": { "total": 15 },
                "card_kind": "dice"
            })
        );
        let decoded: ToolCallOutcome = serde_json::from_value(encoded).expect("outcome deserializes");
        assert_eq!(decoded, outcome);

        let record = ToolRunRecord {
            call_id: "call_1".to_string(),
            name: "roll_dice".to_string(),
            arguments: "{\"sides\":20}".to_string(),
            ok: true,
            content: "15".to_string(),
            data: json!({ "total": 15 }),
            card_kind: Some("dice".to_string()),
        };
        let encoded = serde_json::to_value(&record).expect("record serializes");
        let decoded: ToolRunRecord = serde_json::from_value(encoded).expect("record deserializes");
        assert_eq!(decoded, record);
    }

    struct NoopTools;

    #[async_trait]
    impl ToolExecutor for NoopTools {
        fn tool_schemas(&self) -> Vec<Value> {
            Vec::new()
        }

        fn is_local(&self, _name: &str) -> bool {
            false
        }

        async fn execute_local(&self, _call: &ToolCall) -> ToolCallOutcome {
            ToolCallOutcome { ok: false, content: String::new(), data: Value::Null, card_kind: None }
        }
    }

    #[tokio::test]
    async fn finish_defaults_to_success() {
        assert!(NoopTools.finish().await.is_ok());
    }
}
