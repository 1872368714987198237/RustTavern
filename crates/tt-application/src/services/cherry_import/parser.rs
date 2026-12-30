//! Cherry Studio export shape parsers (v1.x backups, v0.x topic lists,
//! single-conversation and Markdown wrappers).

use std::borrow::Cow;
use std::collections::HashMap;

use serde_json::{Map, Value};

use super::{
    DEFAULT_ASSISTANT_NAME, DEFAULT_TOPIC_TITLE, ParsedExport, ParsedTopic, combine_prompts,
};

mod convert;

use self::convert::{parse_markdown_messages, parse_topic_messages};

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
