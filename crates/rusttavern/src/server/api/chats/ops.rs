//! Execution helpers for the `/api/v1/chats` HTTP handlers.

use axum::Json;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::Utc;
use serde::Serialize;
use serde_json::Value;
use tt_application::dto::chat_history_dto::{ChatHistoryLocator, CurrentCommitReason};
use tt_application::errors::ApplicationError;
use tt_application::services::chat_api_helpers::{
    chat_from_dto, chat_metadata_from_value, checkpoint_plan, compute_chat_hash,
    ensure_message_ids, existing_messages, normalize_saved_message_id, paginate_messages,
    parse_if_match, unique_branch_file_name,
};
use tt_domain::models::chat::{
    Chat, ChatMessage, ChatMetadata, humanized_date, normalize_chat_file_name,
    strip_jsonl_extension,
};

use super::{
    ChatResponse, CheckpointRequest, CheckpointResponse, CreateChatRequest, CreateChatResponse,
    DeletedChatResponse, GetChatQuery, SaveChatRequest, SavedChatResponse,
};
use crate::app::AppState;
use crate::server::api::{ApiError, sync_events};

fn app_error(error: ApplicationError, context: &str) -> ApiError {
    ApiError::from(error).with_context(context)
}

#[derive(Serialize)]
struct ChatHeader<'a> {
    user_name: &'a str,
    character_name: &'a str,
    create_date: &'a str,
    chat_metadata: &'a ChatMetadata,
}

pub(super) async fn get_chat_inner(
    state: &AppState,
    character: &str,
    file_name: &str,
    query: GetChatQuery,
) -> Result<Response, ApiError> {
    if file_name.is_empty() {
        return Err(ApiError::not_found("Chat file name is empty"));
    }
    let mut dto = state.services.chat_service.get_chat(character, file_name).await
        .map_err(|error| app_error(error, &format!("Failed to get chat {character}/{file_name}")))?;
    let chat_hash = compute_chat_hash(&existing_messages(Some(&dto)));
    let total_messages = dto.messages.len();
    let id_file_name = normalize_file_name(file_name).unwrap_or_else(|_| file_name.to_string());
    ensure_message_ids(&id_file_name, &mut dto.messages);
    let (offset, messages, has_more) = paginate_messages(dto.messages, query.tail, query.before);
    let response = ChatResponse {
        character_name: dto.character_name, user_name: dto.user_name, file_name: dto.file_name,
        create_date: dto.create_date, chat_metadata: dto.chat_metadata, messages,
        message_count: dto.message_count, chat_id: dto.chat_id, chat_hash: chat_hash.clone(),
        total_messages, offset, has_more,
    };
    let mut response = Json(response).into_response();
    if let Ok(etag) = HeaderValue::from_str(&format!("\"{chat_hash}\"")) {
        response.headers_mut().insert(header::ETAG, etag);
    }
    Ok(response)
}

pub(super) async fn create_chat_inner(
    state: &AppState,
    headers: &HeaderMap,
    character: &str,
    body: &[u8],
) -> Result<Json<CreateChatResponse>, ApiError> {
    let request: CreateChatRequest = parse_optional_json(body)?;
    let card = state.services.character_service.get_character(character).await
        .map_err(|error| app_error(error, &format!("Failed to load character {character}")))?;
    let CreateChatRequest { file_name: requested_file_name, user_name: requested_user_name, greeting, messages } =
        request;
    let user_name = match non_empty(requested_user_name) {
        Some(name) => name,
        None => default_user_name(state).await?,
    };
    let mut chat = Chat::new(&user_name, character);
    let file_name = match non_empty(requested_file_name) {
        Some(requested) => {
            let normalized = normalize_file_name(&requested)?;
            if chat_exists(state, character, &normalized).await? {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "conflict",
                    format!("Chat {character}/{normalized} already exists"),
                ));
            }
            normalized
        }
        None => {
            let base = chat.file_name.clone().ok_or_else(|| {
                ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", "A new chat has no file name")
            })?;
            unique_default_file_name(state, character, &base).await?
        }
    };
    chat.file_name = Some(file_name.clone());
    chat.messages = match messages {
        Some(messages) => messages.into_iter().map(ChatMessage::from).collect(),
        None => {
            let greeting = greeting.or_else(|| (!card.first_mes.is_empty()).then_some(card.first_mes));
            match greeting {
                Some(text) if !text.is_empty() => vec![ChatMessage::character(character, &text)],
                _ => Vec::new(),
            }
        }
    };
    commit_chat(state, character, &file_name, &chat, CurrentCommitReason::Maintenance).await?;
    let saved = state.services.chat_service.get_chat(character, &file_name).await
        .map_err(|error| app_error(error, "Failed to load the created chat"))?;
    let target = format!("{character}/{file_name}");
    sync_events::publish_resource_changed(state, headers, "chat", "created", Some(&target));
    Ok(Json(CreateChatResponse { file_name, chat: saved }))
}

pub(super) async fn save_chat_inner(
    state: &AppState,
    headers: &HeaderMap,
    character: &str,
    file_name: &str,
    request: SaveChatRequest,
) -> Result<Response, ApiError> {
    if file_name.trim().is_empty() {
        return Err(ApiError::bad_request("Chat file name is empty"));
    }
    let normalized = normalize_file_name(file_name)?;
    state.services.character_service.get_character(character).await
        .map_err(|error| app_error(error, &format!("Failed to load character {character}")))?;
    let existing = if chat_exists(state, character, &normalized).await? {
        Some(state.services.chat_service.get_chat(character, &normalized).await
            .map_err(|error| app_error(error, &format!("Failed to load chat {character}/{normalized}")))?)
    } else {
        None
    };
    let existing_metadata = existing.as_ref()
        .map(|dto| chat_metadata_from_value(dto.chat_metadata.clone()).map_err(ApiError::from))
        .transpose()?;
    let SaveChatRequest {
        user_name: requested_user_name,
        create_date: requested_create_date,
        chat_metadata: requested_metadata,
        messages: requested_messages,
        chat_id: requested_chat_id,
        base_hash: requested_base_hash,
    } = request;
    let current_hash = compute_chat_hash(&existing_messages(existing.as_ref()));
    let expected_hash = requested_base_hash
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| parse_if_match(headers));
    if let Some(expected) = expected_hash && expected != current_hash {
        let latest_metadata = existing.as_ref().map(|dto| dto.chat_metadata.clone()).unwrap_or(Value::Null);
        let mut latest_messages = existing.as_ref().map(|dto| dto.messages.clone()).unwrap_or_default();
        ensure_message_ids(&normalized, &mut latest_messages);
        return Ok((
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error": {
                    "code": "conflict",
                    "message": "Chat was modified on another device",
                    "details": {
                        "current_hash": current_hash,
                        "latest_metadata": latest_metadata,
                        "latest_messages": latest_messages,
                    }
                }
            })),
        )
            .into_response());
    }
    let user_name = match non_empty(requested_user_name)
        .or_else(|| existing.as_ref().and_then(|dto| non_empty(Some(dto.user_name.clone())))) {
        Some(name) => name,
        None => default_user_name(state).await?,
    };
    let create_date = non_empty(requested_create_date)
        .or_else(|| existing.as_ref().and_then(|dto| non_empty(Some(dto.create_date.clone()))))
        .unwrap_or_else(|| humanized_date(Utc::now()));
    let mut metadata = match requested_metadata {
        Some(value) => {
            let mut metadata = serde_json::from_value::<ChatMetadata>(value)
                .map_err(|error| ApiError::bad_request(format!("Invalid chat_metadata: {error}")))?;
            if metadata.integrity.is_none() {
                metadata.integrity = existing_metadata.as_ref().and_then(|e| e.integrity.clone());
            }
            metadata
        }
        None => existing_metadata.clone().unwrap_or_default(),
    };
    if metadata.chat_id_hash == 0 {
        metadata.chat_id_hash = existing_metadata
            .as_ref()
            .map(|existing| existing.chat_id_hash)
            .filter(|hash| *hash != 0)
            .or(requested_chat_id.filter(|hash| *hash != 0))
            .unwrap_or_else(|| Chat::new(&user_name, character).chat_metadata.chat_id_hash);
    }
    let messages: Vec<ChatMessage> = match requested_messages {
        Some(messages) => messages
            .into_iter()
            .map(|input| {
                let mut message = ChatMessage::from(input);
                normalize_saved_message_id(&mut message);
                message
            })
            .collect(),
        None => existing
            .as_ref()
            .map(|dto| dto.messages.iter().cloned().map(ChatMessage::from).collect())
            .unwrap_or_default(),
    };
    let chat = Chat {
        user_name,
        character_name: character.to_string(),
        create_date,
        chat_metadata: metadata,
        messages,
        file_name: Some(normalized.clone()),
    };
    let saved_hash = compute_chat_hash(&chat.messages);
    commit_chat(state, character, &normalized, &chat, CurrentCommitReason::Mutation).await?;
    let locator = ChatHistoryLocator::Character {
        character_id: character.to_string(), file_name: normalized.clone(),
    };
    state.services.chat_history_coordinator.note_current_committed(locator, CurrentCommitReason::Mutation).await;
    let target = format!("{character}/{normalized}");
    sync_events::publish_resource_changed(state, headers, "chat", "updated", Some(&target));
    Ok(Json(SavedChatResponse { saved: true, file_name: normalized, chat_hash: saved_hash }).into_response())
}

pub(super) async fn checkpoint_chat_inner(
    state: &AppState,
    headers: &HeaderMap,
    request: CheckpointRequest,
) -> Result<Json<CheckpointResponse>, ApiError> {
    if request.chat_file.trim().is_empty() {
        return Err(ApiError::bad_request("Chat file name is empty"));
    }
    let CheckpointRequest { character, chat_file, keep_until_index, save_branch, branch_label } = request;
    let normalized = normalize_file_name(&chat_file)?;
    let dto = state.services.chat_service.get_chat(&character, &normalized).await
        .map_err(|error| app_error(error, &format!("Failed to load chat {character}/{normalized}")))?;
    let mut chat = chat_from_dto(&dto, &normalized).map_err(ApiError::from)?;
    let total_messages = chat.messages.len();
    let plan = checkpoint_plan(total_messages, keep_until_index);
    let mut branch_file = None;
    if save_branch && plan.truncated {
        let timestamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
        let branch_name = unique_branch_file_name(
            &state.services.chat_service, &character, &normalized, &timestamp, branch_label.as_deref(),
        )
        .await
        .map_err(ApiError::from)?;
        commit_chat(state, &character, &branch_name, &chat, CurrentCommitReason::Maintenance).await?;
        branch_file = Some(branch_name);
    }
    if plan.truncated {
        chat.messages.truncate(plan.keep_count);
    }
    let remaining_messages = chat.messages.len();
    let chat_hash = compute_chat_hash(&chat.messages);
    commit_chat(state, &character, &normalized, &chat, CurrentCommitReason::Maintenance).await?;
    state.services.chat_history_coordinator.note_current_committed(
        ChatHistoryLocator::Character {
            character_id: character.clone(), file_name: normalized.clone(),
        },
        CurrentCommitReason::Maintenance,
    ).await;
    let target = format!("{character}/{normalized}");
    sync_events::publish_resource_changed(state, headers, "chat", "updated", Some(&target));
    Ok(Json(CheckpointResponse {
        restored: true, character, chat_file: normalized, remaining_messages, chat_hash, branch_file,
    }))
}

pub(super) async fn delete_chat_inner(
    state: &AppState,
    headers: &HeaderMap,
    character: &str,
    file_name: &str,
) -> Result<Json<DeletedChatResponse>, ApiError> {
    if file_name.trim().is_empty() {
        return Err(ApiError::bad_request("Chat file name is empty"));
    }
    let normalized = normalize_file_name(file_name)?;
    state.services.chat_service.delete_chat(character, &normalized).await
        .map_err(|error| app_error(error, &format!("Failed to delete chat {character}/{normalized}")))?;
    let target = format!("{character}/{normalized}");
    sync_events::publish_resource_changed(state, headers, "chat", "deleted", Some(&target));
    Ok(Json(DeletedChatResponse { deleted: true }))
}

pub(super) fn parse_optional_json<T>(body: &[u8]) -> Result<T, ApiError>
where
    T: serde::de::DeserializeOwned + Default,
{
    if body.iter().all(|byte| byte.is_ascii_whitespace()) {
        return Ok(T::default());
    }
    serde_json::from_slice(body)
        .map_err(|error| ApiError::bad_request(format!("Invalid request body: {error}")))
}

fn non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

pub(crate) fn normalize_file_name(file_name: &str) -> Result<String, ApiError> {
    if file_name.trim().is_empty() {
        return Err(ApiError::bad_request("Chat file name cannot be empty or invalid"));
    }
    normalize_chat_file_name(file_name)
        .ok_or_else(|| ApiError::bad_request("Chat file name cannot be empty or invalid"))
}

pub(crate) async fn default_user_name(state: &AppState) -> Result<String, ApiError> {
    let document = state.services.settings_service.sillytavern_document().await
        .map_err(|error| app_error(error, "Failed to read settings"))?;
    Ok(document.get("name1").and_then(Value::as_str).map(str::trim)
        .filter(|name| !name.is_empty()).unwrap_or("User").to_string())
}

async fn chat_exists(state: &AppState, character: &str, file_name: &str) -> Result<bool, ApiError> {
    match state.services.chat_service.get_chat_payload_path(character, file_name).await {
        Ok(_) => Ok(true),
        Err(ApplicationError::NotFound(_)) => Ok(false),
        Err(error) => Err(app_error(
            error,
            &format!("Failed to inspect chat {character}/{file_name}"),
        )),
    }
}

pub(crate) async fn unique_default_file_name(
    state: &AppState,
    character: &str,
    base: &str,
) -> Result<String, ApiError> {
    let base_stem = strip_jsonl_extension(base);
    let normalized = normalize_file_name(base_stem)?;
    if !chat_exists(state, character, &normalized).await? {
        return Ok(normalized);
    }
    for suffix in 2..=1000u32 {
        let candidate = normalize_file_name(&format!("{base_stem} {suffix}"))?;
        if !chat_exists(state, character, &candidate).await? {
            return Ok(candidate);
        }
    }
    Err(ApiError::new(
        StatusCode::CONFLICT,
        "conflict",
        format!("Unable to allocate a chat file name for {character}"),
    ))
}

pub(super) fn encode_chat_payload(chat: &Chat) -> Result<Vec<u8>, ApiError> {
    let header = serde_json::to_string(&ChatHeader {
        user_name: &chat.user_name, character_name: &chat.character_name,
        create_date: &chat.create_date, chat_metadata: &chat.chat_metadata,
    })
    .map_err(|error| ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR, "internal", format!("Failed to serialize chat header: {error}"),
    ))?;
    let mut payload = String::with_capacity(header.len() + chat.messages.len() * 128);
    payload.push_str(&header);
    payload.push('\n');
    for message in &chat.messages {
        let line = serde_json::to_string(message).map_err(|error| ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR, "internal", format!("Failed to serialize chat message: {error}"),
        ))?;
        payload.push_str(&line);
        payload.push('\n');
    }
    Ok(payload.into_bytes())
}

pub(crate) async fn commit_chat(
    state: &AppState,
    character: &str,
    file_name: &str,
    chat: &Chat,
    reason: CurrentCommitReason,
) -> Result<(), ApiError> {
    let payload = encode_chat_payload(chat)?;
    let commit = &state.services.chat_payload_commit_service;
    let locator = ChatHistoryLocator::Character {
        character_id: character.to_string(),
        file_name: file_name.to_string(),
    };
    let session = commit.begin(locator, false, None).await
        .map_err(|error| app_error(error, &format!("Failed to begin saving chat {character}/{file_name}")))?;
    if let Err(error) = commit.append(&session.session_id, 0, &payload).await {
        let _ = commit.abort(&session.session_id).await;
        return Err(app_error(error, &format!("Failed to save chat {character}/{file_name}")));
    }
    commit.finish(&session.session_id, payload.len() as u64, reason).await
        .map_err(|error| app_error(error, &format!("Failed to commit chat {character}/{file_name}")))?;
    Ok(())
}
