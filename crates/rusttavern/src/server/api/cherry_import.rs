//! Cherry Studio chat-history import (`POST /api/v1/import/cherry-studio`).
//!
//! Accepts the real-world Cherry Studio export shapes:
//! - v1.x full backups (`indexedDB.topics` + `indexedDB.message_blocks` +
//!   `localStorage["persist:cherry-studio"]` assistants),
//! - v0.x / direct topic lists (`{ topics: [...] }`),
//! - single-conversation exports (`{ messages: [...] }`) and
//!   `{ format: "markdown", title, content }` wrappers.
//!
//! Parsing is pure and deterministic; the handler only resolves/creates the
//! assistant character card and commits the resulting SillyTavern JSONL chat.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use axum::http::HeaderMap;
use chrono::{NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;
use tt_application::dto::character_dto::CreateCharacterDto;
use tt_application::errors::ApplicationError;
use tt_application::services::prompt_assembly::{
    AttachmentKind, ChatAttachment, validate_attachments,
};
use tt_domain::models::chat::{
    Chat, ChatMessage, MessageExtra, humanized_date, parse_message_timestamp,
};

use super::assistant::{ASSISTANT_NAME, ensure_assistant_character};
use super::chats::{commit_chat, default_user_name, normalize_file_name, unique_default_file_name};
use super::regex::body_error;
use super::sync_events;
use crate::app::AppState;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

const DEFAULT_TOPIC_TITLE: &str = "Cherry Studio 对话";

#[derive(Debug, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct CherryImportRequest {
    /// Parsed Cherry Studio export object (or a JSON string containing one).
    pub data: Value,
    /// Parse and count without writing characters or chats to disk.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub dry_run: Option<bool>,
    /// Optional override: map every imported topic under this character.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub target_character: Option<String>,
    /// Optional filter: import only these Cherry Studio topic ids/titles.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub topic_ids: Option<Vec<String>>,
    /// What to do when a topic id already exists under the character:
    /// `skip` (default), `overwrite`, or `duplicate`.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub duplicate_policy: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct CherryImportItem {
    pub assistant_name: String,
    pub character_name: String,
    pub chat_file: String,
    pub message_count: usize,
    /// `imported`, `skipped`, or `updated`.
    #[serde(default)]
    pub action: String,
}

#[derive(Debug, Serialize, TS)]
pub struct CherryImportResponse {
    pub dry_run: bool,
    pub assistants_imported: usize,
    pub chats_imported: usize,
    #[serde(default)]
    pub skipped_chats: usize,
    #[serde(default)]
    pub updated_chats: usize,
    pub messages_imported: usize,
    pub warnings: Vec<String>,
    pub items: Vec<CherryImportItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DuplicatePolicy {
    Skip,
    Overwrite,
    Duplicate,
}

impl DuplicatePolicy {
    fn parse(value: Option<&str>) -> Result<Self, ApiError> {
        let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            return Ok(Self::Skip);
        };
        match raw.to_ascii_lowercase().as_str() {
            "skip" => Ok(Self::Skip),
            "overwrite" => Ok(Self::Overwrite),
            "duplicate" => Ok(Self::Duplicate),
            _ => Err(ApiError::bad_request(format!(
                "invalid duplicate_policy \"{raw}\": expected skip, overwrite, or duplicate"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone)]
struct ParsedMessage {
    role: Role,
    content: String,
    reasoning: Option<String>,
    model: Option<String>,
    send_date: String,
    attachments: Vec<ChatAttachment>,
}

#[derive(Debug, Clone)]
struct ParsedTopic {
    topic_id: String,
    title: String,
    assistant_name: String,
    assistant_prompt: Option<String>,
    system_prompt: Option<String>,
    messages: Vec<ParsedMessage>,
}

#[derive(Debug, Default)]
struct ParsedExport {
    topics: Vec<ParsedTopic>,
    warnings: Vec<String>,
}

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

/// `POST /api/v1/import/cherry-studio`
pub async fn import(
    State(server): State<Arc<ServerState>>,
    headers: HeaderMap,
    payload: Result<Json<CherryImportRequest>, JsonRejection>,
) -> Result<Json<CherryImportResponse>, ApiError> {
    log_api("cherry_studio_import");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let dry_run = request.dry_run.unwrap_or(false);
    let duplicate_policy = DuplicatePolicy::parse(request.duplicate_policy.as_deref())?;
    let root = decode_request_data(&request.data)?;
    let mut parsed = parse_export(root.as_ref()).map_err(|message| {
        ApiError::bad_request(format!("Invalid Cherry Studio export: {message}"))
    })?;

    if let Some(filter) = request.topic_ids.as_ref() {
        let wanted: HashSet<&str> = filter
            .iter()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .collect();
        if !wanted.is_empty() {
            let before = parsed.topics.len();
            parsed
                .topics
                .retain(|topic| wanted.contains(topic.topic_id.as_str()) || wanted.contains(topic.title.as_str()));
            if parsed.topics.is_empty() && before > 0 {
                parsed
                    .warnings
                    .push("No Cherry Studio topics matched the requested topic_ids".to_string());
            }
        }
    }

    let target_character = request
        .target_character
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    let user_name = if dry_run {
        "User".to_string()
    } else {
        default_user_name(&state).await?
    };

    let warnings = parsed.warnings;
    let mut items = Vec::with_capacity(parsed.topics.len());
    let mut ensured_characters: HashMap<String, String> = HashMap::new();
    let mut existing_topics: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut chats_imported = 0usize;
    let mut skipped_chats = 0usize;
    let mut updated_chats = 0usize;
    let mut messages_imported = 0usize;

    for topic in &parsed.topics {
        let assistant_name = if topic.assistant_name.trim().is_empty() {
            ASSISTANT_NAME.to_string()
        } else {
            topic.assistant_name.trim().to_string()
        };
        let desired_character = target_character
            .clone()
            .unwrap_or_else(|| assistant_name.clone());
        let topic_prompt = combine_prompts([
            topic.assistant_prompt.as_deref(),
            topic.system_prompt.as_deref(),
        ]);

        let character_name = if dry_run {
            desired_character
        } else {
            match ensured_characters.get(&desired_character) {
                Some(existing) => existing.clone(),
                None => {
                    let resolved = ensure_character(
                        &state,
                        &desired_character,
                        topic_prompt.as_deref(),
                    )
                    .await?;
                    ensured_characters.insert(desired_character.clone(), resolved.clone());
                    resolved
                }
            }
        };

        if !existing_topics.contains_key(&character_name) {
            let existing = existing_topic_files(&state, &character_name).await?;
            existing_topics.insert(character_name.clone(), existing);
        }
        let topic_id = topic.topic_id.trim();
        let existing_file = existing_topics
            .get(&character_name)
            .and_then(|topics| topics.get(topic_id))
            .cloned();
        let message_count = topic.messages.len();

        let (action, chat_file) = match (existing_file.as_deref(), duplicate_policy) {
            (Some(file), DuplicatePolicy::Skip) => {
                skipped_chats += 1;
                ("skipped", file.to_string())
            }
            (Some(file), DuplicatePolicy::Overwrite) => {
                if !dry_run {
                    let mut chat = build_chat(topic, &user_name, &character_name, file)?;
                    chat.file_name = Some(file.to_string());
                    commit_chat(
                        &state,
                        &character_name,
                        file,
                        &chat,
                        tt_application::dto::chat_history_dto::CurrentCommitReason::Maintenance,
                    )
                    .await?;
                }
                updated_chats += 1;
                messages_imported += message_count;
                existing_topics
                    .entry(character_name.clone())
                    .or_default()
                    .insert(topic_id.to_string(), file.to_string());
                ("updated", file.to_string())
            }
            _ => {
                let file = if dry_run {
                    planned_chat_file(topic)
                } else {
                    let base = topic_base_name(topic);
                    let file = unique_default_file_name(&state, &character_name, &base).await?;
                    let mut chat = build_chat(topic, &user_name, &character_name, &file)?;
                    chat.file_name = Some(file.clone());
                    commit_chat(
                        &state,
                        &character_name,
                        &file,
                        &chat,
                        tt_application::dto::chat_history_dto::CurrentCommitReason::Maintenance,
                    )
                    .await?;
                    file
                };
                chats_imported += 1;
                messages_imported += message_count;
                existing_topics
                    .entry(character_name.clone())
                    .or_default()
                    .insert(topic_id.to_string(), file.clone());
                ("imported", file)
            }
        };

        items.push(CherryImportItem {
            assistant_name,
            character_name,
            chat_file,
            message_count,
            action: action.to_string(),
        });
    }

    let assistants_imported = if dry_run {
        items
            .iter()
            .map(|item| item.character_name.as_str())
            .collect::<HashSet<_>>()
            .len()
    } else {
        ensured_characters.len()
    };

    if !dry_run {
        let mut notified_characters: HashSet<&str> = HashSet::new();
        for item in &items {
            if item.action == "skipped" {
                continue;
            }
            if notified_characters.insert(item.character_name.as_str()) {
                sync_events::publish_resource_changed(
                    &state,
                    &headers,
                    "character",
                    "updated",
                    Some(&item.character_name),
                );
            }
            let target = format!("{}/{}", item.character_name, item.chat_file);
            let change = if item.action == "updated" { "updated" } else { "created" };
            sync_events::publish_resource_changed(
                &state,
                &headers,
                "chat",
                change,
                Some(&target),
            );
        }
    }

    Ok(Json(CherryImportResponse {
        dry_run,
        assistants_imported,
        chats_imported,
        skipped_chats,
        updated_chats,
        messages_imported,
        warnings,
        items,
    }))
}

fn decode_request_data(data: &Value) -> Result<Cow<'_, Value>, ApiError> {
    match data {
        Value::Object(_) => Ok(Cow::Borrowed(data)),
        Value::String(text) => {
            let parsed: Value = serde_json::from_str(text.trim()).map_err(|error| {
                ApiError::bad_request(format!("Invalid Cherry Studio JSON data: {error}"))
            })?;
            if !parsed.is_object() {
                return Err(ApiError::bad_request(
                    "Cherry Studio data must be a JSON object",
                ));
            }
            Ok(Cow::Owned(parsed))
        }
        _ => Err(ApiError::bad_request(
            "Cherry Studio data must be a JSON object",
        )),
    }
}

async fn ensure_character(
    state: &AppState,
    desired_name: &str,
    system_prompt: Option<&str>,
) -> Result<String, ApiError> {
    if desired_name == ASSISTANT_NAME {
        let character = ensure_assistant_character(&state.services.character_service).await?;
        return Ok(character.name);
    }
    match state
        .services
        .character_service
        .get_character(desired_name)
        .await
    {
        Ok(character) => Ok(character.name),
        Err(ApplicationError::NotFound(_)) => state
            .services
            .character_service
            .create_character(CreateCharacterDto {
                file_name: None,
                json_data: None,
                primary_lorebook: None,
                name: desired_name.to_string(),
                description: "从 Cherry Studio 导入的助手".to_string(),
                personality: String::new(),
                scenario: String::new(),
                first_mes: String::new(),
                mes_example: String::new(),
                creator: Some("Cherry Studio".to_string()),
                creator_notes: None,
                character_version: None,
                tags: Some(vec!["cherry-studio".to_string()]),
                talkativeness: None,
                fav: None,
                alternate_greetings: None,
                system_prompt: system_prompt.map(ToOwned::to_owned),
                post_history_instructions: None,
                extensions: None,
            })
            .await
            .map(|character| character.name)
            .map_err(|error| {
                ApiError::from(error).with_context(&format!(
                    "Failed to create helper character {desired_name}"
                ))
            }),
        Err(error) => Err(ApiError::from(error)
            .with_context(&format!("Failed to load character {desired_name}"))),
    }
}

fn topic_base_name(topic: &ParsedTopic) -> String {
    let title = topic.title.trim();
    if !title.is_empty() {
        return title.to_string();
    }
    let id = topic.topic_id.trim();
    if !id.is_empty() {
        return id.to_string();
    }
    DEFAULT_TOPIC_TITLE.to_string()
}

fn planned_chat_file(topic: &ParsedTopic) -> String {
    normalize_file_name(&topic_base_name(topic))
        .unwrap_or_else(|_| format!("{DEFAULT_TOPIC_TITLE}.jsonl"))
}

/// Existing chats of `character_name` keyed by their Cherry Studio topic id.
async fn existing_topic_files(
    state: &AppState,
    character_name: &str,
) -> Result<HashMap<String, String>, ApiError> {
    let chats = match state
        .services
        .chat_service
        .get_character_chats(character_name)
        .await
    {
        Ok(chats) => chats,
        Err(ApplicationError::NotFound(_)) => return Ok(HashMap::new()),
        Err(error) => {
            return Err(ApiError::from(error).with_context(&format!(
                "Failed to list chats for character {character_name}"
            )));
        }
    };
    Ok(chats
        .into_iter()
        .filter_map(|chat| {
            let topic_id = chat
                .chat_metadata
                .pointer("/extensions/rusttavern/topic_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())?
                .to_string();
            // Repository chat DTOs expose the payload stem; the API uses the
            // `.jsonl` file name.
            let file_name = if chat.file_name.ends_with(".jsonl") {
                chat.file_name
            } else {
                format!("{}.jsonl", chat.file_name)
            };
            Some((topic_id, file_name))
        })
        .collect())
}

fn build_chat(
    topic: &ParsedTopic,
    user_name: &str,
    character_name: &str,
    file_name: &str,
) -> Result<Chat, ApiError> {
    let mut chat = Chat::new(user_name, character_name);
    chat.file_name = Some(file_name.to_string());
    chat.messages = topic
        .messages
        .iter()
        .map(|message| build_message(message, user_name, character_name))
        .collect::<Result<Vec<_>, _>>()?;

    let prompt = combine_prompts([
        topic.assistant_prompt.as_deref(),
        topic.system_prompt.as_deref(),
    ]);
    let mut rusttavern = Map::new();
    let topic_id = topic.topic_id.trim();
    if !topic_id.is_empty() {
        rusttavern.insert("topic_id".to_string(), Value::String(topic_id.to_string()));
    }
    let title = topic.title.trim();
    if !title.is_empty() {
        rusttavern.insert("topic_title".to_string(), Value::String(title.to_string()));
    } else if !topic.topic_id.trim().is_empty() {
        rusttavern.insert(
            "topic_title".to_string(),
            Value::String(topic.topic_id.trim().to_string()),
        );
    }
    if let Some(prompt) = prompt {
        rusttavern.insert(
            "assistant_system_prompt".to_string(),
            Value::String(prompt),
        );
    }
    if !rusttavern.is_empty() {
        let mut extensions = chat.chat_metadata.extensions.take().unwrap_or_default();
        extensions.insert("rusttavern".to_string(), Value::Object(rusttavern));
        chat.chat_metadata.extensions = Some(extensions);
    }
    Ok(chat)
}

fn build_message(
    message: &ParsedMessage,
    user_name: &str,
    character_name: &str,
) -> Result<ChatMessage, ApiError> {
    let mut extra = MessageExtra {
        model: message.model.clone(),
        reasoning: message.reasoning.clone(),
        ..Default::default()
    };
    extra.api = None;
    let mut additional = HashMap::new();
    if !message.attachments.is_empty() {
        let value = serde_json::to_value(&message.attachments).map_err(|error| {
            ApiError::new(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                format!("Failed to serialize imported attachments: {error}"),
            )
        })?;
        additional.insert("attachments".to_string(), value);
    }
    Ok(ChatMessage {
        name: if message.role == Role::User {
            user_name.to_string()
        } else {
            character_name.to_string()
        },
        is_user: message.role == Role::User,
        is_system: false,
        send_date: message.send_date.clone(),
        mes: message.content.clone(),
        extra,
        additional,
    })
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

fn parse_export(root: &Value) -> Result<ParsedExport, String> {
    let Some(object) = root.as_object() else {
        return Err("Cherry Studio export must be a JSON object".to_string());
    };
    if let Some(nested) = object.get("data").filter(|value| value.is_object())
        && !object.contains_key("indexedDB")
        && !object.contains_key("topics")
        && !object.contains_key("messages")
        && !is_markdown_wrapper(root)
    {
        return parse_export(nested);
    }
    if is_markdown_wrapper(root) {
        return parse_markdown_wrapper(root);
    }
    if let Some(indexed_db) = object.get("indexedDB") {
        return parse_format_a(root, indexed_db);
    }
    if let Some(topics) = object.get("topics") {
        return parse_format_b(topics, root);
    }
    if object.get("messages").is_some() {
        return parse_format_c(root);
    }
    Err(
        "Unsupported Cherry Studio export format: expected indexedDB topics, topics, or messages"
            .to_string(),
    )
}

fn is_markdown_wrapper(root: &Value) -> bool {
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

fn parse_format_a(root: &Value, indexed_db_value: &Value) -> Result<ParsedExport, String> {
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
            .unwrap_or_else(|| ASSISTANT_NAME.to_string());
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

fn parse_format_b(topics_value: &Value, root: &Value) -> Result<ParsedExport, String> {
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
            .unwrap_or(ASSISTANT_NAME)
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

fn parse_format_c(root: &Value) -> Result<ParsedExport, String> {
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
        .unwrap_or(ASSISTANT_NAME)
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

fn parse_markdown_wrapper(root: &Value) -> Result<ParsedExport, String> {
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
        .unwrap_or(ASSISTANT_NAME)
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
            let millis = if epoch.abs() < 100_000_000_000 {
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

fn combine_prompts<const N: usize>(parts: [Option<&str>; N]) -> Option<String> {
    let mut seen = HashSet::new();
    let mut merged = Vec::new();
    for part in parts.into_iter().flatten() {
        let trimmed = part.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            merged.push(trimmed.to_string());
        }
    }
    (!merged.is_empty()).then(|| merged.join("\n\n"))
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn format_a_backup_uses_indexed_db_blocks_and_local_storage_assistants() {
        let persist = json!({
            "assistants": json!({
                "assistants": [{
                    "id": "ast-1",
                    "name": "Rust 导师",
                    "prompt": "你是 Rust 导师。",
                    "topics": [{ "id": "topic-1", "name": "所有权入门" }]
                }]
            })
        });
        let root = json!({
            "indexedDB": {
                "topics": [{
                    "id": "topic-1",
                    "assistantId": "ast-1",
                    "messages": [
                        { "id": "m1", "role": "user", "blocks": ["b1"], "createdAt": "2025-07-22T12:00:00.000Z" },
                        { "id": "m2", "role": "assistant", "blocks": ["b2", "b3", "b4"], "createdAt": 1753185600000_i64, "model": { "id": "claude-3", "name": "Claude 3" } }
                    ]
                }],
                "message_blocks": [
                    { "id": "b1", "messageId": "m1", "type": "main_text", "content": "什么是所有权？" },
                    { "id": "b2", "messageId": "m2", "type": "thinking", "content": "先讲借用规则" },
                    { "id": "b3", "messageId": "m2", "type": "main_text", "content": "所有权是 Rust 的内存管理模型。" },
                    { "id": "b4", "messageId": "m2", "type": "code", "content": "let s = String::from(\"hi\");" },
                    { "id": "b5", "messageId": "m2", "type": "image", "url": "data:image/png;base64,AAAA" }
                ]
            },
            "localStorage": {
                "persist:cherry-studio": persist.to_string()
            }
        });

        let parsed = parse_export(&root).expect("parse v1.x backup");
        assert_eq!(parsed.topics.len(), 1);
        let topic = &parsed.topics[0];
        assert_eq!(topic.topic_id, "topic-1");
        assert_eq!(topic.title, "所有权入门");
        assert_eq!(topic.assistant_name, "Rust 导师");
        assert_eq!(topic.assistant_prompt.as_deref(), Some("你是 Rust 导师。"));
        assert_eq!(topic.messages.len(), 2);
        assert_eq!(topic.messages[0].role, Role::User);
        assert_eq!(topic.messages[0].content, "什么是所有权？");
        assert_eq!(
            topic.messages[0].send_date,
            "2025-07-22T12:00:00.000Z"
        );
        let assistant = &topic.messages[1];
        assert_eq!(assistant.role, Role::Assistant);
        assert_eq!(assistant.reasoning.as_deref(), Some("先讲借用规则"));
        assert_eq!(
            assistant.content,
            "所有权是 Rust 的内存管理模型。\n\nlet s = String::from(\"hi\");"
        );
        assert_eq!(assistant.model.as_deref(), Some("Claude 3"));
        assert_eq!(assistant.attachments.len(), 1);
        assert_eq!(
            assistant.attachments[0].data_url.as_deref(),
            Some("data:image/png;base64,AAAA")
        );
    }

    #[test]
    fn format_b_and_single_exports_parse() {
        let root = json!({
            "topics": [{
                "id": "t1",
                "name": "旧版话题",
                "assistantName": "助手小美",
                "messages": [
                    { "role": "system", "content": "系统提示" },
                    { "role": "user", "content": "你好", "createdAt": "2024-01-02T03:04:05Z" },
                    { "role": "assistant", "content": "您好", "reasoning_content": "思考", "model": "gpt-4o" },
                    { "role": "assistant", "content": "   " }
                ]
            }]
        });
        let parsed = parse_export(&root).expect("parse v0.x");
        let topic = &parsed.topics[0];
        assert_eq!(topic.title, "旧版话题");
        assert_eq!(topic.assistant_name, "助手小美");
        assert_eq!(topic.system_prompt.as_deref(), Some("系统提示"));
        assert_eq!(topic.messages.len(), 2);
        assert_eq!(topic.messages[1].reasoning.as_deref(), Some("思考"));
        assert_eq!(topic.messages[1].model.as_deref(), Some("gpt-4o"));

        let single = json!({
            "title": "单聊导出",
            "system_prompt": "单聊系统",
            "messages": [
                { "role": "user", "content": "ping" },
                { "role": "assistant", "content": "pong" }
            ]
        });
        let parsed = parse_export(&single).expect("parse single conversation");
        assert_eq!(parsed.topics[0].title, "单聊导出");
        assert_eq!(parsed.topics[0].messages.len(), 2);
        assert_eq!(parsed.topics[0].system_prompt.as_deref(), Some("单聊系统"));
    }

    #[test]
    fn markdown_wrapper_extracts_turns_and_reasoning() {
        let root = json!({
            "format": "markdown",
            "title": "Markdown 对话",
            "content": "# 导出\n## 🧑‍💻 User\n你好\n## 🤖 Assistant\n<think>先想一想</think>\n你好呀！\n"
        });
        let parsed = parse_export(&root).expect("parse markdown");
        let topic = &parsed.topics[0];
        assert_eq!(topic.title, "Markdown 对话");
        assert_eq!(topic.messages.len(), 2);
        assert_eq!(topic.messages[0].content, "你好");
        assert_eq!(topic.messages[1].content, "你好呀！");
        assert_eq!(topic.messages[1].reasoning.as_deref(), Some("先想一想"));
    }

    #[test]
    fn invalid_shapes_are_rejected() {
        assert!(parse_export(&json!("not an object")).is_err());
        assert!(parse_export(&json!({ "hello": "world" })).is_err());
        assert!(parse_export(&json!({ "indexedDB": 12 })).is_err());
    }

    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode};
    use tower::ServiceExt;

    use crate::server::api::routes;
    use crate::server::api::slash::tests::test_state;

    async fn post_import(router: &Router, body: &str) -> (StatusCode, serde_json::Value) {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/import/cherry-studio")
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .expect("request"),
            )
            .await
            .expect("response");
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
        let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
        (status, json)
    }

    fn v1_export() -> serde_json::Value {
        json!({
            "indexedDB": {
                "topics": [{
                    "id": "topic-1",
                    "assistantId": "ast-1",
                    "messages": [
                        { "id": "m1", "role": "user", "blocks": ["b1"], "createdAt": "2025-07-22T12:00:00.000Z" },
                        { "id": "m2", "role": "assistant", "blocks": ["b2", "b3"], "model": { "name": "Claude 3" } }
                    ]
                }],
                "message_blocks": [
                    { "id": "b1", "messageId": "m1", "type": "main_text", "content": "你好 Cherry" },
                    { "id": "b2", "messageId": "m2", "type": "thinking", "content": "内部推理" },
                    { "id": "b3", "messageId": "m2", "type": "main_text", "content": "你好，我是助手" }
                ]
            },
            "localStorage": {
                "persist:cherry-studio": json!({
                    "assistants": json!({
                        "assistants": [{
                            "id": "ast-1",
                            "name": "Cherry 助手",
                            "prompt": "简洁回答",
                            "topics": [{ "id": "topic-1", "name": "导入话题" }]
                        }]
                    })
                }).to_string()
            }
        })
    }

    #[tokio::test]
    async fn endpoint_dry_run_counts_without_writing_and_real_run_persists_chat() {
        let (server, state, root) = test_state("cherry-import").await;
        let router = routes().with_state(server);
        let payload = json!({ "data": v1_export(), "dry_run": true }).to_string();

        let (status, dry) = post_import(&router, &payload).await;
        assert_eq!(status, StatusCode::OK, "{dry}");
        assert_eq!(dry["dry_run"], json!(true));
        assert_eq!(dry["assistants_imported"], json!(1));
        assert_eq!(dry["chats_imported"], json!(1));
        assert_eq!(dry["messages_imported"], json!(2));
        let dry_item = &dry["items"][0];
        assert_eq!(dry_item["assistant_name"], json!("Cherry 助手"));
        assert_eq!(dry_item["character_name"], json!("Cherry 助手"));
        assert_eq!(dry_item["message_count"], json!(2));
        assert!(dry_item["chat_file"].as_str().is_some_and(|name| name.ends_with(".jsonl")));
        let characters = state
            .services
            .character_service
            .get_all_characters(false)
            .await
            .expect("characters");
        assert!(characters.is_empty(), "dry_run must not create characters");

        let payload = json!({ "data": v1_export(), "dry_run": false }).to_string();
        let (status, imported) = post_import(&router, &payload).await;
        assert_eq!(status, StatusCode::OK, "{imported}");
        assert_eq!(imported["dry_run"], json!(false));
        assert_eq!(imported["assistants_imported"], json!(1));
        assert_eq!(imported["chats_imported"], json!(1));
        assert_eq!(imported["messages_imported"], json!(2));
        let character = imported["items"][0]["character_name"]
            .as_str()
            .expect("character")
            .to_string();
        let chat_file = imported["items"][0]["chat_file"]
            .as_str()
            .expect("chat_file")
            .to_string();
        assert_eq!(character, "Cherry 助手");

        let chat = state
            .services
            .chat_service
            .get_chat(&character, &chat_file)
            .await
            .expect("imported chat");
        assert_eq!(chat.messages.len(), 2);
        assert_eq!(chat.messages[0].mes, "你好 Cherry");
        assert!(chat.messages[0].is_user);
        assert_eq!(chat.messages[1].mes, "你好，我是助手");
        assert_eq!(chat.messages[1].extra.reasoning.as_deref(), Some("内部推理"));
        assert_eq!(chat.messages[1].extra.model.as_deref(), Some("Claude 3"));
        assert_eq!(
            chat.chat_metadata
                .pointer("/extensions/rusttavern/topic_title"),
            Some(&json!("导入话题"))
        );
        assert_eq!(
            chat.chat_metadata
                .pointer("/extensions/rusttavern/assistant_system_prompt"),
            Some(&json!("简洁回答"))
        );

        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn endpoint_rejects_invalid_json_and_unknown_exports() {
        let (server, _state, root) = test_state("cherry-invalid").await;
        let router = routes().with_state(server);

        let (status, response) = post_import(&router, "{not valid json").await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");

        let (status, response) = post_import(&router, r#"{"data":"not json"}"#).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");

        let (status, response) = post_import(&router, r#"{"data":{"hello":"world"}}"#).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");

        let (status, response) = post_import(&router, r#"{"data":[1,2,3]}"#).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");

        let (status, response) = post_import(
            &router,
            &json!({ "data": v1_export(), "duplicate_policy": "merge" }).to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");

        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn endpoint_reimport_skips_duplicate_topic_and_overwrite_updates_in_place() {
        let (server, state, root) = test_state("cherry-dedup").await;
        let router = routes().with_state(server);

        let (status, first) = post_import(&router, &json!({ "data": v1_export() }).to_string()).await;
        assert_eq!(status, StatusCode::OK, "{first}");
        assert_eq!(first["chats_imported"], json!(1));
        assert_eq!(first["skipped_chats"], json!(0));
        assert_eq!(first["updated_chats"], json!(0));
        assert_eq!(first["items"][0]["action"], json!("imported"));
        let character = first["items"][0]["character_name"]
            .as_str()
            .expect("character")
            .to_string();
        let original_file = first["items"][0]["chat_file"]
            .as_str()
            .expect("chat_file")
            .to_string();

        let chat = state
            .services
            .chat_service
            .get_chat(&character, &original_file)
            .await
            .expect("imported chat");
        assert_eq!(
            chat.chat_metadata
                .pointer("/extensions/rusttavern/topic_id"),
            Some(&json!("topic-1"))
        );

        // Re-importing the same backup defaults to skipping.
        let (status, again) = post_import(&router, &json!({ "data": v1_export() }).to_string()).await;
        assert_eq!(status, StatusCode::OK, "{again}");
        assert_eq!(again["chats_imported"], json!(0));
        assert_eq!(again["skipped_chats"], json!(1));
        assert_eq!(again["updated_chats"], json!(0));
        assert_eq!(again["messages_imported"], json!(0));
        assert_eq!(again["items"][0]["action"], json!("skipped"));
        assert_eq!(again["items"][0]["chat_file"], json!(original_file));

        // Dry-run reports the same skip decision without writing.
        let (status, dry_skip) = post_import(
            &router,
            &json!({ "data": v1_export(), "dry_run": true }).to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{dry_skip}");
        assert_eq!(dry_skip["chats_imported"], json!(0));
        assert_eq!(dry_skip["skipped_chats"], json!(1));
        assert_eq!(dry_skip["updated_chats"], json!(0));
        assert_eq!(dry_skip["items"][0]["action"], json!("skipped"));
        assert_eq!(dry_skip["items"][0]["chat_file"], json!(original_file));

        // Overwrite replaces the existing chat in place, including in dry-run.
        let mut changed = v1_export();
        changed["indexedDB"]["message_blocks"][0]["content"] = json!("更新后的消息");
        let (status, dry_overwrite) = post_import(
            &router,
            &json!({ "data": changed, "dry_run": true, "duplicate_policy": "overwrite" }).to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{dry_overwrite}");
        assert_eq!(dry_overwrite["chats_imported"], json!(0));
        assert_eq!(dry_overwrite["skipped_chats"], json!(0));
        assert_eq!(dry_overwrite["updated_chats"], json!(1));
        assert_eq!(dry_overwrite["messages_imported"], json!(2));
        assert_eq!(dry_overwrite["items"][0]["action"], json!("updated"));
        assert_eq!(dry_overwrite["items"][0]["chat_file"], json!(original_file));

        let (status, overwritten) = post_import(
            &router,
            &json!({ "data": changed, "duplicate_policy": "overwrite" }).to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{overwritten}");
        assert_eq!(overwritten["chats_imported"], json!(0));
        assert_eq!(overwritten["skipped_chats"], json!(0));
        assert_eq!(overwritten["updated_chats"], json!(1));
        assert_eq!(overwritten["messages_imported"], json!(2));
        assert_eq!(overwritten["items"][0]["action"], json!("updated"));
        assert_eq!(overwritten["items"][0]["chat_file"], json!(original_file));
        let updated = state
            .services
            .chat_service
            .get_chat(&character, &original_file)
            .await
            .expect("updated chat");
        assert_eq!(updated.messages[0].mes, "更新后的消息");
        let chats = state
            .services
            .chat_service
            .get_character_chats(&character)
            .await
            .expect("chats");
        assert_eq!(chats.len(), 1, "overwrite must not create a duplicate chat file");

        // Duplicate keeps the legacy unique-file behaviour.
        let (status, duplicated) = post_import(
            &router,
            &json!({ "data": v1_export(), "duplicate_policy": "duplicate" }).to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{duplicated}");
        assert_eq!(duplicated["chats_imported"], json!(1));
        assert_eq!(duplicated["skipped_chats"], json!(0));
        assert_eq!(duplicated["updated_chats"], json!(0));
        assert_eq!(duplicated["items"][0]["action"], json!("imported"));
        assert_ne!(duplicated["items"][0]["chat_file"], json!(original_file));
        let chats = state
            .services
            .chat_service
            .get_character_chats(&character)
            .await
            .expect("chats");
        assert_eq!(chats.len(), 2);

        let _ = std::fs::remove_dir_all(root);
    }
}
