use super::*;

#[tokio::test]
async fn character_chat_store_update_json_merges_and_replaces_values() {
    let (repository, root) = setup_repository().await;

    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session",
        &payload_with_integrity("store-merge-a"),
        false,
    )
    .await
    .expect("save chat payload");

    repository
        .set_character_chat_store_json(
            "alice",
            "session",
            "my-ext",
            "index",
            json!({
                "a": 1,
                "nested": { "x": 1 },
            }),
        )
        .await
        .expect("seed store json");

    repository
        .update_character_chat_store_json(
            "alice",
            "session",
            "my-ext",
            "index",
            json!({
                "b": 2,
                "nested": { "y": 2 },
            }),
        )
        .await
        .expect("merge-update store json");

    let merged = repository
        .get_character_chat_store_json("alice", "session", "my-ext", "index")
        .await
        .expect("read merged store json");
    assert_eq!(
        merged,
        json!({
            "a": 1,
            "b": 2,
            "nested": { "x": 1, "y": 2 },
        })
    );

    repository
        .update_character_chat_store_json("alice", "session", "my-ext", "index", json!(42))
        .await
        .expect("replace store json");

    let replaced = repository
        .get_character_chat_store_json("alice", "session", "my-ext", "index")
        .await
        .expect("read replaced store json");
    assert_eq!(replaced, json!(42));

    repository
        .update_character_chat_store_json(
            "alice",
            "session",
            "my-ext",
            "missing",
            json!({ "created": true }),
        )
        .await
        .expect("upsert store json");

    let created = repository
        .get_character_chat_store_json("alice", "session", "my-ext", "missing")
        .await
        .expect("read created store json");
    assert_eq!(created, json!({ "created": true }));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn character_chat_store_update_key_renames_entry() {
    let (repository, root) = setup_repository().await;

    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session",
        &payload_with_integrity("store-rename-a"),
        false,
    )
    .await
    .expect("save chat payload");

    repository
        .set_character_chat_store_json("alice", "session", "my-ext", "old", json!({ "ok": true }))
        .await
        .expect("seed store json");

    repository
        .rename_character_chat_store_key("alice", "session", "my-ext", "old", "new")
        .await
        .expect("rename store key");

    let err = repository
        .get_character_chat_store_json("alice", "session", "my-ext", "old")
        .await
        .expect_err("old key should be gone");
    assert!(
        matches!(err, DomainError::NotFound(_)),
        "expected not found for old key"
    );

    let value = repository
        .get_character_chat_store_json("alice", "session", "my-ext", "new")
        .await
        .expect("read renamed key");
    assert_eq!(value, json!({ "ok": true }));

    let keys = repository
        .list_character_chat_store_keys("alice", "session", "my-ext")
        .await
        .expect("list keys");
    assert_eq!(keys, vec![String::from("new")]);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn group_chat_store_update_json_and_key_work() {
    let (repository, root) = setup_repository().await;

    save_group_chat_payload_from_values(
        &repository,
        &root,
        "group-session",
        &payload_with_integrity("store-group-a"),
        false,
    )
    .await
    .expect("save group chat payload");

    repository
        .update_group_chat_store_json(
            "group-session",
            "my-ext",
            "index",
            json!({ "hello": "world" }),
        )
        .await
        .expect("upsert group store json");

    repository
        .rename_group_chat_store_key("group-session", "my-ext", "index", "index-v2")
        .await
        .expect("rename group store key");

    let value = repository
        .get_group_chat_store_json("group-session", "my-ext", "index-v2")
        .await
        .expect("read renamed group key");
    assert_eq!(value, json!({ "hello": "world" }));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn character_chat_metadata_variables_rewrites_header_and_preserves_payload() {
    let (repository, root) = setup_repository().await;

    let mut payload = payload_with_integrity("vars-a");
    payload[0]["chat_metadata"]["note_prompt"] = json!("keep note");
    payload[0]["chat_metadata"]["extensions"] = json!({
        "keep-ext": { "enabled": true },
    });
    payload[0]["chat_metadata"]["variables"] = json!({
        "old": "value",
    });
    payload.push(json!({
        "name": "Alice",
        "is_user": false,
        "send_date": "2026-01-01T00:00:01.000Z",
        "mes": "second message",
        "extra": {},
    }));

    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save chat payload");

    // Warm the in-memory chat cache and read the prior metadata.
    let cached_before = repository
        .get_chat("alice", "session")
        .await
        .expect("load chat before update");
    assert_eq!(
        cached_before.chat_metadata.variables.get("old"),
        Some(&json!("value"))
    );
    let metadata_before = repository
        .get_character_chat_metadata("alice", "session")
        .await
        .expect("read metadata before update");
    assert_eq!(metadata_before["variables"], json!({ "old": "value" }));

    let new_variables = json!({
        "counter": "3",
        "nested": { "enabled": true },
    });
    repository
        .set_character_chat_metadata_variables("alice", "session", new_variables.clone())
        .await
        .expect("set chat variables");

    let metadata_after = repository
        .get_character_chat_metadata("alice", "session")
        .await
        .expect("read metadata after update");
    assert_eq!(metadata_after["variables"], new_variables);
    assert_eq!(metadata_after["note_prompt"], json!("keep note"));
    assert_eq!(metadata_after["extensions"], payload[0]["chat_metadata"]["extensions"]);
    assert_eq!(metadata_after["integrity"], json!("vars-a"));

    let chat_after = repository
        .get_chat("alice", "session")
        .await
        .expect("reload chat after update");
    assert_eq!(
        chat_after.chat_metadata.variables.get("counter"),
        Some(&json!("3"))
    );
    assert!(!chat_after.chat_metadata.variables.contains_key("old"));
    assert_eq!(chat_after.chat_metadata.note_prompt, "keep note");
    assert_eq!(chat_after.messages.len(), 2);
    assert_eq!(chat_after.messages[0].mes, "hello");
    assert_eq!(chat_after.messages[1].mes, "second message");

    let payload_after = repository
        .get_chat_payload("alice", "session")
        .await
        .expect("read payload after update");
    assert_eq!(payload_after[0]["chat_metadata"]["variables"], new_variables);
    assert_eq!(payload_after[0]["chat_metadata"]["note_prompt"], json!("keep note"));
    assert_eq!(
        payload_after[0]["chat_metadata"]["extensions"],
        payload[0]["chat_metadata"]["extensions"]
    );
    assert_eq!(payload_after[1..], payload[1..]);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn character_chat_metadata_variables_rejects_non_object() {
    let (repository, root) = setup_repository().await;

    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session",
        &payload_with_integrity("vars-invalid"),
        false,
    )
    .await
    .expect("save chat payload");

    let error = repository
        .set_character_chat_metadata_variables("alice", "session", json!("not-an-object"))
        .await
        .expect_err("non-object variables must be rejected");
    assert!(
        matches!(&error, DomainError::InvalidData(message) if message.contains("variables")),
        "expected validation error, got {error:?}"
    );

    let metadata = repository
        .get_character_chat_metadata("alice", "session")
        .await
        .expect("read metadata after rejected update");
    assert!(metadata.get("variables").is_none());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn chat_payload_paging_returns_tail_and_before_for_character_and_group() {
    let (repository, root) = setup_repository().await;
    let mut payload = vec![payload_with_integrity("paging-a")[0].clone()];
    for index in 0..4 {
        payload.push(json!({ "mes": format!("message {index}") }));
    }

    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save character payload");
    save_group_chat_payload_from_values(&repository, &root, "group-session", &payload, false)
        .await
        .expect("save group payload");

    let character_tail = repository
        .get_chat_payload_tail_lines("alice", "session", 2)
        .await
        .expect("read character tail");
    assert_eq!(
        character_tail
            .lines
            .iter()
            .map(|line| serde_json::from_str::<Value>(line).expect("parse tail line"))
            .collect::<Vec<_>>(),
        payload[3..5]
    );
    assert!(character_tail.has_more_before);

    let character_before = repository
        .get_chat_payload_before_lines("alice", "session", character_tail.cursor, 2)
        .await
        .expect("read character prefix");
    assert_eq!(
        character_before
            .lines
            .iter()
            .map(|line| serde_json::from_str::<Value>(line).expect("parse prefix line"))
            .collect::<Vec<_>>(),
        payload[1..3]
    );
    assert!(!character_before.has_more_before);

    let group_tail = repository
        .get_group_chat_payload_tail_lines("group-session", 2)
        .await
        .expect("read group tail");
    assert_eq!(group_tail.lines, character_tail.lines);
    assert!(group_tail.has_more_before);

    let group_before = repository
        .get_group_chat_payload_before_lines("group-session", group_tail.cursor, 2)
        .await
        .expect("read group prefix");
    assert_eq!(group_before.lines, character_before.lines);
    assert!(!group_before.has_more_before);

    let stale_cursor = character_tail.cursor;
    payload.push(json!({ "mes": "message 4" }));
    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("replace character payload");
    let stale = repository
        .get_chat_payload_before_lines("alice", "session", stale_cursor, 1)
        .await;
    assert!(stale.is_err(), "stale paging cursor must be rejected");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn get_chat_for_missing_file_returns_not_found() {
    let (repository, root) = setup_repository().await;

    let error = repository
        .get_chat("alice", "missing.jsonl")
        .await
        .expect_err("missing chat file must be NotFound");
    assert!(matches!(error, DomainError::NotFound(_)));

    let _ = fs::remove_dir_all(&root).await;
}
