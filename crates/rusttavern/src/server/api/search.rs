//! `POST /api/v1/search/chats` — full-text search across one chat, one
//! character's chats, or the most recent chats across every character.
//!
//! Each chat reuses the local BM25 recall (`chat_recall_service`) with
//! `exclude_last: 0` so the newest messages are searchable too, and adds a
//! case-insensitive substring bonus (plus substring-only matches the tokenizer
//! would miss, e.g. a short English word inside a longer token).

use std::sync::Arc;

use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use tt_application::dto::chat_dto::ChatDto;
use tt_application::dto::chat_dto::ChatSearchResultDto;
use tt_application::errors::ApplicationError;
use tt_application::services::chat_recall_service::{self, RecallQuery};
use tt_domain::models::chat::{ChatMessage, normalize_chat_file_name, strip_jsonl_extension};

use super::regex::{body_error, character_storage_stem};
use crate::server::api::{app_state, log_api, ApiError};
use crate::server::router::ServerState;

const DEFAULT_SEARCH_LIMIT: usize = 20;
const MAX_SEARCH_LIMIT: usize = 100;
const MAX_SCAN_CHATS: usize = 100;
const MAX_EXCERPT_CHARS: usize = 240;
const SUBSTRING_BONUS: f64 = 2.0;

#[derive(Debug, Default, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct ChatSearchRequest {
    pub query: String,
    #[serde(default)]
    pub character: Option<String>,
    #[serde(default)]
    pub chat: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Serialize, TS)]
pub struct ChatSearchHit {
    pub character: String,
    pub chat: String,
    pub message_index: usize,
    pub author: String,
    pub is_user: bool,
    pub send_date: String,
    pub excerpt: String,
    pub score: f64,
}

#[derive(Debug, Serialize, TS)]
pub struct ChatSearchResponse {
    pub hits: Vec<ChatSearchHit>,
    pub scanned_chats: usize,
}

/// Resolves the character and full `.jsonl` chat file name a hit points at.
///
/// `chat_service.get_chat` returns the stored file stem without `.jsonl`, and
/// legacy headers may carry an empty `character_name`; fall back to the target
/// locator so clients can still jump to the chat.
fn hit_identity(character: &str, chat_file: &str, loaded: &ChatDto) -> (String, String) {
    let hit_character = if loaded.character_name.trim().is_empty() {
        character.to_string()
    } else {
        loaded.character_name.clone()
    };
    let file_name = if loaded.file_name.trim().is_empty() {
        chat_file
    } else {
        loaded.file_name.as_str()
    };
    let hit_chat = normalize_chat_file_name(file_name)
        .unwrap_or_else(|| format!("{}.jsonl", strip_jsonl_extension(file_name)));
    (hit_character, hit_chat)
}

fn excerpt_for(text: &str, needle: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= MAX_EXCERPT_CHARS {
        return text.to_string();
    }
    let lower = text.to_lowercase();
    let match_char = lower
        .find(&needle.to_lowercase())
        .map(|byte_index| lower[..byte_index].chars().count())
        .unwrap_or(0);
    let window = MAX_EXCERPT_CHARS;
    let start = match_char
        .saturating_sub(window / 3)
        .min(chars.len() - window);
    let end = (start + window).min(chars.len());
    let mut excerpt = String::new();
    if start > 0 {
        excerpt.push('…');
    }
    excerpt.extend(&chars[start..end]);
    if end < chars.len() {
        excerpt.push('…');
    }
    excerpt
}

/// Searches one chat's messages and returns hits ordered best first.
pub(crate) fn search_chat_messages(
    character: &str,
    chat: &str,
    messages: &[ChatMessage],
    query: &str,
    limit: usize,
) -> Vec<ChatSearchHit> {
    let query = query.trim();
    if query.is_empty() || limit == 0 || messages.is_empty() {
        return Vec::new();
    }
    let query_lower = query.to_lowercase();
    let recall_hits = chat_recall_service::search_messages(
        messages,
        &RecallQuery {
            query: query.to_string(),
            limit: Some(limit),
            exclude_last: Some(0),
        },
    );

    let mut hits: Vec<ChatSearchHit> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for hit in recall_hits {
        let Some(message) = messages.get(hit.index) else {
            continue;
        };
        let substring = message.mes.to_lowercase().contains(&query_lower);
        let score = hit.score + if substring { SUBSTRING_BONUS } else { 0.0 };
        seen.insert(hit.index);
        hits.push(ChatSearchHit {
            character: character.to_string(),
            chat: chat.to_string(),
            message_index: hit.index,
            author: message.name.clone(),
            is_user: message.is_user,
            send_date: message.send_date.clone(),
            excerpt: hit.excerpt,
            score,
        });
    }

    // Substring matches the tokenizer did not produce a term for.
    for (index, message) in messages.iter().enumerate() {
        if message.is_system || seen.contains(&index) {
            continue;
        }
        if !message.mes.to_lowercase().contains(&query_lower) {
            continue;
        }
        hits.push(ChatSearchHit {
            character: character.to_string(),
            chat: chat.to_string(),
            message_index: index,
            author: message.name.clone(),
            is_user: message.is_user,
            send_date: message.send_date.clone(),
            excerpt: excerpt_for(&message.mes, query),
            score: 1.0 + SUBSTRING_BONUS,
        });
    }

    hits.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.message_index.cmp(&right.message_index))
    });
    hits.truncate(limit);
    hits
}

async fn character_chat_stem(state: &crate::app::AppState, character: &str) -> Result<String, ApiError> {
    let loaded = state
        .services
        .character_service
        .get_character(character)
        .await
        .map_err(|error| {
            ApiError::from(error).with_context(&format!("Failed to load character {character}"))
        })?;
    Ok(character_storage_stem(&loaded.avatar, character))
}

async fn load_single_chat(
    state: &crate::app::AppState,
    character: &str,
    chat: &str,
) -> Result<ChatDto, ApiError> {
    let stem = character_chat_stem(state, character).await?;
    match state.services.chat_service.get_chat(&stem, chat).await {
        Ok(loaded) => Ok(loaded),
        Err(ApplicationError::NotFound(_)) if stem != character => state
            .services
            .chat_service
            .get_chat(character, chat)
            .await
            .map_err(|error| {
                ApiError::from(error)
                    .with_context(&format!("Failed to load chat {character}/{chat}"))
            }),
        Err(error) => Err(
            ApiError::from(error).with_context(&format!("Failed to load chat {character}/{chat}"))
        ),
    }
}

fn summary_targets(mut summaries: Vec<ChatSearchResultDto>, cap: Option<usize>) -> Vec<(String, String)> {
    summaries.sort_by(|left, right| {
        right
            .date
            .cmp(&left.date)
            .then_with(|| left.character_name.cmp(&right.character_name))
            .then_with(|| left.file_name.cmp(&right.file_name))
    });
    if let Some(cap) = cap {
        summaries.truncate(cap);
    }
    summaries
        .into_iter()
        .map(|summary| (summary.character_name, summary.file_name))
        .collect()
}

async fn resolve_targets(
    state: &crate::app::AppState,
    request: &ChatSearchRequest,
) -> Result<(Vec<(String, String)>, bool), ApiError> {
    let character = request
        .character
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let chat = request
        .chat
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());

    if let Some(chat) = chat {
        let character = character.ok_or_else(|| {
            ApiError::bad_request("character is required when chat is specified")
        })?;
        return Ok((vec![(character.to_string(), chat.to_string())], true));
    }
    if let Some(character) = character {
        let stem = character_chat_stem(state, character).await?;
        let summaries = state
            .services
            .chat_service
            .list_chat_summaries(Some(&stem), false)
            .await
            .map_err(|error| {
                ApiError::from(error)
                    .with_context(&format!("Failed to list chats of {character}"))
            })?;
        return Ok((summary_targets(summaries, None), false));
    }
    let summaries = state
        .services
        .chat_service
        .list_chat_summaries(None, false)
        .await
        .map_err(|error| ApiError::from(error).with_context("Failed to list chats"))?;
    Ok((summary_targets(summaries, Some(MAX_SCAN_CHATS)), false))
}

/// `POST /api/v1/search/chats`
pub async fn search(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<ChatSearchRequest>, JsonRejection>,
) -> Result<Json<ChatSearchResponse>, ApiError> {
    log_api("search_chats");
    let Json(request) = payload.map_err(body_error)?;
    let query = request.query.trim().to_string();
    if query.is_empty() {
        return Err(ApiError::bad_request("Search query must not be empty"));
    }
    let state = app_state(&server).await?;
    let limit = request
        .limit
        .unwrap_or(DEFAULT_SEARCH_LIMIT)
        .clamp(1, MAX_SEARCH_LIMIT);
    let (targets, single) = resolve_targets(&state, &request).await?;
    let mut hits = Vec::new();
    let mut scanned_chats = 0usize;

    for (character, chat_file) in targets {
        let loaded = if single {
            load_single_chat(&state, &character, &chat_file).await?
        } else {
            state
                .services
                .chat_service
                .get_chat(&character, &chat_file)
                .await
                .map_err(|error| {
                    ApiError::from(error)
                        .with_context(&format!("Failed to load chat {character}/{chat_file}"))
                })?
        };
        scanned_chats += 1;
        let messages: Vec<ChatMessage> = loaded.messages.iter().cloned().map(ChatMessage::from).collect();
        let (hit_character, hit_chat) = hit_identity(&character, &chat_file, &loaded);
        let mut chat_hits = search_chat_messages(
            &hit_character,
            &hit_chat,
            &messages,
            &query,
            limit,
        );
        hits.append(&mut chat_hits);
    }

    hits.sort_by(|left, right| {
        right
            .score
            .total_cmp(&left.score)
            .then_with(|| left.character.cmp(&right.character))
            .then_with(|| left.chat.cmp(&right.chat))
            .then_with(|| left.message_index.cmp(&right.message_index))
    });
    hits.truncate(limit);
    Ok(Json(ChatSearchResponse { hits, scanned_chats }))
}

#[cfg(test)]
mod tests {
    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode};
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;

    async fn call(
        router: &Router,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(match body {
                Some(body) => Body::from(body.to_string()),
                None => Body::empty(),
            })
            .expect("request");
        let response = router
            .clone()
            .oneshot(request)
            .await
            .expect("response");
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, json)
    }

    fn message(name: &str, is_user: bool, text: &str) -> ChatMessage {
        ChatMessage {
            name: name.to_string(),
            is_user,
            is_system: false,
            send_date: "2026-01-01 00:00:00".to_string(),
            mes: text.to_string(),
            extra: Default::default(),
            additional: Default::default(),
        }
    }

    #[test]
    fn substring_matches_get_a_bonus_and_include_the_newest_message() {
        let messages = vec![
            message("Bob", true, "The dragon sleeps."),
            message("Alice", false, "We should talk about concatenation."),
            message("Alice", false, "The latest message mentions dragonfire."),
        ];
        let hits = search_chat_messages("Alice", "Story", &messages, "dragon", 10);
        let indexes: Vec<usize> = hits.iter().map(|hit| hit.message_index).collect();
        assert!(indexes.contains(&0), "the old dragon message matches");
        assert!(
            indexes.contains(&2),
            "exclude_last: 0 keeps the newest message searchable"
        );
        assert_eq!(hits[0].message_index, 0, "exact token + substring bonus wins");
        assert!(hits[0].score > 2.0);

        let partial = search_chat_messages("Alice", "Story", &messages, "concaten", 10);
        assert_eq!(partial.len(), 1);
        assert_eq!(partial[0].message_index, 1, "substring-only matches are found");
        assert!(partial[0].excerpt.contains("concatenation"));
    }

    #[test]
    fn system_messages_and_blank_queries_are_ignored_and_limit_applies() {
        let mut system = message("System", false, "dragon system note");
        system.is_system = true;
        let messages = vec![
            system,
            message("Bob", true, "dragon one"),
            message("Alice", false, "dragon two"),
        ];
        assert!(search_chat_messages("Alice", "Story", &messages, "   ", 5).is_empty());
        let hits = search_chat_messages("Alice", "Story", &messages, "dragon", 1);
        assert_eq!(hits.len(), 1);
        assert!(hits.iter().all(|hit| hit.message_index != 0));
    }

    #[test]
    fn excerpt_for_windows_long_text_around_the_match() {
        let text = format!("{}needle{}", "a".repeat(300), "b".repeat(300));
        let excerpt = excerpt_for(&text, "needle");
        assert!(excerpt.contains("needle"));
        assert!(excerpt.starts_with('…') && excerpt.ends_with('…'));
        assert_eq!(excerpt.chars().count(), MAX_EXCERPT_CHARS + 2);
    }

    #[tokio::test]
    async fn search_hits_use_created_chat_file_name_and_character() {
        let (server, _state, root) =
            crate::server::api::slash::tests::test_state("chat-search-routes").await;
        let router = crate::server::api::routes().with_state(server);
        let card_name = "SearchSmokeCard";
        let created_file_name = "smoke-search.jsonl";

        let (status, created_card) = call(
            &router,
            Method::POST,
            "/api/v1/characters",
            Some(json!({
                "name": card_name,
                "first_mes": "Hello from a searchable smoke greeting."
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{created_card}");

        let (status, created_chat) = call(
            &router,
            Method::POST,
            &format!("/api/v1/chats/{card_name}"),
            Some(json!({
                "file_name": created_file_name,
                "greeting": "Hello from a searchable smoke greeting."
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{created_chat}");
        assert_eq!(created_chat["file_name"], json!(created_file_name));

        let (status, searched) = call(
            &router,
            Method::POST,
            "/api/v1/search/chats",
            Some(json!({
                "query": "searchable",
                "character": card_name,
                "chat": created_file_name,
                "limit": 5
            })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{searched}");
        assert_eq!(searched["scanned_chats"], json!(1));
        let hits = searched["hits"].as_array().expect("hits");
        assert_eq!(hits.len(), 1, "{searched}");
        assert_eq!(hits[0]["character"], json!(card_name));
        assert_eq!(hits[0]["chat"], json!(created_file_name));

        let _ = std::fs::remove_dir_all(&root);
    }
}
