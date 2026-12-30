use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::server::api::routes;
use crate::server::api::slash::tests::test_state;

async fn request(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).expect("request"))
        .await
        .expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

async fn seed_character_and_chat(router: &Router, character: &str, chat_file: &str) {
    let (status, created) = request(
        router,
        Method::POST,
        "/api/v1/characters",
        Some(json!({ "name": character })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let (status, saved) = request(
        router,
        Method::PUT,
        &format!("/api/v1/chats/{character}/{chat_file}"),
        Some(json!({
            "user_name": "Tester",
            "messages": [
                { "name": "Tester", "is_user": true, "mes": "原始消息" },
                { "name": character, "is_user": false, "mes": "原始回复" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
}

#[tokio::test]
async fn chat_backup_lifecycle_creates_lists_restores_and_keeps_safety_snapshot() {
    let (server, _state, root) = test_state("backups-lifecycle").await;
    let router = routes().with_state(server);
    seed_character_and_chat(&router, "Alice", "story.jsonl").await;

    let (status, created) = request(
        &router,
        Method::POST,
        "/api/v1/backups/create",
        Some(json!({
            "scope": "chat",
            "character": "Alice",
            "chat_file": "story.jsonl",
            "reason": "before rollback"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["scope"], json!("chat"));
    assert_eq!(created["character"], json!("Alice"));
    assert_eq!(created["chat_file"], json!("story.jsonl"));
    assert_eq!(created["reason"], json!("before rollback"));
    let backup_id = created["id"].as_str().expect("backup id").to_string();

    let (status, listed) = request(&router, Method::GET, "/api/v1/backups?scope=chat", None).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let backups = listed["backups"].as_array().expect("backups array");
    assert!(backups.iter().any(|item| item["id"] == json!(backup_id)));
    let (status, filtered) = request(
        &router,
        Method::GET,
        "/api/v1/backups?scope=settings",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{filtered}");
    assert!(
        filtered["backups"]
            .as_array()
            .expect("filtered backups")
            .iter()
            .all(|item| item["scope"] == json!("settings"))
    );

    // Mutate the live chat after the backup.
    let (status, saved) = request(
        &router,
        Method::PUT,
        "/api/v1/chats/Alice/story.jsonl",
        Some(json!({
            "user_name": "Tester",
            "messages": [
                { "name": "Tester", "is_user": true, "mes": "被修改的消息" }
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");

    let (status, restored) = request(
        &router,
        Method::POST,
        "/api/v1/backups/restore",
        Some(json!({ "backup_id": backup_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(restored["restored"], json!(true));
    assert_eq!(restored["backup_id"], json!(backup_id));
    assert_eq!(restored["target"], json!("Alice/story.jsonl"));
    let safety_id = restored["safety_backup_id"]
        .as_str()
        .expect("safety backup id")
        .to_string();
    assert_ne!(safety_id, backup_id);

    let (status, chat) = request(&router, Method::GET, "/api/v1/chats/Alice/story.jsonl", None).await;
    assert_eq!(status, StatusCode::OK, "{chat}");
    let messages = chat["messages"].as_array().expect("restored messages");
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[0]["mes"], json!("原始消息"));
    assert_eq!(messages[1]["mes"], json!("原始回复"));

    let (status, listed) = request(&router, Method::GET, "/api/v1/backups", None).await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let safety = listed["backups"]
        .as_array()
        .expect("backups")
        .iter()
        .find(|item| item["id"] == json!(safety_id))
        .expect("safety backup listed")
        .clone();
    assert_eq!(safety["reason"], json!("safety-before-restore"));

    // Deleting the safety backup removes it from the list.
    let (status, deleted) = request(
        &router,
        Method::DELETE,
        &format!("/api/v1/backups/{safety_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");
    assert_eq!(deleted["deleted"], json!(true));
    assert_eq!(deleted["backup_id"], json!(safety_id));
    let (_, listed) = request(&router, Method::GET, "/api/v1/backups", None).await;
    assert!(
        !listed["backups"]
            .as_array()
            .expect("backups")
            .iter()
            .any(|item| item["id"] == json!(safety_id))
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn backup_delete_and_restore_reject_path_traversal() {
    let (server, _state, root) = test_state("backups-traversal").await;
    let router = routes().with_state(server);

    for bad in [
        "..%2Fsettings.json",
        "chat_evil_20260101-000000.jsonl%2F..%2F..%2Fsettings.json",
        "..%5Csettings.json",
    ] {
        let (status, response) = request(
            &router,
            Method::DELETE,
            &format!("/api/v1/backups/{bad}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {response}");
    }
    let (status, response) = request(
        &router,
        Method::POST,
        "/api/v1/backups/restore",
        Some(json!({ "backup_id": "../settings.json" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn restore_without_live_chat_skips_safety_backup_and_recreates_chat() {
    let (server, _state, root) = test_state("backups-deleted-chat").await;
    let router = routes().with_state(server);
    seed_character_and_chat(&router, "Bob", "save.jsonl").await;

    let (status, created) = request(
        &router,
        Method::POST,
        "/api/v1/backups/create",
        Some(json!({ "scope": "chat", "character": "Bob", "chat_file": "save.jsonl" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let backup_id = created["id"].as_str().expect("backup id").to_string();

    let (status, deleted) = request(
        &router,
        Method::DELETE,
        "/api/v1/chats/Bob/save.jsonl",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{deleted}");

    let (status, restored) = request(
        &router,
        Method::POST,
        "/api/v1/backups/restore",
        Some(json!({ "backup_id": backup_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(restored["restored"], json!(true));
    assert!(restored.get("safety_backup_id").is_none(), "{restored}");

    let (status, chat) = request(&router, Method::GET, "/api/v1/chats/Bob/save.jsonl", None).await;
    assert_eq!(status, StatusCode::OK, "{chat}");
    assert_eq!(chat["messages"].as_array().expect("messages").len(), 2);

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn settings_backup_round_trips() {
    let (server, _state, root) = test_state("backups-settings").await;
    let router = routes().with_state(server);
    let settings_file = root.join("data/default-user/settings.json");
    std::fs::create_dir_all(settings_file.parent().expect("settings parent"))
        .expect("create settings dir");
    std::fs::write(&settings_file, br#"{"name1":"Original"}"#).expect("write settings");

    let (status, created) = request(
        &router,
        Method::POST,
        "/api/v1/backups/create",
        Some(json!({ "scope": "settings", "reason": "test" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["scope"], json!("settings"));
    let backup_id = created["id"].as_str().expect("backup id").to_string();

    std::fs::write(&settings_file, br#"{"name1":"Changed"}"#).expect("mutate settings");
    let (status, restored) = request(
        &router,
        Method::POST,
        "/api/v1/backups/restore",
        Some(json!({ "backup_id": backup_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(restored["target"], json!("settings.json"));
    let restored_bytes = std::fs::read(&settings_file).expect("read restored settings");
    assert_eq!(restored_bytes, br#"{"name1":"Original"}"#);
    let leftovers: Vec<String> = std::fs::read_dir(settings_file.parent().expect("settings parent"))
        .expect("read settings dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "atomic restore left temp files: {leftovers:?}");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn character_restore_is_atomic_and_clears_the_character_cache() {
    let (server, _state, root) = test_state("backups-character-restore").await;
    let router = routes().with_state(server);
    let (status, created) = request(
        &router,
        Method::POST,
        "/api/v1/characters",
        Some(json!({ "name": "Carol", "description": "Original card" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");

    let (status, backup) = request(
        &router,
        Method::POST,
        "/api/v1/backups/create",
        Some(json!({ "scope": "character", "character": "Carol" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{backup}");
    let backup_id = backup["id"].as_str().expect("backup id").to_string();

    let (status, updated) = request(
        &router,
        Method::PUT,
        "/api/v1/characters/Carol",
        Some(json!({ "description": "Changed card" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");

    let (status, restored) = request(
        &router,
        Method::POST,
        "/api/v1/backups/restore",
        Some(json!({ "backup_id": backup_id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{restored}");
    assert_eq!(restored["restored"], json!(true));

    let (status, character) = request(&router, Method::GET, "/api/v1/characters/Carol", None).await;
    assert_eq!(status, StatusCode::OK, "{character}");
    assert_eq!(character["description"], json!("Original card"), "restored card must be visible immediately");

    let leftovers: Vec<String> = std::fs::read_dir(root.join("data/default-user/characters"))
        .expect("read characters dir")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "atomic restore left temp files: {leftovers:?}");

    let _ = std::fs::remove_dir_all(root);
}
