//! Built-in Pi micro-tools and their executor.
//!
//! Tools are executed synchronously against the chat's interactive state and
//! message list; callers persist the state when `ctx.state_changed` is set.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use tt_domain::models::chat::ChatMessage;

use crate::services::chat_state_service::ChatInteractiveState;

mod builtin;

pub use self::builtin::execute_builtin;

pub const BUILTIN_TOOL_NAMES: [&str; 5] = [
    "roll_dice",
    "get_state",
    "update_state",
    "recall_chat",
    "calc",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct PiToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct PiToolRunRecord {
    pub call_id: String,
    pub name: String,
    pub arguments: String,
    pub ok: bool,
    pub content: String,
    pub data: Value,
    pub card_kind: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct PiToolOutput {
    pub ok: bool,
    pub content: String,
    pub data: Value,
    pub card_kind: Option<String>,
}

pub struct PiToolContext<'a> {
    pub interactive: &'a mut ChatInteractiveState,
    pub messages: &'a [ChatMessage],
    pub state_changed: bool,
}

impl<'a> PiToolContext<'a> {
    pub fn new(interactive: &'a mut ChatInteractiveState, messages: &'a [ChatMessage]) -> Self {
        Self {
            interactive,
            messages,
            state_changed: false,
        }
    }
}

/// List the built-in tool definitions in canonical order.
pub fn list_builtin_definitions() -> Vec<PiToolDefinition> {
    let source = "builtin".to_string();
    vec![
        PiToolDefinition {
            name: "roll_dice".to_string(),
            description: "Roll tabletop dice (TRPG/D&D/COC). Supports NdS, +/-, keep/drop (kh/kl/dl/dh), adv/dis shorthands, exploding '!', DC and COC roll-under checks.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "formula": {
                        "type": "string",
                        "description": "Dice expression such as 1d20+5, 2d20kh1, adv+3, 3d6!, or a bare number."
                    },
                    "label": { "type": "string", "description": "Optional check label, e.g. 感知检定." },
                    "dc": { "type": "integer", "description": "Optional DC for a pass/fail check." },
                    "target_under": { "type": "integer", "description": "Optional COC d100 roll-under target." },
                    "secret": { "type": "boolean", "description": "Hide the roll from players when true." }
                },
                "required": ["formula"],
                "additionalProperties": false
            }),
            source: source.clone(),
        },
        PiToolDefinition {
            name: "get_state".to_string(),
            description: "Read the chat's structured interactive state and version.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            source: source.clone(),
        },
        PiToolDefinition {
            name: "update_state".to_string(),
            description: "Apply an RFC 7396 JSON Merge Patch to the chat's structured interactive state; nested objects merge and null deletes a key.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "patch": { "type": "object", "description": "JSON Merge Patch applied to the current state." },
                    "reason": { "type": "string", "description": "Why the state changed." }
                },
                "required": ["patch"],
                "additionalProperties": false
            }),
            source: source.clone(),
        },
        PiToolDefinition {
            name: "recall_chat".to_string(),
            description: "Search earlier chat history with local BM25 recall (CJK and English); returns matching messages and concise excerpts.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Text to search for in earlier messages." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 20, "description": "Maximum number of hits (default 5)." }
                },
                "required": ["query"],
                "additionalProperties": false
            }),
            source: source.clone(),
        },
        PiToolDefinition {
            name: "calc".to_string(),
            description: "Safely evaluate an arithmetic expression with + - * / % ^, parentheses, and min/max/floor/ceil/round/abs.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "expression": { "type": "string", "description": "Arithmetic expression, e.g. (2+3)*4 or max(1, 2^3)." }
                },
                "required": ["expression"],
                "additionalProperties": false
            }),
            source,
        },
    ]
}

/// Build OpenAI function-calling schemas for the enabled built-in tools.
pub fn openai_tool_schemas(enabled: &[String]) -> Vec<Value> {
    list_builtin_definitions()
        .into_iter()
        .filter(|definition| enabled.iter().any(|name| name == &definition.name))
        .map(|definition| {
            json!({
                "type": "function",
                "function": {
                    "name": definition.name,
                    "description": definition.description,
                    "parameters": definition.parameters,
                }
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
