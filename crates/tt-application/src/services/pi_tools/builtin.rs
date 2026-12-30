//! Built-in Pi tool handlers: argument parsing and execution.

use serde_json::{Map, Value, json};
use tt_domain::dice::{DiceRollOptions, roll_dice};

use crate::services::chat_recall_service::{self, RecallQuery};
use crate::services::chat_state_service::{self, ChatInteractiveState};

use super::{PiToolContext, PiToolOutput};

const MAX_CALC_DEPTH: usize = 128;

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
