//! The gateway request of a generation: the legacy `createGenerationParameters`
//! for the Custom connection, built from the settings document.
//!
//! The payload is the map the chat-completion gateway expects (the same
//! fields the old frontend posted to `/api/backends/chat-completions/generate`);
//! the gateway picks the wire format, resolves the key and the URL, applies
//! the user's body overrides and strips what the provider should not see.

use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::{Map, Value, json};
use tt_ports::repositories::chat_completion_repository::ChatCompletionSource;

use super::cleanup::StoppingStrings;
use super::machine::{Operation, ToolCall};
use super::stream::WireFormat;
use crate::errors::ApplicationError;
use crate::services::prompt_assembly::{
    AttachmentKind, ChatCompletionSettings, OutgoingMessage, is_valid_image_data_url,
};

/// How many stopping strings go to the API as `stop` (the legacy limit).
const MAX_STOP_STRINGS: usize = 4;

/// What the service needs to call the gateway.
#[derive(Debug, Clone)]
pub struct PreparedRequest {
    /// The gateway payload, `stream` already on.
    pub payload: Map<String, Value>,
    pub wire: WireFormat,
    /// `source|model|url`: the connection a token calibration belongs to.
    pub connection_key: String,
    pub model: String,
    /// `chat_completion_source`, as `extra.api` records it.
    pub api: String,
    /// Every stopping string, for the guard that cuts the text; the API
    /// only gets the first [`MAX_STOP_STRINGS`].
    pub stop_strings: StoppingStrings,
}

/// A settings key, at the top level or under `oai_settings`: see [`super::setting`].
fn lookup<'a>(document: &'a Value, key: &str) -> Option<&'a Value> {
    super::setting(document, key)
}

fn text(document: &Value, key: &str) -> String {
    lookup(document, key).and_then(Value::as_str).unwrap_or_default().trim().to_string()
}

fn number(document: &Value, key: &str) -> Option<f64> {
    lookup(document, key).and_then(|value| value.as_f64().or_else(|| value.as_str().and_then(|text| text.trim().parse().ok())))
}

fn number_value(value: f64) -> Value {
    if value.is_finite() && value.fract() == 0.0 && value.abs() <= 9_007_199_254_740_992.0 {
        Value::from(value as i64)
    } else {
        Value::from(value)
    }
}

fn flag(document: &Value, pointer: &str) -> bool {
    document.pointer(pointer).and_then(Value::as_bool).unwrap_or(false)
}

/// An `oai_settings` switch (top level or under `oai_settings`).
fn oai_flag(document: &Value, key: &str) -> bool {
    lookup(document, key).and_then(Value::as_bool).unwrap_or(false)
}

/// The user's stopping strings (`power_user.custom_stopping_strings`, a JSON
/// array), macro-expanded when `custom_stopping_strings_macro` is on.
pub fn stopping_strings(document: &Value, expand: &dyn Fn(&str) -> String) -> StoppingStrings {
    let raw = document.pointer("/power_user/custom_stopping_strings").and_then(Value::as_str).unwrap_or_default();
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(raw) else {
        return StoppingStrings::default();
    };
    let with_macros = flag(document, "/power_user/custom_stopping_strings_macro");
    let strings: Vec<String> = list
        .into_iter()
        .filter_map(|value| value.as_str().map(str::to_string))
        .filter(|value| !value.is_empty())
        .map(|value| if with_macros { expand(&value) } else { value })
        .collect();
    StoppingStrings::new(strings.iter().map(String::as_str))
}

/// The `power_user` switches `cleanUpMessage` reads.
pub fn reply_cleanup(document: &Value, user_name: &str, character_name: &str) -> crate::services::generation::cleanup::ReplyCleanup {
    let switch = |key: &str| document.pointer(&format!("/power_user/{key}")).and_then(Value::as_bool).unwrap_or(false);
    crate::services::generation::cleanup::ReplyCleanup {
        collapse_newlines: switch("collapse_newlines"),
        allow_user_name: switch("allow_name1_display"),
        allow_character_name: switch("allow_name2_display"),
        trim_sentences: switch("trim_sentences"),
        trim_spaces: switch("trim_spaces"),
        user_name: user_name.to_string(),
        character_name: character_name.to_string(),
    }
}

/// `continue_postfix`: what goes between the old text and the new.
pub fn continue_postfix(document: &Value) -> String {
    lookup(document, "continue_postfix").and_then(Value::as_str).unwrap_or_default().to_string()
}

/// Builds the request. `expand` expands macros in the stopping strings.
pub fn prepare(
    document: &Value,
    settings: &ChatCompletionSettings,
    operation: Operation,
    messages: Vec<OutgoingMessage>,
    expand: &dyn Fn(&str) -> String,
) -> Result<PreparedRequest, ApplicationError> {
    let model = text(document, "custom_model");
    if model.is_empty() {
        return Err(ApplicationError::ValidationError("No model selected: custom_model is empty".to_string()));
    }
    let custom_url = text(document, "custom_url");
    let reverse_proxy = text(document, "reverse_proxy");
    if custom_url.is_empty() && reverse_proxy.is_empty() {
        return Err(ApplicationError::ValidationError("Custom endpoint is missing: set custom_url or reverse_proxy".to_string()));
    }
    let format = if settings.custom_api_format.trim().is_empty() { "openai_compat" } else { settings.custom_api_format.trim() };
    let wire = WireFormat::from_custom_api_format(format);
    let source = ChatCompletionSource::Custom.key().to_string();

    let mut payload = Map::new();
    payload.insert("chat_completion_source".to_string(), Value::String(source.clone()));
    payload.insert("custom_api_format".to_string(), Value::String(format.to_string()));
    payload.insert("custom_url".to_string(), Value::String(custom_url.clone()));
    if !reverse_proxy.is_empty() {
        payload.insert("reverse_proxy".to_string(), Value::String(reverse_proxy.clone()));
        payload.insert("proxy_password".to_string(), Value::String(text(document, "proxy_password")));
    }
    let secret_id = text(document, "secret_id");
    if !secret_id.is_empty() {
        payload.insert("secret_id".to_string(), Value::String(secret_id));
    }

    payload.insert("model".to_string(), Value::String(model.clone()));
    payload.insert(
        "messages".to_string(),
        Value::Array(messages.into_iter().map(gateway_message).collect()),
    );
    for (key, setting) in [("temperature", "temp_openai"), ("frequency_penalty", "freq_pen_openai"), ("presence_penalty", "pres_pen_openai"), ("top_p", "top_p_openai")] {
        if let Some(value) = number(document, setting) {
            payload.insert(key.to_string(), number_value(value));
        }
    }
    payload.insert("max_tokens".to_string(), json!(settings.openai_max_tokens));
    payload.insert("stream".to_string(), Value::Bool(true));
    if wire == WireFormat::OpenAi && format == "openai_compat" {
        // The usage block only arrives in a stream when asked for.
        payload.insert("stream_options".to_string(), json!({ "include_usage": true }));
    }

    let stop_strings = stopping_strings(document, expand);
    let for_api: Vec<Value> = stop_strings.strings().iter().take(MAX_STOP_STRINGS).map(|stop| Value::String(stop.clone())).collect();
    if !for_api.is_empty() {
        payload.insert("stop".to_string(), Value::Array(for_api));
    }
    if oai_flag(document, "show_thoughts") {
        payload.insert("include_reasoning".to_string(), Value::Bool(true));
    }
    let reasoning_effort = text(document, "reasoning_effort");
    if !reasoning_effort.is_empty() && reasoning_effort != "auto" {
        payload.insert("reasoning_effort".to_string(), Value::String(reasoning_effort));
    }
    let post_processing = text(document, "custom_prompt_post_processing");
    if !post_processing.is_empty() {
        payload.insert("custom_prompt_post_processing".to_string(), Value::String(post_processing));
    }

    additional_parameters(document, format, &mut payload);

    if wire == WireFormat::Claude {
        if let Some(top_k) = number(document, "top_k_openai") {
            payload.insert("top_k".to_string(), number_value(top_k));
        }
        payload.insert("use_sysprompt".to_string(), Value::Bool(oai_flag(document, "use_sysprompt")));
        // No prefill on a continuation that prefills: the assembler placed
        // the continued message itself.
        let prefill = match operation {
            Operation::Continue if settings.continue_prefill => None,
            Operation::Impersonate => Some(text(document, "assistant_impersonation")),
            _ => Some(settings.assistant_prefill.clone()),
        };
        if let Some(prefill) = prefill.filter(|prefill| !prefill.is_empty()) {
            payload.insert("assistant_prefill".to_string(), Value::String(prefill));
        }
        if oai_flag(document, "custom_claude_prompt_caching") {
            payload.insert("custom_claude_prompt_caching".to_string(), Value::Bool(true));
        }
    }

    let url = if custom_url.is_empty() { &reverse_proxy } else { &custom_url };
    Ok(PreparedRequest {
        payload,
        wire,
        connection_key: format!("{source}|{model}|{url}"),
        model,
        api: source,
        stop_strings,
    })
}

/// Attaches OpenAI-format tool definitions when there are any.
pub fn attach_tools(payload: &mut Map<String, Value>, tools: Vec<Value>) {
    if !tools.is_empty() {
        payload.insert("tools".to_string(), Value::Array(tools));
    }
}

fn normalized_tool_arguments(arguments: &str) -> String {
    let trimmed = arguments.trim();
    if trimmed.is_empty() {
        return "{}".to_string();
    }
    if serde_json::from_str::<Value>(trimmed).is_ok() {
        trimmed.to_string()
    } else {
        json!({ "_raw": arguments }).to_string()
    }
}

fn unique_call_id(base: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base}_{suffix}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        suffix = suffix.saturating_add(1);
    }
}

/// Appends one assistant tool-call turn and its tool results to the payload's
/// OpenAI-format `messages`.
pub fn append_tool_round_messages(
    payload: &mut Map<String, Value>,
    assistant_text: &str,
    calls: &[ToolCall],
    results: &[(String, String, String)],
) {
    let mut used_ids = HashSet::new();
    let mut pending_result_ids: HashMap<String, VecDeque<String>> = HashMap::new();
    let mut tool_calls = Vec::with_capacity(calls.len());
    for (index, call) in calls.iter().enumerate() {
        let base_id = call
            .id
            .as_deref()
            .map(str::trim)
            .filter(|call_id| !call_id.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("call_{index}"));
        let call_id = unique_call_id(&base_id, &mut used_ids);
        pending_result_ids.entry(base_id).or_default().push_back(call_id.clone());
        let name = call.name.as_deref().unwrap_or_default();
        tool_calls.push(json!({
            "id": call_id,
            "type": "function",
            "function": {
                "name": name,
                "arguments": normalized_tool_arguments(&call.arguments),
            },
        }));
    }

    if !payload.get("messages").is_some_and(Value::is_array) {
        payload.insert("messages".to_string(), Value::Array(Vec::new()));
    }
    let Some(messages) = payload.get_mut("messages").and_then(Value::as_array_mut) else {
        return;
    };
    messages.push(json!({
        "role": "assistant",
        "content": assistant_text,
        "tool_calls": tool_calls,
    }));
    for (index, (call_id, name, content)) in results.iter().enumerate() {
        let key = call_id.trim();
        let resolved_id = pending_result_ids
            .get_mut(key)
            .and_then(VecDeque::pop_front)
            .unwrap_or_else(|| {
                let base = if key.is_empty() {
                    format!("call_result_{index}")
                } else {
                    key.to_string()
                };
                unique_call_id(&base, &mut used_ids)
            });
        messages.push(json!({
            "role": "tool",
            "tool_call_id": resolved_id,
            "name": name,
            "content": content,
        }));
    }
}

/// One outgoing message in the OpenAI chat shape. Image attachments turn the
/// content into multimodal parts; text-only messages stay a plain string.
fn gateway_message(message: OutgoingMessage) -> Value {
    let OutgoingMessage {
        role,
        content,
        name,
        attachments,
        ..
    } = message;
    let images: Vec<String> = attachments
        .into_iter()
        .filter_map(|attachment| {
            if attachment.kind != AttachmentKind::Image {
                return None;
            }
            attachment.data_url.filter(|url| is_valid_image_data_url(url))
        })
        .collect();
    let content = if images.is_empty() {
        Value::String(content)
    } else {
        let mut parts = Vec::with_capacity(images.len() + usize::from(!content.is_empty()));
        if !content.is_empty() {
            parts.push(json!({ "type": "text", "text": content }));
        }
        parts.extend(images.into_iter().map(|url| json!({ "type": "image_url", "image_url": { "url": url } })));
        Value::Array(parts)
    };
    json!({ "role": role, "content": content, "name": name })
}

/// `custom_include_body` / `custom_exclude_body` / `custom_include_headers`
/// for this connection: from `additional_parameters_by_source[<key>]`, or
/// the legacy top-level fields.
fn additional_parameters(document: &Value, format: &str, payload: &mut Map<String, Value>) {
    let key = match format {
        "openai_responses" => "custom_openai_responses",
        "claude_messages" => "custom_claude_messages",
        "gemini_interactions" => "custom_gemini_interactions",
        _ => "custom",
    };
    let entry = document.get("additional_parameters_by_source").and_then(|store| store.get(key));
    let field = |name: &str, legacy: &str| -> String {
        entry
            .and_then(|entry| entry.get(name))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| text(document, legacy))
    };
    let include_body = field("include_body", "custom_include_body");
    let exclude_body = field("exclude_body", "custom_exclude_body");
    let include_headers = field("include_headers", "custom_include_headers");
    if !include_body.is_empty() {
        payload.insert("custom_include_body".to_string(), Value::String(include_body));
    }
    if !exclude_body.is_empty() {
        payload.insert("custom_exclude_body".to_string(), Value::String(exclude_body));
    }
    if !include_headers.is_empty() {
        payload.insert("custom_include_headers".to_string(), Value::String(include_headers));
    }
}

impl PreparedRequest {
    /// The payload with the secret fields and the prompt hidden, for logs.
    pub fn redacted(&self) -> Value {
        let mut copy = self.payload.clone();
        for key in ["proxy_password", "custom_include_headers", "messages"] {
            if copy.contains_key(key) {
                copy.insert(key.to_string(), Value::String("…".to_string()));
            }
        }
        Value::Object(copy)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn base_document(extra: serde_json::Value) -> Value {
        let mut document = json!({
            "custom_model": "gpt-4.1-mini",
            "custom_url": "http://localhost:1234/v1",
            "custom_api_format": "openai_compat",
            "temp_openai": 0.7,
            "openai_max_tokens": 300,
            "show_thoughts": true,
            "power_user": { "custom_stopping_strings": "[\"<END>\", \"\"]", "custom_stopping_strings_macro": false }
        });
        document.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        document
    }

    fn settings(document: &Value) -> ChatCompletionSettings {
        ChatCompletionSettings::from_documents(None, document)
    }

    fn no_macros(text: &str) -> String {
        text.to_string()
    }

    fn messages() -> Vec<OutgoingMessage> {
        vec![
            OutgoingMessage { role: "system".into(), content: "SYS".into(), name: None, attachments: Vec::new(), source: String::new() },
            OutgoingMessage { role: "user".into(), content: "hi".into(), name: Some("Bob".into()), attachments: Vec::new(), source: String::new() },
        ]
    }

    fn image_attachment(id: &str, data_url: Option<&str>) -> crate::services::prompt_assembly::ChatAttachment {
        crate::services::prompt_assembly::ChatAttachment {
            id: id.to_string(),
            kind: AttachmentKind::Image,
            name: "photo.png".to_string(),
            mime_type: "image/png".to_string(),
            data_url: data_url.map(str::to_string),
            text_content: None,
        }
    }

    #[test]
    fn image_attachments_become_multimodal_content_parts() {
        let document = base_document(json!({}));
        let mut outgoing = messages();
        outgoing[1].content = "look at this".into();
        outgoing[1].attachments = vec![image_attachment("a", Some("data:image/png;base64,AAAA"))];
        let payload = prepare(&document, &settings(&document), Operation::Normal, outgoing, &no_macros).unwrap().payload;
        assert_eq!(
            payload["messages"][1]["content"],
            json!([
                { "type": "text", "text": "look at this" },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }
            ])
        );
        assert_eq!(payload["messages"][0]["content"], "SYS", "messages without images stay plain strings");
    }

    #[test]
    fn empty_text_with_images_omits_the_text_part_and_invalid_urls_stay_text() {
        let document = base_document(json!({}));
        let mut outgoing = vec![OutgoingMessage {
            role: "user".into(),
            content: String::new(),
            name: None,
            attachments: vec![image_attachment("a", Some("data:image/jpeg;base64,BBBB"))],
            source: String::new(),
        }];
        let payload = prepare(&document, &settings(&document), Operation::Normal, outgoing.clone(), &no_macros).unwrap().payload;
        assert_eq!(
            payload["messages"][0]["content"],
            json!([{ "type": "image_url", "image_url": { "url": "data:image/jpeg;base64,BBBB" } }])
        );

        outgoing[0].content = "caption".into();
        outgoing[0].attachments[0].data_url = Some("https://example.com/photo.png".to_string());
        let payload = prepare(&document, &settings(&document), Operation::Normal, outgoing, &no_macros).unwrap().payload;
        assert_eq!(payload["messages"][0]["content"], "caption", "an invalid data URL falls back to plain text");
    }

    #[test]
    fn the_custom_request_carries_the_connection_the_model_and_the_parameters() {
        let document = base_document(json!({ "reverse_proxy": "http://proxy", "proxy_password": "pw", "reasoning_effort": "low" }));
        let prepared = prepare(&document, &settings(&document), Operation::Normal, messages(), &no_macros).unwrap();
        let payload = prepared.payload;
        assert_eq!(payload["chat_completion_source"], "custom");
        assert_eq!(payload["custom_api_format"], "openai_compat");
        assert_eq!(payload["custom_url"], "http://localhost:1234/v1");
        assert_eq!(payload["reverse_proxy"], "http://proxy");
        assert_eq!(payload["model"], "gpt-4.1-mini");
        assert_eq!(payload["temperature"], 0.7);
        assert!(payload.get("frequency_penalty").is_none(), "unset parameters are left out");
        assert_eq!(payload["max_tokens"], 300);
        assert_eq!(payload["stream"], true);
        assert_eq!(payload["stream_options"], json!({ "include_usage": true }));
        assert_eq!(payload["stop"], json!(["<END>"]), "empty strings are dropped");
        assert_eq!(payload["include_reasoning"], true);
        assert_eq!(payload["reasoning_effort"], "low");
        assert_eq!(payload["messages"][1], json!({ "role": "user", "content": "hi", "name": "Bob" }));
        assert_eq!(prepared.wire, WireFormat::OpenAi);
        assert_eq!(prepared.connection_key, "custom|gpt-4.1-mini|http://localhost:1234/v1");
        assert_eq!(prepared.stop_strings.strings(), &["<END>".to_string()]);
    }

    #[test]
    fn a_missing_model_or_endpoint_fails_fast() {
        let document = base_document(json!({ "custom_model": "" }));
        assert!(matches!(prepare(&document, &settings(&document), Operation::Normal, messages(), &no_macros), Err(ApplicationError::ValidationError(_))));
        let document = base_document(json!({ "custom_url": "" }));
        assert!(prepare(&document, &settings(&document), Operation::Normal, messages(), &no_macros).is_err());
    }

    #[test]
    fn claude_messages_get_the_prefill_unless_the_continuation_prefills() {
        let mut document = base_document(json!({ "custom_api_format": "claude_messages", "assistant_prefill": "PREF", "assistant_impersonation": "IMP", "top_k_openai": 5, "use_sysprompt": true }));
        document["power_user"]["custom_stopping_strings"] = json!("[]");
        let settings = settings(&document);
        let prepared = prepare(&document, &settings, Operation::Normal, messages(), &no_macros).unwrap();
        assert_eq!(prepared.wire, WireFormat::Claude);
        assert_eq!(prepared.payload["assistant_prefill"], "PREF");
        assert_eq!(prepared.payload["top_k"], 5);
        assert_eq!(prepared.payload["use_sysprompt"], true);
        assert!(prepared.payload.get("stream_options").is_none(), "Anthropic has no stream options");
        assert_eq!(prepare(&document, &settings, Operation::Impersonate, messages(), &no_macros).unwrap().payload["assistant_prefill"], "IMP");
        let mut prefill = settings.clone();
        prefill.continue_prefill = true;
        assert!(prepare(&document, &prefill, Operation::Continue, messages(), &no_macros).unwrap().payload.get("assistant_prefill").is_none());
        assert_eq!(prepare(&document, &settings, Operation::Continue, messages(), &no_macros).unwrap().payload["assistant_prefill"], "PREF", "a nudge continuation keeps the prefill");
    }

    #[test]
    fn additional_parameters_come_from_the_store_or_the_legacy_fields() {
        let document = base_document(json!({
            "custom_include_body": "legacy: 1",
            "additional_parameters_by_source": { "custom": { "include_body": "store: 1", "exclude_body": "[\"top_p\"]" } }
        }));
        let payload = prepare(&document, &settings(&document), Operation::Normal, messages(), &no_macros).unwrap().payload;
        assert_eq!(payload["custom_include_body"], "store: 1");
        assert_eq!(payload["custom_exclude_body"], "[\"top_p\"]");
        assert!(payload.get("custom_include_headers").is_none());

        let mut document = base_document(json!({ "custom_api_format": "openai_responses", "custom_include_headers": "{\"x\":1}" }));
        document["additional_parameters_by_source"] = json!({ "custom": { "include_body": "wrong key" } });
        let payload = prepare(&document, &settings(&document), Operation::Normal, messages(), &no_macros).unwrap().payload;
        assert_eq!(payload["custom_include_headers"], "{\"x\":1}");
        assert!(payload.get("custom_include_body").is_none(), "the openai_compat entry does not leak into responses");
    }

    #[test]
    fn stopping_strings_expand_macros_when_the_setting_says_so() {
        let mut document = base_document(json!({}));
        document["power_user"]["custom_stopping_strings"] = json!("[\"{{char}} says\", \"x\", 5]");
        document["power_user"]["custom_stopping_strings_macro"] = json!(true);
        let strings = stopping_strings(&document, &|text| text.replace("{{char}}", "Alice"));
        assert_eq!(strings.strings(), &["Alice says".to_string(), "x".to_string()]);
        document["power_user"]["custom_stopping_strings"] = json!("not json");
        assert!(stopping_strings(&document, &no_macros).is_empty());
        assert_eq!(continue_postfix(&document), "");
        assert_eq!(continue_postfix(&json!({ "oai_settings": { "continue_postfix": " " } })), " ");
    }

    #[test]
    fn the_cleanup_switches_come_from_power_user() {
        let document = json!({ "power_user": { "trim_spaces": true, "allow_name2_display": true } });
        let cleanup = reply_cleanup(&document, "Bob", "Alice");
        assert!(cleanup.trim_spaces && cleanup.allow_character_name && !cleanup.allow_user_name && !cleanup.collapse_newlines);
        assert_eq!((cleanup.user_name.as_str(), cleanup.character_name.as_str()), ("Bob", "Alice"));
    }

    #[test]
    fn redacted_hides_the_secret_fields_and_the_prompt() {
        let document = base_document(json!({ "reverse_proxy": "http://proxy", "proxy_password": "pw" }));
        let prepared = prepare(&document, &settings(&document), Operation::Normal, messages(), &no_macros).unwrap();
        let redacted = prepared.redacted();
        assert_eq!(redacted["proxy_password"], "…");
        assert_eq!(redacted["messages"], "…");
        assert!(redacted.get("custom_include_headers").is_none());
        assert_eq!(redacted["model"], "gpt-4.1-mini");
    }

    #[test]
    fn every_custom_format_builds_a_payload_with_the_right_wire_format() {
        let formats = [
            ("openai_compat", WireFormat::OpenAi, true),
            ("openai_responses", WireFormat::OpenAi, false),
            ("claude_messages", WireFormat::Claude, false),
            ("gemini_interactions", WireFormat::OpenAi, false),
        ];
        for (format, wire, include_usage) in formats {
            let document = base_document(json!({ "custom_api_format": format }));
            let prepared = prepare(&document, &settings(&document), Operation::Normal, messages(), &no_macros).unwrap();
            assert_eq!(prepared.wire, wire, "{format}");
            assert_eq!(prepared.payload["custom_api_format"], format);
            assert_eq!(prepared.payload["stream"], true, "{format}");
            assert_eq!(
                prepared.payload.get("stream_options"),
                include_usage.then(|| json!({ "include_usage": true })).as_ref(),
                "{format}"
            );
            assert_eq!(prepared.payload["model"], "gpt-4.1-mini");
            assert_eq!(prepared.payload["messages"].as_array().unwrap().len(), 2);
        }
    }

    #[test]
    fn attach_tools_sets_tools_only_when_there_are_any() {
        let mut payload = Map::new();
        attach_tools(&mut payload, Vec::new());
        assert!(payload.get("tools").is_none(), "no tools: the payload is untouched");
        let tool = json!({ "type": "function", "function": { "name": "roll_dice" } });
        attach_tools(&mut payload, vec![tool.clone()]);
        assert_eq!(payload["tools"], json!([tool]));
    }

    #[test]
    fn append_tool_round_messages_appends_the_assistant_call_and_tool_result() {
        let mut payload = Map::new();
        payload.insert("messages".to_string(), json!([{ "role": "user", "content": "roll" }]));
        let calls = vec![
            ToolCall { index: 0, id: Some("call_1".to_string()), name: Some("roll_dice".to_string()), arguments: "{\"sides\":20}".to_string() },
            ToolCall { index: 1, id: Some("call_2".to_string()), name: Some("flip".to_string()), arguments: "{}".to_string() },
        ];
        let results = vec![
            ("call_1".to_string(), "roll_dice".to_string(), "15".to_string()),
            ("call_2".to_string(), "flip".to_string(), "heads".to_string()),
        ];
        append_tool_round_messages(&mut payload, "Let me roll.", &calls, &results);
        assert_eq!(
            payload["messages"],
            json!([
                { "role": "user", "content": "roll" },
                {
                    "role": "assistant",
                    "content": "Let me roll.",
                    "tool_calls": [
                        {
                            "id": "call_1",
                            "type": "function",
                            "function": { "name": "roll_dice", "arguments": "{\"sides\":20}" }
                        },
                        {
                            "id": "call_2",
                            "type": "function",
                            "function": { "name": "flip", "arguments": "{}" }
                        }
                    ]
                },
                { "role": "tool", "tool_call_id": "call_1", "name": "roll_dice", "content": "15" },
                { "role": "tool", "tool_call_id": "call_2", "name": "flip", "content": "heads" }
            ])
        );
    }

    #[test]
    fn append_tool_round_messages_creates_messages_when_absent_and_keeps_empty_text() {
        let mut payload = Map::new();
        let calls = vec![ToolCall { index: 0, id: None, name: Some("roll".to_string()), arguments: "{}".to_string() }];
        let results = vec![("call_0".to_string(), "roll".to_string(), "4".to_string())];
        append_tool_round_messages(&mut payload, "", &calls, &results);
        assert_eq!(payload["messages"][0]["role"], "assistant");
        assert_eq!(payload["messages"][0]["content"], "");
        assert_eq!(payload["messages"][0]["tool_calls"][0]["id"], "call_0", "a missing call id gets a stable fallback");
        assert_eq!(payload["messages"][0]["tool_calls"][0]["function"]["name"], "roll");
        assert_eq!(payload["messages"][1]["role"], "tool");
    }

    #[test]
    fn the_stop_strings_sent_to_the_api_are_capped_at_four_while_all_are_kept_for_the_guard() {
        let mut document = base_document(json!({}));
        document["power_user"]["custom_stopping_strings"] = json!("[\"a\", \"b\", \"c\", \"d\", \"e\", \"f\"]");
        let prepared = prepare(&document, &settings(&document), Operation::Normal, messages(), &no_macros).unwrap();
        assert_eq!(prepared.payload["stop"], json!(["a", "b", "c", "d"]));
        assert_eq!(prepared.stop_strings.strings(), &["a", "b", "c", "d", "e", "f"]);
    }

    #[test]
    fn append_tool_round_messages_normalizes_arguments_and_deduplicates_call_ids() {
        let mut payload = Map::new();
        let calls = vec![
            ToolCall { index: 0, id: Some("call_dup".to_string()), name: Some("roll_dice".to_string()), arguments: "   ".to_string() },
            ToolCall { index: 1, id: Some("call_dup".to_string()), name: Some("calc".to_string()), arguments: "{not json".to_string() },
        ];
        let results = vec![
            ("call_dup".to_string(), "roll_dice".to_string(), "1".to_string()),
            ("call_dup".to_string(), "calc".to_string(), "2".to_string()),
        ];
        append_tool_round_messages(&mut payload, "", &calls, &results);

        let tool_calls = payload["messages"][0]["tool_calls"].as_array().expect("tool calls");
        assert_eq!(tool_calls[0]["id"], "call_dup");
        assert_eq!(tool_calls[0]["function"]["arguments"], "{}", "empty arguments become an empty object");
        assert_eq!(tool_calls[1]["id"], "call_dup_2", "duplicate ids are made unique");
        let wrapped: Value = serde_json::from_str(tool_calls[1]["function"]["arguments"].as_str().expect("arguments string"))
            .expect("invalid arguments are wrapped as valid JSON");
        assert_eq!(wrapped, json!({ "_raw": "{not json" }));
        assert_eq!(payload["messages"][1]["tool_call_id"], "call_dup");
        assert_eq!(payload["messages"][2]["tool_call_id"], "call_dup_2");
    }
}
