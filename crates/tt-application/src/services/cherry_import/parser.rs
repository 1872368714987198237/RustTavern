//! Cherry Studio export shape parsers (v1.x backups, v0.x topic lists,
//! single-conversation and Markdown wrappers).

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use chrono::{NaiveDateTime, TimeZone, Utc};
use serde_json::{Map, Value};
use tt_domain::models::chat::{humanized_date, parse_message_timestamp};

use super::{
    DEFAULT_ASSISTANT_NAME, DEFAULT_TOPIC_TITLE, ParsedExport, ParsedMessage, ParsedTopic, Role,
    combine_prompts,
};
use crate::services::prompt_assembly::{AttachmentKind, ChatAttachment, validate_attachments};

#[derive(Debug, Default)]
struct AssistantMeta {
    id: Option<String>,
    name: String,
    prompt: Option<String>,
    topic_titles: HashMap<String, String>,
}

#[derive(Debug, Default)]
struct BlockIndex<'a> {
    by_id: HashMap<&'a str, &'a Value>,
    by_message: HashMap<&'a str, Vec<&'a Value>>,
}

fn decode_json<'a>(value: &'a Value, depth: u8) -> Cow<'a, Value> {
    if depth >= 4 {
        return Cow::Borrowed(value);
    }
    if let Value::String(text) = value {
        let trimmed = text.trim();
        if (trimmed.starts_with('{') || trimmed.starts_with('['))
            && let Ok(parsed) = serde_json::from_str::<Value>(trimmed)
        {
            return Cow::Owned(parsed);
        }
    }
    Cow::Borrowed(value)
}

fn string_field<'a>(object: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| object.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(super) fn is_markdown_wrapper(root: &Value) -> bool {
    let Some(object) = root.as_object() else {
        return false;
    };
    if object
        .get("format")
        .and_then(Value::as_str)
        .is_some_and(|format| format.trim().eq_ignore_ascii_case("markdown"))
    {
        return true;
    }
    object.get("content").is_some_and(Value::is_string)
        && !object.contains_key("messages")
        && !object.contains_key("topics")
        && !object.contains_key("indexedDB")
}

pub(super) fn parse_format_a(root: &Value, indexed_db_value: &Value) -> Result<ParsedExport, String> {
    let mut warnings = Vec::new();
    let indexed = decode_json(indexed_db_value, 0);
    let Some(db) = indexed.as_ref().as_object() else {
        return Err("indexedDB must be an object".to_string());
    };

    let mut assistants = Vec::new();
    collect_local_storage_assistants(root, &mut assistants, &mut warnings);
    if let Some(value) = db.get("assistants") {
        collect_assistants_from_value(value, 1, &mut assistants, &mut warnings);
    }

    let assistant_by_id: HashMap<&str, &AssistantMeta> = assistants
        .iter()
        .filter_map(|assistant| assistant.id.as_deref().map(|id| (id, assistant)))
        .collect();
    let assistant_by_topic: HashMap<&str, &AssistantMeta> = assistants
        .iter()
        .flat_map(|assistant| {
            assistant
                .topic_titles
                .keys()
                .map(move |topic_id| (topic_id.as_str(), assistant))
        })
        .collect();

    let blocks_value = db.get("message_blocks").map(|value| decode_json(value, 1));
    let mut blocks = BlockIndex::default();
    if let Some(blocks_value) = blocks_value.as_deref() {
        match blocks_value {
            Value::Array(array) => {
                for block in array {
                    index_block(block, &mut blocks);
                }
            }
            Value::Object(map) => {
                for block in map.values() {
                    index_block(block, &mut blocks);
                }
            }
            _ => {}
        }
    }

    let indexed_messages_value = db.get("messages").map(|value| decode_json(value, 1));
    let topics_value = db
        .get("topics")
        .map(|value| decode_json(value, 1))
        .ok_or_else(|| "indexedDB.topics is missing".to_string())?;
    let topic_values: Vec<&Value> = match topics_value.as_ref() {
        Value::Array(array) => array.iter().collect(),
        Value::Object(map) => map.values().collect(),
        _ => return Err("indexedDB.topics must be an array".to_string()),
    };

    let mut topics = Vec::with_capacity(topic_values.len());
    for (index, topic_value) in topic_values.iter().enumerate() {
        let Some(topic) = topic_value.as_object() else {
            warnings.push(format!("Skipped non-object Topic at index {index}"));
            continue;
        };
        let topic_id = string_field(topic, &["id", "topicId", "topic_id"])
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("cherry-topic-{}", index + 1));
        let assistant_id = string_field(topic, &["assistantId", "assistant_id"])
            .map(ToOwned::to_owned)
            .or_else(|| {
                topic
                    .get("assistant")
                    .and_then(Value::as_object)
                    .and_then(|assistant| string_field(assistant, &["id"]))
                    .map(ToOwned::to_owned)
            });
        let assistant_meta = assistant_id
            .as_deref()
            .and_then(|id| assistant_by_id.get(id).copied())
            .or_else(|| assistant_by_topic.get(topic_id.as_str()).copied());
        let title = string_field(topic, &["name", "title"])
            .map(ToOwned::to_owned)
            .or_else(|| {
                assistant_meta.and_then(|meta| meta.topic_titles.get(&topic_id).cloned())
            })
            .unwrap_or_else(|| DEFAULT_TOPIC_TITLE.to_string());
        let assistant_name = assistant_meta
            .map(|meta| meta.name.trim().to_string())
            .filter(|name| !name.is_empty())
            .or_else(|| {
                topic
                    .get("assistant")
                    .and_then(Value::as_object)
                    .and_then(|assistant| string_field(assistant, &["name"]))
                    .map(ToOwned::to_owned)
            })
            .unwrap_or_else(|| DEFAULT_ASSISTANT_NAME.to_string());
        let assistant_prompt = assistant_meta
            .and_then(|meta| meta.prompt.clone())
            .or_else(|| {
                topic
                    .get("assistant")
                    .and_then(Value::as_object)
                    .and_then(|assistant| string_field(assistant, &["prompt", "systemPrompt"]))
                    .map(ToOwned::to_owned)
            });
        let explicit_system_prompt = string_field(topic, &["system_prompt", "systemPrompt"])
            .map(ToOwned::to_owned);

        let inline_messages = topic.get("messages").map(|value| decode_json(value, 1));
        let message_slice: Vec<&Value> = if let Some(Value::Array(array)) =
            inline_messages.as_deref()
        {
            array.iter().collect()
        } else {
            indexed_messages_value
                .as_deref()
                .and_then(Value::as_array)
                .map(|array| {
                    array
                        .iter()
                        .filter(|message| {
                            message
                                .get("topicId")
                                .or_else(|| message.get("topic_id"))
                                .and_then(Value::as_str)
                                == Some(topic_id.as_str())
                        })
                        .collect()
                })
                .unwrap_or_default()
        };

        let (messages, system_messages) = parse_topic_messages(
            &message_slice,
            Some(&blocks),
            &topic_id,
            &mut warnings,
        );
        let system_prompt = combine_prompts([
            explicit_system_prompt.as_deref(),
            (!system_messages.is_empty()).then(|| system_messages.join("\n\n")).as_deref(),
        ]);
        topics.push(ParsedTopic {
            topic_id,
            title,
            assistant_name,
            assistant_prompt,
            system_prompt,
            messages,
        });
    }

    Ok(ParsedExport { topics, warnings })
}

fn collect_local_storage_assistants(
    root: &Value,
    assistants: &mut Vec<AssistantMeta>,
    warnings: &mut Vec<String>,
) {
    let Some(storage_value) = root.get("localStorage") else {
        return;
    };
    let storage = decode_json(storage_value, 0);
    let persist = match storage.as_ref() {
        Value::Object(object) => object
            .get("persist:cherry-studio")
            .or_else(|| {
                object
                    .contains_key("assistants")
                    .then_some(storage.as_ref())
            })
            .or_else(|| {
                object
                    .iter()
                    .find(|(key, _)| key.contains("cherry-studio"))
                    .map(|(_, value)| value)
            }),
        Value::String(_) => Some(storage.as_ref()),
        _ => None,
    };
    let Some(persist) = persist else {
        return;
    };
    let decoded = decode_json(persist, 1);
    if let Some(object) = decoded.as_ref().as_object()
        && let Some(value) = object.get("assistants")
    {
        collect_assistants_from_value(value, 2, assistants, warnings);
    }
}

fn collect_assistants_from_value(
    value: &Value,
    depth: u8,
    assistants: &mut Vec<AssistantMeta>,
    warnings: &mut Vec<String>,
) {
    if depth > 4 {
        warnings.push("Skipped deeply nested assistants payload".to_string());
        return;
    }
    let decoded = decode_json(value, depth);
    match decoded.as_ref() {
        Value::Array(array) => {
            for item in array {
                parse_assistant_object(item, depth, assistants, warnings);
            }
        }
        Value::Object(object) => {
            if let Some(nested) = object.get("assistants") {
                collect_assistants_from_value(nested, depth + 1, assistants, warnings);
            } else if object.contains_key("name")
                || object.contains_key("prompt")
                || object.contains_key("id")
            {
                parse_assistant_object(decoded.as_ref(), depth, assistants, warnings);
            } else {
                for item in object.values() {
                    if item.is_object() {
                        parse_assistant_object(item, depth, assistants, warnings);
                    }
                }
            }
        }
        _ => {}
    }
}

fn parse_assistant_object(
    value: &Value,
    _depth: u8,
    assistants: &mut Vec<AssistantMeta>,
    _warnings: &mut Vec<String>,
) {
    let Some(object) = value.as_object() else {
        return;
    };
    let id = string_field(object, &["id", "assistantId"]).map(ToOwned::to_owned);
    let name = string_field(object, &["name", "title"])
        .unwrap_or_default()
        .to_string();
    let prompt = string_field(object, &["prompt", "systemPrompt", "system_prompt"])
        .map(ToOwned::to_owned);
    let mut topic_titles = HashMap::new();
    if let Some(topics_value) = object.get("topics") {
        let decoded = decode_json(topics_value, 2);
        if let Some(array) = decoded.as_ref().as_array() {
            for topic in array {
                let Some(topic_object) = topic.as_object() else {
                    continue;
                };
                let Some(topic_id) = string_field(topic_object, &["id"]) else {
                    continue;
                };
                if let Some(title) = string_field(topic_object, &["name", "title"]) {
                    topic_titles.insert(topic_id.to_string(), title.to_string());
                }
            }
        }
    }
    assistants.push(AssistantMeta {
        id,
        name,
        prompt,
        topic_titles,
    });
}

fn index_block<'a>(block: &'a Value, index: &mut BlockIndex<'a>) {
    if let Some(id) = block.get("id").and_then(Value::as_str) {
        index.by_id.entry(id).or_insert(block);
    }
    if let Some(message_id) = block
        .get("messageId")
        .or_else(|| block.get("message_id"))
        .and_then(Value::as_str)
    {
        index.by_message.entry(message_id).or_default().push(block);
    }
}

pub(super) fn parse_format_b(topics_value: &Value, root: &Value) -> Result<ParsedExport, String> {
    let mut warnings = Vec::new();
    let decoded = decode_json(topics_value, 0);
    let topic_values: Vec<&Value> = match decoded.as_ref() {
        Value::Array(array) => array.iter().collect(),
        Value::Object(map) => map.values().collect(),
        _ => return Err("topics must be an array".to_string()),
    };
    let root_assistant = root.get("assistantName").or_else(|| root.get("assistant_name"));
    let root_prompt = root
        .get("assistantPrompt")
        .or_else(|| root.get("assistant_prompt"));

    let mut topics = Vec::with_capacity(topic_values.len());
    for (index, topic_value) in topic_values.iter().enumerate() {
        let Some(topic) = topic_value.as_object() else {
            warnings.push(format!("Skipped non-object topic at index {index}"));
            continue;
        };
        let topic_id = string_field(topic, &["id", "topicId", "topic_id"])
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("cherry-topic-{}", index + 1));
        let title = string_field(topic, &["name", "title"])
            .unwrap_or(DEFAULT_TOPIC_TITLE)
            .to_string();
        let assistant_name = string_field(topic, &["assistantName", "assistant_name"])
            .or_else(|| root_assistant.and_then(Value::as_str).map(str::trim))
            .filter(|name| !name.is_empty())
            .unwrap_or(DEFAULT_ASSISTANT_NAME)
            .to_string();
        let assistant_prompt = string_field(topic, &["assistantPrompt", "assistant_prompt"])
            .or_else(|| root_prompt.and_then(Value::as_str))
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let explicit_system_prompt = string_field(topic, &["system_prompt", "systemPrompt"])
            .map(ToOwned::to_owned);

        let messages_cow = topic.get("messages").map(|value| decode_json(value, 1));
        let message_slice: Vec<&Value> = messages_cow
            .as_deref()
            .and_then(Value::as_array)
            .map(|array| array.iter().collect())
            .unwrap_or_default();
        let (messages, system_messages) =
            parse_topic_messages(&message_slice, None, &topic_id, &mut warnings);
        let system_prompt = combine_prompts([
            explicit_system_prompt.as_deref(),
            (!system_messages.is_empty()).then(|| system_messages.join("\n\n")).as_deref(),
        ]);
        topics.push(ParsedTopic {
            topic_id,
            title,
            assistant_name,
            assistant_prompt,
            system_prompt,
            messages,
        });
    }
    Ok(ParsedExport { topics, warnings })
}

pub(super) fn parse_format_c(root: &Value) -> Result<ParsedExport, String> {
    let mut warnings = Vec::new();
    let Some(object) = root.as_object() else {
        return Err("messages export must be a JSON object".to_string());
    };
    let topic_id = string_field(object, &["id", "topicId", "topic_id"])
        .unwrap_or("cherry-conversation-1")
        .to_string();
    let title = string_field(object, &["title", "name"])
        .unwrap_or(DEFAULT_TOPIC_TITLE)
        .to_string();
    let assistant_name = string_field(object, &["assistantName", "assistant_name"])
        .unwrap_or(DEFAULT_ASSISTANT_NAME)
        .to_string();
    let assistant_prompt = string_field(object, &["assistantPrompt", "assistant_prompt"])
        .map(ToOwned::to_owned);
    let explicit_system_prompt =
        string_field(object, &["system_prompt", "systemPrompt"]).map(ToOwned::to_owned);
    let messages_value = object
        .get("messages")
        .map(|value| decode_json(value, 1));
    let message_slice: Vec<&Value> = messages_value
        .as_deref()
        .and_then(Value::as_array)
        .map(|array| array.iter().collect())
        .unwrap_or_default();
    let (messages, system_messages) =
        parse_topic_messages(&message_slice, None, &topic_id, &mut warnings);
    let system_prompt = combine_prompts([
        explicit_system_prompt.as_deref(),
        (!system_messages.is_empty()).then(|| system_messages.join("\n\n")).as_deref(),
    ]);
    Ok(ParsedExport {
        topics: vec![ParsedTopic {
            topic_id,
            title,
            assistant_name,
            assistant_prompt,
            system_prompt,
            messages,
        }],
        warnings,
    })
}

pub(super) fn parse_markdown_wrapper(root: &Value) -> Result<ParsedExport, String> {
    let Some(object) = root.as_object() else {
        return Err("markdown export must be a JSON object".to_string());
    };
    let content = object
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut warnings = Vec::new();
    let (messages, system_messages) = parse_markdown_messages(content);
    let topic_id = string_field(object, &["id"]).unwrap_or("cherry-markdown-1").to_string();
    let title = string_field(object, &["title", "name"])
        .unwrap_or(DEFAULT_TOPIC_TITLE)
        .to_string();
    let assistant_name = string_field(object, &["assistantName", "assistant_name"])
        .unwrap_or(DEFAULT_ASSISTANT_NAME)
        .to_string();
    let assistant_prompt = string_field(object, &["assistantPrompt", "assistant_prompt"])
        .map(ToOwned::to_owned);
    let explicit_system_prompt =
        string_field(object, &["system_prompt", "systemPrompt"]).map(ToOwned::to_owned);
    let system_prompt = combine_prompts([
        explicit_system_prompt.as_deref(),
        (!system_messages.is_empty()).then(|| system_messages.join("\n\n")).as_deref(),
    ]);
    if messages.is_empty() {
        warnings.push("Markdown export contained no recognizable conversation turns".to_string());
    }
    Ok(ParsedExport {
        topics: vec![ParsedTopic {
            topic_id,
            title,
            assistant_name,
            assistant_prompt,
            system_prompt,
            messages,
        }],
        warnings,
    })
}

fn parse_topic_messages(
    messages: &[&Value],
    blocks: Option<&BlockIndex<'_>>,
    topic_id: &str,
    warnings: &mut Vec<String>,
) -> (Vec<ParsedMessage>, Vec<String>) {
    let mut parsed = Vec::new();
    let mut system_messages = Vec::new();
    for (message_index, message_value) in messages.iter().enumerate() {
        let Some(message) = message_value.as_object() else {
            warnings.push(format!(
                "Skipped non-object message {message_index} in topic {topic_id}"
            ));
            continue;
        };
        let raw_role = string_field(message, &["role"])
            .unwrap_or_default()
            .to_ascii_lowercase();
        let message_id = string_field(message, &["id"]);

        let resolved_blocks = resolve_message_blocks(message, message_id, blocks, topic_id, warnings);
        let mut text_parts = Vec::new();
        let mut thinking_parts = Vec::new();
        let mut attachments = Vec::new();

        for block in resolved_blocks {
            let block_type = block
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            let content = block_text_content(block);
            match block_type.as_str() {
                "main_text" | "code" | "citation" => {
                    if !content.trim().is_empty() {
                        text_parts.push(content);
                    }
                }
                "thinking" | "reasoning" => {
                    if !content.trim().is_empty() {
                        thinking_parts.push(content);
                    }
                }
                "image" => {
                    if let Some(data_url) = block_image_data_url(block) {
                        push_image_attachment(&mut attachments, &data_url, warnings);
                    }
                }
                "" => {
                    if !content.trim().is_empty() {
                        text_parts.push(content);
                    }
                }
                other => {
                    if !content.trim().is_empty() {
                        text_parts.push(content);
                    }
                    warnings.push(format!(
                        "Topic {topic_id}: imported unsupported block type `{other}` as text"
                    ));
                }
            }
        }

        if text_parts.is_empty()
            && let Some(content) = message.get("content").and_then(Value::as_str)
            && !content.trim().is_empty()
        {
            text_parts.push(content.to_string());
        } else if text_parts.is_empty()
            && let Some(content) = message.get("text").and_then(Value::as_str)
            && !content.trim().is_empty()
        {
            text_parts.push(content.to_string());
        }

        for field in [
            "reasoning_content",
            "reasoning",
            "thinking",
            "reasoningContent",
        ] {
            if let Some(value) = message.get(field).and_then(Value::as_str) {
                let trimmed = value.trim();
                if !trimmed.is_empty()
                    && !thinking_parts.iter().any(|part| part.trim() == trimmed)
                {
                    thinking_parts.push(trimmed.to_string());
                }
            }
        }

        let content = text_parts
            .iter()
            .map(|part| part.trim())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        let reasoning = {
            let joined = thinking_parts
                .iter()
                .map(|part| part.trim())
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            (!joined.is_empty()).then_some(joined)
        };
        let model = message_model(message);
        let send_date = normalize_send_date(
            message
                .get("createdAt")
                .or_else(|| message.get("created_at"))
                .or_else(|| message.get("created"))
                .or_else(|| message.get("timestamp")),
        );

        let role = match raw_role.as_str() {
            "system" | "developer" => {
                if !content.trim().is_empty() {
                    system_messages.push(content);
                }
                continue;
            }
            "user" | "human" => Role::User,
            "assistant" | "ai" | "bot" | "model" | "char" => Role::Assistant,
            _ => {
                warnings.push(format!(
                    "Topic {topic_id}: skipped message {message_index} with unknown role `{raw_role}`"
                ));
                continue;
            }
        };

        if content.trim().is_empty() && reasoning.is_none() && attachments.is_empty() {
            continue;
        }

        parsed.push(ParsedMessage {
            role,
            content,
            reasoning,
            model,
            send_date,
            attachments,
        });
    }
    (parsed, system_messages)
}

fn resolve_message_blocks<'a>(
    message: &'a Map<String, Value>,
    message_id: Option<&str>,
    blocks: Option<&BlockIndex<'a>>,
    topic_id: &str,
    warnings: &mut Vec<String>,
) -> Vec<&'a Value> {
    let Some(blocks) = blocks else {
        return Vec::new();
    };
    let mut resolved: Vec<&'a Value> = Vec::new();
    let mut included_ids: HashSet<&'a str> = HashSet::new();

    if let Some(blocks_value) = message.get("blocks") {
        let decoded = decode_json(blocks_value, 1);
        if let Some(array) = decoded.as_ref().as_array() {
            for item in array {
                match item {
                    Value::String(block_id) => {
                        if let Some(block) = blocks.by_id.get(block_id.as_str()) {
                            if let Some(id) = block.get("id").and_then(Value::as_str) {
                                included_ids.insert(id);
                            }
                            resolved.push(*block);
                        } else {
                            warnings.push(format!(
                                "Topic {topic_id}: message block `{block_id}` was not found"
                            ));
                        }
                    }
                    Value::Object(object) => {
                        if let Some(block_id) = object.get("id").and_then(Value::as_str) {
                            if let Some(block) = blocks.by_id.get(block_id) {
                                if let Some(id) = block.get("id").and_then(Value::as_str) {
                                    included_ids.insert(id);
                                }
                                resolved.push(*block);
                            } else {
                                warnings.push(format!(
                                    "Topic {topic_id}: inline message block `{block_id}` was not found"
                                ));
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if let Some(message_id) = message_id
        && let Some(linked) = blocks.by_message.get(message_id)
    {
        for block in linked {
            let block_id = block.get("id").and_then(Value::as_str);
            if block_id.is_some_and(|id| included_ids.contains(id)) {
                continue;
            }
            resolved.push(*block);
        }
    }
    resolved
}

fn block_text_content(block: &Value) -> String {
    block
        .get("content")
        .or_else(|| block.get("text"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn block_image_data_url(block: &Value) -> Option<String> {
    if let Some(url) = block.get("url").and_then(Value::as_str)
        && url.starts_with("data:")
    {
        return Some(url.to_string());
    }
    match block.get("file") {
        Some(Value::String(value)) if value.starts_with("data:") => Some(value.clone()),
        Some(Value::Object(file)) => file
            .get("url")
            .or_else(|| file.get("data"))
            .or_else(|| file.get("content"))
            .and_then(Value::as_str)
            .filter(|value| value.starts_with("data:"))
            .map(ToOwned::to_owned),
        _ => None,
    }
}

fn push_image_attachment(
    attachments: &mut Vec<ChatAttachment>,
    data_url: &str,
    warnings: &mut Vec<String>,
) {
    let index = attachments.len() + 1;
    let mime_type = data_url
        .strip_prefix("data:")
        .and_then(|rest| rest.split(';').next())
        .filter(|mime| !mime.trim().is_empty())
        .unwrap_or("image/png")
        .to_string();
    let extension = match mime_type.rsplit('/').next().unwrap_or("png") {
        "jpeg" => "jpg",
        "svg+xml" => "svg",
        other if !other.is_empty() => other,
        _ => "png",
    };
    let attachment = ChatAttachment {
        id: format!("cherry-image-{index}"),
        kind: AttachmentKind::Image,
        name: format!("image-{index}.{extension}"),
        mime_type,
        data_url: Some(data_url.to_string()),
        text_content: None,
    };
    if validate_attachments(std::slice::from_ref(&attachment)).is_ok() {
        attachments.push(attachment);
    } else {
        warnings.push(format!(
            "Skipped an invalid or oversized inline image attachment ({index})"
        ));
    }
}

fn message_model(message: &Map<String, Value>) -> Option<String> {
    let value = message.get("model")?;
    match value {
        Value::String(model) => {
            let trimmed = model.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Value::Object(model) => string_field(model, &["name", "id"]).map(ToOwned::to_owned),
        _ => None,
    }
}

fn normalize_send_date(raw: Option<&Value>) -> String {
    let now = Utc::now();
    match raw {
        None | Some(Value::Null) => humanized_date(now),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return humanized_date(now);
            }
            if parse_message_timestamp(trimmed) > 0 {
                return trimmed.to_string();
            }
            if let Ok(naive) = NaiveDateTime::parse_from_str(trimmed, "%Y-%m-%d %H:%M:%S")
                && let Some(local) = chrono::Local.from_local_datetime(&naive).single()
            {
                return local.to_rfc3339();
            }
            humanized_date(now)
        }
        Some(Value::Number(number)) => {
            let Some(epoch) = number.as_i64() else {
                return humanized_date(now);
            };
            let millis = if epoch.unsigned_abs() < 100_000_000_000 {
                epoch.saturating_mul(1000)
            } else {
                epoch
            };
            match Utc.timestamp_millis_opt(millis).single() {
                Some(date) => date.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                None => humanized_date(now),
            }
        }
        _ => humanized_date(now),
    }
}

const THINK_OPEN: &str = "<think>";
const THINK_CLOSE: &str = "</think>";

fn parse_markdown_messages(content: &str) -> (Vec<ParsedMessage>, Vec<String>) {
    let mut messages = Vec::new();
    let mut system_messages = Vec::new();
    let mut current_role: Option<MarkRole> = None;
    let mut buffer: Vec<&str> = Vec::new();
    let mut saw_role = false;
    let mut in_code_fence = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            if current_role.is_some() {
                buffer.push(line);
            }
            continue;
        }
        if !in_code_fence
            && let Some(role) = markdown_role_heading(line)
        {
            flush_markdown_turn(
                current_role,
                &buffer,
                &mut messages,
                &mut system_messages,
            );
            buffer.clear();
            current_role = Some(role);
            saw_role = true;
            continue;
        }
        if current_role.is_some() {
            buffer.push(line);
        }
    }
    flush_markdown_turn(
        current_role,
        &buffer,
        &mut messages,
        &mut system_messages,
    );

    if !saw_role {
        let (text, reasoning) = extract_think_blocks(content.trim());
        if !text.is_empty() || reasoning.is_some() {
            messages.push(ParsedMessage {
                role: Role::Assistant,
                content: text,
                reasoning,
                model: None,
                send_date: humanized_date(Utc::now()),
                attachments: Vec::new(),
            });
        }
    }
    (messages, system_messages)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarkRole {
    System,
    User,
    Assistant,
}

fn flush_markdown_turn(
    role: Option<MarkRole>,
    buffer: &[&str],
    messages: &mut Vec<ParsedMessage>,
    system_messages: &mut Vec<String>,
) {
    let Some(role) = role else {
        return;
    };
    let raw = buffer.join("\n");
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    match role {
        MarkRole::System => system_messages.push(trimmed.to_string()),
        MarkRole::User => messages.push(ParsedMessage {
            role: Role::User,
            content: trimmed.to_string(),
            reasoning: None,
            model: None,
            send_date: humanized_date(Utc::now()),
            attachments: Vec::new(),
        }),
        MarkRole::Assistant => {
            let (content, reasoning) = extract_think_blocks(trimmed);
            if !content.is_empty() || reasoning.is_some() {
                messages.push(ParsedMessage {
                    role: Role::Assistant,
                    content,
                    reasoning,
                    model: None,
                    send_date: humanized_date(Utc::now()),
                    attachments: Vec::new(),
                });
            }
        }
    }
}

fn markdown_role_heading(line: &str) -> Option<MarkRole> {
    let trimmed = line.trim();
    let heading = if trimmed.starts_with('#') {
        trimmed.trim_start_matches('#').trim()
    } else {
        let stripped = trimmed
            .trim_start_matches(['*', '>', '-', ' '])
            .trim();
        let (prefix, _) = stripped.split_once(':')?;
        let prefix = prefix.trim().trim_matches('*').trim();
        if prefix.is_empty() || prefix.chars().count() > 24 {
            return None;
        }
        prefix
    };
    let cleaned = heading
        .trim_matches(|ch: char| !ch.is_alphanumeric() && !ch.is_whitespace())
        .trim();
    if cleaned.is_empty() || cleaned.chars().count() > 48 {
        return None;
    }
    let lower = cleaned.to_ascii_lowercase();
    if lower.contains("system") || cleaned.contains("系统") {
        Some(MarkRole::System)
    } else if lower.contains("user") || cleaned.contains("用户") || lower.contains("human") {
        Some(MarkRole::User)
    } else if lower.contains("assistant")
        || cleaned.contains("助手")
        || lower.contains("chatgpt")
        || lower.contains("claude")
        || lower.contains("gemini")
        || lower.contains("deepseek")
        || lower == "ai"
        || lower.starts_with("ai ")
    {
        Some(MarkRole::Assistant)
    } else {
        None
    }
}

fn extract_think_blocks(input: &str) -> (String, Option<String>) {
    let mut remaining = input.to_string();
    let mut thoughts = Vec::new();
    while let Some(start) = find_ascii_case_insensitive(&remaining, THINK_OPEN, 0) {
        let after_open = start + THINK_OPEN.len();
        let Some(end) = find_ascii_case_insensitive(&remaining, THINK_CLOSE, after_open)
        else {
            break;
        };
        let thought = remaining[after_open..end].trim().to_string();
        if !thought.is_empty() {
            thoughts.push(thought);
        }
        remaining.replace_range(start..end + THINK_CLOSE.len(), "");
    }
    let reasoning = (!thoughts.is_empty()).then(|| thoughts.join("\n"));
    (remaining.trim().to_string(), reasoning)
}

fn find_ascii_case_insensitive(haystack: &str, needle: &str, from: usize) -> Option<usize> {
    if needle.is_empty() || from > haystack.len() {
        return None;
    }
    let needle_bytes = needle.as_bytes();
    let last_start = haystack.len().saturating_sub(needle_bytes.len());
    let mut index = from;
    while index <= last_start {
        if haystack.is_char_boundary(index)
            && haystack
                .get(index..index + needle_bytes.len())
                .is_some_and(|candidate| {
                    candidate.len() == needle_bytes.len()
                        && candidate
                            .as_bytes()
                            .iter()
                            .zip(needle_bytes)
                            .all(|(left, right)| left.eq_ignore_ascii_case(right))
                })
        {
            return Some(index);
        }
        index += 1;
    }
    None
}
