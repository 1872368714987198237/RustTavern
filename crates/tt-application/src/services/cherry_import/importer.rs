//! Cherry Studio import orchestration: resolve characters, de-duplicate
//! existing topics, build SillyTavern chats and commit them through the
//! streamed payload commit path.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;
use tt_domain::models::chat::{
    Chat, ChatMetadata, normalize_chat_file_name, strip_jsonl_extension,
};

use crate::dto::character_dto::CreateCharacterDto;
use crate::dto::chat_history_dto::{ChatHistoryLocator, CurrentCommitReason};
use crate::errors::ApplicationError;
use crate::services::character_service::CharacterService;
use crate::services::chat_payload_commit_service::ChatPayloadCommitService;
use crate::services::chat_service::ChatService;
use crate::services::settings_service::SettingsService;

use super::{
    CherryImportItem, CherryImportRequest, CherryImportResponse, DEFAULT_TOPIC_TITLE,
    DuplicatePolicy, ParsedTopic, build_chat, combine_prompts, decode_request_data,
    filter_topics, parse_export, topic_base_name,
};

/// Identity of the built-in assistant card created on demand when an imported
/// topic targets it.
#[derive(Debug, Clone, Copy)]
pub struct BuiltinAssistantSpec<'a> {
    pub name: &'a str,
    pub avatar: &'a str,
    pub file_stem: &'a str,
    pub description: &'a str,
    pub system_prompt: &'a str,
}

/// Result of a Cherry Studio import run.
pub struct CherryImportOutcome {
    pub response: CherryImportResponse,
    pub touched_characters: Vec<String>,
    pub imported_chats: Vec<(String, String)>,
}

#[derive(Serialize)]
struct ChatHeader<'a> {
    user_name: &'a str,
    character_name: &'a str,
    create_date: &'a str,
    chat_metadata: &'a ChatMetadata,
}

/// Execute a Cherry Studio import end to end.
pub async fn execute_cherry_import(
    character_service: &CharacterService,
    chat_service: &ChatService,
    commit_service: &ChatPayloadCommitService,
    settings_service: &SettingsService,
    request: CherryImportRequest,
    builtin_assistant: &BuiltinAssistantSpec<'_>,
) -> Result<CherryImportOutcome, ApplicationError> {
    let dry_run = request.dry_run.unwrap_or(false);
    let duplicate_policy = DuplicatePolicy::parse(request.duplicate_policy.as_deref())?;
    let root = decode_request_data(&request.data)?;
    let mut parsed = parse_export(root.as_ref()).map_err(|error| match error {
        ApplicationError::ValidationError(message) => {
            ApplicationError::ValidationError(format!("Invalid Cherry Studio export: {message}"))
        }
        other => other,
    })?;

    if let Some(filter) = request.topic_ids.as_deref() {
        filter_topics(&mut parsed, filter);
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
        default_user_name(settings_service).await?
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
            builtin_assistant.name.to_string()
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
                        character_service,
                        builtin_assistant,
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
            let existing = existing_topic_files(chat_service, &character_name).await?;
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
                    let mut chat =
                        build_chat(topic, &user_name, &character_name, file)?;
                    chat.file_name = Some(file.to_string());
                    commit_chat(commit_service, &character_name, file, &chat).await?;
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
                    let file =
                        unique_default_file_name(chat_service, &character_name, &base).await?;
                    let mut chat =
                        build_chat(topic, &user_name, &character_name, &file)?;
                    chat.file_name = Some(file.clone());
                    commit_chat(commit_service, &character_name, &file, &chat).await?;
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

    let mut touched_characters = Vec::new();
    let mut touched_seen = HashSet::new();
    let mut imported_chats = Vec::new();
    for item in &items {
        if item.action == "skipped" {
            continue;
        }
        if touched_seen.insert(item.character_name.clone()) {
            touched_characters.push(item.character_name.clone());
        }
        imported_chats.push((item.character_name.clone(), item.chat_file.clone()));
    }

    Ok(CherryImportOutcome {
        response: CherryImportResponse {
            dry_run,
            assistants_imported,
            chats_imported,
            skipped_chats,
            updated_chats,
            messages_imported,
            warnings,
            items,
        },
        touched_characters,
        imported_chats,
    })
}

async fn default_user_name(
    settings_service: &SettingsService,
) -> Result<String, ApplicationError> {
    let document = settings_service.sillytavern_document().await?;
    Ok(document
        .get("name1")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("User")
        .to_string())
}

fn normalize_file_name(file_name: &str) -> Result<String, ApplicationError> {
    if file_name.trim().is_empty() {
        return Err(ApplicationError::ValidationError(
            "Chat file name cannot be empty or invalid".to_string(),
        ));
    }
    normalize_chat_file_name(file_name).ok_or_else(|| {
        ApplicationError::ValidationError("Chat file name cannot be empty or invalid".to_string())
    })
}

fn planned_chat_file(topic: &ParsedTopic) -> String {
    normalize_file_name(&topic_base_name(topic))
        .unwrap_or_else(|_| format!("{DEFAULT_TOPIC_TITLE}.jsonl"))
}

async fn chat_exists(
    chat_service: &ChatService,
    character: &str,
    file_name: &str,
) -> Result<bool, ApplicationError> {
    match chat_service
        .get_chat_payload_path(character, file_name)
        .await
    {
        Ok(_) => Ok(true),
        Err(ApplicationError::NotFound(_)) => Ok(false),
        Err(error) => Err(error),
    }
}

async fn unique_default_file_name(
    chat_service: &ChatService,
    character: &str,
    base: &str,
) -> Result<String, ApplicationError> {
    let base_stem = strip_jsonl_extension(base);
    let normalized = normalize_file_name(base_stem)?;
    if !chat_exists(chat_service, character, &normalized).await? {
        return Ok(normalized);
    }
    for suffix in 2..=1000u32 {
        let candidate = normalize_file_name(&format!("{base_stem} {suffix}"))?;
        if !chat_exists(chat_service, character, &candidate).await? {
            return Ok(candidate);
        }
    }
    Err(ApplicationError::Conflict(format!(
        "Unable to allocate a chat file name for {character}"
    )))
}

/// Existing chats of `character_name` keyed by their Cherry Studio topic id.
async fn existing_topic_files(
    chat_service: &ChatService,
    character_name: &str,
) -> Result<HashMap<String, String>, ApplicationError> {
    let chats = match chat_service.get_character_chats(character_name).await {
        Ok(chats) => chats,
        Err(ApplicationError::NotFound(_)) => return Ok(HashMap::new()),
        Err(error) => return Err(error),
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

async fn ensure_character(
    character_service: &CharacterService,
    builtin_assistant: &BuiltinAssistantSpec<'_>,
    desired_name: &str,
    system_prompt: Option<&str>,
) -> Result<String, ApplicationError> {
    if desired_name == builtin_assistant.name {
        return ensure_builtin_assistant(character_service, builtin_assistant)
            .await
            .map(|character| character.name);
    }
    match character_service.get_character(desired_name).await {
        Ok(character) => Ok(character.name),
        Err(ApplicationError::NotFound(_)) => character_service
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
            .map(|character| character.name),
        Err(error) => Err(error),
    }
}

async fn ensure_builtin_assistant(
    character_service: &CharacterService,
    builtin_assistant: &BuiltinAssistantSpec<'_>,
) -> Result<crate::dto::character_dto::CharacterDto, ApplicationError> {
    match character_service
        .get_character(builtin_assistant.avatar)
        .await
    {
        Ok(character) => Ok(character),
        Err(ApplicationError::NotFound(_)) => character_service
            .create_character(CreateCharacterDto {
                file_name: Some(builtin_assistant.file_stem.to_string()),
                json_data: None,
                primary_lorebook: None,
                name: builtin_assistant.name.to_string(),
                description: builtin_assistant.description.to_string(),
                personality: String::new(),
                scenario: String::new(),
                first_mes: String::new(),
                mes_example: String::new(),
                creator: None,
                creator_notes: None,
                character_version: None,
                tags: Some(vec!["assistant".to_string(), "topic".to_string()]),
                talkativeness: None,
                fav: None,
                alternate_greetings: None,
                system_prompt: Some(builtin_assistant.system_prompt.to_string()),
                post_history_instructions: None,
                extensions: None,
            })
            .await,
        Err(error) => Err(error),
    }
}

fn encode_chat_payload(chat: &Chat) -> Result<Vec<u8>, ApplicationError> {
    let header = serde_json::to_string(&ChatHeader {
        user_name: &chat.user_name,
        character_name: &chat.character_name,
        create_date: &chat.create_date,
        chat_metadata: &chat.chat_metadata,
    })
    .map_err(|error| {
        ApplicationError::InternalError(format!("Failed to serialize chat header: {error}"))
    })?;
    let mut payload = String::with_capacity(header.len() + chat.messages.len() * 128);
    payload.push_str(&header);
    payload.push('\n');
    for message in &chat.messages {
        let line = serde_json::to_string(message).map_err(|error| {
            ApplicationError::InternalError(format!("Failed to serialize chat message: {error}"))
        })?;
        payload.push_str(&line);
        payload.push('\n');
    }
    Ok(payload.into_bytes())
}

async fn commit_chat(
    commit_service: &ChatPayloadCommitService,
    character: &str,
    file_name: &str,
    chat: &Chat,
) -> Result<(), ApplicationError> {
    let payload = encode_chat_payload(chat)?;
    let locator = ChatHistoryLocator::Character {
        character_id: character.to_string(),
        file_name: file_name.to_string(),
    };
    let session = commit_service.begin(locator, false, None).await?;
    if let Err(error) = commit_service
        .append(&session.session_id, 0, &payload)
        .await
    {
        let _ = commit_service.abort(&session.session_id).await;
        return Err(error);
    }
    commit_service
        .finish(
            &session.session_id,
            payload.len() as u64,
            CurrentCommitReason::Maintenance,
        )
        .await?;
    Ok(())
}
