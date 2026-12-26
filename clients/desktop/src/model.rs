//! Client state and the one background worker that talks to the server.
//!
//! The UI thread never blocks on the network: it posts [`Job`]s and applies
//! the [`Effect`]s that come back on the next frame.

use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};

use serde_json::Value;

use crate::api::{
    ApiError, Character, Chat, ChatSummary, Client, Connection, Message, MessageExtra, Started,
    StreamFrame,
};
use crate::virtual_list::RowList;

/// Chat operations of `POST /api/v1/generation/start`.
pub const OPERATIONS: [(&str, &str); 5] = [
    ("normal", "发送"),
    ("swipe", "重摇 Swipe"),
    ("regenerate", "重新生成"),
    ("continue", "继续"),
    ("impersonate", "代写 Impersonate"),
];

pub fn operation_label(operation: &str) -> &'static str {
    OPERATIONS
        .iter()
        .find(|(id, _)| *id == operation)
        .map_or("发送", |(_, label)| label)
}

#[derive(Debug)]
pub enum JobKind {
    Health,
    Characters,
    Chats(String),
    OpenChat {
        character: String,
        file: String,
    },
    NewChat(String),
    Start {
        character: String,
        chat: String,
        operation: String,
        text: Option<String>,
    },
    Abort(Option<String>),
    Slash {
        character: String,
        chat: String,
        command: String,
    },
    Settings,
    PatchSettings(Value),
    Presets,
}

#[derive(Debug)]
pub struct Job {
    pub connection: Connection,
    pub kind: JobKind,
}

#[derive(Debug)]
pub enum Effect {
    Health(Result<(), ApiError>),
    Characters(Result<Vec<Character>, ApiError>),
    Chats(Result<Vec<ChatSummary>, ApiError>),
    Chat {
        file: String,
        result: Result<Chat, ApiError>,
    },
    NewChat(Result<Chat, ApiError>),
    Started(Result<Started, ApiError>),
    Stream(StreamFrame),
    Abort(Result<bool, ApiError>),
    Slash(Result<Value, ApiError>),
    Settings(Result<Value, ApiError>),
    Patched(Result<Value, ApiError>),
    Presets(Result<Vec<String>, ApiError>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    Checking,
    Online,
    Offline(String),
}

/// The reply being streamed, drawn as the last bubble.
#[derive(Debug, Clone)]
pub struct Live {
    pub generation_id: String,
    /// The server's prompt estimate for this request.
    pub estimated_prompt_tokens: usize,
    pub text: String,
    pub reasoning: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modal {
    None,
    Connection,
    Settings,
}

#[derive(Debug)]
pub struct App {
    pub connection: Connection,
    pub link: Link,
    pub characters: Vec<Character>,
    pub chats: Vec<ChatSummary>,
    pub presets: Vec<String>,
    pub settings: Option<Value>,
    pub settings_patch: String,
    /// Index into `characters`.
    pub selected: Option<usize>,
    pub chat_file: Option<String>,
    pub chat: Option<Chat>,
    pub live: Option<Live>,
    pub composer: String,
    pub operation: &'static str,
    pub modal: Modal,
    /// The connection as edited in the modal; applied on save.
    pub draft: Connection,
    pub filter: String,
    pub notice: Option<(String, bool)>,
    pub rows: RowList,
    rows_file: String,
    /// The user message shown before the server confirms it was appended.
    optimistic: Option<usize>,
    tx: Sender<Job>,
    effect_tx: Sender<Effect>,
    rx: Receiver<Effect>,
    pending: usize,
}

impl App {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let (effects, effect_rx) = mpsc::channel::<Effect>();
        let worker_tx = effects.clone();
        std::thread::Builder::new()
            .name("rusttavern-api".to_string())
            .spawn(move || worker(rx, worker_tx))
            .expect("spawn the api worker");
        let mut app = Self {
            connection: Connection::local(),
            link: Link::Offline("未连接".to_string()),
            characters: Vec::new(),
            chats: Vec::new(),
            presets: Vec::new(),
            settings: None,
            settings_patch: "{\n  \"oai_settings\": {}\n}".to_string(),
            selected: None,
            chat_file: None,
            chat: None,
            live: None,
            composer: String::new(),
            operation: "normal",
            modal: Modal::None,
            draft: Connection::local(),
            filter: String::new(),
            notice: None,
            rows: RowList::default(),
            rows_file: String::new(),
            optimistic: None,
            tx,
            effect_tx: effects,
            rx: effect_rx,
            pending: 0,
        };
        match crate::config::load() {
            Ok(connection) => app.connection = connection,
            Err(message) => app.notify(message, true),
        }
        app.connect();
        app
    }

    pub fn notify(&mut self, message: impl Into<String>, error: bool) {
        self.notice = Some((message.into(), error));
    }

    pub fn character(&self) -> Option<&Character> {
        self.characters.get(self.selected?)
    }

    /// Applies the effects that arrived since the last frame; `true` while
    /// a reply is streaming or an answer is still outstanding.
    pub fn poll(&mut self) -> bool {
        while let Ok(effect) = self.rx.try_recv() {
            if !matches!(effect, Effect::Stream(_)) {
                self.pending = self.pending.saturating_sub(1);
            }
            self.apply(effect);
        }
        self.live.is_some() || self.pending > 0
    }

    pub fn post(&mut self, kind: JobKind) {
        self.pending += 1;
        let job = Job {
            connection: self.connection.clone(),
            kind,
        };
        if self.tx.send(job).is_err() {
            self.pending = self.pending.saturating_sub(1);
            self.notify("后台线程已退出，请重启客户端", true);
        }
    }

    /// Saves the connection and reaches for the server with it.
    pub fn connect(&mut self) {
        if let Err(message) = crate::config::save(&self.connection) {
            self.notify(message, true);
        }
        self.link = Link::Checking;
        self.post(JobKind::Health);
    }

    /// Reconnects with the edited fields of the connection modal.
    pub fn apply_connection(&mut self, connection: Connection) {
        self.connection = connection;
        self.modal = Modal::None;
        self.chat = None;
        self.chats.clear();
        self.characters.clear();
        self.selected = None;
        self.chat_file = None;
        self.live = None;
        self.connect();
    }

    pub fn open_modal(&mut self, modal: Modal) {
        if modal == Modal::Connection {
            self.draft = self.connection.clone();
        }
        self.modal = modal;
    }

    /// `show_thoughts` lives at the top level of the settings document in
    /// old files and under `oai_settings` in new ones; patch where it is.
    pub fn show_thoughts(&self) -> Option<bool> {
        let document = self.settings.as_ref()?.get("sillytavern")?;
        [&document["oai_settings"], document]
            .into_iter()
            .find_map(|value| value.get("show_thoughts"))
            .and_then(Value::as_bool)
    }

    pub fn set_show_thoughts(&mut self, value: bool) {
        let Some(document) = self.settings.as_ref().map(|s| &s["sillytavern"]) else {
            return;
        };
        let patch = if document.get("show_thoughts").is_some() {
            serde_json::json!({ "show_thoughts": value })
        } else {
            serde_json::json!({ "oai_settings": { "show_thoughts": value } })
        };
        self.post(JobKind::PatchSettings(patch));
    }

    pub fn apply_patch(&mut self) {
        match serde_json::from_str::<Value>(&self.settings_patch) {
            Ok(patch) if patch.is_object() => self.post(JobKind::PatchSettings(patch)),
            Ok(_) => self.notify("PATCH 必须是一个 JSON 对象", true),
            Err(error) => self.notify(format!("PATCH 不是合法 JSON：{error}"), true),
        }
    }

    pub fn select_character(&mut self, index: usize) {
        if self.selected == Some(index) || index >= self.characters.len() {
            return;
        }
        self.selected = Some(index);
        self.chat = None;
        self.chat_file = None;
        self.live = None;
        self.optimistic = None;
        let name = self.characters[index].name.clone();
        self.post(JobKind::Chats(name));
    }

    pub fn open_chat(&mut self, file: &str) {
        let Some(character) = self.character().map(|character| character.name.clone()) else {
            return;
        };
        self.chat_file = Some(file.to_string());
        self.chat = None;
        self.live = None;
        self.optimistic = None;
        self.post(JobKind::OpenChat {
            character,
            file: file.to_string(),
        });
    }

    pub fn new_chat(&mut self) {
        let Some(character) = self.character() else {
            return;
        };
        self.post(JobKind::NewChat(character.name.clone()));
    }

    /// The composer's text: a `/command` goes to the slash executor, anything
    /// else starts a generation.
    pub fn submit(&mut self) {
        let text = std::mem::take(&mut self.composer);
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        let Some(character) = self.character() else {
            self.notify("先在左侧选择角色", true);
            return;
        };
        let Some(chat) = self.chat_file.clone() else {
            self.notify("这个角色还没有聊天", true);
            return;
        };
        if text.starts_with('/') && !text.starts_with("//") {
            self.post(JobKind::Slash {
                character: character.name.clone(),
                chat,
                command: text.to_string(),
            });
        } else {
            self.start(Some(text.to_string()));
        }
    }

    /// Starts a generation; `text` is the user message of a `normal` send.
    pub fn start(&mut self, text: Option<String>) {
        if self.live.is_some() {
            self.notify("生成进行中，先按停止", true);
            return;
        }
        let Some(character) = self.character().map(|character| character.name.clone()) else {
            return;
        };
        let Some(chat) = self.chat_file.clone() else {
            self.notify("这个角色还没有聊天", true);
            return;
        };
        if let (Some(text), Some(history)) = (text.clone(), self.chat.as_mut())
            && self.operation == "normal"
        {
            history.messages.push(Message {
                name: if history.user_name.is_empty() {
                    "User".to_string()
                } else {
                    history.user_name.clone()
                },
                is_user: true,
                mes: text.clone(),
                ..Default::default()
            });
            self.optimistic = Some(history.messages.len() - 1);
        }
        let text = text.filter(|_| self.operation == "normal");
        self.post(JobKind::Start {
            character,
            chat,
            operation: self.operation.to_string(),
            text,
        });
    }

    pub fn abort(&mut self) {
        let Some(id) = self.live.as_ref().map(|live| live.generation_id.clone()) else {
            return;
        };
        self.post(JobKind::Abort(Some(id)));
    }

    /// Reads a generation's stream on its own thread, so aborts and other
    /// requests keep flowing while it runs.
    fn follow(&mut self, started: Started) {
        let Started {
            generation_id,
            estimated_prompt_tokens,
        } = started;
        let connection = self.connection.clone();
        let tx = self.effect_tx.clone();
        self.live = Some(Live {
            generation_id: generation_id.clone(),
            estimated_prompt_tokens,
            text: String::new(),
            reasoning: String::new(),
        });
        std::thread::Builder::new()
            .name("rusttavern-stream".to_string())
            .spawn(move || {
                let result = Client::new(&connection).stream(
                    &generation_id,
                    &AtomicBool::new(false),
                    |frame| {
                        let _ = tx.send(Effect::Stream(frame));
                    },
                );
                if let Err(error) = result {
                    let _ = tx.send(Effect::Stream(StreamFrame::Error {
                        code: "stream".to_string(),
                        message: error.to_string(),
                    }));
                }
            })
            .expect("spawn a stream reader");
    }

    pub fn choose_preset(&mut self, preset: &str) {
        let patch = serde_json::json!({ "oai_settings": { "preset_settings_openai": preset } });
        self.post(JobKind::PatchSettings(patch));
    }

    /// `sillytavern.oai_settings.custom_model`: the chat-completion model in use.
    pub fn model(&self) -> Option<&str> {
        self.oai("custom_model")
    }

    pub fn preset(&self) -> Option<&str> {
        self.oai("preset_settings_openai")
    }

    fn oai(&self, key: &str) -> Option<&str> {
        let settings = self.settings.as_ref()?;
        let oai = settings.get("sillytavern")?.get("oai_settings")?;
        oai.get(key)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
    }

    fn apply(&mut self, effect: Effect) {
        match effect {
            Effect::Health(Ok(())) => {
                self.link = Link::Online;
                self.post(JobKind::Characters);
                self.post(JobKind::Presets);
                self.post(JobKind::Settings);
            }
            Effect::Health(Err(error)) => self.link = Link::Offline(error.to_string()),
            Effect::Characters(Ok(characters)) => {
                self.characters = characters;
                if self.selected.is_none() && !self.characters.is_empty() {
                    let index = self.characters.len() - 1;
                    self.selected = Some(index);
                    let name = self.characters[index].name.clone();
                    self.post(JobKind::Chats(name));
                }
            }
            Effect::Characters(Err(error)) => self.notify(error.to_string(), true),
            Effect::Chats(Ok(chats)) => {
                self.chats = chats;
                let known = self
                    .chat_file
                    .as_deref()
                    .is_some_and(|file| self.chats.iter().any(|chat| chat.file_name == file));
                // The most recent chat opens first, as in every chat app.
                if !known && let Some(next) = self.chats.iter().max_by_key(|chat| chat.date) {
                    self.open_chat(&next.file_name.clone());
                }
            }
            Effect::Chats(Err(error)) => self.notify(error.to_string(), true),
            Effect::Chat { file, result } => match result {
                Ok(chat) => {
                    if self.chat_file.as_deref() == Some(file.as_str()) {
                        if self.rows_file != file {
                            self.rows = RowList::default();
                            self.rows_file = file;
                        }
                        self.chat = Some(chat);
                        self.optimistic = None;
                    }
                }
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::NewChat(Ok(chat)) => {
                let file = chat.file_name.clone();
                if let Some(character) = self.character() {
                    let name = character.name.clone();
                    self.post(JobKind::Chats(name));
                }
                if !file.is_empty() {
                    self.open_chat(&file);
                }
            }
            Effect::NewChat(Err(error)) => self.notify(error.to_string(), true),
            Effect::Started(Ok(started)) => self.follow(started),
            Effect::Started(Err(error)) => {
                self.withdraw_optimistic();
                self.notify(error.to_string(), true);
            }
            Effect::Abort(result) => match result {
                Ok(true) => {}
                Ok(false) => self.notify("没有正在进行的生成", false),
                Err(error) => self.notify(error.to_string(), true),
            },
            Effect::Stream(StreamFrame::Started) => {}
            Effect::Stream(StreamFrame::Delta { text, reasoning }) => {
                if let Some(live) = &mut self.live {
                    live.text.push_str(&text);
                    live.reasoning.push_str(&reasoning);
                }
            }
            Effect::Stream(StreamFrame::Done {
                text,
                message_index,
            }) => {
                let Some(live) = self.live.take() else {
                    return;
                };
                self.optimistic = None;
                match message_index {
                    // Impersonate persists nothing: the draft goes to the composer.
                    None => self.composer = text,
                    Some(index) => {
                        let reasoning = (!live.reasoning.is_empty()).then_some(live.reasoning);
                        if let Some(history) = &mut self.chat {
                            land(history, index, text, reasoning);
                        }
                    }
                }
                // The stored message carries model, tokens and swipes: sync.
                self.refresh_chat();
            }
            Effect::Stream(StreamFrame::Error { .. }) => {
                // Sent by the stream thread when the socket itself failed.
                self.live = None;
                self.withdraw_optimistic();
            }
            Effect::Slash(Ok(response)) => self.slash_done(response),
            Effect::Slash(Err(error)) => self.notify(error.to_string(), true),
            Effect::Settings(Ok(settings)) | Effect::Patched(Ok(settings)) => {
                self.settings = Some(settings);
            }
            Effect::Settings(Err(error)) | Effect::Patched(Err(error)) => {
                self.notify(error.to_string(), true)
            }
            Effect::Presets(Ok(presets)) => self.presets = presets,
            Effect::Presets(Err(error)) => self.notify(error.to_string(), true),
        }
    }

    /// `POST /api/v1/slash/execute`'s outcome: the chat when it changed, the
    /// generation `/trigger` and friends started, and what went wrong.
    fn slash_done(&mut self, response: Value) {
        let result = &response["result"];
        if let Some(chat) = response.get("chat")
            && let Ok(chat) = serde_json::from_value::<Chat>(chat.clone())
            && self.chat_file.as_deref() == Some(chat.file_name.as_str())
        {
            self.chat = Some(chat);
        }
        if result["is_error"].as_bool() == Some(true) {
            let message = result["error_message"].as_str().unwrap_or_default();
            self.notify(format!("命令失败：{message}"), true);
            return;
        }
        for warning in result["warnings"].as_array().into_iter().flatten() {
            if let Some(warning) = warning.as_str() {
                self.notify(warning.to_string(), true);
            }
        }
        // `Effect` is externally tagged: `{"Generation": {"id": ..}}`.
        if let Some(id) = started_generation(result) {
            // A slash command gives the id only; there is no token estimate.
            self.follow(Started {
                generation_id: id.to_string(),
                estimated_prompt_tokens: 0,
            });
        }
    }

    fn withdraw_optimistic(&mut self) {
        if let (Some(index), Some(history)) = (self.optimistic, self.chat.as_mut())
            && index < history.messages.len()
        {
            history.messages.truncate(index);
        }
        self.optimistic = None;
    }

    fn refresh_chat(&mut self) {
        if let (Some(character), Some(file)) = (self.character(), self.chat_file.clone()) {
            self.post(JobKind::OpenChat {
                character: character.name.clone(),
                file,
            });
        }
    }
}

/// The id of the generation a slash command started, if it started one.
fn started_generation(result: &Value) -> Option<&str> {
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
fn land(history: &mut Chat, index: usize, text: String, reasoning: Option<String>) {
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
fn worker(rx: Receiver<Job>, tx: Sender<Effect>) {
    for Job { connection, kind } in rx {
        let client = Client::new(&connection);
        let effect = match kind {
            JobKind::Health => Effect::Health(client.health()),
            JobKind::Characters => Effect::Characters(client.characters()),
            JobKind::Chats(name) => Effect::Chats(client.chats(&name)),
            JobKind::OpenChat { character, file } => Effect::Chat {
                file: file.clone(),
                result: client.chat(&character, &file),
            },
            JobKind::NewChat(name) => Effect::NewChat(client.create_chat(&name)),
            JobKind::Start {
                character,
                chat,
                operation,
                text,
            } => Effect::Started(client.start(&character, &chat, &operation, text.as_deref())),
            JobKind::Abort(id) => Effect::Abort(client.abort(id.as_deref())),
            JobKind::Slash {
                character,
                chat,
                command,
            } => Effect::Slash(client.slash(&character, &chat, &command)),
            JobKind::Settings => Effect::Settings(client.settings()),
            JobKind::PatchSettings(patch) => Effect::Patched(client.patch_settings(patch)),
            JobKind::Presets => Effect::Presets(client.presets()),
        };
        if tx.send(effect).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `/trigger` answers with the generation it started.
    #[test]
    fn a_slash_result_names_its_generation_once() {
        let response = json!({
            "result": {
                "pipe": "",
                "is_error": false,
                "warnings": [],
                "effects": [ { "Hide": { "message": 2, "hidden": true } },
                             { "Generation": { "id": "g-7", "generation_type": "normal", "text": "" } } ]
            }
        });
        assert_eq!(started_generation(&response["result"]), Some("g-7"));
        assert_eq!(
            started_generation(&json!({"effects": [{"Hide": {"message": 2}}]})),
            None
        );
        assert_eq!(started_generation(&json!({})), None);
    }

    #[test]
    fn operation_labels_round_trip() {
        assert_eq!(operation_label("swipe"), "重摇 Swipe");
        assert_eq!(operation_label("nope"), "发送");
    }

    #[test]
    fn a_streamed_reply_lands_at_its_index() {
        let mut history = Chat {
            file_name: "c.jsonl".to_string(),
            character_name: "Alice".to_string(),
            user_name: "Bob".to_string(),
            messages: vec![Message::default(), Message::default()],
        };
        land(&mut history, 1, "重摇后".to_string(), None);
        assert_eq!(history.messages.len(), 2);
        assert_eq!(history.messages[1].mes, "重摇后");
        land(
            &mut history,
            2,
            "新回复".to_string(),
            Some("想了想".to_string()),
        );
        assert_eq!(history.messages.len(), 3);
        assert_eq!(history.messages[2].name, "Alice");
        assert_eq!(
            history.messages[2]
                .extra
                .as_ref()
                .and_then(|extra| extra.reasoning.as_deref()),
            Some("想了想")
        );
    }
}
