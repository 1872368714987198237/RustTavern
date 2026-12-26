//! The `/api/v1` client: request shapes, the `x-tt-invoke` header, the
//! `{"error": {"code", "message"}}` contract, and the generation stream.

use std::io::{BufRead, BufReader};
use std::time::Duration;

use base64::Engine;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::sse::{SseMessage, SseParser};

/// Where the `rusttavern` server listens and how to authenticate.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Connection {
    /// `http://host:port`, without a trailing slash.
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

impl Connection {
    pub fn local() -> Self {
        Self {
            base_url: "http://127.0.0.1:8000".to_string(),
            ..Self::default()
        }
    }

    fn base(&self) -> String {
        self.base_url.trim().trim_end_matches('/').to_string()
    }

    fn authorization(&self) -> Option<String> {
        (!self.username.is_empty() || !self.password.is_empty()).then(|| {
            format!(
                "Basic {}",
                base64::engine::general_purpose::STANDARD
                    .encode(format!("{}:{}", self.username, self.password))
            )
        })
    }
}

/// A failure with the server's stable code when it sent one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: Option<u16>,
    pub code: String,
    pub message: String,
}

impl ApiError {
    fn transport(message: impl Into<String>) -> Self {
        Self {
            status: None,
            code: "transport".to_string(),
            message: message.into(),
        }
    }

    /// Reads the error body; anything that is not the contract is kept as text.
    fn from_body(status: u16, body: &str) -> Self {
        let parsed = serde_json::from_str::<Value>(body).ok();
        let error = parsed.as_ref().and_then(|value| value.get("error"));
        match error {
            Some(error) => Self {
                status: Some(status),
                code: error
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
                    .to_string(),
                message: error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or(body)
                    .to_string(),
            },
            None => Self {
                status: Some(status),
                code: "http".to_string(),
                message: format!("HTTP {status}: {}", body.trim()),
            },
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl From<ureq::Error> for ApiError {
    fn from(error: ureq::Error) -> Self {
        match error {
            // Error statuses come back as responses; see `send`.
            ureq::Error::StatusCode(status) => Self::from_body(status, ""),
            other => Self::transport(other.to_string()),
        }
    }
}

/// Path segment as the server expects it; `/` never appears inside a name.
pub fn enc(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Character {
    pub name: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub chat: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatSummary {
    pub file_name: String,
    pub message_count: usize,
    #[serde(default)]
    pub preview: String,
    #[serde(default)]
    pub date: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MessageExtra {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning: Option<String>,
    #[serde(default)]
    pub token_count: Option<u32>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Message {
    pub name: String,
    #[serde(default)]
    pub is_user: bool,
    #[serde(default)]
    pub is_system: bool,
    #[serde(default)]
    pub send_date: String,
    #[serde(default)]
    pub mes: String,
    #[serde(default)]
    pub extra: Option<MessageExtra>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Chat {
    pub file_name: String,
    #[serde(default)]
    pub character_name: String,
    #[serde(default)]
    pub user_name: String,
    #[serde(default)]
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Started {
    pub generation_id: String,
    #[serde(default)]
    pub estimated_prompt_tokens: usize,
}

/// One frame of a generation stream (`GenerationEvent`, `type`-tagged).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamFrame {
    Started,
    Delta {
        text: String,
        reasoning: String,
    },
    Done {
        text: String,
        message_index: Option<usize>,
    },
    Error {
        code: String,
        message: String,
    },
}

impl StreamFrame {
    fn parse(json: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(json).ok()?;
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        match value.get("type")?.as_str()? {
            "started" => Some(Self::Started),
            "delta" => Some(Self::Delta {
                text: text("text"),
                reasoning: text("reasoning"),
            }),
            // `html`, `tool_call` and `usage` are not shown by this client.
            "done" => Some(Self::Done {
                text: text("text"),
                message_index: value
                    .get("message_index")
                    .and_then(Value::as_u64)
                    .map(|v| v as usize),
            }),
            "error" => Some(Self::Error {
                code: text("code"),
                message: text("message"),
            }),
            _ => None,
        }
    }

    fn is_terminal(&self) -> bool {
        matches!(self, Self::Done { .. } | Self::Error { .. })
    }
}

/// Every request carries the CSRF header and, when set, the credentials.
fn prepared<S>(
    request: ureq::RequestBuilder<S>,
    authorization: &Option<String>,
) -> ureq::RequestBuilder<S> {
    let request = request.header("x-tt-invoke", "1");
    match authorization {
        Some(authorization) => request.header("Authorization", authorization.as_str()),
        None => request,
    }
}

fn on_frame(message: &SseMessage) -> Option<StreamFrame> {
    StreamFrame::parse(&message.data)
}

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
        let response = match (method, body) {
            ("POST", Some(body)) => {
                prepared(self.call.post(&url), &self.authorization).send_json(body)
            }
            ("PATCH", Some(body)) => {
                prepared(self.call.patch(&url), &self.authorization).send_json(body)
            }
            ("POST", None) => prepared(self.call.post(&url), &self.authorization).send_empty(),
            _ => prepared(self.call.get(&url), &self.authorization).call(),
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

    /// `GET /api/v1/chats/{character}/{file}`
    pub fn chat(&self, character: &str, file: &str) -> Result<Chat, ApiError> {
        self.json(
            "GET",
            &format!("/api/v1/chats/{}/{}", enc(character), enc(file)),
            None,
        )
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
    ) -> Result<Started, ApiError> {
        let body = serde_json::json!({
            "character": character,
            "chat": chat,
            "operation": operation,
            "text": text,
        });
        self.json("POST", "/api/v1/generation/start", Some(&body))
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
        let request = prepared(self.stream.get(&url), &self.authorization);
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

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn connection_normalizes_the_base_and_builds_basic_auth() {
        let anonymous = Connection {
            base_url: "http://127.0.0.1:8000//".to_string(),
            ..Connection::default()
        };
        assert_eq!(anonymous.base(), "http://127.0.0.1:8000");
        assert_eq!(anonymous.authorization(), None);

        let named = Connection {
            base_url: "http://h:1".to_string(),
            username: "u".to_string(),
            password: "p:w".to_string(),
        };
        assert_eq!(named.authorization().as_deref(), Some("Basic dTpwOnc="));
    }

    #[test]
    fn path_segments_are_percent_encoded() {
        assert_eq!(enc("Alice (v2).jsonl"), "Alice%20%28v2%29.jsonl");
        assert_eq!(enc("角色"), "%E8%A7%92%E8%89%B2");
    }

    #[test]
    fn the_error_contract_is_kept_and_other_bodies_stay_text() {
        let error = ApiError::from_body(
            409,
            r#"{"error":{"code":"conflict","message":"A generation is already running"}}"#,
        );
        assert_eq!(
            error,
            ApiError {
                status: Some(409),
                code: "conflict".to_string(),
                message: "A generation is already running".to_string(),
            }
        );
        assert_eq!(ApiError::from_body(502, "<html>").code, "http");
    }

    #[test]
    fn frames_read_their_fields_and_end_the_stream() {
        let delta = StreamFrame::parse(r#"{"type":"delta","reasoning":"嗯"}"#).unwrap();
        assert_eq!(
            delta,
            StreamFrame::Delta {
                text: String::new(),
                reasoning: "嗯".to_string()
            }
        );
        let done = StreamFrame::parse(
            r#"{"type":"done","status":"finished","text":"hi","message_index":4,"persisted":true}"#,
        )
        .unwrap();
        assert_eq!(
            done,
            StreamFrame::Done {
                text: "hi".to_string(),
                message_index: Some(4)
            }
        );
        assert!(done.is_terminal());
        assert!(StreamFrame::parse(r#"{"type":"usage"}"#).is_none());
        assert!(StreamFrame::parse("not json").is_none());
    }

    /// Answers one request with the recorded headers and a canned SSE body.
    fn serve(body: &'static str) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let read = socket.read(&mut chunk).unwrap();
                assert!(read > 0);
                request.extend_from_slice(&chunk[..read]);
            }
            let _ = tx.send(String::from_utf8(request).unwrap());
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).unwrap();
        });
        (address, rx)
    }

    #[test]
    fn the_stream_sends_the_csrf_header_and_delivers_frames_in_order() {
        let (address, request) = serve(
            "data: {\"type\":\"started\"}\n\n\
             data: {\"type\":\"delta\",\"text\":\"a\"}\n\n\
             data: {\"type\":\"delta\",\"text\":\"b\"}\n\n\
             data: {\"type\":\"done\",\"text\":\"ab\",\"message_index\":1}\n\n",
        );
        let connection = Connection {
            base_url: format!("http://{address}"),
            username: "u".to_string(),
            password: "p".to_string(),
        };
        let mut frames = Vec::new();
        Client::new(&connection)
            .stream("gen-1", &AtomicBool::new(false), |frame| frames.push(frame))
            .unwrap();
        assert_eq!(
            frames,
            vec![
                StreamFrame::Started,
                StreamFrame::Delta {
                    text: "a".to_string(),
                    reasoning: String::new()
                },
                StreamFrame::Delta {
                    text: "b".to_string(),
                    reasoning: String::new()
                },
                StreamFrame::Done {
                    text: "ab".to_string(),
                    message_index: Some(1)
                },
            ]
        );
        let request = request.recv().unwrap().to_lowercase();
        assert!(request.starts_with("get /api/v1/stream/gen-1 "));
        assert!(request.contains("x-tt-invoke: 1"));
        assert!(
            request.contains("authorization: basic dtpw"),
            "request headers: {request}"
        );
    }

    #[test]
    fn a_cancelled_stream_stops_before_the_first_frame() {
        let (address, _request) = serve("data: {\"type\":\"delta\",\"text\":\"late\"}\n\n");
        let connection = Connection {
            base_url: format!("http://{address}"),
            ..Connection::default()
        };
        let mut frames = 0;
        Client::new(&connection)
            .stream("x", &AtomicBool::new(true), |_| frames += 1)
            .unwrap();
        assert_eq!(frames, 0);
    }
}
