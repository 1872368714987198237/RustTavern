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
