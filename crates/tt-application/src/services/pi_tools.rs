//! Built-in Pi micro-tools and their executor.
//!
//! Tools are executed synchronously against the chat's interactive state and
//! message list; callers persist the state when `ctx.state_changed` is set.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ts_rs::TS;
use tt_domain::dice::{DiceRollOptions, roll_dice};
use tt_domain::models::chat::ChatMessage;

use crate::services::chat_recall_service::{self, RecallQuery};
use crate::services::chat_state_service::{self, ChatInteractiveState};

pub const BUILTIN_TOOL_NAMES: [&str; 5] = [
    "roll_dice",
    "get_state",
    "update_state",
    "recall_chat",
    "calc",
];

const MAX_CALC_DEPTH: usize = 128;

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

/// Execute a built-in tool by name.
pub fn execute_builtin(name: &str, args: &Value, ctx: &mut PiToolContext<'_>) -> PiToolOutput {
    let result = match name {
        "roll_dice" => execute_roll_dice(args),
        "get_state" => execute_get_state(ctx),
        "update_state" => execute_update_state(args, ctx),
        "recall_chat" => execute_recall_chat(args, ctx),
        "calc" => execute_calc(args),
        other => Err(format!("unknown builtin tool '{other}'")),
    };
    match result {
        Ok(output) => output,
        Err(message) => error_output(message),
    }
}

fn error_output(message: String) -> PiToolOutput {
    PiToolOutput {
        ok: false,
        content: message,
        data: Value::Null,
        card_kind: None,
    }
}

fn object_args(args: &Value) -> Result<&Map<String, Value>, String> {
    match args {
        Value::Object(map) => Ok(map),
        _ => Err("tool arguments must be a JSON object".to_string()),
    }
}

fn required_string<'a>(map: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    match map.get(key) {
        Some(Value::String(value)) if !value.trim().is_empty() => Ok(value.as_str()),
        Some(Value::String(_)) => Err(format!("argument '{key}' cannot be empty")),
        Some(_) => Err(format!("argument '{key}' must be a string")),
        None => Err(format!("missing required argument '{key}'")),
    }
}

fn optional_string(map: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(format!("argument '{key}' must be a string")),
    }
}

fn optional_i64(map: &Map<String, Value>, key: &str) -> Result<Option<i64>, String> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => {
            if let Some(value) = number.as_i64() {
                return Ok(Some(value));
            }
            if let Some(value) = number.as_f64() {
                if value.is_finite()
                    && value.fract() == 0.0
                    && value >= i64::MIN as f64
                    && value <= i64::MAX as f64
                {
                    return Ok(Some(value as i64));
                }
                return Err(format!("argument '{key}' must be an integer"));
            }
            Err(format!("argument '{key}' must be an integer"))
        }
        Some(_) => Err(format!("argument '{key}' must be an integer")),
    }
}

fn optional_bool(map: &Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("argument '{key}' must be a boolean")),
    }
}

fn optional_limit(map: &Map<String, Value>) -> Result<Option<usize>, String> {
    match optional_i64(map, "limit")? {
        None => Ok(None),
        Some(value) if value < 0 => Err("argument 'limit' must be non-negative".to_string()),
        Some(value) => usize::try_from(value)
            .map(Some)
            .map_err(|_| "argument 'limit' is out of range".to_string()),
    }
}

fn state_payload(interactive: &ChatInteractiveState) -> Value {
    json!({
        "state": Value::Object(interactive.state.clone()),
        "version": interactive.version,
        "reaction_mode": interactive.reaction_mode,
    })
}

fn execute_roll_dice(args: &Value) -> Result<PiToolOutput, String> {
    let map = object_args(args)?;
    let formula = required_string(map, "formula")?;
    let options = DiceRollOptions {
        label: optional_string(map, "label")?,
        dc: optional_i64(map, "dc")?,
        target_under: optional_i64(map, "target_under")?,
        secret: optional_bool(map, "secret")?.unwrap_or(false),
    };
    let result = roll_dice(formula, &options).map_err(|error| error.to_string())?;
    let data = serde_json::to_value(&result)
        .map_err(|error| format!("failed to serialize dice result: {error}"))?;
    Ok(PiToolOutput {
        ok: true,
        content: result.summary,
        data,
        card_kind: Some("dice".to_string()),
    })
}

fn execute_get_state(ctx: &PiToolContext<'_>) -> Result<PiToolOutput, String> {
    let payload = state_payload(ctx.interactive);
    let content = serde_json::to_string(&payload)
        .map_err(|error| format!("failed to serialize interactive state: {error}"))?;
    Ok(PiToolOutput {
        ok: true,
        content,
        data: payload,
        card_kind: Some("state".to_string()),
    })
}

fn execute_update_state(
    args: &Value,
    ctx: &mut PiToolContext<'_>,
) -> Result<PiToolOutput, String> {
    let map = object_args(args)?;
    let patch = map
        .get("patch")
        .ok_or_else(|| "missing required argument 'patch'".to_string())?;
    if !patch.is_object() {
        return Err("argument 'patch' must be a JSON object".to_string());
    }
    chat_state_service::validate_state_patch(patch)?;
    let reason = optional_string(map, "reason")?
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "update_state".to_string());
    chat_state_service::apply_state_patch(ctx.interactive, patch, reason, "pi_tool".to_string());
    ctx.state_changed = true;
    let payload = state_payload(ctx.interactive);
    let content = serde_json::to_string(&payload)
        .map_err(|error| format!("failed to serialize interactive state: {error}"))?;
    Ok(PiToolOutput {
        ok: true,
        content,
        data: payload,
        card_kind: Some("state".to_string()),
    })
}

fn execute_recall_chat(
    args: &Value,
    ctx: &PiToolContext<'_>,
) -> Result<PiToolOutput, String> {
    let map = object_args(args)?;
    let query = required_string(map, "query")?;
    let limit = optional_limit(map)?;
    let recall_query = RecallQuery {
        query: query.to_string(),
        limit,
        exclude_last: None,
    };
    let hits = chat_recall_service::search_messages(ctx.messages, &recall_query);
    let content = if hits.is_empty() {
        "未找到匹配的历史消息。".to_string()
    } else {
        hits.iter()
            .map(|hit| format!("#[{}] {}: {}", hit.index, hit.author, hit.excerpt))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let data = serde_json::to_value(&hits)
        .map_err(|error| format!("failed to serialize recall hits: {error}"))?;
    Ok(PiToolOutput {
        ok: true,
        content,
        data,
        card_kind: Some("recall".to_string()),
    })
}

fn execute_calc(args: &Value) -> Result<PiToolOutput, String> {
    let map = object_args(args)?;
    let expression = required_string(map, "expression")?;
    let value = evaluate_expression(expression)?;
    let data = json!({ "expression": expression, "value": value });
    Ok(PiToolOutput {
        ok: true,
        content: format_calc_number(value),
        data,
        card_kind: Some("calc".to_string()),
    })
}

fn ensure_finite(value: f64) -> Result<f64, String> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err("numeric result is not finite".to_string())
    }
}

fn format_calc_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// Evaluate an arithmetic expression using a bounded recursive-descent parser.
fn evaluate_expression(input: &str) -> Result<f64, String> {
    if input.trim().is_empty() {
        return Err("expression cannot be empty".to_string());
    }
    let mut parser = CalcParser {
        chars: input.chars().collect(),
        at: 0,
    };
    let value = parser.parse_expr(0)?;
    parser.skip_whitespace();
    if let Some(ch) = parser.chars.get(parser.at) {
        return Err(format!("unexpected character '{ch}'"));
    }
    ensure_finite(value)
}

struct CalcParser {
    chars: Vec<char>,
    at: usize,
}

impl CalcParser {
    fn skip_whitespace(&mut self) {
        while let Some(ch) = self.chars.get(self.at)
            && ch.is_whitespace()
        {
            self.at += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.skip_whitespace();
        self.chars.get(self.at).copied()
    }

    fn bump(&mut self) -> Option<char> {
        self.skip_whitespace();
        let ch = self.chars.get(self.at).copied()?;
        self.at += 1;
        Some(ch)
    }

    fn parse_expr(&mut self, depth: usize) -> Result<f64, String> {
        if depth > MAX_CALC_DEPTH {
            return Err("expression is nested too deeply".to_string());
        }
        let mut value = self.parse_term(depth)?;
        loop {
            match self.peek() {
                Some('+') => {
                    self.at += 1;
                    let rhs = self.parse_term(depth)?;
                    value = ensure_finite(value + rhs)?;
                }
                Some('-') => {
                    self.at += 1;
                    let rhs = self.parse_term(depth)?;
                    value = ensure_finite(value - rhs)?;
                }
                _ => break,
            }
        }
        Ok(value)
    }

    fn parse_term(&mut self, depth: usize) -> Result<f64, String> {
        let mut value = self.parse_unary(depth)?;
        loop {
            match self.peek() {
                Some('*') => {
                    self.at += 1;
                    let rhs = self.parse_unary(depth)?;
                    value = ensure_finite(value * rhs)?;
                }
                Some('/') => {
                    self.at += 1;
                    let rhs = self.parse_unary(depth)?;
                    if rhs == 0.0 {
                        return Err("division by zero".to_string());
                    }
                    value = ensure_finite(value / rhs)?;
                }
                Some('%') => {
                    self.at += 1;
                    let rhs = self.parse_unary(depth)?;
                    if rhs == 0.0 {
                        return Err("modulo by zero".to_string());
                    }
                    value = ensure_finite(value % rhs)?;
                }
                _ => break,
            }
        }
        Ok(value)
    }

    fn parse_unary(&mut self, depth: usize) -> Result<f64, String> {
        if depth > MAX_CALC_DEPTH {
            return Err("expression is nested too deeply".to_string());
        }
        match self.peek() {
            Some('+') => {
                self.at += 1;
                self.parse_unary(depth + 1)
            }
            Some('-') => {
                self.at += 1;
                let value = self.parse_unary(depth + 1)?;
                ensure_finite(-value)
            }
            _ => self.parse_power(depth),
        }
    }

    fn parse_power(&mut self, depth: usize) -> Result<f64, String> {
        let base = self.parse_primary(depth)?;
        if self.peek() == Some('^') {
            self.at += 1;
            let exponent = self.parse_unary(depth + 1)?;
            ensure_finite(base.powf(exponent))
        } else {
            Ok(base)
        }
    }

    fn parse_primary(&mut self, depth: usize) -> Result<f64, String> {
        if depth > MAX_CALC_DEPTH {
            return Err("expression is nested too deeply".to_string());
        }
        let Some(ch) = self.peek() else {
            return Err("unexpected end of expression".to_string());
        };
        if ch == '(' {
            self.at += 1;
            let value = self.parse_expr(depth + 1)?;
            if self.bump() != Some(')') {
                return Err("missing closing parenthesis".to_string());
            }
            Ok(value)
        } else if ch.is_ascii_digit() || ch == '.' {
            self.parse_number()
        } else if ch.is_ascii_alphabetic() || ch == '_' {
            self.parse_function(depth)
        } else {
            Err(format!("unexpected character '{ch}'"))
        }
    }

    fn parse_number(&mut self) -> Result<f64, String> {
        self.skip_whitespace();
        let start = self.at;
        while let Some(ch) = self.chars.get(self.at)
            && ch.is_ascii_digit()
        {
            self.at += 1;
        }
        if self.chars.get(self.at) == Some(&'.') {
            self.at += 1;
            while let Some(ch) = self.chars.get(self.at)
                && ch.is_ascii_digit()
            {
                self.at += 1;
            }
        }
        let digits_end = self.at;
        if digits_end == start || (digits_end == start + 1 && self.chars.get(start) == Some(&'.'))
        {
            return Err("invalid number".to_string());
        }
        if matches!(self.chars.get(self.at), Some('e' | 'E')) {
            let exponent_start = self.at;
            self.at += 1;
            if matches!(self.chars.get(self.at), Some('+' | '-')) {
                self.at += 1;
            }
            let exponent_digits_start = self.at;
            while let Some(ch) = self.chars.get(self.at)
                && ch.is_ascii_digit()
            {
                self.at += 1;
            }
            if self.at == exponent_digits_start {
                return Err(format!("invalid exponent at position {exponent_start}"));
            }
        }
        let text: String = self.chars[start..self.at].iter().collect();
        let value = text
            .parse::<f64>()
            .map_err(|_| format!("invalid number '{text}'"))?;
        ensure_finite(value)
    }

    fn parse_function(&mut self, depth: usize) -> Result<f64, String> {
        let start = self.at;
        while let Some(ch) = self.chars.get(self.at)
            && (ch.is_ascii_alphanumeric() || *ch == '_')
        {
            self.at += 1;
        }
        let name: String = self.chars[start..self.at]
            .iter()
            .collect::<String>()
            .to_ascii_lowercase();
        if self.peek() != Some('(') {
            return Err(format!("unknown identifier '{name}'"));
        }
        self.at += 1;
        let mut args = Vec::new();
        if self.peek() == Some(')') {
            self.at += 1;
        } else {
            loop {
                args.push(self.parse_expr(depth + 1)?);
                match self.peek() {
                    Some(',') => {
                        self.at += 1;
                    }
                    Some(')') => {
                        self.at += 1;
                        break;
                    }
                    Some(other) => {
                        return Err(format!(
                            "expected ',' or ')' in {name}(...) but found '{other}'"
                        ));
                    }
                    None => return Err(format!("missing closing parenthesis in {name}(...)")),
                }
            }
        }
        apply_function(&name, &args)
    }
}

fn require_one_arg(name: &str, args: &[f64]) -> Result<f64, String> {
    if args.len() != 1 {
        return Err(format!(
            "{name}() expects exactly 1 argument, got {}",
            args.len()
        ));
    }
    Ok(args[0])
}

fn apply_function(name: &str, args: &[f64]) -> Result<f64, String> {
    let value = match name {
        "floor" => require_one_arg(name, args)?.floor(),
        "ceil" => require_one_arg(name, args)?.ceil(),
        "round" => require_one_arg(name, args)?.round(),
        "abs" => require_one_arg(name, args)?.abs(),
        "min" => {
            if args.is_empty() {
                return Err("min() expects at least 1 argument".to_string());
            }
            args.iter().copied().fold(f64::INFINITY, f64::min)
        }
        "max" => {
            if args.is_empty() {
                return Err("max() expects at least 1 argument".to_string());
            }
            args.iter().copied().fold(f64::NEG_INFINITY, f64::max)
        }
        _ => return Err(format!("unknown function '{name}'")),
    };
    ensure_finite(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn messages_with_history() -> Vec<ChatMessage> {
        let mut messages = vec![
            ChatMessage::user("玩家", "我们在古堡地下发现了一条青铜龙。"),
            ChatMessage::character("DM", "青铜龙在沉睡，空气中弥漫着硫磺味。"),
        ];
        for index in 0..6 {
            messages.push(ChatMessage::character(
                "DM",
                &format!("当前场景描述 {index}：走廊安静无声。"),
            ));
        }
        messages
    }

    #[test]
    fn builtin_definitions_cover_all_tool_names() {
        let definitions = list_builtin_definitions();
        let names: Vec<&str> = definitions.iter().map(|def| def.name.as_str()).collect();
        assert_eq!(names, BUILTIN_TOOL_NAMES.to_vec());
        assert!(definitions.iter().all(|def| def.source == "builtin"));
        assert!(
            definitions
                .iter()
                .all(|def| def.parameters.get("type") == Some(&json!("object")))
        );
    }

    #[test]
    fn openai_schemas_filter_enabled_tools() {
        let enabled = vec!["roll_dice".to_string(), "calc".to_string(), "unknown".to_string()];
        let schemas = openai_tool_schemas(&enabled);
        assert_eq!(schemas.len(), 2);
        let names: Vec<&str> = schemas
            .iter()
            .filter_map(|schema| schema["function"]["name"].as_str())
            .collect();
        assert_eq!(names, vec!["roll_dice", "calc"]);
        assert!(schemas.iter().all(|schema| schema["type"] == json!("function")));
        assert!(openai_tool_schemas(&[]).is_empty());
    }

    #[test]
    fn roll_dice_tool_returns_dice_card_and_full_result() {
        let mut interactive = ChatInteractiveState::default();
        let messages = Vec::new();
        let mut ctx = PiToolContext::new(&mut interactive, &messages);
        let output = execute_builtin(
            "roll_dice",
            &json!({
                "formula": "2d6+3",
                "label": "力量检定",
                "dc": 10
            }),
            &mut ctx,
        );
        assert!(output.ok, "{}", output.content);
        assert_eq!(output.card_kind.as_deref(), Some("dice"));
        assert_eq!(output.data["formula"], json!("2d6+3"));
        assert_eq!(output.data["normalized"], json!("2d6+3"));
        assert_eq!(output.data["label"], json!("力量检定"));
        assert_eq!(output.data["dc"], json!(10));
        assert!(output.data["total"].is_i64());
        assert!(output.data["summary"].as_str().is_some_and(|s| s.contains("DC 10")));
        assert!(output.data["terms"].is_array());

        let invalid = execute_builtin("roll_dice", &json!({ "formula": "1d20+" }), &mut ctx);
        assert!(!invalid.ok);
        assert!(invalid.card_kind.is_none());
        assert!(invalid.data.is_null());
    }

    #[test]
    fn roll_dice_tool_validates_arguments() {
        let mut interactive = ChatInteractiveState::default();
        let messages = Vec::new();
        let mut ctx = PiToolContext::new(&mut interactive, &messages);
        for args in [
            json!({}),
            json!({ "formula": "" }),
            json!({ "formula": 123 }),
            json!({ "formula": "1d20", "dc": "high" }),
            json!({ "formula": "1d20", "secret": "yes" }),
            json!("not-an-object"),
        ] {
            let output = execute_builtin("roll_dice", &args, &mut ctx);
            assert!(!output.ok, "expected failure for {args}");
            assert!(output.card_kind.is_none());
        }
        let unknown = execute_builtin("nope", &json!({}), &mut ctx);
        assert!(!unknown.ok);
        assert!(unknown.content.contains("unknown builtin tool"));
    }

    #[test]
    fn get_and_update_state_tools_round_trip() {
        let mut interactive = ChatInteractiveState::default();
        interactive.state.insert("hp".to_string(), json!(10));
        interactive.state.insert("gold".to_string(), json!(3));
        interactive.version = 4;
        let messages = Vec::new();
        let mut ctx = PiToolContext::new(&mut interactive, &messages);

        let read = execute_builtin("get_state", &json!({}), &mut ctx);
        assert!(read.ok);
        assert_eq!(read.card_kind.as_deref(), Some("state"));
        assert_eq!(read.data["version"], json!(4));
        assert_eq!(read.data["state"]["hp"], json!(10));
        let parsed: Value = serde_json::from_str(&read.content).expect("content json");
        assert_eq!(parsed, read.data);

        let updated = execute_builtin(
            "update_state",
            &json!({
                "patch": { "hp": 7, "inventory": { "potion": 1 } },
                "reason": "受到伤害"
            }),
            &mut ctx,
        );
        assert!(updated.ok);
        assert_eq!(updated.card_kind.as_deref(), Some("state"));
        assert!(ctx.state_changed);
        assert_eq!(ctx.interactive.version, 5);
        assert_eq!(ctx.interactive.state["hp"], json!(7));
        assert_eq!(ctx.interactive.state["gold"], json!(3));
        assert_eq!(ctx.interactive.state["inventory"], json!({ "potion": 1 }));
        assert_eq!(ctx.interactive.history.len(), 1);
        assert_eq!(ctx.interactive.history[0].reason, "受到伤害");
        assert_eq!(ctx.interactive.history[0].source, "pi_tool");
        assert_eq!(updated.data["state"]["hp"], json!(7));

        let before = ctx.interactive.clone();
        let bad_patch = execute_builtin("update_state", &json!({ "patch": [1, 2] }), &mut ctx);
        assert!(!bad_patch.ok);
        assert_eq!(&*ctx.interactive, &before);
    }

    #[test]
    fn recall_chat_tool_returns_formatted_excerpts() {
        let messages = messages_with_history();
        let mut interactive = ChatInteractiveState::default();
        let mut ctx = PiToolContext::new(&mut interactive, &messages);

        let output = execute_builtin("recall_chat", &json!({ "query": "青铜龙" }), &mut ctx);
        assert!(output.ok);
        assert_eq!(output.card_kind.as_deref(), Some("recall"));
        let hits = output.data.as_array().expect("hits array");
        assert_eq!(hits.len(), 2);
        let indices: Vec<i64> = hits
            .iter()
            .filter_map(|hit| hit["index"].as_i64())
            .collect();
        assert!(indices.contains(&0));
        assert!(indices.contains(&1));
        assert!(output.content.contains("青铜龙"));
        assert!(output.content.contains("玩家"));
        assert!(output.content.contains("DM"));

        let limited = execute_builtin(
            "recall_chat",
            &json!({ "query": "青铜龙", "limit": 1 }),
            &mut ctx,
        );
        assert_eq!(limited.data.as_array().map(Vec::len), Some(1));

        let none = execute_builtin("recall_chat", &json!({ "query": "银河战舰" }), &mut ctx);
        assert!(none.ok);
        assert_eq!(none.data, json!([]));
        assert!(none.content.contains("未找到"));

        let missing = execute_builtin("recall_chat", &json!({}), &mut ctx);
        assert!(!missing.ok);
        let negative = execute_builtin(
            "recall_chat",
            &json!({ "query": "青铜龙", "limit": -1 }),
            &mut ctx,
        );
        assert!(!negative.ok);
    }

    fn run_calc(expression: &str) -> PiToolOutput {
        let mut interactive = ChatInteractiveState::default();
        let messages = Vec::new();
        let mut ctx = PiToolContext::new(&mut interactive, &messages);
        execute_builtin("calc", &json!({ "expression": expression }), &mut ctx)
    }

    fn calc_value(expression: &str) -> f64 {
        let output = run_calc(expression);
        assert!(output.ok, "calc failed for {expression}: {}", output.content);
        output.data["value"].as_f64().expect("numeric value")
    }

    #[test]
    fn calc_respects_precedence_and_associativity() {
        assert_eq!(calc_value("2+3*4"), 14.0);
        assert_eq!(calc_value("(2+3)*4"), 20.0);
        assert_eq!(calc_value("2^3^2"), 512.0);
        assert_eq!(calc_value("-2^2"), -4.0);
        assert_eq!(calc_value("(-2)^2"), 4.0);
        assert_eq!(calc_value("2^-3"), 0.125);
        assert_eq!(calc_value("10%3"), 1.0);
        assert_eq!(calc_value("1/4"), 0.25);
        assert_eq!(calc_value(" 1 + 2 * 3 "), 7.0);
        assert_eq!(calc_value("+5"), 5.0);
        assert_eq!(calc_value("--5"), 5.0);
        assert_eq!(calc_value("1e3+2"), 1002.0);
        assert_eq!(calc_value(".5+.25"), 0.75);
    }

    #[test]
    fn calc_supports_listed_functions() {
        assert_eq!(calc_value("floor(3.7)+ceil(1.2)"), 5.0);
        assert_eq!(calc_value("round(2.5)"), 3.0);
        assert_eq!(calc_value("round(-2.5)"), -3.0);
        assert_eq!(calc_value("abs(-4.5)"), 4.5);
        assert_eq!(calc_value("min(2,5,1)"), 1.0);
        assert_eq!(calc_value("max(2,5)"), 5.0);
        assert_eq!(calc_value("max(min(10, 3), 2^3)"), 8.0);
        assert_eq!(calc_value("FLOOR(2.9)"), 2.0);

        let output = run_calc("2+3*4");
        assert!(output.ok);
        assert_eq!(output.card_kind.as_deref(), Some("calc"));
        assert_eq!(output.content, "14");
        assert_eq!(output.data["expression"], json!("2+3*4"));
        assert_eq!(output.data["value"], json!(14.0));

        let decimal = run_calc("1/4");
        assert_eq!(decimal.content, "0.25");
    }

    #[test]
    fn calc_reports_errors_safely() {
        for (expression, needle) in [
            ("1/0", "division by zero"),
            ("5%0", "modulo by zero"),
            ("1+", "unexpected end"),
            ("(1+2", "missing closing parenthesis"),
            ("sqrt(4)", "unknown function"),
            ("foo", "unknown identifier"),
            ("1.2.3", "unexpected character"),
            ("floor(1, 2)", "exactly 1 argument"),
            ("min()", "at least 1 argument"),
            ("", "cannot be empty"),
            ("1 $ 2", "unexpected character"),
        ] {
            let output = run_calc(expression);
            assert!(!output.ok, "expected error for {expression:?}");
            assert!(
                output.content.contains(needle),
                "expected {needle:?} in {:?}",
                output.content
            );
            assert!(output.card_kind.is_none());
        }

        let deep = format!("{}1{}", "(".repeat(300), ")".repeat(300));
        let deep_output = run_calc(&deep);
        assert!(!deep_output.ok);
        assert!(deep_output.content.contains("deeply"));

        let missing = {
            let mut interactive = ChatInteractiveState::default();
            let messages = Vec::new();
            let mut ctx = PiToolContext::new(&mut interactive, &messages);
            execute_builtin("calc", &json!({}), &mut ctx)
        };
        assert!(!missing.ok);
    }
}
