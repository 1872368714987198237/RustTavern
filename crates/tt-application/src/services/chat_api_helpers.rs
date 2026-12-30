//! Deterministic chat hashing, pagination, stable message IDs & checkpoint planning.
//!
//! These helpers are pure application/domain logic shared by the `/api/v1/chats`
//! HTTP handlers. Keeping them here makes the wire layer a thin adapter and lets
//! hashing/ID/pagination behavior be unit-tested without an HTTP router.

use http::{HeaderMap, header};
use serde_json::Value;
use tt_domain::models::chat::{
    Chat, ChatMessage, ChatMetadata, normalize_chat_file_name, strip_jsonl_extension,
};

use crate::dto::chat_dto::{ChatDto, ChatMessageDto};
use crate::errors::ApplicationError;
use crate::services::chat_service::ChatService;

const FNV1A_128_OFFSET_BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
const FNV1A_128_PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

/// Deterministic 128-bit FNV-1a hash rendered as 32 lowercase hex characters.
pub fn fnv1a_128_hex(bytes: &[u8]) -> String {
    let mut hash = FNV1A_128_OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(FNV1A_128_PRIME);
    }
    format!("{hash:032x}")
}

fn write_canonical_json(value: &Value, out: &mut String) {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            if let Ok(encoded) = serde_json::to_string(value) {
                out.push_str(&encoded);
            }
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical_json(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                if let Ok(encoded) = serde_json::to_string(key) {
                    out.push_str(&encoded);
                }
                out.push(':');
                if let Some(item) = map.get(key) {
                    write_canonical_json(item, out);
                }
            }
            out.push('}');
        }
    }
}

/// Stable content hash of a chat's messages, independent of map key order.
pub fn compute_chat_hash(messages: &[ChatMessage]) -> String {
    let value = serde_json::to_value(messages).unwrap_or(Value::Null);
    let mut canonical = String::new();
    write_canonical_json(&value, &mut canonical);
    fnv1a_128_hex(canonical.as_bytes())
}

fn non_empty_str(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

/// Deterministic id for legacy messages that do not carry one on disk.
pub fn stable_message_id(file_name: &str, index: usize, message: &ChatMessageDto) -> String {
    if let Some(id) = non_empty_str(message.extra.additional.get("message_id"))
        .or_else(|| non_empty_str(message.additional.get("message_id")))
    {
        return id.to_string();
    }
    let prefix: String = message.mes.chars().take(64).collect();
    fnv1a_128_hex(
        format!(
            "{file_name}|{index}|{}|{}|{prefix}",
            message.send_date, message.is_user
        )
        .as_bytes(),
    )
}

/// Exposes a stable `message_id` on every message in a read response without
/// changing the stored file.
pub fn ensure_message_ids(file_name: &str, messages: &mut [ChatMessageDto]) {
    for (index, message) in messages.iter_mut().enumerate() {
        let id = stable_message_id(file_name, index, message);
        message
            .extra
            .additional
            .insert("message_id".to_string(), Value::String(id.clone()));
        message
            .additional
            .insert("message_id".to_string(), Value::String(id));
    }
}

/// Keeps an incoming `message_id` in `extra.additional`; assigns a UUID when
/// the client did not supply one.
pub fn normalize_saved_message_id(message: &mut ChatMessage) {
    let nested = non_empty_str(message.extra.additional.get("message_id")).map(str::to_string);
    let top_level = message
        .additional
        .remove("message_id")
        .and_then(|value| non_empty_str(Some(&value)).map(str::to_string));
    let id = nested
        .or(top_level)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    message
        .extra
        .additional
        .insert("message_id".to_string(), Value::String(id));
}

/// Extracts the optimistic-lock hash from an `If-Match` header.
///
/// Accepts strong, weak (`W/"..."`) and bare values; ignores `*` and empty.
pub fn parse_if_match(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::IF_MATCH)?.to_str().ok()?.trim();
    let raw = raw.strip_prefix("W/").unwrap_or(raw).trim();
    let value = raw.trim_matches('"').trim();
    (!value.is_empty() && value != "*").then(|| value.to_string())
}

/// Slices a message window; returns `(offset, page, has_more)`.
pub fn paginate_messages(
    messages: Vec<ChatMessageDto>,
    tail: Option<usize>,
    before: Option<usize>,
) -> (usize, Vec<ChatMessageDto>, bool) {
    let total = messages.len();
    let end = before.unwrap_or(total).min(total);
    let start = tail.map(|count| end.saturating_sub(count)).unwrap_or(0);
    let has_more = start > 0;
    if start == 0 && end == total {
        return (0, messages, false);
    }
    let page = messages
        .into_iter()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect();
    (start, page, has_more)
}

/// Result of planning a checkpoint rollback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckpointPlan {
    /// Number of messages that remain after the rollback.
    pub keep_count: usize,
    /// Whether at least one message would be dropped.
    pub truncated: bool,
}

/// Plans how many messages a checkpoint keeps (`keep_until_index` inclusive).
pub fn checkpoint_plan(total_messages: usize, keep_until_index: usize) -> CheckpointPlan {
    let keep_count = keep_until_index.saturating_add(1).min(total_messages);
    CheckpointPlan {
        keep_count,
        truncated: keep_count < total_messages,
    }
}

/// Restricts a branch label to ASCII alphanumerics, `-`, `_` and `.`.
pub fn sanitize_branch_label(label: &str) -> String {
    let mut sanitized = String::new();
    for ch in label.trim().chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            sanitized.push(ch);
        } else if !sanitized.ends_with('-') {
            sanitized.push('-');
        }
    }
    sanitized
        .trim_matches('-')
        .chars()
        .take(48)
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

/// Base sibling name for a checkpoint branch (without `.jsonl` normalization).
pub fn branch_file_base_name(
    source_file_name: &str,
    timestamp: &str,
    branch_label: Option<&str>,
) -> String {
    let stem = strip_jsonl_extension(source_file_name);
    match branch_label
        .map(sanitize_branch_label)
        .filter(|label| !label.is_empty())
    {
        Some(label) => format!("{stem}#branch-{timestamp}-{label}"),
        None => format!("{stem}#branch-{timestamp}"),
    }
}

fn normalize_branch_file_name(file_name: &str) -> Result<String, ApplicationError> {
    normalize_chat_file_name(file_name).ok_or_else(|| {
        ApplicationError::ValidationError(
            "Chat file name cannot be empty or invalid".to_string(),
        )
    })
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

/// Allocates a unique sibling `<stem>#branch-<timestamp>[-<label>][-N].jsonl`.
pub async fn unique_branch_file_name(
    chat_service: &ChatService,
    character: &str,
    source_file_name: &str,
    timestamp: &str,
    branch_label: Option<&str>,
) -> Result<String, ApplicationError> {
    let base_stem = branch_file_base_name(source_file_name, timestamp, branch_label);
    let candidate = normalize_branch_file_name(&base_stem)?;
    if !chat_exists(chat_service, character, &candidate).await? {
        return Ok(candidate);
    }
    for suffix in 2..=1000u32 {
        let candidate = normalize_branch_file_name(&format!("{base_stem}-{suffix}"))?;
        if !chat_exists(chat_service, character, &candidate).await? {
            return Ok(candidate);
        }
    }
    Err(ApplicationError::Conflict(format!(
        "Unable to allocate a branch chat file name for {character}"
    )))
}

/// Parses stored `chat_metadata` JSON, reporting corruption as an internal error.
pub fn chat_metadata_from_value(value: Value) -> Result<ChatMetadata, ApplicationError> {
    serde_json::from_value::<ChatMetadata>(value).map_err(|error| {
        ApplicationError::InternalError(format!("Stored chat metadata is invalid: {error}"))
    })
}

/// Converts stored DTO messages back into domain messages.
pub fn existing_messages(dto: Option<&ChatDto>) -> Vec<ChatMessage> {
    dto.map(|dto| {
        dto.messages
            .iter()
            .cloned()
            .map(ChatMessage::from)
            .collect()
    })
    .unwrap_or_default()
}

/// Reconstructs a domain [`Chat`] from a stored [`ChatDto`] and file name.
pub fn chat_from_dto(dto: &ChatDto, file_name: &str) -> Result<Chat, ApplicationError> {
    Ok(Chat {
        user_name: dto.user_name.clone(),
        character_name: dto.character_name.clone(),
        create_date: dto.create_date.clone(),
        chat_metadata: chat_metadata_from_value(dto.chat_metadata.clone())?,
        messages: existing_messages(Some(dto)),
        file_name: Some(file_name.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use serde_json::json;
    use tt_domain::models::chat::{ChatMessage, MessageExtra};

    use super::*;
    use crate::dto::chat_dto::MessageExtraDto;

    fn sample_message(index: usize) -> ChatMessageDto {
        let is_user = !index.is_multiple_of(2);
        ChatMessageDto {
            name: if is_user { "Bob" } else { "Alice" }.to_string(),
            is_user,
            is_system: false,
            send_date: format!("2026-01-0{} 10:00am", index + 1),
            mes: format!("message {index}"),
            extra: MessageExtraDto::from(MessageExtra::default()),
            additional: HashMap::new(),
        }
    }

    #[test]
    fn fnv1a_128_hex_matches_the_offset_basis_and_is_deterministic() {
        assert_eq!(fnv1a_128_hex(b""), "6c62272e07bb014262b821756295c58d");
        assert_eq!(fnv1a_128_hex(b"hello"), fnv1a_128_hex(b"hello"));
        assert_ne!(fnv1a_128_hex(b"hello"), fnv1a_128_hex(b"hello!"));
        assert_eq!(fnv1a_128_hex(b"hello").len(), 32);
    }

    #[test]
    fn chat_hash_is_stable_across_extra_key_insertion_order() {
        let mut first = ChatMessage::user("Bob", "hi");
        first.extra.additional.insert("a".to_string(), json!(1));
        first
            .extra
            .additional
            .insert("b".to_string(), json!({"y": 2, "x": 1}));
        let mut second = ChatMessage::user("Bob", "hi");
        second
            .extra
            .additional
            .insert("b".to_string(), json!({"x": 1, "y": 2}));
        second.extra.additional.insert("a".to_string(), json!(1));
        assert_eq!(
            compute_chat_hash(&[first.clone()]),
            compute_chat_hash(&[second])
        );

        let mut edited = first;
        edited.mes = "edited".to_string();
        assert_ne!(
            compute_chat_hash(&[edited]),
            compute_chat_hash(&[ChatMessage::user("Bob", "hi")])
        );
    }

    #[test]
    fn parse_if_match_accepts_quoted_weak_and_bare_hashes() {
        let mut headers = HeaderMap::new();
        assert_eq!(parse_if_match(&headers), None);
        headers.insert(header::IF_MATCH, header::HeaderValue::from_static("\"abc123\""));
        assert_eq!(parse_if_match(&headers).as_deref(), Some("abc123"));
        headers.insert(
            header::IF_MATCH,
            header::HeaderValue::from_static("W/\"abc123\""),
        );
        assert_eq!(parse_if_match(&headers).as_deref(), Some("abc123"));
        headers.insert(header::IF_MATCH, header::HeaderValue::from_static("abc123"));
        assert_eq!(parse_if_match(&headers).as_deref(), Some("abc123"));
        headers.insert(header::IF_MATCH, header::HeaderValue::from_static("*"));
        assert_eq!(parse_if_match(&headers), None);
    }

    #[test]
    fn stable_message_ids_are_deterministic_and_preserved() {
        let mut messages = vec![sample_message(0), sample_message(1)];
        ensure_message_ids("story.jsonl", &mut messages);
        let first_ids: Vec<String> = messages
            .iter()
            .map(|message| {
                message
                    .extra
                    .additional
                    .get("message_id")
                    .and_then(Value::as_str)
                    .expect("message_id")
                    .to_string()
            })
            .collect();
        assert_eq!(first_ids.len(), 2);
        assert_ne!(first_ids[0], first_ids[1]);
        assert_eq!(
            messages[0]
                .additional
                .get("message_id")
                .and_then(Value::as_str),
            Some(first_ids[0].as_str())
        );

        let mut again = vec![sample_message(0), sample_message(1)];
        ensure_message_ids("story.jsonl", &mut again);
        let second_ids: Vec<String> = again
            .iter()
            .map(|message| {
                message
                    .extra
                    .additional
                    .get("message_id")
                    .and_then(Value::as_str)
                    .expect("message_id")
                    .to_string()
            })
            .collect();
        assert_eq!(first_ids, second_ids);

        let mut existing = sample_message(0);
        existing
            .extra
            .additional
            .insert("message_id".to_string(), json!("fixed-id"));
        ensure_message_ids("story.jsonl", &mut [existing.clone()]);
        assert_eq!(stable_message_id("story.jsonl", 0, &existing), "fixed-id");

        let mut saved = ChatMessage::user("Bob", "hello");
        saved
            .additional
            .insert("message_id".to_string(), json!("incoming-id"));
        normalize_saved_message_id(&mut saved);
        assert_eq!(
            saved
                .extra
                .additional
                .get("message_id")
                .and_then(Value::as_str),
            Some("incoming-id")
        );
        assert!(!saved.additional.contains_key("message_id"));

        let mut fresh = ChatMessage::user("Bob", "no id");
        normalize_saved_message_id(&mut fresh);
        let generated = fresh
            .extra
            .additional
            .get("message_id")
            .and_then(Value::as_str)
            .expect("generated id");
        assert!(!generated.is_empty());
    }

    #[test]
    fn pagination_windows_keep_the_full_chat_hash() {
        let raw: Vec<ChatMessage> = (0..5)
            .map(|index| ChatMessage::from(sample_message(index)))
            .collect();
        let full_hash = compute_chat_hash(&raw);
        let messages: Vec<ChatMessageDto> = (0..5).map(sample_message).collect();

        let (offset, page, has_more) = paginate_messages(messages.clone(), None, None);
        assert_eq!((offset, page.len(), has_more), (0, 5, false));

        let (offset, page, has_more) = paginate_messages(messages.clone(), Some(2), None);
        assert_eq!((offset, page.len(), has_more), (3, 2, true));
        assert_eq!(page[0].mes, "message 3");
        assert_eq!(page[1].mes, "message 4");

        let (offset, page, has_more) = paginate_messages(messages.clone(), Some(2), Some(4));
        assert_eq!((offset, page.len(), has_more), (2, 2, true));
        assert_eq!(page[0].mes, "message 2");
        assert_eq!(page[1].mes, "message 3");

        let (offset, page, has_more) = paginate_messages(messages.clone(), Some(10), Some(99));
        assert_eq!((offset, page.len(), has_more), (0, 5, false));

        let (offset, page, has_more) = paginate_messages(messages, Some(2), Some(0));
        assert_eq!((offset, page.len(), has_more), (0, 0, false));

        let page_raw: Vec<ChatMessage> = (0..5)
            .map(|index| ChatMessage::from(sample_message(index)))
            .collect();
        assert_eq!(compute_chat_hash(&page_raw), full_hash);
    }

    #[test]
    fn checkpoint_plan_and_branch_naming() {
        assert_eq!(
            checkpoint_plan(5, 1),
            CheckpointPlan {
                keep_count: 2,
                truncated: true,
            }
        );
        assert_eq!(
            checkpoint_plan(5, 4),
            CheckpointPlan {
                keep_count: 5,
                truncated: false,
            }
        );
        assert_eq!(
            checkpoint_plan(5, usize::MAX),
            CheckpointPlan {
                keep_count: 5,
                truncated: false,
            }
        );
        assert_eq!(
            checkpoint_plan(0, 0),
            CheckpointPlan {
                keep_count: 0,
                truncated: false,
            }
        );

        assert_eq!(
            branch_file_base_name("story.jsonl", "20261226-120000", None),
            "story#branch-20261226-120000"
        );
        assert_eq!(
            normalize_chat_file_name(&branch_file_base_name(
                "story.jsonl",
                "20261226-120000",
                Some("before edit")
            ))
            .expect("branch file name"),
            "story#branch-20261226-120000-before-edit.jsonl"
        );
        assert_eq!(
            branch_file_base_name("story.jsonl", "20261226-120000", Some("  ")),
            "story#branch-20261226-120000"
        );
    }

    #[test]
    fn sanitize_branch_label_replaces_unsafe_characters_and_trims_dashes() {
        assert_eq!(sanitize_branch_label(" before edit "), "before-edit");
        assert_eq!(sanitize_branch_label("a/b:c"), "a-b-c");
        assert_eq!(sanitize_branch_label("---"), "");
        assert_eq!(sanitize_branch_label("keep_me.v2"), "keep_me.v2");
        assert!(sanitize_branch_label(&"a".repeat(100)).len() <= 48);
    }

    #[test]
    fn chat_from_dto_restores_header_metadata_and_messages() {
        let dto = ChatDto {
            character_name: "Alice".to_string(),
            user_name: "Bob".to_string(),
            file_name: "story.jsonl".to_string(),
            create_date: "2026-01-01@00h00m00s".to_string(),
            chat_metadata: json!({ "chat_id_hash": 42, "note_prompt": "note" }),
            messages: vec![sample_message(0)],
            message_count: 1,
            chat_id: 42,
        };
        let chat = chat_from_dto(&dto, "story.jsonl").expect("chat");
        assert_eq!(chat.user_name, "Bob");
        assert_eq!(chat.character_name, "Alice");
        assert_eq!(chat.chat_metadata.chat_id_hash, 42);
        assert_eq!(chat.chat_metadata.note_prompt, "note");
        assert_eq!(chat.messages.len(), 1);
        assert_eq!(chat.file_name.as_deref(), Some("story.jsonl"));

        let invalid = ChatDto {
            chat_metadata: json!({ "chat_id_hash": "not-a-number" }),
            ..dto
        };
        let error = chat_from_dto(&invalid, "story.jsonl").unwrap_err();
        assert!(matches!(error, ApplicationError::InternalError(_)));
    }
}
