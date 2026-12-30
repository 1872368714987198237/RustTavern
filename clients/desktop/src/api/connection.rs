//! Server connection settings, the error contract, and shared request helpers.

use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::types::ChatConflict;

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
    /// Start a local `rusttavern` with this client; see `server_launcher`.
    #[serde(default)]
    pub launch_server: bool,
}

impl Connection {
    pub fn local() -> Self {
        Self {
            base_url: "http://127.0.0.1:8000".to_string(),
            ..Self::default()
        }
    }

    /// The port of `base_url`, when it names one.
    pub fn port(&self) -> Option<u16> {
        let base = self.base();
        let authority = base
            .trim_start_matches("https://")
            .trim_start_matches("http://");
        let host = authority.split(['/', '?', '#']).next()?;
        let port = match host.rsplit_once(':') {
            Some((_, port)) => port,
            None => return None,
        };
        port.trim_matches(['[', ']']).parse::<u16>().ok()
    }

    pub(super) fn base(&self) -> String {
        self.base_url.trim().trim_end_matches('/').to_string()
    }

    pub(super) fn authorization(&self) -> Option<String> {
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
    /// Structured `error.details` body (e.g. the 409 chat conflict payload).
    pub details: Option<Box<Value>>,
}

impl ApiError {
    pub(super) fn transport(message: impl Into<String>) -> Self {
        Self {
            status: None,
            code: "transport".to_string(),
            message: message.into(),
            details: None,
        }
    }

    /// Parsed `details` of an HTTP 409 chat conflict, when this error is one.
    pub fn conflict(&self) -> Option<ChatConflict> {
        if self.status != Some(409) && self.code != "conflict" {
            return None;
        }
        serde_json::from_value(self.details.as_deref().cloned()?).ok()
    }

    /// Reads the error body; anything that is not the contract is kept as text.
    pub(super) fn from_body(status: u16, body: &str) -> Self {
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
                details: error.get("details").cloned().map(Box::new),
            },
            None => Self {
                status: Some(status),
                code: "http".to_string(),
                message: format!("HTTP {status}: {}", body.trim()),
                details: None,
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

/// A stable per-process identifier attached to write requests as
/// `X-RT-Client-Id`, so the server can tag `resource_changed` events with
/// their origin and this client can ignore its own echo.
pub fn client_id() -> &'static str {
    static ID: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_nanos());
        format!("desktop-{}-{nanos:x}", std::process::id())
    });
    ID.as_str()
}

/// Every request carries the CSRF header and, when set, the credentials.
/// Write requests also carry `X-RT-Client-Id` for conflict-free multi-client
/// sync.
pub(super) fn prepared<S>(
    request: ureq::RequestBuilder<S>,
    authorization: &Option<String>,
    write: bool,
) -> ureq::RequestBuilder<S> {
    let request = request.header("x-tt-invoke", "1");
    let request = if write {
        request.header("X-RT-Client-Id", client_id())
    } else {
        request
    };
    match authorization {
        Some(authorization) => request.header("Authorization", authorization.as_str()),
        None => request,
    }
}
