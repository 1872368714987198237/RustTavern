use super::*;

#[tokio::test]
async fn chat_payload_bytes_roundtrip_and_path() {
    let (repository, root) = setup_repository().await;

    let raw_payload = payload_to_jsonl(&payload_with_integrity("bytes-a"));
    let source = root.join("chat-source.jsonl");
    fs::write(&source, &raw_payload)
        .await
        .expect("write chat source payload");
    commit_character_payload_file(&repository, "alice", "session", &source, false)
        .await
        .expect("save payload from source file");

    let loaded_bytes = repository
        .get_chat_payload_bytes("alice", "session")
        .await
        .expect("load raw payload bytes");
    assert_eq!(loaded_bytes, raw_payload.as_bytes());

    let payload_path = repository
        .get_chat_payload_path("alice", "session")
        .await
        .expect("get payload path");
    assert!(payload_path.exists());
    assert_eq!(
        payload_path.file_name().and_then(|name| name.to_str()),
        Some("session.jsonl")
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn chat_commit_sanitizes_windows_unsafe_path_segments() {
    let (repository, root) = setup_repository().await;

    let character_name = "ali:ce";
    let file_name = "session:2026/02*21?";
    let raw_payload = payload_to_jsonl(&payload_with_integrity("bytes-safe-path"));
    let source = root.join("unsafe-path-source.jsonl");
    fs::write(&source, &raw_payload)
        .await
        .expect("write unsafe chat payload source");

    commit_character_payload_file(&repository, character_name, file_name, &source, false)
        .await
        .expect("save payload from source file with unsafe path segments");

    let expected_path = root
        .join("chats")
        .join(sanitize_filename(character_name))
        .join(format!("{}.jsonl", sanitize_filename(file_name)));
    assert!(expected_path.exists());

    let loaded_bytes = repository
        .get_chat_payload_bytes(character_name, file_name)
        .await
        .expect("load raw payload bytes via unsanitized identifiers");
    assert_eq!(loaded_bytes, raw_payload.as_bytes());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn chat_commit_preserves_unicode_and_upstream_spacing() {
    let (repository, root) = setup_repository().await;

    let character_name = "角色";
    let file_name = " 中文会话 .jsonl";
    let raw_payload = payload_to_jsonl(&payload_with_integrity("unicode-file-name"));
    let source = root.join("unicode-chat-source.jsonl");
    fs::write(&source, &raw_payload)
        .await
        .expect("write unicode chat payload source");

    commit_character_payload_file(&repository, character_name, file_name, &source, false)
        .await
        .expect("save payload with unicode chat file name");

    let expected_path = root
        .join("chats")
        .join(sanitize_filename(character_name))
        .join(" 中文会话 .jsonl");
    assert!(expected_path.exists());
    assert!(
        !root
            .join("chats")
            .join(sanitize_filename(character_name))
            .join("中文会话.jsonl")
            .exists()
    );

    let loaded_bytes = repository
        .get_chat_payload_bytes(character_name, " 中文会话 ")
        .await
        .expect("load unicode chat payload bytes");
    assert_eq!(loaded_bytes, raw_payload.as_bytes());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn chat_commit_keeps_uppercase_jsonl_as_stem_text() {
    let (repository, root) = setup_repository().await;

    let raw_payload = payload_to_jsonl(&payload_with_integrity("uppercase-jsonl-stem"));
    let source = root.join("uppercase-jsonl-source.jsonl");
    fs::write(&source, &raw_payload)
        .await
        .expect("write uppercase jsonl chat payload source");

    commit_character_payload_file(&repository, "alice", "Story.JSONL", &source, false)
        .await
        .expect("save payload with uppercase JSONL in stem");

    assert!(
        root.join("chats")
            .join("alice")
            .join("Story.JSONL.jsonl")
            .exists()
    );
    assert!(
        !root
            .join("chats")
            .join("alice")
            .join("Story.jsonl")
            .exists()
    );

    let loaded_bytes = repository
        .get_chat_payload_bytes("alice", "Story.JSONL")
        .await
        .expect("load uppercase JSONL stem payload bytes");
    assert_eq!(loaded_bytes, raw_payload.as_bytes());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn legacy_hash_truncated_chat_dir_is_read_through_alias() {
    let (repository, root) = setup_repository().await;

    let characters_dir = root.join("characters");
    fs::create_dir_all(&characters_dir)
        .await
        .expect("create characters directory");
    fs::write(characters_dir.join("Alice#1.png"), b"")
        .await
        .expect("create exact character card");

    let legacy_dir = root.join("chats").join("Alice");
    fs::create_dir_all(&legacy_dir)
        .await
        .expect("create legacy chat dir");
    let raw_payload = payload_to_jsonl(&payload_with_integrity("legacy-hash"));
    fs::write(legacy_dir.join("session.jsonl"), &raw_payload)
        .await
        .expect("write legacy chat payload");

    let loaded = repository
        .get_chat_payload_bytes("Alice#1", "session")
        .await
        .expect("read legacy payload through exact identity");
    assert_eq!(loaded, raw_payload.as_bytes());

    let aliases = fs::read_to_string(root.join("user").join("cache").join("chat_aliases_v1.json"))
        .await
        .expect("read alias file");
    assert!(aliases.contains("\"Alice#1\""));
    assert!(aliases.contains("\"dir\": \"Alice\""));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn legacy_alias_keeps_new_saves_in_existing_physical_dir() {
    let (repository, root) = setup_repository().await;

    let legacy_dir = root.join("chats").join("Alice");
    fs::create_dir_all(&legacy_dir)
        .await
        .expect("create legacy chat dir");
    fs::write(
        legacy_dir.join("session.jsonl"),
        payload_to_jsonl(&payload_with_integrity("legacy-save-a")),
    )
    .await
    .expect("write legacy payload");

    let raw_payload = payload_to_jsonl(&payload_with_integrity("legacy-save-b"));
    let source = root.join("legacy-save-source.jsonl");
    fs::write(&source, &raw_payload)
        .await
        .expect("write new payload source");

    commit_character_payload_file(&repository, "Alice#1", "followup", &source, false)
        .await
        .expect("save through exact identity into legacy dir");

    assert!(legacy_dir.join("followup.jsonl").exists());
    assert!(
        !root
            .join("chats")
            .join("Alice#1")
            .join("followup.jsonl")
            .exists()
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn legacy_percent_decoded_basename_dir_is_read_for_exact_stem() {
    let (repository, root) = setup_repository().await;

    let legacy_dir = root.join("chats").join("B");
    fs::create_dir_all(&legacy_dir)
        .await
        .expect("create legacy decoded basename dir");
    fs::write(
        legacy_dir.join("session.jsonl"),
        payload_to_jsonl(&payload_with_integrity("legacy-percent")),
    )
    .await
    .expect("write decoded basename payload");

    let summaries = repository
        .list_chat_summaries(Some("Alice%2FB"), false)
        .await
        .expect("list summaries through decoded legacy alias");
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].character_name, "Alice%2FB");
    assert_eq!(summaries[0].file_name, "session.jsonl");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn alias_store_merges_concurrent_repository_instances() {
    let (repository_a, root) = setup_repository().await;
    let repository_b = repository_for_root(&root);
    repository_b
        .ensure_directory_exists()
        .await
        .expect("create second repository dirs");

    let _ = repository_b
        .get_chat_payload_bytes("Warm#1", "missing")
        .await
        .expect_err("warm stale alias store without writing");

    for (dir_name, integrity) in [("Alice", "alias-merge-a"), ("Bob", "alias-merge-b")] {
        let legacy_dir = root.join("chats").join(dir_name);
        fs::create_dir_all(&legacy_dir)
            .await
            .expect("create legacy chat dir");
        fs::write(
            legacy_dir.join("session.jsonl"),
            payload_to_jsonl(&payload_with_integrity(integrity)),
        )
        .await
        .expect("write legacy payload");
    }

    repository_a
        .get_chat_payload_bytes("Alice#1", "session")
        .await
        .expect("repository A writes first alias");
    repository_b
        .get_chat_payload_bytes("Bob#1", "session")
        .await
        .expect("repository B merges existing alias before writing");

    let aliases = fs::read_to_string(root.join("user").join("cache").join("chat_aliases_v1.json"))
        .await
        .expect("read alias file");
    assert!(aliases.contains("\"Alice#1\""));
    assert!(aliases.contains("\"dir\": \"Alice\""));
    assert!(aliases.contains("\"Bob#1\""));
    assert!(aliases.contains("\"dir\": \"Bob\""));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn shared_alias_store_serializes_concurrent_repository_writes() {
    let root = unique_temp_root();
    let chat_aliases = new_shared_chat_alias_store_for_user_dir(&root);
    let repository_a = FileChatRepository::with_chat_aliases(
        root.join("characters"),
        root.join("chats"),
        root.join("group chats"),
        root.join("backups"),
        chat_aliases.clone(),
    );
    let repository_b = FileChatRepository::with_chat_aliases(
        root.join("characters"),
        root.join("chats"),
        root.join("group chats"),
        root.join("backups"),
        chat_aliases,
    );

    repository_a
        .ensure_directory_exists()
        .await
        .expect("create shared repository dirs");

    for (dir_name, integrity) in [("Alice", "shared-alias-a"), ("Bob", "shared-alias-b")] {
        let legacy_dir = root.join("chats").join(dir_name);
        fs::create_dir_all(&legacy_dir)
            .await
            .expect("create legacy chat dir");
        fs::write(
            legacy_dir.join("session.jsonl"),
            payload_to_jsonl(&payload_with_integrity(integrity)),
        )
        .await
        .expect("write legacy payload");
    }

    let (loaded_a, loaded_b) = tokio::try_join!(
        repository_a.get_chat_payload_bytes("Alice#1", "session"),
        repository_b.get_chat_payload_bytes("Bob#1", "session")
    )
    .expect("shared alias store writes both aliases");
    assert_eq!(
        loaded_a,
        payload_to_jsonl(&payload_with_integrity("shared-alias-a")).as_bytes()
    );
    assert_eq!(
        loaded_b,
        payload_to_jsonl(&payload_with_integrity("shared-alias-b")).as_bytes()
    );

    let aliases = fs::read_to_string(root.join("user").join("cache").join("chat_aliases_v1.json"))
        .await
        .expect("read alias file");
    assert!(aliases.contains("\"Alice#1\""));
    assert!(aliases.contains("\"dir\": \"Alice\""));
    assert!(aliases.contains("\"Bob#1\""));
    assert!(aliases.contains("\"dir\": \"Bob\""));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn legacy_candidate_does_not_steal_an_existing_character_dir() {
    let (repository, root) = setup_repository().await;

    let characters_dir = root.join("characters");
    fs::create_dir_all(&characters_dir)
        .await
        .expect("create characters directory");
    fs::write(characters_dir.join("Alice.png"), b"")
        .await
        .expect("create legacy candidate character card");
    fs::write(characters_dir.join("Alice#1.png"), b"")
        .await
        .expect("create exact character card");

    let legacy_dir = root.join("chats").join("Alice");
    fs::create_dir_all(&legacy_dir)
        .await
        .expect("create candidate chat dir");
    fs::write(
        legacy_dir.join("session.jsonl"),
        payload_to_jsonl(&payload_with_integrity("legacy-conflict")),
    )
    .await
    .expect("write candidate payload");

    let error = repository
        .get_chat_payload_bytes("Alice#1", "session")
        .await
        .expect_err("conflicting legacy candidate should not be used");
    assert!(matches!(error, DomainError::NotFound(_)));
    assert!(
        !root
            .join("user")
            .join("cache")
            .join("chat_aliases_v1.json")
            .exists()
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn chat_commit_rejects_chat_file_names_that_sanitize_to_empty() {
    let (repository, root) = setup_repository().await;

    let raw_payload = payload_to_jsonl(&payload_with_integrity("invalid-file-name"));
    let source = root.join("invalid-chat-name-source.jsonl");
    fs::write(&source, &raw_payload)
        .await
        .expect("write invalid chat payload source");

    let error = commit_character_payload_file(&repository, "alice", "*.jsonl", &source, false)
        .await
        .expect_err("empty sanitized chat file name should fail");

    assert!(
        matches!(error, DomainError::InvalidData(message) if message == "Invalid chat file name")
    );
    assert!(!root.join("chats").join("alice").join("chat.jsonl").exists());
    assert!(!root.join("chats").join("alice").join(".jsonl").exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn chat_commit_rejects_names_that_lose_jsonl_suffix_after_truncation() {
    let (repository, root) = setup_repository().await;

    let raw_payload = payload_to_jsonl(&payload_with_integrity("truncated-extension"));
    let source = root.join("truncated-extension-source.jsonl");
    fs::write(&source, &raw_payload)
        .await
        .expect("write chat payload source");

    let overlong_file_name = "a".repeat(250);
    let error =
        commit_character_payload_file(&repository, "alice", &overlong_file_name, &source, false)
            .await
            .expect_err("chat file name must keep a complete jsonl suffix");

    assert!(
        matches!(error, DomainError::InvalidData(message) if message == "Invalid chat file name")
    );
    assert!(!root.join("chats").join("alice").exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn chat_commit_enforces_integrity() {
    let (repository, root) = setup_repository().await;

    let source_a = root.join("source-a.jsonl");
    let payload_a = payload_to_jsonl(&payload_with_integrity("path-a"));
    fs::write(&source_a, &payload_a)
        .await
        .expect("write first source payload");

    commit_character_payload_file(&repository, "alice", "session", &source_a, false)
        .await
        .expect("save payload from source file");

    let source_b = root.join("source-b.jsonl");
    let payload_b = payload_to_jsonl(&payload_with_integrity("path-b"));
    fs::write(&source_b, &payload_b)
        .await
        .expect("write second source payload");

    let error = commit_character_payload_file(&repository, "alice", "session", &source_b, false)
        .await
        .expect_err("save should fail on integrity mismatch");
    assert!(matches!(error, DomainError::InvalidData(message) if message == "integrity"));

    commit_character_payload_file(&repository, "alice", "session", &source_b, true)
        .await
        .expect("forced save should bypass integrity check");

    let loaded_bytes = repository
        .get_chat_payload_bytes("alice", "session")
        .await
        .expect("load chat payload bytes");
    assert_eq!(loaded_bytes, payload_b.as_bytes());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn chat_commit_rejects_missing_integrity_when_existing_has_one() {
    let (repository, root) = setup_repository().await;

    let source_a = root.join("source-with-integrity.jsonl");
    let payload_a = payload_to_jsonl(&payload_with_integrity("path-a"));
    fs::write(&source_a, &payload_a)
        .await
        .expect("write source payload with integrity");

    commit_character_payload_file(&repository, "alice", "session", &source_a, false)
        .await
        .expect("save payload from source file");

    let source_b = root.join("source-without-integrity.jsonl");
    let payload_b = payload_to_jsonl(&payload_without_integrity());
    fs::write(&source_b, &payload_b)
        .await
        .expect("write source payload without integrity");

    let error = commit_character_payload_file(&repository, "alice", "session", &source_b, false)
        .await
        .expect_err("save should fail when incoming integrity is missing");
    assert!(matches!(error, DomainError::InvalidData(message) if message == "integrity"));

    commit_character_payload_file(&repository, "alice", "session", &source_b, true)
        .await
        .expect("forced save should bypass missing integrity check");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn concurrent_chat_commits_publish_only_complete_payloads() {
    let (repository, root) = setup_repository().await;
    let repository = Arc::new(repository);
    let payload_a = payload_to_jsonl(&payload_with_message(
        "path-concurrent",
        "2026-01-01T00:00:00.000Z",
        "concurrent-a",
        "Assistant",
    ));
    let payload_b = payload_to_jsonl(&payload_with_message(
        "path-concurrent",
        "2026-01-01T00:00:00.000Z",
        "concurrent-b",
        "Assistant",
    ));
    let target = character_target("alice", "session");
    let session_a = repository
        .begin(target.clone(), false, None)
        .await
        .expect("begin concurrent a");
    let session_b = repository
        .begin(target, false, None)
        .await
        .expect("begin concurrent b");
    repository
        .append(&session_a.session_id, 0, payload_a.as_bytes())
        .await
        .expect("stage concurrent a");
    repository
        .append(&session_b.session_id, 0, payload_b.as_bytes())
        .await
        .expect("stage concurrent b");

    let barrier = Arc::new(Barrier::new(3));
    let repository_a = Arc::clone(&repository);
    let repository_b = Arc::clone(&repository);
    let barrier_a = Arc::clone(&barrier);
    let barrier_b = Arc::clone(&barrier);
    let size_a = payload_a.len() as u64;
    let size_b = payload_b.len() as u64;

    let save_a = tokio::spawn(async move {
        barrier_a.wait().await;
        repository_a.finish(&session_a.session_id, size_a).await
    });
    let save_b = tokio::spawn(async move {
        barrier_b.wait().await;
        repository_b.finish(&session_b.session_id, size_b).await
    });
    barrier.wait().await;

    let result_a = save_a.await.expect("join concurrent save a");
    let result_b = save_b.await.expect("join concurrent save b");
    assert!(result_a.is_ok(), "first concurrent save should succeed");
    assert!(result_b.is_ok(), "second concurrent save should succeed");

    let loaded_bytes = repository
        .get_chat_payload_bytes("alice", "session")
        .await
        .expect("load concurrent payload bytes");
    assert!(
        loaded_bytes == payload_a.as_bytes() || loaded_bytes == payload_b.as_bytes(),
        "final payload should match one completed save"
    );

    let _ = fs::remove_dir_all(&root).await;
}
