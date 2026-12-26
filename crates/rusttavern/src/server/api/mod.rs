//! `/api/v1` — the REST façade the new frontend talks to.
//!
//! Each resource module keeps its handlers thin — path and query in, one
//! service call, JSON or [`ApiError`] out — so that prompt assembly,
//! rendering and generation can be added as further resources without
//! touching the transport. The legacy `/__tt/invoke` contract stays as it is
//! for the old frontend.
//!
//! Errors are always `{"error": {"code", "message"}}` (see [`error`]). A
//! backend that is still starting (or failed to start) answers `503
//! backend_unavailable` on every route. State-changing routes and stream
//! subscriptions require the same CSRF header as `/__tt/invoke`
//! (`x-tt-invoke`), enforced in `server::security`.

pub mod assistant;
pub mod backups;
pub mod characters;
pub mod chats;
pub mod cherry_import;
pub mod compare;
pub mod connections;
pub mod error;
pub mod extensions;
pub mod generation;
pub mod groups;
pub mod interactive;
pub mod macros;
pub mod personas;
pub mod presets;
pub mod prompt;
pub mod quick_replies;
pub mod regex;
pub mod render;
pub mod search;
pub mod settings;
pub mod slash;
pub mod stream;
pub mod sync_events;
pub mod variables;
pub mod worldinfo;
pub mod worldinfo_activation;

#[cfg(test)]
mod bindings;

use std::sync::Arc;

use axum::Router;

use crate::app::AppState;
use crate::presentation::errors::CommandError;
use crate::server::router::ServerState;

pub use error::ApiError;

/// Route table of the façade, without state so `build_router` can merge it.
pub fn routes() -> Router<Arc<ServerState>> {
    Router::new()
        .route(
            "/api/v1/characters",
            axum::routing::get(characters::list),
        )
        .route(
            "/api/v1/characters",
            axum::routing::post(characters::create),
        )
        .route(
            "/api/v1/characters/import",
            axum::routing::post(characters::import),
        )
        .route(
            "/api/v1/characters/{name}",
            axum::routing::get(characters::get),
        )
        .route(
            "/api/v1/characters/{name}",
            axum::routing::put(characters::update),
        )
        .route(
            "/api/v1/characters/{name}",
            axum::routing::delete(characters::delete),
        )
        .route(
            "/api/v1/characters/{name}/chats",
            axum::routing::get(characters::chats),
        )
        .route(
            "/api/v1/characters/{name}/export",
            axum::routing::get(characters::export),
        )
        .route("/api/v1/chats", axum::routing::get(chats::list))
        .route(
            "/api/v1/chats/{character}",
            axum::routing::post(chats::create),
        )
        .route(
            "/api/v1/chats/checkpoint",
            axum::routing::post(chats::checkpoint),
        )
        .route(
            "/api/v1/chats/{character}/{*file_name}",
            axum::routing::get(chats::get),
        )
        .route(
            "/api/v1/chats/{character}/{*file_name}",
            axum::routing::put(chats::save),
        )
        .route(
            "/api/v1/chats/{character}/{*file_name}",
            axum::routing::delete(chats::delete),
        )
        .route("/api/v1/personas", axum::routing::get(personas::list))
        .route("/api/v1/groups", axum::routing::get(groups::list))
        .route("/api/v1/groups", axum::routing::post(groups::create))
        .route("/api/v1/groups/{id}", axum::routing::get(groups::get))
        .route("/api/v1/groups/{id}", axum::routing::put(groups::update))
        .route("/api/v1/groups/{id}", axum::routing::delete(groups::delete))
        .route(
            "/api/v1/quick-replies",
            axum::routing::get(quick_replies::list),
        )
        .route(
            "/api/v1/quick-replies/{name}",
            axum::routing::put(quick_replies::save),
        )
        .route(
            "/api/v1/quick-replies/{name}",
            axum::routing::delete(quick_replies::delete),
        )
        .route(
            "/api/v1/search/chats",
            axum::routing::post(search::search),
        )
        .route("/api/v1/worldinfo", axum::routing::get(worldinfo::list))
        .route(
            "/api/v1/worldinfo/{name}",
            axum::routing::get(worldinfo::get),
        )
        .route(
            "/api/v1/worldinfo/{name}",
            axum::routing::put(worldinfo::put),
        )
        .route(
            "/api/v1/worldinfo/{name}",
            axum::routing::delete(worldinfo::delete),
        )
        .route(
            "/api/v1/presets/{preset_type}",
            axum::routing::get(presets::list),
        )
        .route(
            "/api/v1/presets/{preset_type}/{name}",
            axum::routing::get(presets::get),
        )
        .route(
            "/api/v1/presets/{preset_type}/{name}",
            axum::routing::put(presets::put),
        )
        .route(
            "/api/v1/presets/{preset_type}/{name}",
            axum::routing::delete(presets::delete),
        )
        .route(
            "/api/v1/connections",
            axum::routing::get(connections::list),
        )
        .route(
            "/api/v1/connections/profiles",
            axum::routing::post(connections::create_profile),
        )
        .route(
            "/api/v1/connections/profiles/{id}",
            axum::routing::put(connections::update_profile),
        )
        .route(
            "/api/v1/connections/profiles/{id}",
            axum::routing::delete(connections::delete_profile),
        )
        .route(
            "/api/v1/connections/profiles/{id}/activate",
            axum::routing::post(connections::activate_profile),
        )
        .route(
            "/api/v1/connections/quick-switch",
            axum::routing::post(connections::quick_switch),
        )
        .route(
            "/api/v1/connections/models",
            axum::routing::post(connections::list_models),
        )
        .route("/api/v1/secrets", axum::routing::get(connections::list_secrets))
        .route("/api/v1/secrets", axum::routing::post(connections::create_secret))
        .route(
            "/api/v1/secrets/{key}/{id}",
            axum::routing::delete(connections::delete_secret),
        )
        .route("/api/v1/settings", axum::routing::get(settings::get))
        .route("/api/v1/settings", axum::routing::patch(settings::patch))
        .route(
            "/api/v1/regex/apply",
            axum::routing::post(regex::apply),
        )
        .route("/api/v1/render", axum::routing::post(render::render))
        .route(
            "/api/v1/macros/expand",
            axum::routing::post(macros::expand),
        )
        .route("/api/v1/variables", axum::routing::get(variables::get))
        .route("/api/v1/variables", axum::routing::put(variables::put))
        .route("/api/v1/prompt/assemble", axum::routing::post(prompt::assemble))
        .route(
            "/api/v1/generation/start",
            axum::routing::post(generation::start),
        )
        .route(
            "/api/v1/generation/abort",
            axum::routing::post(generation::abort),
        )
        .route(
            "/api/v1/generation/branch",
            axum::routing::post(generation::branch),
        )
        .route(
            "/api/v1/generation/compare",
            axum::routing::post(compare::compare),
        )
        .route(
            "/api/v1/generation/{id}",
            axum::routing::get(generation::status),
        )
        .route(
            "/api/v1/generation/{id}/tool-result",
            axum::routing::post(generation::tool_result),
        )
        .route(
            "/api/v1/slash/execute",
            axum::routing::post(slash::execute),
        )
        .route(
            "/api/v1/slash/commands",
            axum::routing::get(slash::commands),
        )
        .route(
            "/api/v1/worldinfo/activate",
            axum::routing::post(worldinfo_activation::activate_world_info),
        )
        .route("/api/v1/events", axum::routing::get(stream::events))
        .route(
            "/api/v1/stream/{stream_id}",
            axum::routing::get(stream::stream),
        )
        .route(
            "/api/v1/assistant/ensure",
            axum::routing::post(assistant::ensure),
        )
        .route(
            "/api/v1/assistant/topic",
            axum::routing::patch(assistant::patch_topic),
        )
        .route(
            "/api/v1/extensions",
            axum::routing::get(extensions::list),
        )
        .route(
            "/api/v1/extensions",
            axum::routing::post(extensions::create),
        )
        .route(
            "/api/v1/extensions/{id}",
            axum::routing::get(extensions::get),
        )
        .route(
            "/api/v1/extensions/{id}",
            axum::routing::put(extensions::update),
        )
        .route(
            "/api/v1/extensions/{id}",
            axum::routing::delete(extensions::delete),
        )
        .route(
            "/api/v1/extensions/{id}/toggle",
            axum::routing::patch(extensions::toggle),
        )
        .route(
            "/api/v1/dice/roll",
            axum::routing::post(interactive::dice_roll),
        )
        .route(
            "/api/v1/tools",
            axum::routing::get(interactive::list_tools),
        )
        .route(
            "/api/v1/interactive/cards",
            axum::routing::get(interactive::list_cards),
        )
        .route(
            "/api/v1/interactive/state",
            axum::routing::get(interactive::get_state),
        )
        .route(
            "/api/v1/interactive/state",
            axum::routing::patch(interactive::patch_state),
        )
        .route(
            "/api/v1/interactive/state/rollback",
            axum::routing::post(interactive::rollback_state),
        )
        .route(
            "/api/v1/interactive/events",
            axum::routing::get(interactive::list_events),
        )
        .route(
            "/api/v1/interactive/events",
            axum::routing::post(interactive::record_event),
        )
        .route(
            "/api/v1/interactive/events/consume",
            axum::routing::post(interactive::consume_events),
        )
        .route(
            "/api/v1/interactive/recall",
            axum::routing::post(interactive::recall),
        )
        .route("/api/v1/backups", axum::routing::get(backups::list))
        .route(
            "/api/v1/backups/preview",
            axum::routing::get(backups::preview),
        )
        .route(
            "/api/v1/backups/create",
            axum::routing::post(backups::create),
        )
        .route(
            "/api/v1/backups/restore",
            axum::routing::post(backups::restore),
        )
        .route(
            "/api/v1/backups/{backup_id}",
            axum::routing::delete(backups::delete),
        )
        .route(
            "/api/v1/import/cherry-studio",
            axum::routing::post(cherry_import::import),
        )
        .route("/api/v1/health", axum::routing::get(health))
}

async fn health() -> &'static str {
    "ok"
}

/// Resolves the initialised application state, or fails with
/// `backend_unavailable` while the backend is still starting.
pub(crate) async fn app_state(server: &ServerState) -> Result<Arc<AppState>, ApiError> {
    match server.app_state.get().await {
        Ok(state) => Ok(state),
        Err(CommandError::InternalServerError(message)) if message.starts_with("Backend initialization") => {
            Err(ApiError::backend_unavailable(message))
        }
        Err(error) => Err(error.into()),
    }
}

/// One debug line per request, on the same target as legacy commands.
pub(crate) fn log_api(operation: &str) {
    tracing::debug!(
        target: crate::observability_targets::COMMAND,
        command = operation,
        "API request",
    );
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode};
    use tower::ServiceExt;
    use tt_ports::host_resource::{
        HostResourceAssetStore, HostResourceSourceRequest, HostResourceStoreError,
        OpenedHostResource,
    };

    use super::*;

    /// A store that holds nothing; the façade never serves host resources.
    struct EmptyStore;

    impl HostResourceAssetStore for EmptyStore {
        fn open(
            &self,
            _request: HostResourceSourceRequest<'_>,
        ) -> Result<OpenedHostResource, HostResourceStoreError> {
            Err(HostResourceStoreError::internal("no assets in tests"))
        }
    }

    fn server_state_with_backend_failure() -> Arc<ServerState> {
        let app_state = crate::server::router::AppStateSlot::new();
        app_state.set(Err("test backend is not started".to_string()));
        Arc::new(ServerState {
            events: Arc::new(crate::app::events::EventBus::new()),
            registry: Arc::new(crate::server::dispatch::CommandRegistry::new()),
            app_state,
            host_resources: Arc::new(
                tt_application::services::host_resource_service::HostResourceService::new(
                    false,
                    Arc::new(EmptyStore),
                ),
            ),
            streams: crate::server::stream::StreamRegistry::new(),
            shutdown: tokio::sync::watch::channel(false).0,
            web_root: PathBuf::new(),
            data_root: PathBuf::new(),
        })
    }

    /// Every data route of the façade. SSE routes are excluded: they wait for
    /// a stream instead of answering.
    const DATA_ROUTES: [(&Method, &str); 84] = [
        (&Method::POST, "/api/v1/assistant/ensure"),
        (&Method::PATCH, "/api/v1/assistant/topic"),
        (&Method::GET, "/api/v1/characters"),
        (&Method::POST, "/api/v1/characters"),
        (&Method::GET, "/api/v1/characters/Alice"),
        (&Method::GET, "/api/v1/characters/Alice/chats"),
        (&Method::GET, "/api/v1/characters/Alice/export"),
        (&Method::POST, "/api/v1/characters/import"),
        (&Method::PUT, "/api/v1/characters/Alice"),
        (&Method::DELETE, "/api/v1/characters/Alice"),
        (&Method::GET, "/api/v1/chats"),
        (&Method::GET, "/api/v1/chats/Alice/2024-01-01@0000-user.jsonl"),
        (&Method::POST, "/api/v1/chats/Alice"),
        (&Method::POST, "/api/v1/chats/checkpoint"),
        (&Method::PUT, "/api/v1/chats/Alice/2024-01-01@0000-user.jsonl"),
        (&Method::DELETE, "/api/v1/chats/Alice/2024-01-01@0000-user.jsonl"),
        (&Method::GET, "/api/v1/personas"),
        (&Method::GET, "/api/v1/groups"),
        (&Method::POST, "/api/v1/groups"),
        (&Method::GET, "/api/v1/groups/39203f0c-1234"),
        (&Method::PUT, "/api/v1/groups/39203f0c-1234"),
        (&Method::DELETE, "/api/v1/groups/39203f0c-1234"),
        (&Method::GET, "/api/v1/quick-replies"),
        (&Method::PUT, "/api/v1/quick-replies/Smoke"),
        (&Method::DELETE, "/api/v1/quick-replies/Smoke"),
        (&Method::POST, "/api/v1/search/chats"),
        (&Method::GET, "/api/v1/worldinfo"),
        (&Method::GET, "/api/v1/worldinfo/lore"),
        (&Method::PUT, "/api/v1/worldinfo/lore"),
        (&Method::DELETE, "/api/v1/worldinfo/lore"),
        (&Method::GET, "/api/v1/presets/chat_completion"),
        (&Method::GET, "/api/v1/presets/chat_completion/Default"),
        (&Method::PUT, "/api/v1/presets/chat_completion/Default"),
        (&Method::DELETE, "/api/v1/presets/chat_completion/Default"),
        (&Method::GET, "/api/v1/connections"),
        (&Method::POST, "/api/v1/connections/profiles"),
        (&Method::PUT, "/api/v1/connections/profiles/p1"),
        (&Method::DELETE, "/api/v1/connections/profiles/p1"),
        (&Method::POST, "/api/v1/connections/profiles/p1/activate"),
        (&Method::POST, "/api/v1/connections/quick-switch"),
        (&Method::POST, "/api/v1/connections/models"),
        (&Method::GET, "/api/v1/secrets?key=api_key_custom"),
        (&Method::POST, "/api/v1/secrets"),
        (&Method::DELETE, "/api/v1/secrets/api_key_custom/s1"),
        (&Method::GET, "/api/v1/settings"),
        (&Method::PATCH, "/api/v1/settings"),
        (&Method::POST, "/api/v1/regex/apply"),
        (&Method::POST, "/api/v1/render"),
        (&Method::POST, "/api/v1/macros/expand"),
        (&Method::GET, "/api/v1/variables"),
        (&Method::PUT, "/api/v1/variables"),
        (&Method::POST, "/api/v1/worldinfo/activate"),
        (&Method::POST, "/api/v1/prompt/assemble"),
        (&Method::POST, "/api/v1/generation/start"),
        (&Method::POST, "/api/v1/generation/abort"),
        (&Method::POST, "/api/v1/generation/branch"),
        (&Method::POST, "/api/v1/generation/compare"),
        (&Method::GET, "/api/v1/generation/gen-1"),
        (&Method::POST, "/api/v1/slash/execute"),
        (&Method::GET, "/api/v1/slash/commands"),
        (&Method::GET, "/api/v1/extensions"),
        (&Method::POST, "/api/v1/extensions"),
        (&Method::GET, "/api/v1/extensions/blackjack-dealer-bridge"),
        (&Method::PUT, "/api/v1/extensions/blackjack-dealer-bridge"),
        (&Method::DELETE, "/api/v1/extensions/blackjack-dealer-bridge"),
        (&Method::PATCH, "/api/v1/extensions/blackjack-dealer-bridge/toggle"),
        (&Method::POST, "/api/v1/dice/roll"),
        (&Method::GET, "/api/v1/tools"),
        (&Method::GET, "/api/v1/interactive/cards?character=Alice&chat=chat.jsonl"),
        (&Method::GET, "/api/v1/interactive/state?character=Alice&chat=chat.jsonl"),
        (&Method::PATCH, "/api/v1/interactive/state"),
        (&Method::POST, "/api/v1/interactive/state/rollback"),
        (&Method::GET, "/api/v1/interactive/events?character=Alice&chat=chat.jsonl"),
        (&Method::POST, "/api/v1/interactive/events"),
        (&Method::POST, "/api/v1/interactive/events/consume"),
        (&Method::POST, "/api/v1/interactive/recall"),
        (&Method::POST, "/api/v1/generation/gen-1/tool-result"),
        (&Method::GET, "/api/v1/backups"),
        (&Method::GET, "/api/v1/backups/preview?backup_id=chat_Alice_20260101-000000.jsonl"),
        (&Method::POST, "/api/v1/backups/create"),
        (&Method::POST, "/api/v1/backups/restore"),
        (&Method::DELETE, "/api/v1/backups/settings_20260101-000000.json"),
        (&Method::POST, "/api/v1/import/cherry-studio"),
        (&Method::GET, "/api/v1/health"),
    ];

    #[tokio::test]
    async fn data_routes_are_routed_and_report_the_backend_state() {
        let router = routes().with_state(server_state_with_backend_failure());
        for (method, path) in DATA_ROUTES {
            if path == "/api/v1/health" {
                continue;
            }
            // Write routes parse their body before they look at the
            // backend; a valid body lets them get as far as the 503.
            let body = match *method {
                Method::GET | Method::DELETE => Body::empty(),
                _ if path == "/api/v1/generation/branch" => {
                    Body::from(r#"{"character":"Alice","chat":"chat.jsonl"}"#)
                }
                _ if path == "/api/v1/chats/checkpoint" => {
                    Body::from(
                        r#"{"character":"Alice","chat_file":"chat.jsonl","keep_until_index":0}"#,
                    )
                }
                _ if path == "/api/v1/generation/compare" => Body::from(
                    r#"{"character":"Alice","chat":"chat.jsonl","profile_ids":["p1","p2"]}"#,
                ),
                _ if path == "/api/v1/groups" => {
                    Body::from(r#"{"name":"Party","members":[]}"#)
                }
                _ if path == "/api/v1/search/chats" => Body::from(r#"{"query":"dragon"}"#),
                _ if path.starts_with("/api/v1/quick-replies") && *method == Method::PUT => {
                    Body::from(r#"{"qr_list":[]}"#)
                }
                _ if path == "/api/v1/characters" && *method == Method::POST => {
                    Body::from(r#"{"name":"Alice"}"#)
                }
                _ if path == "/api/v1/assistant/topic" => {
                    Body::from(r#"{"character":"助手","chat":"topic.jsonl"}"#)
                }
                _ if path == "/api/v1/slash/execute" => {
                    Body::from(r#"{"command":"/echo hi","dry_run":true}"#)
                }
                _ if path == "/api/v1/assistant/ensure" => Body::from("{}"),
                _ if path == "/api/v1/backups/create" => Body::from(r#"{"scope":"settings"}"#),
                _ if path == "/api/v1/backups/restore" => {
                    Body::from(r#"{"backup_id":"settings_20260101-000000.json"}"#)
                }
                _ if path == "/api/v1/import/cherry-studio" => {
                    Body::from(r#"{"data":{"topics":[]}}"#)
                }
                _ if path.starts_with("/api/v1/extensions") => {
                    if *method == Method::PATCH {
                        Body::from(r#"{"enabled":false}"#)
                    } else {
                        Body::from(
                            r#"{"name":"Test Extension","code":"export default function (pi) {}"}"#,
                        )
                    }
                }
                _ if path == "/api/v1/dice/roll" => Body::from(r#"{"formula":"1d20"}"#),
                _ if path == "/api/v1/generation/gen-1/tool-result" => {
                    Body::from(r#"{"call_id":"call_1","ok":true,"content":"ok"}"#)
                }
                _ if path.starts_with("/api/v1/interactive/state") => {
                    if *method == Method::PATCH {
                        Body::from(
                            r#"{"character":"Alice","chat":"chat.jsonl","patch":{"hp":1}}"#,
                        )
                    } else {
                        Body::from(
                            r#"{"character":"Alice","chat":"chat.jsonl","target_version":0}"#,
                        )
                    }
                }
                _ if path == "/api/v1/interactive/events/consume" => {
                    Body::from(r#"{"character":"Alice","chat":"chat.jsonl"}"#)
                }
                _ if path == "/api/v1/interactive/events" && *method == Method::POST => {
                    Body::from(
                        r#"{"character":"Alice","chat":"chat.jsonl","source":"widget","event":"click","summary":"clicked"}"#,
                    )
                }
                _ if path == "/api/v1/interactive/recall" => {
                    Body::from(
                        r#"{"character":"Alice","chat":"chat.jsonl","query":"dragon"}"#,
                    )
                }
                _ if path == "/api/v1/connections/profiles"
                    || (*method == Method::PUT
                        && path.starts_with("/api/v1/connections/profiles/")) =>
                {
                    Body::from(
                        r#"{"name":"Test","format":"openai_compat","url":"https://api.example.com/v1","model":"gpt-example"}"#,
                    )
                }
                _ => Body::from(r#"{"text":"x","placement":"ai_output"}"#),
            };
            let response = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method.clone())
                        .uri(path)
                        .header("content-type", "application/json")
                        .body(body)
                        .unwrap(),
                )
                .await
                .unwrap_or_else(|error| panic!("{method} {path}: {error}"));
            let status = response.status();
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{method} {path}");
            assert_eq!(json["error"]["code"], "backend_unavailable", "{method} {path}");
        }
    }

    #[tokio::test]
    async fn health_answers_without_a_backend() {
        let router = routes().with_state(server_state_with_backend_failure());
        let response = router
            .oneshot(
                Request::builder()
                    .uri("/api/v1/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn unknown_api_paths_are_not_caught_by_the_facade() {
        let router = routes()
            .with_state(server_state_with_backend_failure())
            .fallback(|| async { StatusCode::NOT_FOUND });
        let response = router
            .oneshot(
                Request::builder()
                    .uri("/api/v1/characters/Alice/unknown")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
