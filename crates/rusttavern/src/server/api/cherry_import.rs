//! Cherry Studio chat-history import (`POST /api/v1/import/cherry-studio`).
//!
//! Thin HTTP adapter: decodes the request, delegates parsing, filtering and
//! chat construction to [`tt_application::services::cherry_import`], ensures
//! the assistant character card exists, commits the resulting SillyTavern
//! JSONL chat, and publishes sync events.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use axum::http::{HeaderMap, StatusCode};
use serde_json::Value;
use tt_application::dto::character_dto::CreateCharacterDto;
use tt_application::errors::ApplicationError;
use tt_application::services::cherry_import::{
    DEFAULT_TOPIC_TITLE, DuplicatePolicy, ParsedTopic, build_chat, combine_prompts,
    decode_request_data, filter_topics, parse_export, topic_base_name,
};

pub use tt_application::services::cherry_import::{
    CherryImportItem, CherryImportRequest, CherryImportResponse,
};

use super::assistant::{ASSISTANT_NAME, ensure_assistant_character};
use super::chats::{commit_chat, default_user_name, normalize_file_name, unique_default_file_name};
use super::regex::body_error;
use super::sync_events;
use crate::app::AppState;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

#[cfg(test)]
mod tests;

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
    let duplicate_policy =
        DuplicatePolicy::parse(request.duplicate_policy.as_deref()).map_err(bad_request)?;
    let root = decode_request_data(&request.data).map_err(bad_request)?;
    let mut parsed = parse_export(root.as_ref()).map_err(invalid_export)?;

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
                    let resolved =
                        ensure_character(&state, &desired_character, topic_prompt.as_deref())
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
                    let mut chat =
                        build_chat(topic, &user_name, &character_name, file).map_err(internal_error)?;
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
                    let mut chat = build_chat(topic, &user_name, &character_name, &file)
                        .map_err(internal_error)?;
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

fn bad_request(error: ApplicationError) -> ApiError {
    match error {
        ApplicationError::ValidationError(message) => ApiError::bad_request(message),
        other => ApiError::from(other),
    }
}

fn invalid_export(error: ApplicationError) -> ApiError {
    match error {
        ApplicationError::ValidationError(message) => {
            ApiError::bad_request(format!("Invalid Cherry Studio export: {message}"))
        }
        other => ApiError::from(other),
    }
}

fn internal_error(error: ApplicationError) -> ApiError {
    match error {
        ApplicationError::InternalError(message) => {
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", message)
        }
        other => ApiError::from(other),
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
