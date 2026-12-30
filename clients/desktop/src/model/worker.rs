//! Background API worker and the pure helpers it and the sync layer share.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::api::{
    CheckpointRequest, Chat, Client, Message, MessageExtra, ResourceChanged, WidgetCardAction,
};

use super::types::{Effect, EffectSender, Job, JobKind};

/// Synthetic change sent after the event stream reconnects: events missed
/// while disconnected are recovered by refreshing every visible slice.
pub(super) fn resync_event() -> ResourceChanged {
    ResourceChanged {
        resource: "resync".to_string(),
        action: "reconnected".to_string(),
        target: None,
        origin_client_id: None,
        generation_id: None,
        timestamp: String::new(),
        revision: None,
    }
}

/// Branch chat file next to `file`: `<stem>-branch-<unix_secs>.jsonl`.
pub(super) fn branch_file_name(file: &str) -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let stem = file.strip_suffix(".jsonl").unwrap_or(file);
    format!("{stem}-branch-{secs}.jsonl")
}

/// Request body of `POST /api/v1/interactive/events` for a card action:
/// the action's payload plus the character/chat locator.
pub(super) fn card_event_body(action: &WidgetCardAction, character: &str, chat: &str) -> Value {
    match &action.payload {
        Value::Object(map) => {
            let mut body = map.clone();
            body.insert("character".to_string(), Value::String(character.to_string()));
            body.insert("chat".to_string(), Value::String(chat.to_string()));
            if !body.contains_key("event") {
                body.insert("event".to_string(), Value::String(action.id.clone()));
            }
            if !body.contains_key("summary") {
                body.insert(
                    "summary".to_string(),
                    Value::String(action.summary.clone()),
                );
            }
            if !body.contains_key("source") {
                body.insert(
                    "source".to_string(),
                    Value::String("native_cards".to_string()),
                );
            }
            Value::Object(body)
        }
        _ => serde_json::json!({
            "character": character,
            "chat": chat,
            "source": "native_cards",
            "event": action.id,
            "summary": action.summary,
        }),
    }
}

/// Exponential reconnect backoff: 1s, 2s, 4s, 8s, 16s, then 30s.
pub(super) fn backoff_delay(attempt: u32) -> Duration {
    Duration::from_secs((1u64 << attempt.min(5)).min(30))
}

/// Sleeps for `delay`, waking early when the listener is cancelled.
pub(super) fn sleep_interruptibly(cancel: &AtomicBool, delay: Duration) {
    let deadline = Instant::now() + delay;
    while !cancel.load(Ordering::Relaxed) {
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        std::thread::sleep((deadline - now).min(Duration::from_millis(100)));
    }
}

/// Character named by a backend chat target (`"{character}/{file_name}"`);
/// a bare target keeps the selected character.
pub(super) fn chat_target_character<'a>(
    target: &'a str,
    fallback: Option<&'a str>,
) -> Option<&'a str> {
    target
        .split_once('/')
        .map_or(fallback, |(character, _)| Some(character))
}

/// Whether a backend chat target names the open conversation. A bare target
/// matches either side for legacy payloads without a character prefix.
pub(super) fn chat_target_touches_open(
    target: Option<&str>,
    character: Option<&str>,
    file: Option<&str>,
) -> bool {
    let Some(target) = target else {
        return true;
    };
    match target.split_once('/') {
        Some((target_character, target_file)) => {
            (Some(target_character), Some(target_file)) == (character, file)
        }
        None => Some(target) == character || Some(target) == file,
    }
}

/// The id of the generation a slash command started, if it started one.
pub(super) fn started_generation(result: &Value) -> Option<&str> {
    result["effects"]
        .as_array()?
        .iter()
        .filter_map(|effect| effect.get("Generation"))
        .find_map(|generation| generation.get("id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

/// Puts a finished reply where the server stored it: `index` inside the
/// history replaces that message (swipe, regenerate, continue), one past
/// the end appends the new reply.
pub(super) fn land(history: &mut Chat, index: usize, text: String, reasoning: Option<String>) {
    if index < history.messages.len() {
        history.messages[index].mes = text;
        history.messages[index].extra = None;
    } else {
        history.messages.push(Message {
            name: history.character_name.clone(),
            mes: text,
            extra: Some(MessageExtra {
                reasoning,
                ..Default::default()
            }),
            ..Default::default()
        });
    }
}

/// Runs every job to completion, one at a time, in the order posted. The
/// server is local; requests take milliseconds, and a slow one only delays
/// the ones behind it, never the UI.
pub(super) fn worker(rx: Receiver<Job>, tx: EffectSender) {
    for Job { connection, kind } in rx {
        let client = Client::new(&connection);
        let effect = match kind {
            JobKind::Health => Effect::Health(client.health()),
            JobKind::WaitServer => {
                Effect::Health(client.wait_health(std::time::Duration::from_secs(30)))
            }
            JobKind::Characters => Effect::Characters(client.characters()),
            JobKind::Chats(name) => Effect::Chats {
                result: client.chats(&name),
                character: name,
            },
            JobKind::OpenChat {
                character,
                file,
                tail,
            } => Effect::Chat {
                file: file.clone(),
                result: client.chat_page(&character, &file, Some(tail), None),
            },
            JobKind::LoadEarlier {
                character,
                file,
                before,
            } => Effect::Earlier {
                file: file.clone(),
                result: client.chat_page(&character, &file, Some(80), Some(before)),
            },
            JobKind::EditMessage {
                character,
                file,
                index,
                text,
                base_hash,
            } => {
                let mut local_messages = Vec::new();
                let result = match client.chat(&character, &file) {
                    Ok(mut full) => {
                        if index < full.messages.len() {
                            full.messages[index].mes = text;
                        }
                        local_messages = full.messages.clone();
                        client.save_chat(
                            &character,
                            &file,
                            &full.messages,
                            Some(&base_hash),
                            Some(&full.user_name),
                            Some(&full.chat_metadata),
                        )
                    }
                    Err(error) => Err(error),
                };
                Effect::MessageSaved {
                    file,
                    result,
                    local_messages,
                }
            }
            JobKind::DeleteMessage {
                character,
                file,
                index,
                base_hash,
            } => {
                let mut local_messages = Vec::new();
                let result = match client.chat(&character, &file) {
                    Ok(mut full) => {
                        if index < full.messages.len() {
                            full.messages.remove(index);
                        }
                        local_messages = full.messages.clone();
                        client.save_chat(
                            &character,
                            &file,
                            &full.messages,
                            Some(&base_hash),
                            Some(&full.user_name),
                            Some(&full.chat_metadata),
                        )
                    }
                    Err(error) => Err(error),
                };
                Effect::MessageSaved {
                    file,
                    result,
                    local_messages,
                }
            }
            JobKind::SaveChat {
                character,
                file,
                messages,
                base_hash,
                user_name,
                chat_metadata,
            } => {
                let result = client.save_chat(
                    &character,
                    &file,
                    &messages,
                    base_hash.as_deref(),
                    user_name.as_deref(),
                    chat_metadata.as_ref(),
                );
                Effect::Saved {
                    file,
                    result,
                    local_messages: messages,
                }
            }
            JobKind::Checkpoint {
                character,
                chat_file,
                keep_until_index,
                save_branch,
                branch_label,
                follow_up,
            } => Effect::Checkpoint {
                file: chat_file.clone(),
                result: client.checkpoint(&CheckpointRequest {
                    character,
                    chat_file,
                    keep_until_index,
                    save_branch,
                    branch_label,
                }),
                follow_up,
            },
            JobKind::Cards { character, chat } => Effect::Cards {
                file: chat.clone(),
                result: client.cards(&character, &chat),
            },
            JobKind::WidgetEvent { body } => {
                Effect::WidgetEvent(client.post_interactive_event(&body))
            }
            JobKind::PromptAssemble {
                character,
                chat,
                preset,
                generation_type,
            } => {
                let body = serde_json::json!({
                    "character": character,
                    "chat": chat,
                    "preset": preset,
                    "generation_type": generation_type,
                });
                Effect::Prompt(client.assemble_prompt(&body))
            }
            JobKind::NewChat(name) => Effect::NewChat(client.create_chat(&name)),
            JobKind::Start {
                character,
                chat,
                operation,
                text,
                tools,
            } => Effect::Started(client.start(
                &character,
                &chat,
                &operation,
                text.as_deref(),
                Some(tools),
            )),
            JobKind::Connections => Effect::Connections(client.connections()),
            JobKind::QuickSwitch(switch) => Effect::Switched(client.quick_switch(&switch)),
            JobKind::EnsureAssistant => Effect::Assistant(client.ensure_assistant(true)),
            JobKind::RollDice(roll) => Effect::Dice(client.roll_dice(&roll)),
            JobKind::State { character, chat } => Effect::State {
                file: chat.clone(),
                result: client.interactive_state(&character, &chat),
            },
            JobKind::PatchState {
                character,
                chat,
                patch,
                reaction_mode,
            } => Effect::StateWritten(client.patch_interactive_state(
                &character,
                &chat,
                patch.as_ref(),
                reaction_mode,
            )),
            JobKind::Rollback {
                character,
                chat,
                target_version,
            } => Effect::StateWritten(client.rollback_interactive_state(
                &character,
                &chat,
                target_version,
            )),
            JobKind::Consume { character, chat } => Effect::Consumed(
                client
                    .consume_widget_events(&character, &chat, None)
                    .map(|_| ()),
            ),
            JobKind::Abort(id) => Effect::Abort(client.abort(id.as_deref())),
            JobKind::Slash {
                character,
                chat,
                command,
            } => Effect::Slash(client.slash(&character, &chat, &command)),
            JobKind::Settings => Effect::Settings(client.settings()),
            JobKind::PatchSettings(patch) => Effect::Patched(client.patch_settings(patch)),
            JobKind::Presets => Effect::Presets(client.presets()),
            JobKind::Backups { character, chat } => {
                Effect::Backups(client.backups(character.as_deref(), chat.as_deref()))
            }
            JobKind::CreateBackup { character, chat } => {
                Effect::BackupCreated(client.create_backup(&character, &chat))
            }
            JobKind::RestoreBackup {
                file_name,
                character,
                chat,
            } => Effect::BackupRestored(client.restore_backup(&file_name, &character, &chat)),
            JobKind::ImportCherry { data, dry_run } => {
                Effect::CherryImported(client.import_cherry_studio(&data, dry_run))
            }
        };
        if !tx.send(effect) {
            return;
        }
    }
}
