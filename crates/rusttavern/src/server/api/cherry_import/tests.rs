use serde_json::json;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use tower::ServiceExt;

use crate::server::api::routes;
use crate::server::api::slash::tests::test_state;

async fn post_import(router: &Router, body: &str) -> (StatusCode, serde_json::Value) {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/import/cherry-studio")
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .expect("request"),
        )
        .await
        .expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.expect("body");
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, json)
}

fn v1_export() -> serde_json::Value {
    json!({
        "indexedDB": {
            "topics": [{
                "id": "topic-1",
                "assistantId": "ast-1",
                "messages": [
                    { "id": "m1", "role": "user", "blocks": ["b1"], "createdAt": "2025-07-22T12:00:00.000Z" },
                    { "id": "m2", "role": "assistant", "blocks": ["b2", "b3"], "model": { "name": "Claude 3" } }
                ]
            }],
            "message_blocks": [
                { "id": "b1", "messageId": "m1", "type": "main_text", "content": "你好 Cherry" },
                { "id": "b2", "messageId": "m2", "type": "thinking", "content": "内部推理" },
                { "id": "b3", "messageId": "m2", "type": "main_text", "content": "你好，我是助手" }
            ]
        },
        "localStorage": {
            "persist:cherry-studio": json!({
                "assistants": json!({
                    "assistants": [{
                        "id": "ast-1",
                        "name": "Cherry 助手",
                        "prompt": "简洁回答",
                        "topics": [{ "id": "topic-1", "name": "导入话题" }]
                    }]
                })
            }).to_string()
        }
    })
}

#[tokio::test]
async fn endpoint_dry_run_counts_without_writing_and_real_run_persists_chat() {
    let (server, state, root) = test_state("cherry-import").await;
    let router = routes().with_state(server);
    let payload = json!({ "data": v1_export(), "dry_run": true }).to_string();

    let (status, dry) = post_import(&router, &payload).await;
    assert_eq!(status, StatusCode::OK, "{dry}");
    assert_eq!(dry["dry_run"], json!(true));
    assert_eq!(dry["assistants_imported"], json!(1));
    assert_eq!(dry["chats_imported"], json!(1));
    assert_eq!(dry["messages_imported"], json!(2));
    let dry_item = &dry["items"][0];
    assert_eq!(dry_item["assistant_name"], json!("Cherry 助手"));
    assert_eq!(dry_item["character_name"], json!("Cherry 助手"));
    assert_eq!(dry_item["message_count"], json!(2));
    assert!(dry_item["chat_file"].as_str().is_some_and(|name| name.ends_with(".jsonl")));
    let characters = state
        .services
        .character_service
        .get_all_characters(false)
        .await
        .expect("characters");
    assert!(characters.is_empty(), "dry_run must not create characters");

    let payload = json!({ "data": v1_export(), "dry_run": false }).to_string();
    let (status, imported) = post_import(&router, &payload).await;
    assert_eq!(status, StatusCode::OK, "{imported}");
    assert_eq!(imported["dry_run"], json!(false));
    assert_eq!(imported["assistants_imported"], json!(1));
    assert_eq!(imported["chats_imported"], json!(1));
    assert_eq!(imported["messages_imported"], json!(2));
    let character = imported["items"][0]["character_name"]
        .as_str()
        .expect("character")
        .to_string();
    let chat_file = imported["items"][0]["chat_file"]
        .as_str()
        .expect("chat_file")
        .to_string();
    assert_eq!(character, "Cherry 助手");

    let chat = state
        .services
        .chat_service
        .get_chat(&character, &chat_file)
        .await
        .expect("imported chat");
    assert_eq!(chat.messages.len(), 2);
    assert_eq!(chat.messages[0].mes, "你好 Cherry");
    assert!(chat.messages[0].is_user);
    assert_eq!(chat.messages[1].mes, "你好，我是助手");
    assert_eq!(chat.messages[1].extra.reasoning.as_deref(), Some("内部推理"));
    assert_eq!(chat.messages[1].extra.model.as_deref(), Some("Claude 3"));
    assert_eq!(
        chat.chat_metadata
            .pointer("/extensions/rusttavern/topic_title"),
        Some(&json!("导入话题"))
    );
    assert_eq!(
        chat.chat_metadata
            .pointer("/extensions/rusttavern/assistant_system_prompt"),
        Some(&json!("简洁回答"))
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn endpoint_rejects_invalid_json_and_unknown_exports() {
    let (server, _state, root) = test_state("cherry-invalid").await;
    let router = routes().with_state(server);

    let (status, response) = post_import(&router, "{not valid json").await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");

    let (status, response) = post_import(&router, r#"{"data":"not json"}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");

    let (status, response) = post_import(&router, r#"{"data":{"hello":"world"}}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");

    let (status, response) = post_import(&router, r#"{"data":[1,2,3]}"#).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");

    let (status, response) = post_import(
        &router,
        &json!({ "data": v1_export(), "duplicate_policy": "merge" }).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{response}");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn endpoint_reimport_skips_duplicate_topic_and_overwrite_updates_in_place() {
    let (server, state, root) = test_state("cherry-dedup").await;
    let router = routes().with_state(server);

    let (status, first) = post_import(&router, &json!({ "data": v1_export() }).to_string()).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["chats_imported"], json!(1));
    assert_eq!(first["skipped_chats"], json!(0));
    assert_eq!(first["updated_chats"], json!(0));
    assert_eq!(first["items"][0]["action"], json!("imported"));
    let character = first["items"][0]["character_name"]
        .as_str()
        .expect("character")
        .to_string();
    let original_file = first["items"][0]["chat_file"]
        .as_str()
        .expect("chat_file")
        .to_string();

    let chat = state
        .services
        .chat_service
        .get_chat(&character, &original_file)
        .await
        .expect("imported chat");
    assert_eq!(
        chat.chat_metadata
            .pointer("/extensions/rusttavern/topic_id"),
        Some(&json!("topic-1"))
    );

    // Re-importing the same backup defaults to skipping.
    let (status, again) = post_import(&router, &json!({ "data": v1_export() }).to_string()).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["chats_imported"], json!(0));
    assert_eq!(again["skipped_chats"], json!(1));
    assert_eq!(again["updated_chats"], json!(0));
    assert_eq!(again["messages_imported"], json!(0));
    assert_eq!(again["items"][0]["action"], json!("skipped"));
    assert_eq!(again["items"][0]["chat_file"], json!(original_file));

    // Dry-run reports the same skip decision without writing.
    let (status, dry_skip) = post_import(
        &router,
        &json!({ "data": v1_export(), "dry_run": true }).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{dry_skip}");
    assert_eq!(dry_skip["chats_imported"], json!(0));
    assert_eq!(dry_skip["skipped_chats"], json!(1));
    assert_eq!(dry_skip["updated_chats"], json!(0));
    assert_eq!(dry_skip["items"][0]["action"], json!("skipped"));
    assert_eq!(dry_skip["items"][0]["chat_file"], json!(original_file));

    // Overwrite replaces the existing chat in place, including in dry-run.
    let mut changed = v1_export();
    changed["indexedDB"]["message_blocks"][0]["content"] = json!("更新后的消息");
    let (status, dry_overwrite) = post_import(
        &router,
        &json!({ "data": changed, "dry_run": true, "duplicate_policy": "overwrite" }).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{dry_overwrite}");
    assert_eq!(dry_overwrite["chats_imported"], json!(0));
    assert_eq!(dry_overwrite["skipped_chats"], json!(0));
    assert_eq!(dry_overwrite["updated_chats"], json!(1));
    assert_eq!(dry_overwrite["messages_imported"], json!(2));
    assert_eq!(dry_overwrite["items"][0]["action"], json!("updated"));
    assert_eq!(dry_overwrite["items"][0]["chat_file"], json!(original_file));

    let (status, overwritten) = post_import(
        &router,
        &json!({ "data": changed, "duplicate_policy": "overwrite" }).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{overwritten}");
    assert_eq!(overwritten["chats_imported"], json!(0));
    assert_eq!(overwritten["skipped_chats"], json!(0));
    assert_eq!(overwritten["updated_chats"], json!(1));
    assert_eq!(overwritten["messages_imported"], json!(2));
    assert_eq!(overwritten["items"][0]["action"], json!("updated"));
    assert_eq!(overwritten["items"][0]["chat_file"], json!(original_file));
    let updated = state
        .services
        .chat_service
        .get_chat(&character, &original_file)
        .await
        .expect("updated chat");
    assert_eq!(updated.messages[0].mes, "更新后的消息");
    let chats = state
        .services
        .chat_service
        .get_character_chats(&character)
        .await
        .expect("chats");
    assert_eq!(chats.len(), 1, "overwrite must not create a duplicate chat file");

    // Duplicate keeps the legacy unique-file behaviour.
    let (status, duplicated) = post_import(
        &router,
        &json!({ "data": v1_export(), "duplicate_policy": "duplicate" }).to_string(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{duplicated}");
    assert_eq!(duplicated["chats_imported"], json!(1));
    assert_eq!(duplicated["skipped_chats"], json!(0));
    assert_eq!(duplicated["updated_chats"], json!(0));
    assert_eq!(duplicated["items"][0]["action"], json!("imported"));
    assert_ne!(duplicated["items"][0]["chat_file"], json!(original_file));
    let chats = state
        .services
        .chat_service
        .get_character_chats(&character)
        .await
        .expect("chats");
    assert_eq!(chats.len(), 2);

    let _ = std::fs::remove_dir_all(root);
}
