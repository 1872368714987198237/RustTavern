//! The slash commands' implementations: the `/if` operands and boolean
//! evaluation, variable conversion helpers, and the command methods of the
//! [`Runner`].

use std::collections::HashMap;

use chrono::Utc;
use serde_json::{Value, json};
use tt_domain::macros::{Scope as VariableScope, VariableValue, format_js_number, js_number};
use tt_domain::models::chat::message_date_format;
use tt_domain::models::regex_script::RegexPlacement;
use tt_ports::generation_control::{GenerationKind, GenerationRequest};

use crate::dto::chat_dto::{ChatMessageDto, MessageExtraDto};
use crate::errors::ApplicationError;
use crate::services::slash_command::executor::{
    AddRole, ArgValue, Args, Effect, Flow, Runner, is_true_boolean, parse_int,
};

/// A resolved `/if` operand.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Operand {
    Number(f64),
    Text(String),
}

fn operand_from_variable(value: &VariableValue) -> Operand {
    match value {
        VariableValue::Number(number) => Operand::Number(*number),
        VariableValue::Text(text) => {
            if !text.trim().is_empty()
                && let Some(number) = js_number(text)
            {
                Operand::Number(number)
            } else {
                Operand::Text(text.clone())
            }
        }
        VariableValue::Json(value) => Operand::Text(value.to_string()),
    }
}

/// The legacy `evalBoolean`, without JavaScript evaluation.
pub(crate) fn eval_boolean(
    rule: Option<&str>,
    left: &Operand,
    right: Option<&Operand>,
) -> Result<bool, String> {
    let Some(right) = right else {
        let Some(rule) = rule else {
            return Ok(operand_truthy(left));
        };
        if rule != "not" {
            return Err(format!(
                "Unknown boolean comparison rule for truthy check. If right operand is not provided, the rule must not provided or be 'not'. Provided: {rule}"
            ));
        }
        return Ok(!operand_truthy(left));
    };
    let rule = rule.unwrap_or("eq");
    if let (Operand::Number(left), Operand::Number(right)) = (left, right) {
        match rule {
            "gt" => return Ok(left > right),
            "gte" => return Ok(left >= right),
            "lt" => return Ok(left < right),
            "lte" => return Ok(left <= right),
            "eq" => return Ok(left == right),
            "neq" => return Ok(left != right),
            "in" | "nin" => {}
            other => {
                return Err(format!(
                    "Unknown boolean comparison rule for type number. Accepted: gt, gte, lt, lte, eq, neq. Provided: {other}"
                ));
            }
        }
    }
    let left_text = operand_string(left);
    let right_text = operand_string(right);
    match rule {
        "in" => Ok(left_text.contains(&right_text)),
        "nin" => Ok(!left_text.contains(&right_text)),
        "eq" => Ok(left_text == right_text),
        "neq" => Ok(left_text != right_text),
        other => Err(format!(
            "Unknown boolean comparison rule for type string. Accepted: in, nin, eq, neq. Provided: {other}"
        )),
    }
}

fn operand_truthy(operand: &Operand) -> bool {
    match operand {
        Operand::Number(number) => *number != 0.0 && !number.is_nan(),
        Operand::Text(text) => {
            let lowered = text.trim().to_ascii_lowercase();
            if matches!(lowered.as_str(), "on" | "true" | "1") {
                true
            } else if matches!(lowered.as_str(), "off" | "false" | "0") {
                false
            } else {
                !text.is_empty()
            }
        }
    }
}

fn variable_scope_name(scope: VariableScope) -> &'static str {
    match scope {
        VariableScope::Local => "local",
        VariableScope::Global => "global",
    }
}

fn operand_string(operand: &Operand) -> String {
    match operand {
        Operand::Number(number) => format_js_number(*number),
        Operand::Text(text) => text.to_lowercase(),
    }
}

fn convert_value_type(value: &str, as_type: Option<&str>) -> Value {
    let kind = as_type.map(|kind| kind.trim().to_ascii_lowercase());
    match kind.as_deref() {
        None | Some("string") | Some("str") => Value::String(value.to_string()),
        Some("null") | Some("undefined") | Some("none") => Value::Null,
        Some("number") | Some("float") => js_number(value)
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        Some("int") => parse_int(value).map(Value::from).unwrap_or(Value::Null),
        Some("boolean") | Some("bool") => Value::Bool(is_true_boolean(value)),
        Some("list") | Some("array") => serde_json::from_str::<Value>(value)
            .ok()
            .filter(Value::is_array)
            .unwrap_or_else(|| json!([])),
        Some("object") | Some("dict") | Some("dictionary") => serde_json::from_str::<Value>(value)
            .ok()
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({})),
        Some(_) => Value::String(value.to_string()),
    }
}

fn json_value_to_display(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(true) => "1".to_string(),
        Value::Bool(false) => "0".to_string(),
        Value::Number(number) => number
            .as_i64()
            .map(|value| value.to_string())
            .or_else(|| number.as_f64().map(format_js_number))
            .unwrap_or_else(|| number.to_string()),
        Value::String(text) => {
            if text.trim().is_empty() {
                text.clone()
            } else if let Some(number) = js_number(text) {
                format_js_number(number)
            } else {
                text.clone()
            }
        }
        Value::Array(_) | Value::Object(_) => {
            serde_json::to_string(value).unwrap_or_default()
        }
    }
}

fn stored_variable(variables: &tt_domain::macros::Variables, name: &str) -> Option<Value> {
    variables.local.get(name).cloned()
}

fn stored_global_variable(variables: &tt_domain::macros::Variables, name: &str) -> Option<Value> {
    variables.global.get(name).cloned()
}

impl<'a> Runner<'a> {
    pub(crate) async fn hide(
        &mut self,
        args: &Args,
        hidden: bool,
    ) -> Result<Flow, ApplicationError> {
        let indices = self.message_range(args);
        let mut changed = Vec::new();
        {
            let chat = self.chat()?;
            for index in indices {
                if let Some(message) = chat.messages.get_mut(index) {
                    message.is_system = hidden;
                    changed.push(index);
                }
            }
        }
        for index in changed {
            self.push_effect(Effect::Hide {
                message: index,
                hidden,
            });
        }
        self.set_pipe(String::new());
        Ok(Flow::Continue)
    }

    pub(crate) async fn pin(
        &mut self,
        args: &Args,
        pinned: bool,
    ) -> Result<Flow, ApplicationError> {
        let indices = self.message_range(args);
        let mut changed = Vec::new();
        {
            let chat = self.chat()?;
            for index in indices {
                if let Some(message) = chat.messages.get_mut(index) {
                    message
                        .extra
                        .additional
                        .insert("isPinned".to_string(), Value::Bool(pinned));
                    changed.push(index);
                }
            }
        }
        for index in changed {
            self.push_effect(Effect::Pin {
                message: index,
                pinned,
            });
        }
        self.set_pipe(String::new());
        Ok(Flow::Continue)
    }

    pub(crate) async fn delete(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        let indices = self.message_range(args);
        {
            let chat = self.chat()?;
            for index in indices.iter().rev() {
                if *index < chat.messages.len() {
                    chat.messages.remove(*index);
                }
            }
            if !indices.is_empty() {
                if !chat.chat_metadata.is_object() {
                    chat.chat_metadata = json!({});
                }
                chat.chat_metadata["tainted"] = json!(true);
            }
        }
        for index in indices {
            self.push_effect(Effect::Delete { message: index });
        }
        self.set_pipe(String::new());
        Ok(Flow::Continue)
    }

    pub(crate) async fn add_message(
        &mut self,
        args: &Args,
        requested: AddRole,
    ) -> Result<Flow, ApplicationError> {
        let (role, role_name) = match requested {
            AddRole::Any => match args
                .text(&["role"])
                .map(|role| role.trim().to_ascii_lowercase())
                .as_deref()
            {
                None | Some("") | Some("character") | Some("char") | Some("assistant") => {
                    (AddRole::Character, "character")
                }
                Some("user") => (AddRole::User, "user"),
                Some("narrator") | Some("nar") | Some("system") => (AddRole::Narrator, "narrator"),
                Some(other) => return self.fail(format!("Unknown role for /add: {other}")),
            },
            AddRole::User => (AddRole::User, "user"),
            AddRole::Character => (AddRole::Character, "character"),
            AddRole::Narrator => (AddRole::Narrator, "narrator"),
        };
        let text = args.unnamed_text().trim().to_string();
        if text.is_empty() {
            return self.fail("message text cannot be empty");
        }
        let (default_user, default_character) = match self.chat.as_ref() {
            Some(chat) => (chat.user_name.clone(), chat.character_name.clone()),
            None => (String::new(), String::new()),
        };
        let scope_user = self
            .scope
            .user_name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(default_user);
        let scope_character = self
            .scope
            .character
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(default_character);
        let mut name = match role {
            AddRole::User => args.text(&["name"]).unwrap_or(scope_user),
            AddRole::Character => args
                .text(&["name"])
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(scope_character),
            AddRole::Narrator => args
                .text(&["name"])
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| "System".to_string()),
            AddRole::Any => args.text(&["name"]).unwrap_or(scope_character),
        };
        if matches!(role, AddRole::Character)
            && let Some(service) = self.characters
        {
            let query = args
                .text(&["avatar"])
                .filter(|query| !query.trim().is_empty())
                .or_else(|| args.text(&["name"]).filter(|query| !query.trim().is_empty()));
            if let Some(query) = query {
                match service.get_character(query.trim()).await {
                    Ok(card) => {
                        if args.text(&["name"]).is_none() && !card.name.trim().is_empty() {
                            name = card.name;
                        }
                    }
                    Err(error) => {
                        if args.text(&["avatar"]).is_some() {
                            self.warn(format!(
                                "Character for avatar {query} not found: {error}"
                            ));
                        }
                    }
                }
            }
        }
        let placement = match role {
            AddRole::User | AddRole::Any => RegexPlacement::UserInput,
            AddRole::Character => RegexPlacement::AiOutput,
            AddRole::Narrator => RegexPlacement::SlashCommand,
        };
        let mes = self.regex(&text, placement, Some(&name)).await?;
        let compact = args.boolean(&["compact"], false);
        let is_user = matches!(role, AddRole::User);
        let mut extra = MessageExtraDto {
            api: None,
            model: None,
            reasoning: None,
            reasoning_duration: None,
            token_count: None,
            is_small_sys: Some(compact),
            gen_started: None,
            gen_finished: None,
            swipe_id: None,
            swipes: None,
            swipe_info: None,
            title: None,
            force_avatar: None,
            additional: HashMap::new(),
        };
        match role {
            AddRole::User | AddRole::Any => {}
            AddRole::Character => {
                extra.api = Some("manual".to_string());
                extra.model = Some("slash command".to_string());
            }
            AddRole::Narrator => {
                extra.api = Some("manual".to_string());
                extra.model = Some("slash command".to_string());
                extra
                    .additional
                    .insert("type".to_string(), json!("narrator"));
            }
        }
        let message = ChatMessageDto {
            name: name.clone(),
            is_user,
            is_system: false,
            send_date: message_date_format(Utc::now()),
            mes: mes.clone(),
            extra,
            additional: HashMap::new(),
        };
        let at = args.text(&["at"]);
        let index = self.insert_message(message, at.as_deref());
        self.push_effect(Effect::Add {
            message: index,
            role: role_name,
            name,
        });
        let returns_text = args
            .text(&["return"])
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("text"));
        self.set_pipe(if returns_text { mes } else { String::new() });
        Ok(Flow::Continue)
    }

    pub(crate) async fn inject(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        let id = args
            .text(&["id"])
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| {
                uuid::Uuid::new_v4()
                    .simple()
                    .to_string()
                    .chars()
                    .take(10)
                    .collect()
            });
        let value = args.unnamed_text();
        let filter = match args.get(&["filter"]) {
            Some(ArgValue::Closure(closure)) => {
                if closure.raw_text.trim().is_empty() {
                    return self.fail(
                        "Failed to parse the filter argument. Make sure it is a valid non-empty closure.",
                    );
                }
                Some(closure.raw_text.clone())
            }
            Some(ArgValue::Text(text)) if !text.trim().is_empty() => {
                return self.fail(
                    "Failed to parse the filter argument. Make sure it is a valid non-empty closure.",
                );
            }
            _ => None,
        };
        let removed = value.is_empty();
        {
            let chat = self.chat()?;
            if !chat.chat_metadata.is_object() {
                chat.chat_metadata = json!({});
            }
            let metadata = chat
                .chat_metadata
                .as_object_mut()
                .ok_or_else(|| ApplicationError::InternalError("chat metadata is not an object".to_string()))?;
            let injects = metadata
                .entry("script_injects".to_string())
                .or_insert_with(|| json!({}));
            if !injects.is_object() {
                *injects = json!({});
            }
            let map = injects.as_object_mut().ok_or_else(|| {
                ApplicationError::InternalError("script_injects is not an object".to_string())
            })?;
            if removed {
                map.remove(&id);
            } else {
                let position = match args
                    .text(&["position"])
                    .as_deref()
                    .map(str::trim)
                {
                    Some("before") => 2,
                    Some("chat") => 1,
                    Some("none") => -1,
                    Some("after") | Some(_) | None => 0,
                };
                let depth = args
                    .text(&["depth"])
                    .and_then(|depth| parse_int(&depth))
                    .unwrap_or(4);
                let scan = args.boolean(&["scan"], false);
                let role = match args
                    .text(&["role"])
                    .as_deref()
                    .map(|role| role.trim().to_ascii_lowercase())
                    .as_deref()
                {
                    Some("user") => 1,
                    Some("assistant") => 2,
                    _ => 0,
                };
                map.insert(
                    id.clone(),
                    json!({
                        "value": value,
                        "position": position,
                        "depth": depth,
                        "scan": scan,
                        "role": role,
                        "filter": filter,
                    }),
                );
            }
        }
        self.push_effect(Effect::Inject {
            id: id.clone(),
            removed,
        });
        self.set_pipe(id);
        Ok(Flow::Continue)
    }

    pub(crate) async fn trigger(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        if !args.unnamed_text().trim().is_empty() {
            self.warn("group member selection is not supported for /trigger");
        }
        let scope = self.generation_scope()?;
        let request = GenerationRequest::new(scope, GenerationKind::Normal, "");
        let id = self.generation.start(request).await?;
        self.push_effect(Effect::Generation {
            id: id.clone(),
            generation_type: GenerationKind::Normal.as_str(),
            text: String::new(),
            quiet_prompt: None,
        });
        if args.boolean(&["await"], false) {
            self.generation.wait(&id).await?;
        }
        self.set_pipe(String::new());
        Ok(Flow::Continue)
    }

    pub(crate) async fn impersonate(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        let prompt = args.unnamed_text().trim().to_string();
        let quiet_prompt = if prompt.is_empty() {
            None
        } else {
            Some(prompt)
        };
        let scope = self.generation_scope()?;
        let mut request =
            GenerationRequest::new(scope, GenerationKind::Impersonate, String::new());
        request.quiet_prompt = quiet_prompt.clone();
        let id = self.generation.start(request).await?;
        self.push_effect(Effect::Generation {
            id: id.clone(),
            generation_type: GenerationKind::Impersonate.as_str(),
            text: String::new(),
            quiet_prompt,
        });
        if args.boolean(&["await"], false) {
            self.generation.wait(&id).await?;
        }
        self.set_pipe(String::new());
        Ok(Flow::Continue)
    }

    pub(crate) async fn stop(&mut self) -> Result<Flow, ApplicationError> {
        let stopped = self.generation.abort(None).await?;
        self.push_effect(Effect::GenerationStopped { stopped });
        self.set_pipe(stopped.to_string());
        Ok(Flow::Continue)
    }

    pub(crate) async fn abort(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        let reason = args.unnamed_text();
        let reason = reason.trim();
        self.aborted = Some(if reason.is_empty() {
            "/abort command executed".to_string()
        } else {
            reason.to_string()
        });
        Ok(Flow::Aborted)
    }

    fn operand(&self, text: &str) -> Operand {
        if text.is_empty() {
            return Operand::Text(String::new());
        }
        let trimmed = text.trim();
        if !trimmed.is_empty()
            && let Some(number) = js_number(trimmed)
        {
            return Operand::Number(number);
        }
        if self.has_variable(VariableScope::Local, text) {
            return operand_from_variable(&self.variable(VariableScope::Local, text));
        }
        if self.has_variable(VariableScope::Global, text) {
            return operand_from_variable(&self.variable(VariableScope::Global, text));
        }
        Operand::Text(text.to_string())
    }

    pub(crate) async fn if_command(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        let Some(left_text) = args.text(&["left", "a", "first", "x"]) else {
            return self.fail("Left operand is not provided");
        };
        let left = self.operand(&left_text);
        let right = args
            .text(&["right", "b", "second", "y"])
            .map(|text| self.operand(&text));
        let rule = args
            .text(&["rule"])
            .map(|rule| rule.trim().to_string())
            .filter(|rule| !rule.is_empty());
        let outcome = eval_boolean(rule.as_deref(), &left, right.as_ref())
            .map_err(ApplicationError::ValidationError)?;
        let then_branch = match args.unnamed.first() {
            Some(ArgValue::Closure(closure)) => Some(ArgValue::Closure(closure.clone())),
            Some(_) => Some(ArgValue::Text(
                args.unnamed
                    .iter()
                    .map(|value| value.text().to_string())
                    .collect::<Vec<_>>()
                    .join(" "),
            )),
            None => None,
        };
        let else_branch = args.get(&["else"]).cloned().filter(|value| match value {
            ArgValue::Text(text) => !text.trim().is_empty(),
            ArgValue::Closure(_) => true,
        });
        let branch = if outcome { then_branch } else { else_branch };
        match branch {
            Some(branch) => self.run_branch(branch).await,
            None => {
                self.set_pipe(String::new());
                Ok(Flow::Continue)
            }
        }
    }

    pub(crate) async fn echo(&mut self, args: &Args) -> Result<Flow, ApplicationError> {
        let text = args.unnamed_text();
        if text.is_empty() {
            self.warn("No argument provided for /echo command");
            self.set_pipe(String::new());
            return Ok(Flow::Continue);
        }
        let severity = match args.text(&["severity"]) {
            Some(raw) => {
                let value = raw.trim().to_ascii_lowercase();
                if matches!(value.as_str(), "info" | "warning" | "error" | "success") {
                    value
                } else {
                    self.warn(format!(
                        "Invalid severity provided for /echo command: {raw}"
                    ));
                    "info".to_string()
                }
            }
            None => "info".to_string(),
        };
        let title = args.text(&["title"]).filter(|title| !title.is_empty());
        self.push_effect(Effect::Toast {
            severity,
            title,
            text: text.clone(),
        });
        self.set_pipe(text);
        Ok(Flow::Continue)
    }

    pub(crate) async fn set_variable(
        &mut self,
        args: &Args,
        scope: VariableScope,
    ) -> Result<Flow, ApplicationError> {
        if scope == VariableScope::Local {
            let _ = self.chat()?;
        }
        let key = args
            .text(&["key", "name"])
            .map(|key| key.trim().to_string())
            .unwrap_or_default();
        if key.is_empty() {
            return self.fail("Variable name cannot be empty or undefined.");
        }
        let value = args.unnamed_text();
        let index = args.text(&["index"]);
        let as_type = args.text(&["as"]);
        let stored = self.with_variables(|variables| -> Result<Value, ApplicationError> {
            if let Some(index) = index.as_deref() {
                let existing = match scope {
                    VariableScope::Local => stored_variable(variables, &key),
                    VariableScope::Global => stored_global_variable(variables, &key),
                };
                let parsed = match existing {
                    Some(Value::String(text)) => {
                        serde_json::from_str::<Value>(&text).unwrap_or(Value::Null)
                    }
                    Some(value @ Value::Array(_)) => value,
                    Some(value @ Value::Object(_)) => value,
                    _ => Value::Null,
                };
                let converted = convert_value_type(&value, as_type.as_deref());
                let container = if let Some(number) = js_number(index).filter(|n| n.is_finite()) {
                    let mut items = match parsed {
                        Value::Array(items) => items,
                        _ => Vec::new(),
                    };
                    let position = number as isize;
                    if position >= 0 {
                        let position = position as usize;
                        if items.len() <= position {
                            items.resize(position + 1, Value::Null);
                        }
                        items[position] = converted;
                    }
                    Value::Array(items)
                } else {
                    let mut object = match parsed {
                        Value::Object(map) => map,
                        _ => serde_json::Map::new(),
                    };
                    object.insert(index.to_string(), converted);
                    Value::Object(object)
                };
                let serialized = serde_json::to_string(&container).map_err(|error| {
                    ApplicationError::InternalError(format!(
                        "Failed to serialize variable container: {error}"
                    ))
                })?;
                variables.set(scope, &key, VariableValue::Text(serialized.clone()));
                Ok(Value::String(serialized))
            } else {
                variables.set(scope, &key, VariableValue::Text(value.clone()));
                Ok(Value::String(value.clone()))
            }
        })?;
        self.push_effect(Effect::Variable {
            scope: variable_scope_name(scope),
            name: key,
            value: stored,
        });
        self.set_pipe(value);
        Ok(Flow::Continue)
    }

    pub(crate) async fn get_variable(
        &mut self,
        args: &Args,
        scope: VariableScope,
    ) -> Result<Flow, ApplicationError> {
        let key = match args.text(&["key"]) {
            Some(key) if !key.trim().is_empty() => key.trim().to_string(),
            _ => args.unnamed_text().trim().to_string(),
        };
        if key.is_empty() {
            self.set_pipe(String::new());
            return Ok(Flow::Continue);
        }
        let index = args.text(&["index"]);
        let result = self.with_variables(|variables| {
            if let Some(index) = index.as_deref() {
                let display = variables.get(scope, &key).to_display();
                let parsed = serde_json::from_str::<Value>(&display).unwrap_or(Value::Null);
                let selected = if let Some(number) = js_number(index).filter(|n| n.is_finite()) {
                    let position = number as isize;
                    if position < 0 {
                        None
                    } else {
                        parsed
                            .as_array()
                            .and_then(|items| items.get(position as usize))
                            .cloned()
                    }
                } else {
                    parsed
                        .as_object()
                        .and_then(|object| object.get(index))
                        .cloned()
                };
                selected
                    .as_ref()
                    .map(json_value_to_display)
                    .unwrap_or_default()
            } else {
                variables.get(scope, &key).to_display()
            }
        });
        self.set_pipe(result);
        Ok(Flow::Continue)
    }
}

