use super::*;

#[tokio::test]
async fn summary_cache_is_invalidated_after_payload_save() {
    let (repository, root) = setup_repository().await;
    let first_payload = vec![
        json!({
            "chat_metadata": {
                "chat_id_hash": 300,
            },
            "user_name": "User",
            "character_name": "Alice",
        }),
        json!({
            "name": "Alice",
            "is_user": false,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "old message",
            "extra": {},
        }),
    ];
    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session",
        &first_payload,
        false,
    )
    .await
    .expect("save first payload");

    let initial = repository
        .list_chat_summaries(Some("alice"), false)
        .await
        .expect("list summaries");
    assert_eq!(initial[0].preview, "old message");
    let cached_chat = repository
        .get_chat("alice", "session")
        .await
        .expect("prime chat memory cache");
    assert_eq!(cached_chat.messages[0].mes, "old message");

    let updated_payload = vec![
        json!({
            "chat_metadata": {
                "chat_id_hash": 300,
            },
            "user_name": "User",
            "character_name": "Alice",
        }),
        json!({
            "name": "Alice",
            "is_user": false,
            "send_date": "2026-01-02T00:00:00.000Z",
            "mes": "new message",
            "extra": {},
        }),
    ];
    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session",
        &updated_payload,
        true,
    )
    .await
    .expect("save updated payload");

    let refreshed = repository
        .list_chat_summaries(Some("alice"), false)
        .await
        .expect("list refreshed summaries");
    assert_eq!(refreshed[0].preview, "new message");
    let refreshed_chat = repository
        .get_chat("alice", "session")
        .await
        .expect("read chat after commit");
    assert_eq!(refreshed_chat.messages[0].mes, "new message");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn search_cache_is_invalidated_when_new_chat_file_is_saved() {
    let (repository, root) = setup_repository().await;

    let first_payload = vec![
        json!({
            "chat_metadata": {
                "chat_id_hash": 500,
            },
            "user_name": "User",
            "character_name": "Alice",
        }),
        json!({
            "name": "Alice",
            "is_user": false,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "hello world",
            "extra": {},
        }),
    ];
    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session-a",
        &first_payload,
        false,
    )
    .await
    .expect("save first payload");

    let cached_empty = repository
        .search_chats("dragon", Some("alice"))
        .await
        .expect("initial search should succeed");
    assert!(cached_empty.is_empty());

    let second_payload = vec![
        json!({
            "chat_metadata": {
                "chat_id_hash": 501,
            },
            "user_name": "User",
            "character_name": "Alice",
        }),
        json!({
            "name": "Alice",
            "is_user": false,
            "send_date": "2026-01-02T00:00:00.000Z",
            "mes": "a dragon appears",
            "extra": {},
        }),
    ];
    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session-b",
        &second_payload,
        false,
    )
    .await
    .expect("save second payload");

    let refreshed = repository
        .search_chats("dragon", Some("alice"))
        .await
        .expect("search after save should refresh cache");
    assert_eq!(refreshed.len(), 1);
    assert_eq!(refreshed[0].file_name, "session-b.jsonl");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn search_cache_is_invalidated_after_import_chat_payload() {
    let (repository, root) = setup_repository().await;

    let cached_empty = repository
        .search_chats("phoenix", Some("alice"))
        .await
        .expect("initial search should succeed");
    assert!(cached_empty.is_empty());

    let import_path = root.join("import-phoenix.jsonl");
    let import_content = payload_to_jsonl(&[
        json!({
            "chat_metadata": {
                "chat_id_hash": 600,
            },
            "user_name": "User",
            "character_name": "Alice",
        }),
        json!({
            "name": "Alice",
            "is_user": false,
            "send_date": "2026-01-03T00:00:00.000Z",
            "mes": "phoenix rises",
            "extra": {},
        }),
    ]);
    fs::write(&import_path, import_content)
        .await
        .expect("write import source");

    repository
        .import_chat_payload("alice", "Alice", "User", &import_path, "jsonl")
        .await
        .expect("import payload");

    let refreshed = repository
        .search_chats("phoenix", Some("alice"))
        .await
        .expect("search after import should refresh cache");
    assert_eq!(refreshed.len(), 1);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn summary_index_is_persisted_and_reloaded() {
    let (repository, root) = setup_repository().await;

    let payload = vec![
        json!({
            "chat_metadata": {
                "chat_id_hash": 700,
            },
            "user_name": "User",
            "character_name": "Alice",
        }),
        json!({
            "name": "Alice",
            "is_user": false,
            "send_date": "2026-01-04T00:00:00.000Z",
            "mes": "persist me",
            "extra": {},
        }),
    ];
    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save payload");

    let summaries = repository
        .list_chat_summaries(Some("alice"), false)
        .await
        .expect("list summaries");
    assert_eq!(summaries.len(), 1);

    let index_path = root
        .join("user")
        .join("cache")
        .join("chat_summary_index_v1.json");
    assert!(index_path.exists());

    let persisted_text = fs::read_to_string(&index_path)
        .await
        .expect("read persisted index");
    let persisted_json: Value =
        serde_json::from_str(&persisted_text).expect("parse persisted index as json");
    assert_eq!(
        persisted_json
            .get("entries")
            .and_then(Value::as_array)
            .map(|entries| entries.len()),
        Some(1)
    );

    let reloaded_repository = repository_for_root(&root);
    reloaded_repository
        .ensure_directory_exists()
        .await
        .expect("create directories for reloaded repository");

    let reloaded = reloaded_repository
        .list_chat_summaries(Some("alice"), false)
        .await
        .expect("list summaries after reload");
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded[0].preview, "persist me");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_chat_summaries_without_filter_ignores_non_character_directories() {
    let (repository, root) = setup_repository().await;

    let backup_like_dir = root.join("chats").join("backups");
    fs::create_dir_all(&backup_like_dir)
        .await
        .expect("create backup-like directory");
    fs::write(
        backup_like_dir.join("chat_alice_20260218-120000.jsonl"),
        payload_to_jsonl(&payload_with_integrity("backup-a")),
    )
    .await
    .expect("write backup-like chat file");

    let summaries = repository
        .list_chat_summaries(None, false)
        .await
        .expect("list summaries");
    assert!(summaries.is_empty());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_chat_summaries_without_filter_keeps_character_directories_with_cards() {
    let (repository, root) = setup_repository().await;

    let characters_dir = root.join("characters");
    fs::create_dir_all(&characters_dir)
        .await
        .expect("create characters directory");
    fs::write(characters_dir.join("alice.png"), b"")
        .await
        .expect("create character card");

    let payload = payload_with_integrity("normal-a");
    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save normal character chat");

    let summaries = repository
        .list_chat_summaries(None, false)
        .await
        .expect("list summaries");

    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].file_name, "session.jsonl");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_recent_chat_summaries_ranks_by_last_message_date_not_file_mtime() {
    let (repository, root) = setup_repository().await;
    let characters_dir = root.join("characters");
    fs::create_dir_all(&characters_dir)
        .await
        .expect("create characters directory");
    fs::write(characters_dir.join("alice.png"), b"")
        .await
        .expect("create alice card");

    let newer_payload = payload_with_message(
        "recent-newer-date",
        "2026-01-03T00:00:00.000Z",
        "newer date",
        "Alice",
    );
    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session-newer-date",
        &newer_payload,
        false,
    )
    .await
    .expect("save newer-date chat");

    let newer_path = root
        .join("chats")
        .join("alice")
        .join("session-newer-date.jsonl");
    let older_path = root
        .join("chats")
        .join("alice")
        .join("session-newer-mtime.jsonl");
    let older_payload = payload_with_message(
        "recent-older-date",
        "2026-01-01T00:00:00.000Z",
        "older date",
        "Alice",
    );
    for _ in 0..50 {
        save_chat_payload_from_values(
            &repository,
            &root,
            "alice",
            "session-newer-mtime",
            &older_payload,
            false,
        )
        .await
        .expect("save newer-mtime chat");

        if modified_millis(&older_path).await > modified_millis(&newer_path).await {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        modified_millis(&older_path).await > modified_millis(&newer_path).await,
        "test precondition: older send_date file must have newer mtime"
    );

    let results = repository
        .list_recent_chat_summaries(None, false, 1, &[])
        .await
        .expect("list recent summaries");

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].file_name, "session-newer-date.jsonl");

    let index_path = root
        .join("user")
        .join("cache")
        .join("chat_summary_index_v1.json");
    let parsed: Value = serde_json::from_str(
        &fs::read_to_string(&index_path)
            .await
            .expect("read summary index"),
    )
    .expect("parse summary index");
    assert_eq!(
        parsed
            .get("entries")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1)
    );
    assert_eq!(
        parsed
            .get("stats_entries")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1)
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_recent_chat_summaries_ignores_root_chats_without_character_identity() {
    let (repository, root) = setup_repository().await;
    let characters_dir = root.join("characters");
    fs::create_dir_all(&characters_dir)
        .await
        .expect("create characters directory");
    fs::write(characters_dir.join("alice.png"), b"")
        .await
        .expect("create alice card");

    let character_payload = payload_with_message(
        "recent-character",
        "2026-01-01T00:00:00.000Z",
        "character",
        "Alice",
    );
    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "character-session",
        &character_payload,
        false,
    )
    .await
    .expect("save character chat");

    let root_payload =
        payload_with_message("recent-root", "2026-01-03T00:00:00.000Z", "root", "Root");
    fs::write(
        root.join("chats").join("root-session.jsonl"),
        payload_to_jsonl(&root_payload),
    )
    .await
    .expect("write root chat");

    let results = repository
        .list_recent_chat_summaries(None, false, 1, &[])
        .await
        .expect("list recent summaries");

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].file_name, "character-session.jsonl");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_recent_chat_summaries_zero_limit_skips_unpinned_stats() {
    let (repository, root) = setup_repository().await;
    let characters_dir = root.join("characters");
    fs::create_dir_all(&characters_dir)
        .await
        .expect("create characters directory");
    fs::write(characters_dir.join("alice.png"), b"")
        .await
        .expect("create alice card");

    let payload = payload_with_message("recent-zero", "2026-01-01T00:00:00.000Z", "zero", "Alice");
    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save chat");

    let results = repository
        .list_recent_chat_summaries(None, false, 0, &[])
        .await
        .expect("list recent summaries");

    assert!(results.is_empty());
    assert!(
        !root
            .join("user")
            .join("cache")
            .join("chat_summary_index_v1.json")
            .exists()
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_recent_chat_summaries_limits_results_and_keeps_pinned() {
    let (repository, root) = setup_repository().await;
    let characters_dir = root.join("characters");
    fs::create_dir_all(&characters_dir)
        .await
        .expect("create characters directory");
    fs::write(characters_dir.join("alice.png"), b"")
        .await
        .expect("create alice card");
    fs::write(characters_dir.join("bob.png"), b"")
        .await
        .expect("create bob card");

    let old_payload =
        payload_with_message("recent-old", "2026-01-01T00:00:00.000Z", "old", "Alice");
    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session-old",
        &old_payload,
        false,
    )
    .await
    .expect("save old chat");

    let mid_payload =
        payload_with_message("recent-mid", "2026-01-02T00:00:00.000Z", "mid", "Alice");
    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session-mid",
        &mid_payload,
        false,
    )
    .await
    .expect("save middle chat");

    let new_payload = payload_with_message("recent-new", "2026-01-03T00:00:00.000Z", "new", "Bob");
    save_chat_payload_from_values(
        &repository,
        &root,
        "bob",
        "session-new",
        &new_payload,
        false,
    )
    .await
    .expect("save new chat");

    let pinned = vec![PinnedCharacterChat {
        character_name: "alice".to_string(),
        file_name: "session-old".to_string(),
    }];
    let results = repository
        .list_recent_chat_summaries(None, false, 2, &pinned)
        .await
        .expect("list recent summaries");

    assert_eq!(results.len(), 2);
    assert!(
        results
            .iter()
            .any(|entry| entry.file_name == "session-old.jsonl")
    );
    assert!(
        results
            .iter()
            .any(|entry| entry.file_name == "session-new.jsonl")
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_recent_chat_summaries_preserves_upstream_spacing_in_pinned_keys() {
    let (repository, root) = setup_repository().await;
    let characters_dir = root.join("characters");
    fs::create_dir_all(&characters_dir)
        .await
        .expect("create characters directory");
    fs::write(characters_dir.join("alice.png"), b"")
        .await
        .expect("create alice card");

    let plain_payload =
        payload_with_message("recent-plain", "2026-01-01T00:00:00.000Z", "plain", "Alice");
    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        "session",
        &plain_payload,
        false,
    )
    .await
    .expect("save plain chat");

    let spaced_payload = payload_with_message(
        "recent-spaced",
        "2026-01-02T00:00:00.000Z",
        "spaced",
        "Alice",
    );
    save_chat_payload_from_values(
        &repository,
        &root,
        "alice",
        " session",
        &spaced_payload,
        false,
    )
    .await
    .expect("save spaced chat");

    let pinned = vec![PinnedCharacterChat {
        character_name: "alice".to_string(),
        file_name: " session".to_string(),
    }];
    let results = repository
        .list_recent_chat_summaries(None, false, 1, &pinned)
        .await
        .expect("list recent summaries");

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].file_name, " session.jsonl");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_recent_group_chat_summaries_ranks_by_last_message_date_not_file_mtime() {
    let (repository, root) = setup_repository().await;

    let newer_payload = payload_with_message(
        "group-recent-newer-date",
        "2026-01-03T00:00:00.000Z",
        "newer date",
        "Group",
    );
    save_group_chat_payload_from_values(
        &repository,
        &root,
        "group-newer-date",
        &newer_payload,
        false,
    )
    .await
    .expect("save newer-date group chat");

    let newer_path = root.join("group chats").join("group-newer-date.jsonl");
    let older_path = root.join("group chats").join("group-newer-mtime.jsonl");
    let older_payload = payload_with_message(
        "group-recent-older-date",
        "2026-01-01T00:00:00.000Z",
        "older date",
        "Group",
    );
    for _ in 0..50 {
        save_group_chat_payload_from_values(
            &repository,
            &root,
            "group-newer-mtime",
            &older_payload,
            false,
        )
        .await
        .expect("save newer-mtime group chat");

        if modified_millis(&older_path).await > modified_millis(&newer_path).await {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        modified_millis(&older_path).await > modified_millis(&newer_path).await,
        "test precondition: older send_date group file must have newer mtime"
    );

    let results = repository
        .list_recent_group_chat_summaries(None, false, 1, &[])
        .await
        .expect("list recent group summaries");

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].file_name, "group-newer-date.jsonl");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_recent_group_chat_summaries_limits_results_and_keeps_pinned() {
    let (repository, root) = setup_repository().await;

    let old_group_payload = payload_with_message(
        "group-recent-old",
        "2026-01-01T00:00:00.000Z",
        "old group",
        "Group",
    );
    save_group_chat_payload_from_values(&repository, &root, "group-old", &old_group_payload, false)
        .await
        .expect("save old group chat");

    let new_group_payload = payload_with_message(
        "group-recent-new",
        "2026-01-03T00:00:00.000Z",
        "new group",
        "Group",
    );
    save_group_chat_payload_from_values(&repository, &root, "group-new", &new_group_payload, false)
        .await
        .expect("save new group chat");

    let pinned = vec![PinnedGroupChat {
        chat_id: "group-old".to_string(),
    }];
    let results = repository
        .list_recent_group_chat_summaries(None, false, 2, &pinned)
        .await
        .expect("list recent group summaries");

    assert_eq!(results.len(), 2);
    assert!(
        results
            .iter()
            .any(|entry| entry.file_name == "group-old.jsonl")
    );
    assert!(
        results
            .iter()
            .any(|entry| entry.file_name == "group-new.jsonl")
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_recent_group_chat_summaries_preserves_upstream_spacing_in_pinned_keys() {
    let (repository, root) = setup_repository().await;

    let plain_payload = payload_with_message(
        "group-recent-plain",
        "2026-01-01T00:00:00.000Z",
        "plain group",
        "Group",
    );
    save_group_chat_payload_from_values(&repository, &root, "group", &plain_payload, false)
        .await
        .expect("save plain group chat");

    let spaced_payload = payload_with_message(
        "group-recent-spaced",
        "2026-01-02T00:00:00.000Z",
        "spaced group",
        "Group",
    );
    save_group_chat_payload_from_values(&repository, &root, " group", &spaced_payload, false)
        .await
        .expect("save spaced group chat");

    let pinned = vec![PinnedGroupChat {
        chat_id: " group".to_string(),
    }];
    let results = repository
        .list_recent_group_chat_summaries(None, false, 1, &pinned)
        .await
        .expect("list recent group summaries");

    assert_eq!(results.len(), 1);
    assert_eq!(results[0].file_name, " group.jsonl");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn recent_summary_skips_fingerprint_and_search_builds_it_lazily() {
    let (repository, root) = setup_repository().await;

    let payload = payload_with_message(
        "lazy-fingerprint",
        "2026-01-05T00:00:00.000Z",
        "dragon keyword",
        "Alice",
    );
    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save payload");

    let recent = repository
        .list_recent_chat_summaries(Some("alice"), false, 1, &[])
        .await
        .expect("list recent summaries");
    assert_eq!(recent.len(), 1);

    let index_path = root
        .join("user")
        .join("cache")
        .join("chat_summary_index_v1.json");
    let index_before_search = fs::read_to_string(&index_path)
        .await
        .expect("read summary index after recent list");
    let parsed_before: Value =
        serde_json::from_str(&index_before_search).expect("parse summary index before search");
    let before_entries = parsed_before
        .get("entries")
        .and_then(Value::as_array)
        .expect("entries should exist");
    assert_eq!(before_entries.len(), 1);
    assert!(
        before_entries[0]
            .get("fingerprint")
            .map(Value::is_null)
            .unwrap_or(true),
        "recent listing should not materialize fingerprint"
    );

    let search = repository
        .search_chats("dragon", Some("alice"))
        .await
        .expect("search chats");
    assert_eq!(search.len(), 1);

    let index_after_search = fs::read_to_string(&index_path)
        .await
        .expect("read summary index after search");
    let parsed_after: Value =
        serde_json::from_str(&index_after_search).expect("parse summary index after search");
    let after_entries = parsed_after
        .get("entries")
        .and_then(Value::as_array)
        .expect("entries should exist");
    assert_eq!(after_entries.len(), 1);
    assert!(
        after_entries[0]
            .get("fingerprint")
            .is_some_and(|value| !value.is_null()),
        "search should materialize fingerprint lazily"
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn empty_character_search_uses_summary_without_fingerprint() {
    let (repository, root) = setup_repository().await;

    let payload = payload_with_message(
        "empty-search-character",
        "2026-01-05T00:00:00.000Z",
        "dragon keyword",
        "Alice",
    );
    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save payload");

    let results = repository
        .search_chats("   ", Some("alice"))
        .await
        .expect("empty search should list summaries");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].file_name, "session.jsonl");

    let index_path = root
        .join("user")
        .join("cache")
        .join("chat_summary_index_v1.json");
    let index_after_empty_search = fs::read_to_string(&index_path)
        .await
        .expect("read summary index after empty search");
    let parsed: Value =
        serde_json::from_str(&index_after_empty_search).expect("parse summary index");
    let entries = parsed
        .get("entries")
        .and_then(Value::as_array)
        .expect("entries should exist");
    assert_eq!(entries.len(), 1);
    assert!(
        entries[0]
            .get("fingerprint")
            .map(Value::is_null)
            .unwrap_or(true),
        "empty search should not materialize fingerprint"
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn empty_group_search_uses_summary_without_fingerprint() {
    let (repository, root) = setup_repository().await;

    let payload = payload_with_message(
        "empty-search-group",
        "2026-01-05T00:00:00.000Z",
        "dragon keyword",
        "Group",
    );
    save_group_chat_payload_from_values(&repository, &root, "group-session", &payload, false)
        .await
        .expect("save group payload");

    let chat_ids = vec!["group-session".to_string()];
    let results = repository
        .search_group_chats("", Some(&chat_ids))
        .await
        .expect("empty group search should list summaries");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].file_name, "group-session.jsonl");

    let index_path = root
        .join("user")
        .join("cache")
        .join("chat_summary_index_v1.json");
    let index_after_empty_search = fs::read_to_string(&index_path)
        .await
        .expect("read summary index after empty group search");
    let parsed: Value =
        serde_json::from_str(&index_after_empty_search).expect("parse summary index");
    let entries = parsed
        .get("entries")
        .and_then(Value::as_array)
        .expect("entries should exist");
    assert_eq!(entries.len(), 1);
    assert!(
        entries[0]
            .get("fingerprint")
            .map(Value::is_null)
            .unwrap_or(true),
        "empty group search should not materialize fingerprint"
    );

    let _ = fs::remove_dir_all(&root).await;
}
