use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;
use tt_application::services::pi_extension_service::starters::{
    BUILTIN_BLACKJACK_ID, BUILTIN_DND_ID,
};

use super::*;
use crate::server::api::routes;
use crate::server::api::slash::tests::test_state;

#[tokio::test]
async fn http_routes_expose_crud_and_status_codes() {
    let (server, _state, root) = test_state("extensions-http").await;
    let router = routes().with_state(server);

    let (status, list) = send(&router, Method::GET, "/api/v1/extensions", Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["extensions"].as_array().map(Vec::len), Some(2));
    assert_eq!(list["extensions"][0]["id"], json!(BUILTIN_BLACKJACK_ID));
    assert_eq!(list["extensions"][0]["name"], json!("21点荷官联动"));
    assert_eq!(list["extensions"][1]["id"], json!(BUILTIN_DND_ID));

    let (status, detail) = send(
        &router,
        Method::GET,
        "/api/v1/extensions/blackjack-dealer-bridge",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["id"], json!(BUILTIN_BLACKJACK_ID));
    assert_eq!(detail["builtin"], json!(true));
    assert!(
        detail["code"]
            .as_str()
            .is_some_and(|code| code.contains("registerCommand"))
    );

    let (status, missing) = send(
        &router,
        Method::GET,
        "/api/v1/extensions/does-not-exist",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
    assert_eq!(missing["error"]["code"], json!("not_found"));

    let (status, created) = send(
        &router,
        Method::POST,
        "/api/v1/extensions",
        json!({
            "id": "http-ext",
            "name": "HTTP Extension",
            "description": "created through routes",
            "code": "export default function (pi) { pi.log('http'); }"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["id"], json!("http-ext"));
    assert_eq!(created["builtin"], json!(false));

    let (status, upserted) = send(
        &router,
        Method::POST,
        "/api/v1/extensions",
        json!({
            "id": "http-ext",
            "name": "HTTP Extension Updated",
            "code": "export default function (pi) { pi.log('http-v2'); }"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{upserted}");
    assert_eq!(upserted["name"], json!("HTTP Extension Updated"));
    assert_eq!(
        upserted["description"],
        json!("created through routes"),
        "omitted optional fields keep stored values"
    );

    let (status, updated) = send(
        &router,
        Method::PUT,
        "/api/v1/extensions/http-ext",
        json!({
            "id": "http-ext",
            "name": "HTTP Extension v3",
            "code": "export default function (pi) { pi.log('http-v3'); }",
            "scope": "chat"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["name"], json!("HTTP Extension v3"));
    assert_eq!(updated["scope"], json!("chat"));

    let (status, toggled) = send(
        &router,
        Method::PATCH,
        "/api/v1/extensions/http-ext/toggle",
        json!({ "enabled": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{toggled}");
    assert_eq!(toggled["enabled"], json!(false));
    assert_eq!(toggled["builtin"], json!(false));

    let (status, rejected) = send(
        &router,
        Method::DELETE,
        "/api/v1/extensions/blackjack-dealer-bridge",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{rejected}");
    assert_eq!(
        rejected["error"]["message"],
        json!("Built-in extension can be disabled instead of deleted")
    );

    let (status, deleted) = send(
        &router,
        Method::DELETE,
        "/api/v1/extensions/http-ext",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["deleted"], json!(true));

    let (status, traversal) = send(
        &router,
        Method::GET,
        "/api/v1/extensions/..%2Fevil",
        Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{traversal}");
    assert_eq!(traversal["error"]["code"], json!("bad_request"));

    let (status, oversized) = send(
        &router,
        Method::POST,
        "/api/v1/extensions",
        json!({
            "id": "big",
            "name": "Big",
            "code": "x".repeat(MAX_EXTENSION_CODE_BYTES + 1)
        }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{oversized}");
    assert_eq!(oversized["error"]["code"], json!("bad_request"));

    let _ = std::fs::remove_dir_all(&root);
}

async fn send(router: &Router, method: Method, uri: &str, body: Value) -> (StatusCode, Value) {
    let body = if body.is_null() {
        Body::empty()
    } else {
        Body::from(body.to_string())
    };
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .body(body)
                .expect("request"),
        )
        .await
        .expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}
