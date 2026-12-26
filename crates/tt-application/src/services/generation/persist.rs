//! How a finished generation changes the chat: the legacy `saveReply`, the
//! swipe bookkeeping of `StreamingProcessor`, and the branch snapshot of
//! `bookmarks.js`.
//!
//! Everything here works on a `Chat` in memory; the service saves it once
//! afterwards, so a reply and its swipe slot land in the file together.
//!
//! Stored the way the legacy frontend stored it, because the old UI reads
//! it during the transition: `gen_started` / `gen_finished` are top-level
//! message fields (here `additional`), the reply's `extra` carries `api`,
//! `model`, `reasoning` and `token_count`, and every persisted message has
//! `swipe_id`, `swipes` and `swipe_info`.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use tt_domain::models::chat::{Chat, ChatMessage, MessageExtra};

use super::cleanup::ReplyCleanup;
use super::machine::{GenerationResult, Operation};

/// Where the reply went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Persisted {
    pub message_index: Option<usize>,
    pub swipe_id: Option<u32>,
}

/// What the reply needs to know about the settings.
#[derive(Debug)]
pub struct PersistSettings<'a> {
    /// `continue_postfix`: what goes between the old text and the new.
    pub continue_postfix: String,
    pub cleanup: &'a ReplyCleanup,
    /// `extra.token_count`, when `message_token_count_enabled` is on.
    pub token_count: Option<u32>,
}

#[derive(Debug, thiserror::Error)]
pub enum PersistError {
    #[error("Cannot {operation} an empty chat")]
    EmptyChat { operation: &'static str },
    #[error("The last message is not a reply that can be {operation}")]
    NotAReply { operation: &'static str },
}

/// Applies a finished generation to the chat.
pub fn apply(chat: &mut Chat, operation: Operation, result: &GenerationResult, settings: &PersistSettings<'_>) -> Result<Persisted, PersistError> {
    if !operation.persists() {
        return Ok(Persisted::default());
    }
    chat.chat_metadata.tainted = true;
    match operation {
        Operation::Normal => Ok(push_reply(chat, &result.text, result, settings)),
        // The legacy deleted the last reply first, then generated; here
        // both happen in one save.
        Operation::Regenerate => {
            if chat.messages.last().is_some_and(|message| !message.is_user) {
                chat.messages.pop();
            }
            Ok(push_reply(chat, &result.text, result, settings))
        }
        Operation::Swipe => swipe(chat, &result.text, result, settings),
        // A user message at the end cannot be continued; the legacy saved a
        // new reply instead.
        Operation::Continue if chat.messages.last().is_none_or(|message| message.is_user) => Ok(push_reply(chat, &result.text, result, settings)),
        Operation::Continue => continue_reply(chat, &result.text, result, settings),
        Operation::Impersonate | Operation::Quiet => Ok(Persisted::default()),
    }
}

/// A new message at the end of the chat.
fn push_reply(chat: &mut Chat, text: &str, result: &GenerationResult, settings: &PersistSettings<'_>) -> Persisted {
    let text = settings.cleanup.clean(text, false);
    let mut message = ChatMessage::character(&chat.character_name, &text);
    message.send_date = result.send_date();
    set_gen_times(&mut message, result);
    stamp_reply(&mut message.extra, result, settings);
    message.extra.swipe_id = Some(0);
    message.extra.swipes = Some(vec![text]);
    write_swipe_info(&mut message);
    let index = chat.messages.len();
    chat.messages.push(message);
    Persisted { message_index: Some(index), swipe_id: Some(0) }
}

fn swipe(chat: &mut Chat, text: &str, result: &GenerationResult, settings: &PersistSettings<'_>) -> Result<Persisted, PersistError> {
    let Some(message) = chat.messages.last_mut() else {
        return Err(PersistError::EmptyChat { operation: "swipe" });
    };
    if message.is_user || message.extra.is_small_sys == Some(true) {
        return Err(PersistError::NotAReply { operation: "swiped" });
    }
    // The current text is the first swipe when the message has none (the
    // legacy `ensureSwipes`); new swipes always go to the end of the list.
    if message.extra.swipes.as_ref().is_none_or(Vec::is_empty) {
        message.extra.swipes = Some(vec![message.mes.clone()]);
    }
    let index = message.extra.swipes.as_ref().map_or(0, Vec::len) as u32;
    let text = settings.cleanup.clean(text, false);
    let mut swipes = message.extra.swipes.take().unwrap_or_default();
    while swipes.len() < index as usize {
        swipes.push(String::new());
    }
    swipes.push(text.clone());
    message.extra.swipes = Some(swipes);
    message.extra.swipe_id = Some(index);
    message.mes = text;
    message.send_date = result.send_date();
    set_gen_times(message, result);
    stamp_reply(&mut message.extra, result, settings);
    write_swipe_info(message);
    Ok(Persisted { message_index: Some(chat.messages.len() - 1), swipe_id: Some(index) })
}

fn continue_reply(chat: &mut Chat, text: &str, result: &GenerationResult, settings: &PersistSettings<'_>) -> Result<Persisted, PersistError> {
    let Some(message) = chat.messages.last_mut() else {
        return Err(PersistError::EmptyChat { operation: "continue" });
    };
    let swipe_id = message.extra.swipe_id.unwrap_or(0);
    let combined = settings.cleanup.clean(&format!("{}{}{text}", message.mes, settings.continue_postfix), false);
    let mut swipes = message.extra.swipes.take().filter(|swipes| !swipes.is_empty()).unwrap_or_else(|| vec![message.mes.clone()]);
    while swipes.len() <= swipe_id as usize {
        swipes.push(String::new());
    }
    swipes[swipe_id as usize] = combined.clone();
    message.extra.swipes = Some(swipes);
    message.extra.swipe_id = Some(swipe_id);
    message.mes = combined;
    message.send_date = result.send_date();
    set_gen_times(message, result);
    stamp_reply(&mut message.extra, result, settings);
    write_swipe_info(message);
    Ok(Persisted { message_index: Some(chat.messages.len() - 1), swipe_id: Some(swipe_id) })
}

/// The legacy `gen_started` / `gen_finished`, as the old UI reads them.
fn set_gen_times(message: &mut ChatMessage, result: &GenerationResult) {
    message.additional.insert("gen_started".to_string(), Value::String(result.gen_started()));
    message.additional.insert("gen_finished".to_string(), Value::String(result.gen_finished()));
}

/// `saveReply` on an existing message: these fields are set, the rest stays.
fn stamp_reply(extra: &mut MessageExtra, result: &GenerationResult, settings: &PersistSettings<'_>) {
    extra.api = Some(result.api.clone());
    extra.model = Some(result.model.clone());
    extra.reasoning = Some(result.reasoning.clone());
    if settings.token_count.is_some() {
        extra.token_count = settings.token_count;
    }
    if !result.tool_runs.is_empty() {
        let runs: Vec<Value> = result
            .tool_runs
            .iter()
            .map(|run| {
                json!({
                    "call_id": run.call_id,
                    "name": run.name,
                    "arguments": run.arguments,
                    "ok": run.ok,
                    "content": run.content,
                    "data": run.data,
                    "card_kind": run.card_kind,
                })
            })
            .collect();
        extra.additional.insert("tool_runs".to_string(), Value::Array(runs));
    }
}

/// `swipe_info[swipe_id]` describes the current swipe; the list covers
/// every swipe so the UI can read any of them.
fn write_swipe_info(message: &mut ChatMessage) {
    let swipe_id = message.extra.swipe_id.unwrap_or(0) as usize;
    let len = message.extra.swipes.as_ref().map_or(swipe_id + 1, Vec::len).max(swipe_id + 1);
    let mut info = message.extra.swipe_info.take().unwrap_or_default();
    while info.len() < len {
        info.push(json!({}));
    }
    info[swipe_id] = json!({
        "send_date": message.send_date,
        "gen_started": message.additional.get("gen_started"),
        "gen_finished": message.additional.get("gen_finished"),
        "extra": message.extra,
    });
    message.extra.swipe_info = Some(info);
}

/// The branch of a chat: the messages up to `upto` inclusive, with the
/// target message on the given swipe, and `main_chat` pointing back.
pub fn build_branch(chat: &Chat, upto: usize, swipe_id: Option<usize>, main_chat: &str, name: &str) -> Result<Chat, PersistError> {
    let Some(target) = chat.messages.get(upto) else {
        return Err(PersistError::EmptyChat { operation: "branch" });
    };
    if let Some(swipe) = swipe_id
        && swipe >= target.extra.swipes.as_ref().map_or(0, Vec::len)
    {
        return Err(PersistError::NotAReply { operation: "branched at swipe" });
    }
    let mut branch = Chat {
        user_name: chat.user_name.clone(),
        character_name: chat.character_name.clone(),
        create_date: chat.create_date.clone(),
        chat_metadata: chat.chat_metadata.clone(),
        file_name: Some(name.to_string()),
        messages: chat.messages[..=upto].to_vec(),
    };
    // The legacy dropped `lastInContextMessageId`; the field is a plain number here.
    branch.chat_metadata.last_in_context_message_id = 0;
    branch.chat_metadata.additional.insert("main_chat".to_string(), Value::String(main_chat.to_string()));
    if let Some(swipe) = swipe_id
        && let Some(message) = branch.messages.last_mut()
        && let Some(text) = message.extra.swipes.as_ref().and_then(|swipes| swipes.get(swipe))
    {
        let info = message.extra.swipe_info.as_ref().and_then(|info| info.get(swipe)).cloned().unwrap_or(Value::Null);
        message.extra.swipe_id = Some(swipe as u32);
        message.mes = text.clone();
        if let Some(send_date) = info.get("send_date").and_then(Value::as_str) {
            message.send_date = send_date.to_string();
        }
        if let Some(extra) = info.get("extra") {
            message.extra = serde_json::from_value(extra.clone()).unwrap_or(message.extra.clone());
            message.extra.swipe_id = Some(swipe as u32);
            message.extra.swipes = target.extra.swipes.clone();
            message.extra.swipe_info = target.extra.swipe_info.clone();
        }
    }
    Ok(branch)
}

/// ` - Branch #N` after the last existing one; the stem of `main` without
/// an earlier branch suffix (or the legacy prefix). `None` after a thousand
/// tries, as the legacy.
pub fn branch_name(main: &str, existing: &BTreeSet<String>) -> Option<String> {
    let stripped = main.rfind(" - Branch #").map_or(main, |at| &main[..at]);
    let stem = match stripped.strip_prefix("Branch #").and_then(|rest| rest.split_once(" - ")) {
        Some((number, name)) if !number.is_empty() && number.chars().all(|digit| digit.is_ascii_digit()) => name,
        _ => stripped,
    };
    (1..=1000).map(|i| format!("{stem} - Branch #{i}")).find(|name| !existing.contains(name))
}

#[cfg(test)]
mod tests {
    use chrono::DateTime;

    use super::*;

    fn at(time: &str) -> DateTime<chrono::Utc> {
        DateTime::parse_from_rfc3339(time).unwrap().into()
    }

    fn result(text: &str, reasoning: &str) -> GenerationResult {
        GenerationResult {
            text: text.to_string(),
            reasoning: reasoning.to_string(),
            tool_calls: Vec::new(),
            usage: None,
            finish_reason: Some("stop".into()),
            started: at("2026-01-01T00:00:00.000Z"),
            finished: at("2026-01-01T00:00:05.000Z"),
            api: "custom".to_string(),
            model: "gpt".to_string(),
            tool_runs: Vec::new(),
        }
    }

    fn settings(cleanup: &ReplyCleanup) -> PersistSettings<'_> {
        PersistSettings { continue_postfix: " ".to_string(), cleanup, token_count: Some(12) }
    }

    fn plain() -> ReplyCleanup {
        ReplyCleanup::default()
    }

    fn chat_with(messages: Vec<ChatMessage>) -> Chat {
        Chat {
            user_name: "Bob".to_string(),
            character_name: "Alice".to_string(),
            create_date: "d".to_string(),
            chat_metadata: Default::default(),
            messages,
            file_name: Some("Story".to_string()),
        }
    }

    fn sample() -> Chat {
        chat_with(vec![ChatMessage::user("Bob", "Hello"), ChatMessage::character("Alice", "Hi there.")])
    }

    #[test]
    fn a_normal_reply_is_appended_with_its_swipe_bookkeeping() {
        let mut chat = sample();
        let persisted = apply(&mut chat, Operation::Normal, &result("New reply.", "thought"), &settings(&plain())).unwrap();
        assert_eq!(persisted, Persisted { message_index: Some(2), swipe_id: Some(0) });
        assert_eq!(chat.messages.len(), 3);
        let reply = &chat.messages[2];
        assert!(!reply.is_user && reply.name == "Alice");
        assert_eq!(reply.mes, "New reply.");
        assert_eq!(reply.extra.api.as_deref(), Some("custom"));
        assert_eq!(reply.extra.model.as_deref(), Some("gpt"));
        assert_eq!(reply.extra.reasoning.as_deref(), Some("thought"));
        assert_eq!(reply.extra.token_count, Some(12));
        assert_eq!(reply.extra.swipe_id, Some(0));
        assert_eq!(reply.extra.swipes, Some(vec!["New reply.".to_string()]));
        assert_eq!(reply.additional["gen_started"], "2026-01-01T00:00:00.000Z");
        assert_eq!(reply.additional["gen_finished"], "2026-01-01T00:00:05.000Z");
        let info = reply.extra.swipe_info.as_ref().unwrap();
        assert_eq!(info.len(), 1);
        assert_eq!(info[0]["send_date"], reply.send_date);
        assert_eq!(info[0]["gen_started"], "2026-01-01T00:00:00.000Z");
        assert_eq!(info[0]["extra"]["api"], "custom");
        assert!(chat.chat_metadata.tainted);
    }

    #[test]
    fn a_swipe_is_appended_and_selected() {
        let mut chat = sample();
        chat.messages[1].extra.swipe_id = Some(0);
        chat.messages[1].extra.swipes = Some(vec!["Hi there.".to_string(), "Old second.".to_string()]);
        chat.messages[1].extra.swipe_info = Some(vec![json!({ "send_date": "a" }), json!({ "send_date": "b" })]);
        let persisted = apply(&mut chat, Operation::Swipe, &result("Third take.", ""), &settings(&plain())).unwrap();
        assert_eq!(persisted, Persisted { message_index: Some(1), swipe_id: Some(2) });
        assert_eq!(chat.messages.len(), 2, "a swipe adds no message");
        let reply = &chat.messages[1];
        assert_eq!(reply.mes, "Third take.");
        assert_eq!(reply.extra.swipe_id, Some(2));
        assert_eq!(reply.extra.swipes, Some(vec!["Hi there.".to_string(), "Old second.".to_string(), "Third take.".to_string()]));
        let info = reply.extra.swipe_info.as_ref().unwrap();
        assert_eq!(info.len(), 3);
        assert_eq!(info[2]["send_date"], reply.send_date);
        assert_eq!(info[0]["send_date"], "a", "the older swipes keep their info");
    }

    #[test]
    fn a_swipe_on_a_message_without_swipes_makes_the_old_text_the_first_one() {
        let mut chat = sample();
        let persisted = apply(&mut chat, Operation::Swipe, &result("Again.", ""), &settings(&plain())).unwrap();
        assert_eq!(persisted, Persisted { message_index: Some(1), swipe_id: Some(1) });
        assert_eq!(chat.messages[1].extra.swipes, Some(vec!["Hi there.".to_string(), "Again.".to_string()]));
        assert_eq!(chat.messages[1].mes, "Again.");
    }

    #[test]
    fn a_swipe_needs_a_reply_to_swipe() {
        let mut chat = chat_with(vec![ChatMessage::user("Bob", "Hello")]);
        assert!(matches!(apply(&mut chat, Operation::Swipe, &result("x", ""), &settings(&plain())), Err(PersistError::NotAReply { .. })));
        let mut empty = chat_with(vec![]);
        assert!(matches!(apply(&mut empty, Operation::Swipe, &result("x", ""), &settings(&plain())), Err(PersistError::EmptyChat { .. })));
    }

    #[test]
    fn a_continuation_appends_after_the_postfix_and_updates_the_swipe() {
        let mut chat = sample();
        chat.messages[1].extra.swipes = Some(vec!["Hi there.".to_string()]);
        chat.messages[1].extra.swipe_id = Some(0);
        chat.messages[1].extra.additional.insert("keep".to_string(), json!(1));
        let persisted = apply(&mut chat, Operation::Continue, &result("And more.", ""), &settings(&plain())).unwrap();
        assert_eq!(persisted, Persisted { message_index: Some(1), swipe_id: Some(0) });
        let reply = &chat.messages[1];
        assert_eq!(reply.mes, "Hi there. And more.");
        assert_eq!(reply.extra.swipes, Some(vec!["Hi there. And more.".to_string()]));
        assert_eq!(reply.extra.swipe_info.as_ref().unwrap()[0]["send_date"], reply.send_date);
        assert_eq!(reply.extra.reasoning.as_deref(), Some(""));
        assert_eq!(reply.additional["gen_finished"], "2026-01-01T00:00:05.000Z");
        assert_eq!(reply.extra.additional["keep"], 1, "the other extra fields stay");
    }

    #[test]
    fn a_continuation_of_a_user_message_becomes_a_new_reply() {
        let mut chat = chat_with(vec![ChatMessage::character("Alice", "Hi"), ChatMessage::user("Bob", "go on")]);
        let persisted = apply(&mut chat, Operation::Continue, &result("Sure.", ""), &settings(&plain())).unwrap();
        assert_eq!(persisted.message_index, Some(2));
        assert_eq!(chat.messages[2].mes, "Sure.");
    }

    #[test]
    fn regenerate_replaces_the_last_reply() {
        let mut chat = sample();
        let persisted = apply(&mut chat, Operation::Regenerate, &result("Better.", ""), &settings(&plain())).unwrap();
        assert_eq!(persisted, Persisted { message_index: Some(1), swipe_id: Some(0) });
        assert_eq!(chat.messages.len(), 2);
        assert_eq!(chat.messages[1].mes, "Better.");
    }

    #[test]
    fn regenerate_after_a_user_message_just_replies() {
        let mut chat = chat_with(vec![ChatMessage::user("Bob", "Hello")]);
        let persisted = apply(&mut chat, Operation::Regenerate, &result("Hi.", ""), &settings(&plain())).unwrap();
        assert_eq!(persisted.message_index, Some(1));
        assert_eq!(chat.messages.len(), 2);
    }

    #[test]
    fn impersonate_persists_nothing() {
        let mut chat = sample();
        let before = serde_json::to_value(&chat.messages).unwrap();
        let persisted = apply(&mut chat, Operation::Impersonate, &result("Bob says", ""), &settings(&plain())).unwrap();
        assert_eq!(persisted, Persisted::default());
        assert_eq!(serde_json::to_value(&chat.messages).unwrap(), before);
        assert!(!chat.chat_metadata.tainted);
    }

    #[test]
    fn the_cleanup_runs_on_the_stored_text_and_token_count_stays_when_not_counted() {
        let mut chat = sample();
        let cleanup = ReplyCleanup { trim_spaces: true, trim_sentences: true, ..Default::default() };
        apply(&mut chat, Operation::Normal, &result("  Cut here.  And this half", ""), &settings(&cleanup)).unwrap();
        assert_eq!(chat.messages[2].mes, "Cut here.");

        let mut chat = sample();
        chat.messages[1].extra.token_count = Some(7);
        let cleanup = plain();
        let mut without_count = settings(&cleanup);
        without_count.token_count = None;
        apply(&mut chat, Operation::Continue, &result("More.", ""), &without_count).unwrap();
        assert_eq!(chat.messages[1].extra.token_count, Some(7), "not counted: the old value stays");
    }

    #[test]
    fn tool_runs_are_stored_in_the_reply_extra_when_present() {
        use super::super::tools::ToolRunRecord;

        let mut with_runs = result("Rolled.", "");
        with_runs.tool_runs.push(ToolRunRecord {
            call_id: "call_1".to_string(),
            name: "roll_dice".to_string(),
            arguments: "{\"sides\":20}".to_string(),
            ok: true,
            content: "15".to_string(),
            data: json!({ "total": 15 }),
            card_kind: Some("dice".to_string()),
        });
        let mut chat = sample();
        apply(&mut chat, Operation::Normal, &with_runs, &settings(&plain())).unwrap();
        let runs = chat.messages[2].extra.additional.get("tool_runs").expect("tool_runs stored");
        assert_eq!(
            runs,
            &json!([{
                "call_id": "call_1",
                "name": "roll_dice",
                "arguments": "{\"sides\":20}",
                "ok": true,
                "content": "15",
                "data": { "total": 15 },
                "card_kind": "dice"
            }])
        );

        let mut without_runs = sample();
        apply(&mut without_runs, Operation::Normal, &result("Plain.", ""), &settings(&plain())).unwrap();
        assert!(!without_runs.messages[2].extra.additional.contains_key("tool_runs"), "no runs: no extra key");
    }

    #[test]
    fn branch_names_number_after_the_existing_ones() {
        let existing: BTreeSet<String> = ["Story - Branch #1", "Story - Branch #2"].iter().map(|s| s.to_string()).collect();
        assert_eq!(branch_name("Story", &existing).as_deref(), Some("Story - Branch #3"));
        assert_eq!(branch_name("Story - Branch #2", &existing).as_deref(), Some("Story - Branch #3"), "an old suffix is stripped first");
        assert_eq!(branch_name("Branch #1 - Story", &BTreeSet::new()).as_deref(), Some("Story - Branch #1"), "the legacy prefix too");
        assert_eq!(branch_name("Branches - Story", &BTreeSet::new()).as_deref(), Some("Branches - Story - Branch #1"));
        let all: BTreeSet<String> = (1..=1000).map(|i| format!("Story - Branch #{i}")).collect();
        assert_eq!(branch_name("Story", &all), None);
    }

    #[test]
    fn a_branch_copies_the_messages_up_to_the_target_with_the_swipe_selected() {
        let mut chat = sample();
        let mut third = ChatMessage::character("Alice", "Third");
        third.send_date = "first date".to_string();
        third.extra.swipe_id = Some(0);
        third.extra.swipes = Some(vec!["Third".to_string(), "Third (alt)".to_string()]);
        third.extra.swipe_info = Some(vec![json!({ "send_date": "a", "extra": { "token_count": 1 } }), json!({ "send_date": "b", "extra": { "token_count": 2 } })]);
        chat.messages.push(third);
        chat.chat_metadata.additional.insert("note".to_string(), json!("kept"));

        let branch = build_branch(&chat, 2, Some(1), "Story", "Story - Branch #1").unwrap();
        assert_eq!(branch.file_name.as_deref(), Some("Story - Branch #1"));
        assert_eq!(branch.messages.len(), 3);
        let target = &branch.messages[2];
        assert_eq!(target.mes, "Third (alt)");
        assert_eq!(target.extra.swipe_id, Some(1));
        assert_eq!(target.send_date, "b");
        assert_eq!(target.extra.token_count, Some(2), "the swipe's own extra");
        assert_eq!(target.extra.swipes.as_ref().unwrap().len(), 2, "the swipes themselves travel along");
        assert_eq!(branch.chat_metadata.additional["main_chat"], "Story");
        assert_eq!(branch.chat_metadata.additional["note"], "kept");
        assert_eq!(branch.chat_metadata.last_in_context_message_id, 0);

        let whole = build_branch(&chat, 2, None, "Story", "x").unwrap();
        assert_eq!(whole.messages[2].mes, "Third");
        assert_eq!(whole.messages[2].send_date, "first date");
        assert!(matches!(build_branch(&chat, 9, None, "Story", "x"), Err(PersistError::EmptyChat { .. })));
        assert!(matches!(build_branch(&chat, 0, Some(3), "Story", "x"), Err(PersistError::NotAReply { .. })));
    }
}
