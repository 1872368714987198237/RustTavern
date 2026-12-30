    use std::path::PathBuf;
    use std::sync::Arc;

    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode, header};
    use tower::ServiceExt;
    use tt_ports::host_resource::{
        HostResourceAssetStore, HostResourceSourceRequest, HostResourceStoreError,
        OpenedHostResource,
    };

    use super::static_files::{looks_like_asset_path, parse_single_range, resolve_under_root};
    use super::{AppStateSlot, ServerState, build_router};
    use crate::server::config::SecurityConfig;
    use crate::server::security::{SecurityPolicy, SecurityState, SessionStore};
    use axum::Router;

    struct EmptyHostStore;

    impl HostResourceAssetStore for EmptyHostStore {
        fn open(
            &self,
            _request: HostResourceSourceRequest<'_>,
        ) -> Result<OpenedHostResource, HostResourceStoreError> {
            Err(HostResourceStoreError::internal("no assets in tests"))
        }
    }

    fn test_server_state(web_root: PathBuf) -> Arc<ServerState> {
        Arc::new(ServerState {
            events: Arc::new(crate::app::events::EventBus::new()),
            app_state: AppStateSlot::new(),
            host_resources: Arc::new(
                tt_application::services::host_resource_service::HostResourceService::new(
                    false,
                    Arc::new(EmptyHostStore),
                ),
            ),
            streams: crate::server::stream::StreamRegistry::new(),
            shutdown: tokio::sync::watch::channel(false).0,
            web_root,
        })
    }

    fn allow_all_security() -> Arc<SecurityState> {
        let policy =
            SecurityPolicy::from_config(&SecurityConfig::default()).expect("policy builds");
        Arc::new(SecurityState {
            policy,
            sessions: SessionStore::new(),
        })
    }

    async fn get(app: &Router, uri: &str) -> axum::response::Response {
        app.clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(uri)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response")
    }

    async fn body_text(response: axum::response::Response) -> String {
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        String::from_utf8(bytes.to_vec()).expect("body is utf-8")
    }

    #[tokio::test]
    async fn serves_react_spa_and_rejects_traversal_or_unknown_api_routes() {
        let base = std::env::temp_dir().join(format!(
            "rusttavern-router-web-serving-{}",
            uuid::Uuid::new_v4()
        ));
        let web_root = base.join("web").join("dist");
        std::fs::create_dir_all(web_root.join("_app")).expect("create web root");
        std::fs::write(
            web_root.join("index.html"),
            "<div id=\"root\">react-shell</div>",
        )
        .expect("write react index");
        std::fs::write(
            web_root.join("_app").join("main.js"),
            "console.log('react-bundle');",
        )
        .expect("write react bundle");
        std::fs::write(base.join("secret"), "top-secret").expect("write secret");

        let app = build_router(test_server_state(web_root), allow_all_security());

        let response = get(&app, "/").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(body_text(response).await.contains("react-shell"));

        let response = get(&app, "/_app/main.js").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(body_text(response).await.contains("react-bundle"));

        let response = get(&app, "/studio/deep/link").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(body_text(response).await.contains("react-shell"));

        let response = get(&app, "/..%2F..%2Fsecret").await;
        assert!(response.status().is_client_error());
        assert!(!body_text(response).await.contains("top-secret"));

        let response = get(&app, "/api/v1/health").await;
        assert_eq!(response.status(), StatusCode::OK);

        let response = get(&app, "/api/v1/does-not-exist").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(body_text(response).await.contains("\"code\":\"not_found\""));

        let _ = std::fs::remove_dir_all(&base);
    }

    fn web_root() -> PathBuf {
        PathBuf::from(if cfg!(windows) { "C:/srv/web" } else { "/srv/web" })
    }

    #[test]
    fn resolve_under_root_accepts_plain_relative_paths() {
        let root = web_root();
        assert_eq!(
            resolve_under_root(&root, "scripts/extensions/foo.js"),
            Some(root.join("scripts").join("extensions").join("foo.js"))
        );
    }

    #[test]
    fn resolve_under_root_rejects_escapes() {
        let root = web_root();
        // Absolute paths: `Path::join` would replace the root entirely.
        assert_eq!(resolve_under_root(&root, "/etc/passwd"), None);
        assert_eq!(resolve_under_root(&root, "//host/share/file"), None);
        // Traversal and separator smuggling.
        assert_eq!(resolve_under_root(&root, "../secret"), None);
        assert_eq!(resolve_under_root(&root, "a/../../secret"), None);
        assert_eq!(resolve_under_root(&root, "..\\secret"), None);
        assert_eq!(resolve_under_root(&root, ""), None);
    }

    #[cfg(windows)]
    #[test]
    fn resolve_under_root_rejects_windows_drive_prefix() {
        // `web_root.join("C:/Windows/win.ini")` resolves to the drive path, so
        // the prefix component has to be refused, not joined.
        assert_eq!(resolve_under_root(&web_root(), "C:/Windows/win.ini"), None);
        assert_eq!(resolve_under_root(&web_root(), "C:Windows/win.ini"), None);
    }

    #[test]
    fn resolved_paths_stay_inside_the_root() {
        let root = web_root();
        let resolved = resolve_under_root(&root, "css/user.css").expect("resolved");
        assert!(resolved.starts_with(&root));
    }

    #[test]
    fn asset_paths_are_distinguished_from_deep_links() {
        assert!(looks_like_asset_path("scripts/foo.js"));
        assert!(looks_like_asset_path("index.html"));
        assert!(!looks_like_asset_path("characters"));
        assert!(!looks_like_asset_path("some/deep/link"));
        // A dot in a directory name must not make the last segment an asset.
        assert!(!looks_like_asset_path("dir.with.dots/page"));
    }

    #[test]
    fn range_open_ended() {
        assert_eq!(parse_single_range("bytes=10-", 100), Some((10, 99)));
    }

    #[test]
    fn range_closed() {
        assert_eq!(parse_single_range("bytes=10-20", 100), Some((10, 20)));
    }

    #[test]
    fn range_suffix() {
        assert_eq!(parse_single_range("bytes=-10", 100), Some((90, 99)));
        assert_eq!(parse_single_range("bytes=-0", 100), None);
    }

    #[test]
    fn range_clamped_to_total() {
        assert_eq!(parse_single_range("bytes=10-999", 100), Some((10, 99)));
    }

    #[test]
    fn range_unsatisfiable_or_malformed_is_none() {
        assert_eq!(parse_single_range("bytes=100-", 100), None);
        assert_eq!(parse_single_range("bytes=20-10", 100), None);
        assert_eq!(parse_single_range("bytes=abc", 100), None);
        assert_eq!(parse_single_range("items=0-1", 100), None);
    }

    #[test]
    fn multi_range_falls_back_to_full_representation() {
        assert_eq!(parse_single_range("bytes=0-1,3-4", 100), None);
    }

    #[tokio::test]
    async fn api_gzip_middleware_compresses_large_json_and_skips_small_or_sse() {
        use std::io::Read as _;

        use axum::routing::get;
        use flate2::read::GzDecoder;

        async fn large_json() -> axum::Json<serde_json::Value> {
            axum::Json(serde_json::json!({ "items": vec!["x".repeat(2048)] }))
        }
        async fn small_json() -> axum::Json<serde_json::Value> {
            axum::Json(serde_json::json!({ "ok": true }))
        }
        async fn sse() -> axum::response::Response {
            axum::response::Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "text/event-stream")
                .body(Body::from("data: {}\n\n"))
                .expect("sse")
        }

        let app = axum::Router::new()
            .route("/api/v1/large", get(large_json))
            .route("/api/v1/small", get(small_json))
            .route("/api/v1/sse", get(sse))
            .layer(axum::middleware::from_fn(
                super::compression::api_gzip_middleware,
            ));

        let request = |uri: &str| {
            Request::builder()
                .method(Method::GET)
                .uri(uri)
                .header(header::ACCEPT_ENCODING, "gzip, deflate")
                .body(Body::empty())
                .expect("request")
        };

        let response = app
            .clone()
            .oneshot(request("/api/v1/large"))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_ENCODING)
                .and_then(|value| value.to_str().ok()),
            Some("gzip")
        );
        assert!(
            response
                .headers()
                .get(header::VARY)
                .and_then(|value| value.to_str().ok())
                .is_some_and(|value| value.contains("Accept-Encoding"))
        );
        let content_length: usize = response
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.parse().ok())
            .expect("content length");
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        assert_eq!(bytes.len(), content_length);
        let mut decoder = GzDecoder::new(bytes.as_ref());
        let mut decoded = String::new();
        decoder.read_to_string(&mut decoded).expect("gunzip");
        assert!(decoded.len() >= 2048, "decoded len {}", decoded.len());
        assert!(decoded.contains("\"items\""), "{decoded}");

        let response = app
            .clone()
            .oneshot(request("/api/v1/small"))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers().get(header::CONTENT_ENCODING).is_none());
        assert_eq!(body_text(response).await, "{\"ok\":true}");

        let response = app
            .oneshot(request("/api/v1/sse"))
            .await
            .expect("response");
        assert!(response.headers().get(header::CONTENT_ENCODING).is_none());
        assert_eq!(body_text(response).await, "data: {}\n\n");
    }
