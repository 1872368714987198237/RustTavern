use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::sync::Mutex;
use tokio_tungstenite::tungstenite::Message;

use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_completion_repository::{
    ChatCompletionApiConfig, ChatCompletionRepositoryGenerateResponse,
};

use super::normalizers;
use super::ws_transport::{
    ResponsesWsStream, connect_responses_ws, response_create_event, ws_connection_key,
};
use super::{
    HttpChatCompletionRepository, OPERATION_GENERATE_PERSISTENT_WS, response_from_ws_payload,
};

/// Sessions idle for longer than this are closed and removed on the next
/// pool access. A run that ends without reaching the explicit close path
/// (client disconnect, host wait timeout) would otherwise pin its WebSocket
/// connection forever.
const WS_SESSION_IDLE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Upper bound on concurrently open WebSocket sessions; when full, the
/// least-recently-used session is evicted on the next access.
const MAX_WS_SESSIONS: usize = 8;

#[derive(Default)]
pub(crate) struct ResponsesWsSessionPool {
    sessions: Mutex<HashMap<String, Arc<ResponsesWsSessionEntry>>>,
}

/// Pool entry for one WebSocket session.
///
/// Only the socket sits behind the async mutex. A generation holds that lock for
/// the whole model response (tens of seconds to minutes), so the pool's
/// bookkeeping — the idle sweep, LRU eviction and the connection-key check —
/// must be answerable without taking it. Doing otherwise blocked those passes
/// while they held the pool lock, which queued every other `session()` and
/// `close()` (including the idle sweep and run-timeout cleanup) behind an
/// in-progress generation.
struct ResponsesWsSessionEntry {
    /// Immutable for the entry's lifetime: a config change retires the entry
    /// rather than mutating it.
    connection_key: String,
    session: Mutex<ResponsesWsSession>,
    last_used: std::sync::Mutex<Instant>,
}

impl ResponsesWsSessionEntry {
    fn last_used(&self) -> Instant {
        *self.last_used.lock().expect("ws session clock poisoned")
    }

    fn touch(&self) {
        *self.last_used.lock().expect("ws session clock poisoned") = Instant::now();
    }
}

struct ResponsesWsSession {
    socket: ResponsesWsStream,
}

/// Closes a retired session. Always called with the pool lock released.
async fn close_pooled_session(
    session_id: &str,
    entry: Arc<ResponsesWsSessionEntry>,
    reason: &'static str,
) {
    let close_result = entry.session.lock().await.close().await;
    if let Err(error) = close_result {
        tracing::warn!(
            session_id,
            reason,
            error = %error,
            "Failed to close OpenAI Responses WebSocket session"
        );
    }
}

impl ResponsesWsSessionPool {
    async fn session(
        &self,
        repository: &HttpChatCompletionRepository,
        config: &ChatCompletionApiConfig,
        endpoint_path: &str,
        session_id: &str,
    ) -> Result<Arc<ResponsesWsSessionEntry>, DomainError> {
        let (client, transport_revision) = repository.websocket_client()?;
        let connection_key = ws_connection_key(config, endpoint_path, transport_revision)?;

        // Phase 1: all pool bookkeeping under the pool lock, with no `.await`
        // on a session lock inside it.
        let mut retired: Vec<(String, Arc<ResponsesWsSessionEntry>, &'static str)> = Vec::new();
        let reusable = {
            let mut sessions = self.sessions.lock().await;
            let now = Instant::now();

            // Drop sessions idle past the timeout so a run that never reaches
            // the close path cannot pin sockets forever.
            let idle: Vec<String> = sessions
                .iter()
                .filter(|(_, entry)| {
                    now.saturating_duration_since(entry.last_used()) > WS_SESSION_IDLE_TIMEOUT
                })
                .map(|(id, _)| id.clone())
                .collect();
            for id in idle {
                if let Some(entry) = sessions.remove(&id) {
                    retired.push((id, entry, "idle"));
                }
            }

            let existing = sessions.get(session_id).cloned();
            let reusable = match existing {
                Some(entry) if entry.connection_key == connection_key => {
                    entry.touch();
                    Some(entry)
                }
                Some(_) => {
                    // Connection settings changed: retire the stale socket.
                    if let Some(entry) = sessions.remove(session_id) {
                        retired.push((session_id.to_string(), entry, "config changed"));
                    }
                    None
                }
                None => None,
            };

            // Keep the table bounded by evicting the least-recently-used entry.
            while sessions.len() >= MAX_WS_SESSIONS {
                let Some(oldest_id) = sessions
                    .iter()
                    .filter(|(id, _)| id.as_str() != session_id)
                    .min_by_key(|(_, entry)| entry.last_used())
                    .map(|(id, _)| id.clone())
                else {
                    break;
                };
                match sessions.remove(&oldest_id) {
                    Some(entry) => retired.push((oldest_id, entry, "evicted")),
                    None => break,
                }
            }

            reusable
        };

        for (id, entry, reason) in retired {
            close_pooled_session(&id, entry, reason).await;
        }

        if let Some(entry) = reusable {
            return Ok(entry);
        }

        // Phase 2: connect with the pool lock released, so a slow handshake does
        // not serialize the whole pool.
        let socket = connect_responses_ws(client, config, endpoint_path).await?;
        let entry = Arc::new(ResponsesWsSessionEntry {
            connection_key,
            session: Mutex::new(ResponsesWsSession { socket }),
            last_used: std::sync::Mutex::new(Instant::now()),
        });

        let replaced = {
            let mut sessions = self.sessions.lock().await;
            sessions.insert(session_id.to_string(), entry.clone())
        };
        if let Some(replaced) = replaced {
            // A concurrent request connected for the same id; close the socket
            // being displaced instead of leaking it.
            close_pooled_session(session_id, replaced, "replaced").await;
        }

        Ok(entry)
    }

    pub(crate) async fn close(&self, session_id: &str) {
        let entry = self.sessions.lock().await.remove(session_id);
        if let Some(entry) = entry {
            close_pooled_session(session_id, entry, "closed").await;
        }
    }
}

impl ResponsesWsSession {
    async fn close(&mut self) -> Result<(), DomainError> {
        self.socket.close(None).await.map_err(|error| {
            DomainError::InternalError(format!("OpenAI Responses WebSocket close failed: {error}"))
        })
    }

    async fn generate(&mut self, event: Value) -> Result<Value, DomainError> {
        self.socket
            .send(Message::Text(event.to_string().into()))
            .await
            .map_err(|error| {
                DomainError::transient(format!("OpenAI Responses WebSocket send failed: {error}"))
            })?;

        loop {
            let Some(message) = self.socket.next().await else {
                return Err(DomainError::transient(
                    "OpenAI Responses WebSocket closed before response.completed".to_string(),
                ));
            };
            let message = message.map_err(|error| {
                DomainError::transient(format!("OpenAI Responses WebSocket read failed: {error}"))
            })?;

            match message {
                Message::Text(text) => {
                    if let Some(response) = response_from_ws_payload(
                        text.as_str().as_bytes(),
                        OPERATION_GENERATE_PERSISTENT_WS,
                    )? {
                        return Ok(response);
                    }
                }
                Message::Binary(bytes) => {
                    if let Some(response) =
                        response_from_ws_payload(bytes.as_ref(), OPERATION_GENERATE_PERSISTENT_WS)?
                    {
                        return Ok(response);
                    }
                }
                Message::Ping(bytes) => {
                    self.socket
                        .send(Message::Pong(bytes))
                        .await
                        .map_err(|error| {
                            DomainError::transient(format!(
                                "OpenAI Responses WebSocket pong failed: {error}"
                            ))
                        })?;
                }
                Message::Close(frame) => {
                    return Err(DomainError::transient(format!(
                        "OpenAI Responses WebSocket closed before response.completed: {frame:?}"
                    )));
                }
                Message::Pong(_) | Message::Frame(_) => {}
            }
        }
    }
}

pub(super) async fn generate_persistent_ws(
    pool: &ResponsesWsSessionPool,
    repository: &HttpChatCompletionRepository,
    config: &ChatCompletionApiConfig,
    endpoint_path: &str,
    payload: &Value,
    session_id: &str,
) -> Result<ChatCompletionRepositoryGenerateResponse, DomainError> {
    let event = response_create_event(payload)?;
    let entry = pool
        .session(repository, config, endpoint_path, session_id)
        .await?;
    let result = {
        let mut session = entry.session.lock().await;
        session.generate(event).await
    };
    // A long generation must not look idle to the pool's sweep.
    entry.touch();

    match result {
        Ok(response) => Ok(normalizers::normalize_openai_responses_response(response)),
        Err(error) => {
            pool.close(session_id).await;
            Err(error)
        }
    }
}

