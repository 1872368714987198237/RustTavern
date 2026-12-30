use super::*;

#[tokio::test]
async fn save_and_load_chat_preserves_additional_fields() {
    let (repository, root) = setup_repository().await;

    let payload = vec![
        json!({
            "chat_metadata": {
                "integrity": "slug-a",
                "scenario": "metadata value",
            },
            "user_name": "unused",
            "character_name": "unused",
        }),
        json!({
            "name": "Assistant",
            "is_user": false,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "Hello",
            "custom_top_level": "kept",
            "extra": {
                "display_text": "Hello",
                "custom_extra": "kept",
            },
        }),
    ];

    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save payload");

    let chat = repository
        .get_chat("alice", "session")
        .await
        .expect("load chat");
    let message = chat.messages.first().expect("message should exist");

    assert_eq!(
        chat.chat_metadata
            .additional
            .get("scenario")
            .and_then(Value::as_str),
        Some("metadata value")
    );
    assert_eq!(
        message
            .additional
            .get("custom_top_level")
            .and_then(Value::as_str),
        Some("kept")
    );
    assert_eq!(
        message
            .extra
            .additional
            .get("custom_extra")
            .and_then(Value::as_str),
        Some("kept")
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn group_chat_payload_bytes_roundtrip_and_path() {
    let (repository, root) = setup_repository().await;

    let raw_payload = payload_to_jsonl(&payload_with_integrity("group-bytes-a"));
    let source = root.join("group-source.jsonl");
    fs::write(&source, &raw_payload)
        .await
        .expect("write group source payload");
    commit_group_payload_file(&repository, "group-session", &source, false)
        .await
        .expect("save group payload from source file");

    let payload_path = repository
        .get_group_chat_payload_path("group-session")
        .await
        .expect("get group payload path");
    assert!(payload_path.exists());

    let loaded_bytes = fs::read(&payload_path)
        .await
        .expect("load group payload bytes");
    assert_eq!(loaded_bytes, raw_payload.as_bytes());
    assert_eq!(
        payload_path.file_name().and_then(|name| name.to_str()),
        Some("group-session.jsonl")
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn group_chat_commit_sanitizes_windows_unsafe_id() {
    let (repository, root) = setup_repository().await;

    let group_id = "group:one/2026*02?21";
    let raw_payload = payload_to_jsonl(&payload_with_integrity("group-safe-path"));
    let source = root.join("group-unsafe-id-source.jsonl");
    fs::write(&source, &raw_payload)
        .await
        .expect("write group payload source");

    commit_group_payload_file(&repository, group_id, &source, false)
        .await
        .expect("save group payload from source file with unsafe id");

    let expected_path = root
        .join("group chats")
        .join(format!("{}.jsonl", sanitize_filename(group_id)));
    assert!(expected_path.exists());

    let loaded_bytes = fs::read(&expected_path)
        .await
        .expect("load group payload bytes via unsanitized id");
    assert_eq!(loaded_bytes, raw_payload.as_bytes());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn group_chat_commit_rejects_ids_that_sanitize_to_empty() {
    let (repository, root) = setup_repository().await;

    let raw_payload = payload_to_jsonl(&payload_with_integrity("group-invalid-id"));
    let source = root.join("group-invalid-id-source.jsonl");
    fs::write(&source, &raw_payload)
        .await
        .expect("write group payload source");

    let error = commit_group_payload_file(&repository, "*.jsonl", &source, false)
        .await
        .expect_err("empty sanitized group chat id should fail");

    assert!(
        matches!(error, DomainError::InvalidData(message) if message == "Invalid chat file name")
    );
    assert!(!root.join("group chats").join("chat.jsonl").exists());
    assert!(!root.join("group chats").join(".jsonl").exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn group_chat_commit_enforces_integrity() {
    let (repository, root) = setup_repository().await;

    let source_a = root.join("group-source-a.jsonl");
    let payload_a = payload_to_jsonl(&payload_with_integrity("group-path-a"));
    fs::write(&source_a, &payload_a)
        .await
        .expect("write first group source payload");

    commit_group_payload_file(&repository, "group-session", &source_a, false)
        .await
        .expect("save group payload from source file");

    let source_b = root.join("group-source-b.jsonl");
    let payload_b = payload_to_jsonl(&payload_with_integrity("group-path-b"));
    fs::write(&source_b, &payload_b)
        .await
        .expect("write second group source payload");

    let error = commit_group_payload_file(&repository, "group-session", &source_b, false)
        .await
        .expect_err("save should fail on integrity mismatch");
    assert!(matches!(error, DomainError::InvalidData(message) if message == "integrity"));

    commit_group_payload_file(&repository, "group-session", &source_b, true)
        .await
        .expect("forced group save should bypass integrity check");

    let payload_path = repository
        .get_group_chat_payload_path("group-session")
        .await
        .expect("get group payload path");
    let loaded_bytes = fs::read(&payload_path)
        .await
        .expect("load group payload bytes");
    assert_eq!(loaded_bytes, payload_b.as_bytes());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn group_chat_payload_roundtrip_and_delete() {
    let (repository, root) = setup_repository().await;
    let payload = payload_with_integrity("group-a");

    let source = root.join("group-roundtrip.jsonl");
    fs::write(&source, payload_to_jsonl(&payload))
        .await
        .expect("write group payload source");
    commit_group_payload_file(&repository, "group-session", &source, false)
        .await
        .expect("save group payload from source file");

    let payload_path = repository
        .get_group_chat_payload_path("group-session")
        .await
        .expect("get group payload path");
    let bytes = fs::read(&payload_path)
        .await
        .expect("read group payload bytes");
    let saved = crate::jsonl_utils::parse_jsonl_bytes(&bytes).expect("parse group payload");
    assert_eq!(saved.len(), payload.len());

    repository
        .delete_group_chat_payload("group-session")
        .await
        .expect("delete group chat payload");

    let deleted = repository
        .get_group_chat_payload_path("group-session")
        .await;
    assert!(matches!(deleted, Err(DomainError::NotFound(_))));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_chat_payload_creates_unique_files() {
    let (repository, root) = setup_repository().await;

    let import_path = root.join("import.jsonl");
    let import_content = payload_to_jsonl(&payload_with_integrity("import-a"));
    fs::write(&import_path, import_content)
        .await
        .expect("write import file");

    let first = repository
        .import_chat_payload("alice", "Alice", "User", &import_path, "jsonl")
        .await
        .expect("first import");
    let second = repository
        .import_chat_payload("alice", "Alice", "User", &import_path, "jsonl")
        .await
        .expect("second import");

    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 1);
    assert_ne!(first[0], second[0]);
    assert!(root.join("chats").join("alice").join(&first[0]).exists());
    assert!(root.join("chats").join("alice").join(&second[0]).exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_chat_payload_preserves_unchanged_jsonl_bytes() {
    let (repository, root) = setup_repository().await;

    let import_path = root.join("raw-import.jsonl");
    let import_content = concat!(
        "{ \"chat_metadata\" : { \"integrity\" : \"raw-import\" } }\r\n",
        "{ \"name\" : \"Alice\", \"is_user\" : false, \"mes\" : \"kept\", \"extra\" : { \"note\" : true } }\n",
        "not-json but SillyTavern keeps it\n"
    );
    fs::write(&import_path, import_content.as_bytes())
        .await
        .expect("write raw import file");

    let files = repository
        .import_chat_payload("alice", "Alice", "User", &import_path, "jsonl")
        .await
        .expect("import raw JSONL");

    let saved = fs::read(root.join("chats").join("alice").join(&files[0]))
        .await
        .expect("read imported raw JSONL");
    assert_eq!(saved, import_content.as_bytes());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_chat_payload_flattens_chub_jsonl_without_normalizing_messages() {
    let (repository, root) = setup_repository().await;

    let import_path = root.join("chub-import.jsonl");
    let import_content = [
        r#"{"chat_metadata":{"integrity":"chub-import"}}"#,
        r#"{"is_user":false,"mes":{"message":"hello"},"swipes":[{"message":"alt"},{"message":""},{"other":"kept"}]}"#,
    ]
    .join("\n");
    fs::write(&import_path, import_content)
        .await
        .expect("write Chub import file");

    let files = repository
        .import_chat_payload("alice", "Alice", "User", &import_path, "jsonl")
        .await
        .expect("import Chub JSONL");

    let saved_bytes = fs::read(root.join("chats").join("alice").join(&files[0]))
        .await
        .expect("read imported Chub JSONL");
    let saved = crate::jsonl_utils::parse_jsonl_bytes(&saved_bytes).expect("parse Chub import");

    assert_eq!(saved.len(), 2);
    assert_eq!(saved[1].get("mes"), Some(&json!("hello")));
    assert_eq!(saved[1].pointer("/swipes/0"), Some(&json!("alt")));
    assert_eq!(saved[1].pointer("/swipes/1"), Some(&json!({"message": ""})));
    assert!(saved[1].get("name").is_none());
    assert!(saved[1].get("extra").is_none());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_chat_payload_preserves_jsonl_suffix_for_long_character_names() {
    let (repository, root) = setup_repository().await;

    let import_path = root.join("long-import.jsonl");
    let import_content = payload_to_jsonl(&payload_with_integrity("import-long"));
    fs::write(&import_path, import_content)
        .await
        .expect("write long import file");

    let long_display_name = "角色".repeat(130);
    let first = repository
        .import_chat_payload("alice", &long_display_name, "User", &import_path, "jsonl")
        .await
        .expect("first import with long display name");
    let second = repository
        .import_chat_payload("alice", &long_display_name, "User", &import_path, "jsonl")
        .await
        .expect("second import with long display name");

    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 1);
    assert_ne!(first[0], second[0]);
    for file_name in [&first[0], &second[0]] {
        assert!(file_name.ends_with(".jsonl"));
        assert!(file_name.len() <= 255);
        assert!(root.join("chats").join("alice").join(file_name).exists());
    }

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn rename_chat_keeps_raw_header_fields_intact() {
    let (repository, root) = setup_repository().await;
    let payload = vec![
        json!({
            "chat_metadata": {
                "integrity": "rename-a",
            },
            "user_name": "unused",
            "character_name": "unused",
            "custom_header": {
                "keep": true,
            },
        }),
        json!({
            "name": "User",
            "is_user": true,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "hello",
            "extra": {},
        }),
    ];

    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save payload");

    let committed_file_name = repository
        .rename_chat("alice", "session", "session-renamed.jsonl")
        .await
        .expect("rename chat");
    assert_eq!(committed_file_name, "session-renamed");

    let renamed = repository
        .get_chat_payload("alice", "session-renamed")
        .await
        .expect("read renamed payload");
    assert_eq!(
        renamed[0]
            .get("custom_header")
            .and_then(Value::as_object)
            .and_then(|entry| entry.get("keep"))
            .and_then(Value::as_bool),
        Some(true)
    );

    let old = repository.get_chat_payload("alice", "session").await;
    assert!(matches!(old, Err(DomainError::NotFound(_))));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn rename_chat_rejects_empty_sanitized_target_without_fallback() {
    let (repository, root) = setup_repository().await;

    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session",
        &payload_with_integrity("rename-invalid-target"),
        false,
    )
    .await
    .expect("save payload");

    let error = repository
        .rename_chat("alice", "session", "*.jsonl")
        .await
        .expect_err("empty sanitized rename target should fail");

    assert!(
        matches!(error, DomainError::InvalidData(message) if message == "Invalid chat file name")
    );
    assert!(
        root.join("chats")
            .join("alice")
            .join("session.jsonl")
            .exists()
    );
    assert!(!root.join("chats").join("alice").join("chat.jsonl").exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn rename_chat_rejects_existing_target_without_overwrite() {
    let (repository, root) = setup_repository().await;

    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session",
        &payload_with_integrity("rename-source"),
        false,
    )
    .await
    .expect("save source payload");
    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session-renamed",
        &payload_with_integrity("rename-target"),
        false,
    )
    .await
    .expect("save target payload");

    let error = repository
        .rename_chat("alice", "session", "session-renamed")
        .await
        .expect_err("existing target should fail");

    assert!(
        matches!(error, DomainError::InvalidData(message) if message.contains("Chat already exists"))
    );
    assert!(
        root.join("chats")
            .join("alice")
            .join("session.jsonl")
            .exists()
    );
    assert!(
        root.join("chats")
            .join("alice")
            .join("session-renamed.jsonl")
            .exists()
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn rename_group_chat_returns_committed_file_stem() {
    let (repository, root) = setup_repository().await;
    let payload = payload_with_integrity("group-rename-a");

    save_group_chat_payload_from_values(&repository, &root, "group-session", &payload, false)
        .await
        .expect("save group payload");

    let committed_file_name = repository
        .rename_group_chat_payload("group-session", "group-session-renamed.jsonl")
        .await
        .expect("rename group chat");

    assert_eq!(committed_file_name, "group-session-renamed");
    assert!(
        root.join("group chats")
            .join("group-session-renamed.jsonl")
            .exists()
    );
    assert!(
        !root
            .join("group chats")
            .join("group-session.jsonl")
            .exists()
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn rename_group_chat_rejects_existing_target_without_overwrite() {
    let (repository, root) = setup_repository().await;

    save_group_chat_payload_from_values(
        &repository,
        &root,
        "group-session",
        &payload_with_integrity("group-rename-source"),
        false,
    )
    .await
    .expect("save source group payload");
    save_group_chat_payload_from_values(
        &repository,
        &root,
        "group-session-renamed",
        &payload_with_integrity("group-rename-target"),
        false,
    )
    .await
    .expect("save target group payload");

    let error = repository
        .rename_group_chat_payload("group-session", "group-session-renamed")
        .await
        .expect_err("existing target should fail");

    assert!(
        matches!(error, DomainError::InvalidData(message) if message.contains("Group chat already exists"))
    );
    assert!(
        root.join("group chats")
            .join("group-session.jsonl")
            .exists()
    );
    assert!(
        root.join("group chats")
            .join("group-session-renamed.jsonl")
            .exists()
    );

    let _ = fs::remove_dir_all(&root).await;
}
