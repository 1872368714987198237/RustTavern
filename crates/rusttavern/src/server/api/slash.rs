//! `/api/v1/slash/*` — executing the first batch of slash commands and
//! reading their catalog.
//!
//! The service lives in `tt-application`; this module binds the host's
//! [`GenerationControl`] (over [`GenerationService`](tt_application::services::generation::GenerationService))
//! for requests that need to start, stop or await a generation, and exposes
//! the endpoint shapes.

use std::sync::Arc;

use async_trait::async_trait;
use axum::Json;
use axum::extract::{State, rejection::JsonRejection};
use serde::Deserialize;
use serde_json::{Value, json};
use ts_rs::TS;
use tt_application::errors::ApplicationError;
use tt_application::services::slash_command::{
    ExecuteRequest, ExecuteResponse, ExecuteSource, SlashScope,
};
use tt_domain::errors::DomainError;
use tt_ports::generation_control::{GenerationControl, GenerationRequest};

use super::generation::GenerationStartRequest;
use super::regex::{ChatScope, body_error};
use crate::app::AppState;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

/// The host's [`GenerationControl`]: maps the slash commands' generation
/// requests onto `POST /api/v1/generation/*`'s shared implementation and
/// [`GenerationService`](tt_application::services::generation::GenerationService).
struct HostGenerationControl {
    server: Arc<ServerState>,
    state: Arc<AppState>,
}

impl HostGenerationControl {
    fn new(server: Arc<ServerState>, state: Arc<AppState>) -> Self {
        Self { server, state }
    }
}

#[async_trait]
impl GenerationControl for HostGenerationControl {
    async fn start(&self, request: GenerationRequest) -> Result<String, DomainError> {
        let start = GenerationStartRequest {
            scope: ChatScope {
                character: Some(request.scope.character),
                chat: Some(request.scope.chat),
                user_name: request.scope.user_name,
                preset: request.scope.preset,
            },
            operation: request.kind.as_str().to_string(),
             text: if request.text.is_empty() {
                 None
             } else {
                 Some(request.text)
             },
             attachments: Vec::new(),
             quiet_prompt: request.quiet_prompt,
            max_context: None,
            max_reply: None,
            stream_id: None,
            enable_tools: None,
            enabled_tools: None,
            delegated_tools: Vec::new(),
            max_tool_rounds: None,
            consume_widget_events: None,
            auto_retry: None,
        };
        super::generation::start_for(&self.server, &self.state, start, None)
            .await
            .map(|response| response.generation_id)
            .map_err(api_error_to_domain)
    }

    async fn abort(&self, id: Option<&str>) -> Result<bool, DomainError> {
        match normalize_abort_id(id) {
            Some(id) => Ok(self.state.services.generation_service.abort(id)),
            None => Ok(self
                .state
                .services
                .generation_service
                .abort_active()
                .is_some()),
        }
    }

    async fn wait(&self, id: &str) -> Result<String, DomainError> {
        self.state
            .services
            .generation_service
            .wait(id)
            .await
            .map_err(application_error_to_domain)
    }
}

fn normalize_abort_id(id: Option<&str>) -> Option<&str> {
    id.map(str::trim).filter(|id| !id.is_empty())
}

fn api_error_to_domain(error: ApiError) -> DomainError {
    match error.code {
        "bad_request" => DomainError::InvalidData(error.message),
        "not_found" => DomainError::NotFound(error.message),
        "conflict" => DomainError::Conflict(error.message),
        "unauthorized" => DomainError::AuthenticationError(error.message),
        "cancelled" => DomainError::Cancelled(error.message),
        "too_many_requests" => DomainError::RateLimited {
            message: error.message,
        },
        "upstream_failure" => DomainError::Transient(error.message),
        _ => DomainError::InternalError(error.message),
    }
}

fn application_error_to_domain(error: ApplicationError) -> DomainError {
    match error {
        ApplicationError::RateLimited(message) => DomainError::RateLimited { message },
        ApplicationError::Transient(message) => DomainError::Transient(message),
        ApplicationError::UpstreamFailure(failure) => DomainError::UpstreamFailure(failure),
        ApplicationError::Cancelled(message) => DomainError::Cancelled(message),
        ApplicationError::InternalError(message) => DomainError::InternalError(message),
        ApplicationError::ValidationError(message) => DomainError::InvalidData(message),
        ApplicationError::Conflict(message) => DomainError::Conflict(message),
        ApplicationError::NotFound(message) => DomainError::NotFound(message),
        ApplicationError::Unauthorized(message) => DomainError::AuthenticationError(message),
        ApplicationError::PermissionDenied(message) => DomainError::AuthenticationError(message),
    }
}

/// `POST /api/v1/slash/execute`
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct SlashExecuteRequest {
    #[serde(flatten)]
    pub scope: ChatScope,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub args: Option<String>,
    /// `chat_input` when omitted; `message` for embedded message commands.
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub message_index: Option<usize>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub dry_run: bool,
}

impl SlashExecuteRequest {
    fn into_execute_request(self, source: ExecuteSource) -> ExecuteRequest {
        ExecuteRequest {
            scope: SlashScope {
                character: self.scope.character,
                chat: self.scope.chat,
                user_name: self.scope.user_name,
                preset: self.scope.preset,
            },
            command: self.command,
            name: self.name,
            args: self.args,
            source,
            message_index: self.message_index,
            dry_run: self.dry_run,
        }
    }
}

fn parse_source(source: Option<&str>) -> Result<ExecuteSource, ApiError> {
    match source.map(str::trim).filter(|value| !value.is_empty()) {
        None | Some("chat_input") => Ok(ExecuteSource::ChatInput),
        Some("message") => Ok(ExecuteSource::Message),
        Some(other) => Err(ApiError::bad_request(format!(
            "Unknown slash command source '{other}': expected \"chat_input\" or \"message\""
        ))),
    }
}

fn slash_scope_from_chat(scope: &ChatScope) -> SlashScope {
    SlashScope {
        character: scope.character.clone(),
        chat: scope.chat.clone(),
        user_name: scope.user_name.clone(),
        preset: scope.preset.clone(),
    }
}

/// The slash-command lines of a message, joined into one script; `None` when
/// no line starts with `/` (comments are not commands).
fn embedded_script(text: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| {
            line.starts_with('/')
                && !line.starts_with("//")
                && !line.starts_with("/#")
                && !line.starts_with("/*")
        })
        .collect();
    if lines.is_empty() {
        None
    } else {
        Some(lines.join(" | "))
    }
}

/// Runs the embedded slash commands of a message when it lands. Only the
/// embedded whitelist actually executes (`/del` and friends stay as text);
/// a message without a slash-command line is a no-op.
// Called by the message-landing paths once replies and chat writes run it.
#[allow(dead_code)]
pub(crate) async fn execute_embedded_message_commands(
    server: &Arc<ServerState>,
    state: &Arc<AppState>,
    scope: &ChatScope,
    message_index: usize,
    text: &str,
) {
    let Some(command) = embedded_script(text) else {
        return;
    };
    let request = ExecuteRequest {
        scope: slash_scope_from_chat(scope),
        command: Some(command),
        name: None,
        args: None,
        source: ExecuteSource::Message,
        message_index: Some(message_index),
        dry_run: false,
    };
    let service = state.services.slash_command_service.with_generation(Arc::new(
        HostGenerationControl::new(Arc::clone(server), Arc::clone(state)),
    ));
    if let Err(error) = service.execute(request).await {
        tracing::warn!(
            message_index,
            %error,
            "Embedded slash commands failed to run"
        );
    }
}

/// `POST /api/v1/slash/execute`
pub async fn execute(
    State(server): State<Arc<ServerState>>,
    payload: Result<Json<SlashExecuteRequest>, JsonRejection>,
) -> Result<Json<ExecuteResponse>, ApiError> {
    log_api("slash_execute");
    let Json(body) = payload.map_err(body_error)?;
    let source = parse_source(body.source.as_deref())?;
    let state = app_state(&server).await?;
    let service = state.services.slash_command_service.with_generation(Arc::new(
        HostGenerationControl::new(Arc::clone(&server), Arc::clone(&state)),
    ));
    let response = service
        .execute(body.into_execute_request(source))
        .await
        .map_err(ApiError::from)?;
    Ok(Json(response))
}

/// `GET /api/v1/slash/commands`
pub async fn commands(State(server): State<Arc<ServerState>>) -> Result<Json<Value>, ApiError> {
    log_api("slash_commands");
    let state = app_state(&server).await?;
    Ok(Json(json!({
        "commands": state.services.slash_command_service.commands(),
    })))
}

/// Lets the compiler prove the wire shapes and the host control.
#[cfg(test)]
pub(crate) mod tests {
    use std::path::{Path, PathBuf};

    use async_trait::async_trait;
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode};
    use tower::ServiceExt;
    use tt_application::services::bundled_template_service::BundledTemplateService;
    use tt_application::services::host_resource_service::HostResourceService;
    use tt_application::services::runtime_paths_service::RuntimePathsService;
    use tt_application::services::user_media_service::UserMediaService;
    use tt_adapter_http::HttpClientPool;
    use tt_ports::bundled_template::BundledTemplateStore;
    use tt_ports::host_resource::{
        HostResourceAssetStore, HostResourceSourceRequest, HostResourceStoreError,
        OpenedHostResource,
    };
    use tt_ports::runtime_paths::{
        RuntimeModeInfo, RuntimePathConfigInfo, RuntimePathConfigStore, RuntimePathsSnapshot,
    };
    use tt_ports::user_media::{UserMediaEntry, UserMediaStore, UserMediaStoreError};

    use crate::app::context::AppContext;
    use crate::app::events::EventBus;
    use crate::app::host_handles::HostHandles;
    use crate::app::{BackendReadiness, StartupProfile};
    use crate::infrastructure::assets::ResourceRoots;
    use crate::infrastructure::logging::devtools::BackendLogStore;
    use crate::infrastructure::logging::llm_api_logs::LlmApiLogStore;
    use crate::infrastructure::paths::RuntimePaths;
    use crate::server::api::routes;
    use crate::server::dispatch::CommandRegistry;
    use crate::server::router::AppStateSlot;
    use crate::server::stream::StreamRegistry;
 
    use super::*;

    struct EmptyHostStore;

    impl HostResourceAssetStore for EmptyHostStore {
        fn open(
            &self,
            _request: HostResourceSourceRequest<'_>,
        ) -> Result<OpenedHostResource, HostResourceStoreError> {
            Err(HostResourceStoreError::internal("no assets in tests"))
        }
    }

    struct EmptyMediaStore;

    #[async_trait]
    impl UserMediaStore for EmptyMediaStore {
        async fn write_file(
            &self,
            _relative_path: &Path,
            _bytes: Vec<u8>,
        ) -> Result<(), UserMediaStoreError> {
            Err(UserMediaStoreError::internal("read-only test store"))
        }

        async fn ensure_folder(&self, _relative_folder: &Path) -> Result<(), UserMediaStoreError> {
            Err(UserMediaStoreError::internal("read-only test store"))
        }

        async fn list_files(
            &self,
            _relative_folder: &Path,
        ) -> Result<Vec<UserMediaEntry>, UserMediaStoreError> {
            Ok(Vec::new())
        }

        async fn list_folders(&self) -> Result<Vec<String>, UserMediaStoreError> {
            Ok(Vec::new())
        }

        async fn delete_file(&self, _relative_path: &Path) -> Result<(), UserMediaStoreError> {
            Err(UserMediaStoreError::internal("read-only test store"))
        }
    }

    struct EmptyRuntimePathsStore;
 
    #[async_trait]
    impl RuntimePathConfigStore for EmptyRuntimePathsStore {
        fn load_config(&self, _app_root: &Path) -> Result<Option<RuntimePathConfigInfo>, DomainError> {
            Ok(None)
        }

        async fn request_data_root_change(
            &self,
            _app_root: &Path,
            _current_data_root: &Path,
            _raw_target: &str,
        ) -> Result<(), DomainError> {
            Err(DomainError::InvalidData("read-only test store".to_string()))
        }
    }

    struct EmptyTemplateStore;

    impl BundledTemplateStore for EmptyTemplateStore {
        fn read_text(&self, _relative_path: &str) -> Result<String, DomainError> {
            Err(DomainError::NotFound("no templates in tests".to_string()))
        }
    }

    fn server_state_without_backend() -> Arc<ServerState> {
        let app_state = AppStateSlot::new();
        app_state.set(Err("test backend is not started".to_string()));
        Arc::new(ServerState {
            events: Arc::new(EventBus::new()),
            registry: Arc::new(CommandRegistry::new()),
            app_state,
            host_resources: Arc::new(HostResourceService::new(false, Arc::new(EmptyHostStore))),
            streams: StreamRegistry::new(),
            shutdown: tokio::sync::watch::channel(false).0,
            web_root: PathBuf::new(),
            data_root: PathBuf::new(),
        })
    }

    pub(crate) async fn test_state(label: &str) -> (Arc<ServerState>, Arc<AppState>, PathBuf) {
        let root = std::env::temp_dir().join(format!(
            "rusttavern-slash-api-test-{label}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).expect("create test root");
        let runtime_paths = RuntimePaths {
            app_root: root.clone(),
            data_root: root.join("data"),
            log_root: root.join("logs"),
        };
        let startup_profile =
            StartupProfile::load(&runtime_paths.data_root).expect("startup profile");
        let events = Arc::new(EventBus::new());
        let llm_api_log_store = Arc::new(LlmApiLogStore::new(
            Arc::clone(&events),
            runtime_paths.log_root.clone(),
        ));
        let resources = Arc::new(ResourceRoots::new(root.clone()));
        let app_context = Arc::new(AppContext {
            http_client_pool: Arc::new(HttpClientPool::new("rusttavern-test")),
            llm_api_log_store: Arc::clone(&llm_api_log_store),
            resources: Arc::clone(&resources),
        });
        let streams = StreamRegistry::new();
        let host_handles = HostHandles {
            backend_errors: Arc::new(crate::app::backend_errors::BackendErrorHub::new(Arc::clone(
                &events,
            ))),
            backend_readiness: Arc::new(BackendReadiness::new()),
            observability: Arc::new(crate::app::dev_observability::DevObservabilityHub::new(
                runtime_paths.clone(),
                Arc::new(BackendLogStore::new(Arc::clone(&events))),
                Arc::clone(&llm_api_log_store),
            )),
            host_resources: Arc::new(HostResourceService::new(false, Arc::new(EmptyHostStore))),
            user_media: Arc::new(UserMediaService::new(Arc::new(EmptyMediaStore))),
            runtime_paths: Arc::new(RuntimePathsService::new(
                RuntimePathsSnapshot {
                    mode: RuntimeModeInfo::Standard,
                    app_root: runtime_paths.app_root.clone(),
                    data_root: runtime_paths.data_root.clone(),
                },
                Arc::new(EmptyRuntimePathsStore),
            )),
            templates: Arc::new(BundledTemplateService::new(Arc::new(EmptyTemplateStore))),
            resources: Arc::clone(&resources),
            streams: streams.clone(),
            data_root: runtime_paths.data_root.clone(),
        };
        let state = Arc::new(
            AppState::new(app_context, runtime_paths, startup_profile, host_handles)
                .await
                .expect("app state"),
        );
        let app_state_slot = AppStateSlot::new();
        app_state_slot.set(Ok(Arc::clone(&state)));
        let server = Arc::new(ServerState {
            events,
            registry: Arc::new(CommandRegistry::new()),
            app_state: app_state_slot,
            host_resources: Arc::new(HostResourceService::new(false, Arc::new(EmptyHostStore))),
            streams,
            shutdown: tokio::sync::watch::channel(false).0,
            web_root: root.clone(),
            data_root: root.join("data"),
        });
        (server, state, root)
    }

    #[test]
    fn execute_request_reads_its_scope_script_and_defaults() {
        let request: SlashExecuteRequest = serde_json::from_value(json!({
            "character": "Alice",
            "chat": "chat.jsonl",
            "user_name": "Bob",
            "preset": "Default",
            "command": "/hide id=2",
            "source": "message",
            "message_index": 3,
            "dry_run": true
        }))
        .expect("request");
        assert_eq!(request.scope.character.as_deref(), Some("Alice"));
        assert_eq!(request.scope.chat.as_deref(), Some("chat.jsonl"));
        assert_eq!(request.scope.user_name.as_deref(), Some("Bob"));
        assert_eq!(request.scope.preset.as_deref(), Some("Default"));
        assert_eq!(request.command.as_deref(), Some("/hide id=2"));
        assert_eq!(request.source.as_deref(), Some("message"));
        assert_eq!(request.message_index, Some(3));
        assert!(request.dry_run);

        let minimal: SlashExecuteRequest =
            serde_json::from_value(json!({})).expect("minimal request");
        assert!(minimal.command.is_none());
        assert!(minimal.name.is_none());
        assert!(minimal.source.is_none());
        assert!(!minimal.dry_run);
    }

    #[test]
    fn an_unknown_source_is_rejected_and_blank_means_chat_input() {
        assert_eq!(parse_source(None).expect("default"), ExecuteSource::ChatInput);
        assert_eq!(
            parse_source(Some("chat_input")).expect("chat input"),
            ExecuteSource::ChatInput
        );
        assert_eq!(parse_source(Some("  ")).expect("blank"), ExecuteSource::ChatInput);
        assert_eq!(
            parse_source(Some("message")).expect("message"),
            ExecuteSource::Message
        );

        let error = parse_source(Some("system")).expect_err("unknown source");
        assert_eq!(error.status, StatusCode::BAD_REQUEST);
        assert_eq!(error.code, "bad_request");
        assert!(error.message.contains("system"));
    }

    #[test]
    fn embedded_commands_are_collected_from_slash_lines_only() {
        assert_eq!(embedded_script("Just prose\nwith /not a command"), None);
        assert_eq!(
            embedded_script("Hello\n/hide id=1\n  /pin id=2  \n// a comment\n/* block */\n"),
            Some("/hide id=1 | /pin id=2".to_string())
        );
    }

    #[tokio::test]
    async fn execute_endpoint_rejects_an_unknown_source() {
        let router = routes().with_state(server_state_without_backend());
        let response = router
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/slash/execute")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"command":"/echo hi","source":"system"}"#,
                    ))
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        let json: Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(json["error"]["code"], "bad_request");
    }

    #[tokio::test]
    async fn host_generation_control_aborts_and_waits_for_missing_generations() {
        let (server, state, root) = test_state("control").await;
        let control = HostGenerationControl::new(Arc::clone(&server), Arc::clone(&state));

        assert!(
            !control
                .abort(Some("__no_such_generation__"))
                .await
                .expect("abort by id")
        );
        assert!(!control.abort(None).await.expect("abort active"));
        assert!(!control.abort(Some("   ")).await.expect("abort blank"));

        let error = control
            .wait("__no_such_generation__")
            .await
            .expect_err("wait for an unknown generation");
        assert!(
            matches!(error, DomainError::NotFound(message) if message.contains("__no_such_generation__"))
        );

        let _ = std::fs::remove_dir_all(root);
    }
}
