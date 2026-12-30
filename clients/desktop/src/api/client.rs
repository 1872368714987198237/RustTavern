//! HTTP/SSE client for the `/api/v1` endpoints.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::Value;

use crate::sse::SseParser;

use super::connection::{enc, prepared, ApiError, Connection};
use super::interactive_types::{
    Consumed, DiceRoll, InteractiveState, PromptAssemble, ReactionMode, Rolled, WidgetCardsResponse,
};
use super::sse::{on_frame, on_global_event, GlobalEvent, StreamFrame};
use super::types::{
    save_chat_body, Assistant, BackupCreated, BackupRestored, BackupsList, Character, Chat,
    ChatSummary, CheckpointRequest, CheckpointResponse, CherryImportSummary, Connections, Message,
    QuickSwitch, SavedChat, Started,
};

pub struct Client {
    call: ureq::Agent,
    stream: ureq::Agent,
    base: String,
    authorization: Option<String>,
}

impl Client {
    pub fn new(connection: &Connection) -> Self {
        let call: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            // Keep the error body: the server's `{"error": {code, message}}`.
            .http_status_as_error(false)
            .build()
            .into();
        // A stream idles between tokens; only the per-read timeout applies.
        let stream: ureq::Agent = ureq::Agent::config_builder()
            .timeout_per_read(Some(Duration::from_secs(300)))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            call,
            stream,
            base: connection.base(),
            authorization: connection.authorization(),
        }
    }

    /// One request with the CSRF header and the credentials. An error status
    /// is answered as `Err` with the server's error contract.
    fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<ureq::http::Response<ureq::Body>, ApiError> {
        let url = format!("{}{}", self.base, path);
        let write = method != "GET";
        let response = match (method, body) {
            ("POST", Some(body)) => {
                prepared(self.call.post(&url), &self.authorization, write).send_json(body)
            }
            ("PATCH", Some(body)) => {
                prepared(self.call.patch(&url), &self.authorization, write).send_json(body)
            }
            ("PUT", Some(body)) => {
                prepared(self.call.put(&url), &self.authorization, write).send_json(body)
            }
            ("POST", None) => prepared(self.call.post(&url), &self.authorization, write)
                .send_empty(),
            _ => prepared(self.call.get(&url), &self.authorization, false).call(),
        }
        .map_err(ApiError::from)?;
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(response);
        }
        let text = response.into_body().read_to_string().unwrap_or_default();
        Err(ApiError::from_body(status, &text))
    }

    fn json<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<T, ApiError> {
        self.send(method, path, body)?
            .into_body()
            .read_json::<T>()
            .map_err(|error| ApiError::transport(format!("{path}: {error}")))
    }

    /// `GET /api/v1/health`: text `ok` once the backend is initialised.
    pub fn health(&self) -> Result<(), ApiError> {
        let body = self
            .send("GET", "/api/v1/health", None)?
            .into_body()
            .read_to_string()
            .map_err(|error| ApiError::transport(error.to_string()))?;
        if body.trim() == "ok" {
            Ok(())
        } else {
            Err(ApiError::transport("/api/v1/health: expected \"ok\""))
        }
    }

    /// `GET /api/v1/health` every 300 ms until it answers `ok`, for a server
    /// this client just started. `Err` is the last answer, or the timeout.
    pub fn wait_health(&self, limit: Duration) -> Result<(), ApiError> {
        let started = std::time::Instant::now();
        let mut last = ApiError::transport("/api/v1/health: no answer");
        while started.elapsed() < limit {
            match self.health() {
                Ok(()) => return Ok(()),
                Err(error) => last = error,
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        Err(last)
    }
    /// `GET /api/v1/characters`
    pub fn characters(&self) -> Result<Vec<Character>, ApiError> {
        self.json("GET", "/api/v1/characters", None)
    }

    /// `GET /api/v1/characters/{name}/chats`
    pub fn chats(&self, character: &str) -> Result<Vec<ChatSummary>, ApiError> {
        self.json(
            "GET",
            &format!("/api/v1/characters/{}/chats", enc(character)),
            None,
        )
    }

    /// `GET /api/v1/chats/{character}/{file}` (full chat).
    pub fn chat(&self, character: &str, file: &str) -> Result<Chat, ApiError> {
        self.chat_page(character, file, None, None)
    }

    /// `GET /api/v1/chats/{character}/{file}?tail=&before=` (windowed chat).
    pub fn chat_page(
        &self,
        character: &str,
        file: &str,
        tail: Option<usize>,
        before: Option<usize>,
    ) -> Result<Chat, ApiError> {
        let mut query = Vec::new();
        if let Some(tail) = tail {
            query.push(format!("tail={tail}"));
        }
        if let Some(before) = before {
            query.push(format!("before={before}"));
        }
        let suffix = if query.is_empty() {
            String::new()
        } else {
            format!("?{}", query.join("&"))
        };
        self.json(
            "GET",
            &format!("/api/v1/chats/{}/{}{suffix}", enc(character), enc(file)),
            None,
        )
    }

    /// `PUT /api/v1/chats/{character}/{file}` with an optional `base_hash`.
    pub fn save_chat(
        &self,
        character: &str,
        file: &str,
        messages: &[Message],
        base_hash: Option<&str>,
        user_name: Option<&str>,
        chat_metadata: Option<&Value>,
    ) -> Result<SavedChat, ApiError> {
        let body = save_chat_body(messages, base_hash, user_name, chat_metadata);
        self.json(
            "PUT",
            &format!("/api/v1/chats/{}/{}", enc(character), enc(file)),
            Some(&body),
        )
    }

    /// `POST /api/v1/chats/checkpoint`
    pub fn checkpoint(&self, request: &CheckpointRequest) -> Result<CheckpointResponse, ApiError> {
        let body = serde_json::to_value(request)
            .map_err(|error| ApiError::transport(error.to_string()))?;
        self.json("POST", "/api/v1/chats/checkpoint", Some(&body))
    }

    /// `GET /api/v1/interactive/cards?character=&chat=`
    pub fn cards(&self, character: &str, chat: &str) -> Result<WidgetCardsResponse, ApiError> {
        self.json(
            "GET",
            &format!(
                "/api/v1/interactive/cards?character={}&chat={}",
                enc(character),
                enc(chat)
            ),
            None,
        )
    }

    /// `POST /api/v1/interactive/events`
    pub fn post_interactive_event(&self, body: &Value) -> Result<Value, ApiError> {
        self.json("POST", "/api/v1/interactive/events", Some(body))
    }

    /// `POST /api/v1/prompt/assemble`
    pub fn assemble_prompt(&self, body: &Value) -> Result<PromptAssemble, ApiError> {
        self.json::<PromptAssemble>("POST", "/api/v1/prompt/assemble", Some(body))
            .map(PromptAssemble::normalized)
    }

    /// `POST /api/v1/chats/{character}`; the server seeds the greeting.
    pub fn create_chat(&self, character: &str) -> Result<Chat, ApiError> {
        #[derive(Deserialize)]
        struct Created {
            chat: Chat,
        }
        let created: Created =
            self.json("POST", &format!("/api/v1/chats/{}", enc(character)), None)?;
        Ok(created.chat)
    }

    /// `POST /api/v1/generation/start`; `text` is appended for `normal`.
    pub fn start(
        &self,
        character: &str,
        chat: &str,
        operation: &str,
        text: Option<&str>,
        enable_tools: Option<bool>,
    ) -> Result<Started, ApiError> {
        let body = serde_json::json!({
            "character": character,
            "chat": chat,
            "operation": operation,
            "text": text,
            "enable_tools": enable_tools,
        });
        self.json("POST", "/api/v1/generation/start", Some(&body))
    }

    /// `GET /api/v1/connections`
    pub fn connections(&self) -> Result<Connections, ApiError> {
        self.json("GET", "/api/v1/connections", None)
    }

    /// `POST /api/v1/connections/quick-switch`
    pub fn quick_switch(&self, switch: &QuickSwitch) -> Result<Connections, ApiError> {
        let body =
            serde_json::to_value(switch).map_err(|error| ApiError::transport(error.to_string()))?;
        self.json("POST", "/api/v1/connections/quick-switch", Some(&body))
    }

    /// `POST /api/v1/assistant/ensure`; with `create_chat` the answer's
    /// `chat` is the new topic.
    pub fn ensure_assistant(&self, create_chat: bool) -> Result<Assistant, ApiError> {
        let body = serde_json::json!({ "create_chat": create_chat });
        self.json("POST", "/api/v1/assistant/ensure", Some(&body))
    }

    /// `POST /api/v1/dice/roll`
    pub fn roll_dice(&self, roll: &DiceRoll) -> Result<Rolled, ApiError> {
        let body =
            serde_json::to_value(roll).map_err(|error| ApiError::transport(error.to_string()))?;
        self.json("POST", "/api/v1/dice/roll", Some(&body))
    }

    /// `GET /api/v1/interactive/state?character=&chat=`
    pub fn interactive_state(
        &self,
        character: &str,
        chat: &str,
    ) -> Result<InteractiveState, ApiError> {
        self.json(
            "GET",
            &format!(
                "/api/v1/interactive/state?character={}&chat={}",
                enc(character),
                enc(chat)
            ),
            None,
        )
    }

    /// `PATCH /api/v1/interactive/state`: a JSON merge patch on the state,
    /// the reaction mode, or both.
    pub fn patch_interactive_state(
        &self,
        character: &str,
        chat: &str,
        patch: Option<&Value>,
        reaction_mode: Option<ReactionMode>,
    ) -> Result<InteractiveState, ApiError> {
        let body = serde_json::json!({
            "character": character,
            "chat": chat,
            "patch": patch,
            "reaction_mode": reaction_mode,
            "source": "desktop",
        });
        self.json("PATCH", "/api/v1/interactive/state", Some(&body))
    }

    /// `POST /api/v1/interactive/state/rollback`
    pub fn rollback_interactive_state(
        &self,
        character: &str,
        chat: &str,
        target_version: u64,
    ) -> Result<InteractiveState, ApiError> {
        let body = serde_json::json!({
            "character": character,
            "chat": chat,
            "target_version": target_version,
        });
        self.json("POST", "/api/v1/interactive/state/rollback", Some(&body))
    }

    /// `POST /api/v1/interactive/events/consume`; `None` marks every
    /// pending event consumed.
    pub fn consume_widget_events(
        &self,
        character: &str,
        chat: &str,
        event_ids: Option<&[String]>,
    ) -> Result<Consumed, ApiError> {
        let body = serde_json::json!({
            "character": character,
            "chat": chat,
            "event_ids": event_ids,
        });
        self.json("POST", "/api/v1/interactive/events/consume", Some(&body))
    }

    /// `GET /api/v1/events?since_revision=<N>` (+ `Last-Event-ID`): the global
    /// SSE feed. Carries `resource_changed` when another device (or the
    /// server) edits characters, chats, settings, connections or presets.
    /// Runs until `cancel` is raised or the socket closes; callers reconnect
    /// while active. `connected` fires once after the HTTP stream is accepted,
    /// before any event is read.
    pub fn stream_events(
        &self,
        since_revision: Option<u64>,
        cancel: &std::sync::atomic::AtomicBool,
        mut deliver: impl FnMut(GlobalEvent),
        mut connected: impl FnMut(),
    ) -> Result<(), ApiError> {
        let url = match since_revision {
            Some(revision) => format!("{}/api/v1/events?since_revision={revision}", self.base),
            None => format!("{}/api/v1/events", self.base),
        };
        let request = prepared(self.stream.get(&url), &self.authorization, false);
        let request = match since_revision {
            Some(revision) => request.header("Last-Event-ID", &revision.to_string()),
            None => request,
        };
        let response = request.call().map_err(ApiError::from)?;
        if !(200..300).contains(&response.status().as_u16()) {
            let status = response.status().as_u16();
            let text = response.into_body().read_to_string().unwrap_or_default();
            return Err(ApiError::from_body(status, &text));
        }
        connected();
        let reader = BufReader::new(response.into_body().into_reader());
        let mut parser = SseParser::new();
        for line in reader.lines() {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Ok(());
            }
            let line = line.map_err(|error| ApiError::transport(error.to_string()))?;
            let Some(message) = parser.push_line(&line) else {
                continue;
            };
            if let Some(event) = on_global_event(&message) {
                deliver(event);
            }
        }
        if let Some(event) = parser.finish().and_then(|message| on_global_event(&message)) {
            deliver(event);
        }
        Ok(())
    }

    /// `GET /api/v1/backups?character=&chat=`
    pub fn backups(
        &self,
        character: Option<&str>,
        chat: Option<&str>,
    ) -> Result<BackupsList, ApiError> {
        let mut query = Vec::new();
        if let Some(character) = character.filter(|value| !value.is_empty()) {
            query.push(format!("character={}", enc(character)));
        }
        if let Some(chat) = chat.filter(|value| !value.is_empty()) {
            query.push(format!("chat={}", enc(chat)));
        }
        let path = if query.is_empty() {
            "/api/v1/backups".to_string()
        } else {
            format!("/api/v1/backups?{}", query.join("&"))
        };
        self.json("GET", &path, None)
    }

    /// `POST /api/v1/backups/create`
    pub fn create_backup(&self, character: &str, chat: &str) -> Result<BackupCreated, ApiError> {
        let body = serde_json::json!({ "character": character, "chat": chat });
        self.json("POST", "/api/v1/backups/create", Some(&body))
    }

    /// `POST /api/v1/backups/restore`: the server saves a safety backup of
    /// the live chat before restoring `file_name`.
    pub fn restore_backup(
        &self,
        file_name: &str,
        character: &str,
        chat: &str,
    ) -> Result<BackupRestored, ApiError> {
        let body = serde_json::json!({
            "file_name": file_name,
            "character": character,
            "chat": chat,
        });
        self.json("POST", "/api/v1/backups/restore", Some(&body))
    }

    /// `POST /api/v1/import/cherry-studio`: with `dry_run` it only reports
    /// what would be imported.
    pub fn import_cherry_studio(
        &self,
        data: &Value,
        dry_run: bool,
    ) -> Result<CherryImportSummary, ApiError> {
        let body = serde_json::json!({ "data": data, "dry_run": dry_run });
        self.json("POST", "/api/v1/import/cherry-studio", Some(&body))
    }

    /// `POST /api/v1/generation/abort`
    pub fn abort(&self, generation_id: Option<&str>) -> Result<bool, ApiError> {
        #[derive(Deserialize)]
        struct Aborted {
            aborted: bool,
        }
        let body = serde_json::json!({ "generation_id": generation_id });
        let aborted: Aborted = self.json("POST", "/api/v1/generation/abort", Some(&body))?;
        Ok(aborted.aborted)
    }

    /// `POST /api/v1/slash/execute` with a script typed in the composer.
    pub fn slash(&self, character: &str, chat: &str, command: &str) -> Result<Value, ApiError> {
        let body = serde_json::json!({
            "character": character,
            "chat": chat,
            "command": command,
            "source": "chat_input",
        });
        self.json("POST", "/api/v1/slash/execute", Some(&body))
    }

    /// `GET /api/v1/settings`
    pub fn settings(&self) -> Result<Value, ApiError> {
        self.json("GET", "/api/v1/settings", None)
    }

    /// `PATCH /api/v1/settings` with a JSON merge patch.
    pub fn patch_settings(&self, patch: Value) -> Result<Value, ApiError> {
        self.json(
            "PATCH",
            "/api/v1/settings",
            Some(&serde_json::json!({ "patch": patch })),
        )
    }

    /// `GET /api/v1/presets/chat_completion`
    pub fn presets(&self) -> Result<Vec<String>, ApiError> {
        self.json("GET", "/api/v1/presets/chat_completion", None)
    }

    /// `GET /api/v1/stream/{id}` until it ends, `cancel` is raised, or the
    /// socket closes. Frames arrive in order; replayed history first.
    pub fn stream(
        &self,
        generation_id: &str,
        cancel: &std::sync::atomic::AtomicBool,
        mut deliver: impl FnMut(StreamFrame),
    ) -> Result<(), ApiError> {
        let url = format!("{}/api/v1/stream/{}", self.base, enc(generation_id));
        let request = prepared(self.stream.get(&url), &self.authorization, false);
        let response = request.call().map_err(ApiError::from)?;
        if !(200..300).contains(&response.status().as_u16()) {
            let status = response.status().as_u16();
            let text = response.into_body().read_to_string().unwrap_or_default();
            return Err(ApiError::from_body(status, &text));
        }
        let reader = BufReader::new(response.into_body().into_reader());
        let mut parser = SseParser::new();
        for line in reader.lines() {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Ok(());
            }
            let line = line.map_err(|error| ApiError::transport(error.to_string()))?;
            let Some(message) = parser.push_line(&line) else {
                continue;
            };
            if let Some(frame) = on_frame(&message) {
                let terminal = frame.is_terminal();
                deliver(frame);
                if terminal {
                    return Ok(());
                }
            }
        }
        // A stream that ended without the closing blank line.
        if let Some(frame) = parser.finish().and_then(|message| on_frame(&message)) {
            deliver(frame);
        }
        Ok(())
    }
}

