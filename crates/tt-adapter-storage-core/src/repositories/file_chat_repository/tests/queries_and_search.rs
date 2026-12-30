use super::*;

#[tokio::test]
async fn calculate_character_chat_stats_uses_last_message_send_date() {
    let (repository, root) = setup_repository().await;
    let older = payload_with_message("stats-old", "2026-01-01T00:00:00.000Z", "older", "alice");
    let newer = payload_with_message("stats-new", "2026-01-03T00:00:00.000Z", "newer", "alice");

    save_chat_payload_from_values(&repository, &root, "alice", "older", &older, false)
        .await
        .expect("save older payload");
    save_chat_payload_from_values(&repository, &root, "alice", "newer", &newer, false)
        .await
        .expect("save newer payload");

    let (chat_size, date_last_chat) = repository
        .calculate_character_chat_stats("alice")
        .await
        .expect("calculate chat stats");

    assert!(chat_size > 0);
    assert_eq!(date_last_chat, timestamp_millis("2026-01-03T00:00:00.000Z"));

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
        Some(0)
    );
    assert_eq!(
        parsed
            .get("stats_entries")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(2)
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn calculate_character_chat_stats_counts_jsonl_files_only() {
    let (repository, root) = setup_repository().await;
    let payload = payload_with_message("stats-size", "2026-01-01T00:00:00.000Z", "hello", "alice");

    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save payload");

    let chat_dir = root.join("chats").join("alice");
    let jsonl_size = fs::metadata(chat_dir.join("session.jsonl"))
        .await
        .expect("read jsonl metadata")
        .len();
    fs::write(chat_dir.join("sidecar.txt"), vec![b'x'; 4096])
        .await
        .expect("write sidecar");

    let (chat_size, _) = repository
        .calculate_character_chat_stats("alice")
        .await
        .expect("calculate chat stats");

    assert_eq!(chat_size, jsonl_size);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_chat_summaries_returns_streamed_metadata() {
    let (repository, root) = setup_repository().await;
    let payload = vec![
        json!({
            "chat_metadata": {
                "integrity": "summary-a",
                "chat_id_hash": 42,
                "custom": "value",
            },
            "user_name": "unused",
            "character_name": "unused",
        }),
        json!({
            "name": "User",
            "is_user": true,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "hello there",
            "extra": {},
        }),
        json!({
            "name": "Alice",
            "is_user": false,
            "send_date": "2026-01-02T00:00:00.000Z",
            "mes": "latest response",
            "extra": {},
        }),
    ];

    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save payload");

    let summaries = repository
        .list_chat_summaries(Some("alice"), true)
        .await
        .expect("list chat summaries");
    assert_eq!(summaries.len(), 1);
    let summary = &summaries[0];
    assert_eq!(summary.character_name, "alice");
    assert_eq!(summary.file_name, "session.jsonl");
    assert_eq!(summary.message_count, 2);
    assert_eq!(summary.preview, "latest response");
    assert_eq!(summary.chat_id.as_deref(), Some("42"));
    assert_eq!(
        summary
            .chat_metadata
            .as_ref()
            .and_then(|meta| meta.get("custom"))
            .and_then(Value::as_str),
        Some("value")
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_chat_summaries_counts_large_crlf_jsonl_without_fingerprint() {
    let (repository, root) = setup_repository().await;

    let chat_dir = root.join("chats").join("alice");
    fs::create_dir_all(&chat_dir)
        .await
        .expect("create character chat dir");

    let header = json!({
        "chat_metadata": {
            "integrity": "large-summary",
            "chat_id_hash": 77,
        },
        "user_name": "unused",
        "character_name": "unused",
    });
    let large_middle_message = json!({
        "name": "User",
        "is_user": true,
        "send_date": "2026-01-01T00:00:00.000Z",
        "mes": "x".repeat(70_000),
        "extra": {},
    });
    let tail_message = json!({
        "name": "Alice",
        "is_user": false,
        "send_date": "2026-01-02T00:00:00.000Z",
        "mes": "tail response",
        "extra": {},
    });

    let raw_jsonl = [
        serde_json::to_string(&header).expect("serialize header"),
        String::new(),
        serde_json::to_string(&large_middle_message).expect("serialize large message"),
        "   \t".to_string(),
        serde_json::to_string(&tail_message).expect("serialize tail message"),
    ]
    .join("\r\n");
    fs::write(chat_dir.join("session.jsonl"), raw_jsonl)
        .await
        .expect("write raw crlf jsonl");

    let summaries = repository
        .list_chat_summaries(Some("alice"), true)
        .await
        .expect("list chat summaries");

    assert_eq!(summaries.len(), 1);
    let summary = &summaries[0];
    assert_eq!(summary.character_name, "alice");
    assert_eq!(summary.file_name, "session.jsonl");
    assert_eq!(summary.message_count, 2);
    assert_eq!(summary.preview, "tail response");
    assert_eq!(summary.chat_id.as_deref(), Some("77"));

    let index_path = root
        .join("user")
        .join("cache")
        .join("chat_summary_index_v1.json");
    let index_after_summary = fs::read_to_string(&index_path)
        .await
        .expect("read summary index after summary list");
    let parsed: Value = serde_json::from_str(&index_after_summary).expect("parse summary index");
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
        "summary listing should not materialize fingerprint"
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn search_group_chats_respects_query_and_chat_filter() {
    let (repository, root) = setup_repository().await;

    let group_one = vec![
        json!({
            "chat_metadata": {
                "chat_id_hash": 100,
            },
            "user_name": "User",
            "character_name": "unused",
        }),
        json!({
            "name": "Narrator",
            "is_user": false,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "dragon appears",
            "extra": {},
        }),
    ];
    let group_two = vec![
        json!({
            "chat_metadata": {
                "chat_id_hash": 101,
            },
            "user_name": "User",
            "character_name": "unused",
        }),
        json!({
            "name": "Narrator",
            "is_user": false,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "unicorn appears",
            "extra": {},
        }),
    ];

    save_group_chat_payload_from_values(&repository, &root, "group-one", &group_one, false)
        .await
        .expect("save group one");
    save_group_chat_payload_from_values(&repository, &root, "group-two", &group_two, false)
        .await
        .expect("save group two");

    let group_filter = vec!["group-one".to_string()];
    let filtered = repository
        .search_group_chats("dragon", Some(&group_filter))
        .await
        .expect("search group chats");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].file_name, "group-one.jsonl");

    let no_match = repository
        .search_group_chats("unicorn", Some(&group_filter))
        .await
        .expect("search group chats no match");
    assert!(no_match.is_empty());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn search_character_chat_messages_returns_scored_hits_and_respects_role_filter() {
    let (repository, root) = setup_repository().await;

    let payload = vec![
        json!({
            "chat_metadata": {
                "integrity": "search-a",
            },
            "user_name": "unused",
            "character_name": "unused",
        }),
        json!({
            "name": "User",
            "is_user": true,
            "is_system": false,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "今天我们去北京吃烤鸭。",
            "extra": {},
        }),
        json!({
            "name": "Alice",
            "is_user": false,
            "is_system": false,
            "send_date": "2026-01-01T00:00:01.000Z",
            "mes": "我最喜欢北京烤鸭，还有豆汁儿。",
            "extra": {},
        }),
        json!({
            "name": "System",
            "is_user": false,
            "is_system": true,
            "send_date": "2026-01-01T00:00:02.000Z",
            "mes": "系统提示：请注意安全。",
            "extra": {},
        }),
        json!({
            "name": "Alice",
            "is_user": false,
            "is_system": false,
            "send_date": "2026-01-01T00:00:03.000Z",
            "mes": "明天去上海吧。",
            "extra": {},
        }),
    ];

    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save payload");

    let hits = repository
        .search_character_chat_messages(
            "alice",
            "session",
            ChatMessageSearchQuery {
                query: "北京烤鸭".to_string(),
                limit: 2,
                filters: None,
            },
        )
        .await
        .expect("search messages");

    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].index, 1);
    assert_eq!(hits[0].role, ChatMessageRole::Assistant);
    assert!(hits[0].text.contains("北京烤鸭"));
    assert!(hits[0].score > 0.9);

    let user_hits = repository
        .search_character_chat_messages(
            "alice",
            "session",
            ChatMessageSearchQuery {
                query: "北京烤鸭".to_string(),
                limit: 10,
                filters: Some(ChatMessageSearchFilters {
                    role: Some(ChatMessageRole::User),
                    start_index: None,
                    end_index: None,
                    scan_limit: None,
                }),
            },
        )
        .await
        .expect("search messages with role filter");

    assert_eq!(user_hits.len(), 1);
    assert_eq!(user_hits[0].index, 0);
    assert_eq!(user_hits[0].role, ChatMessageRole::User);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn read_character_chat_messages_returns_selected_messages_and_total_count() {
    let (repository, root) = setup_repository().await;

    let payload = vec![
        json!({
            "chat_metadata": {
                "integrity": "read-a",
            },
            "user_name": "unused",
            "character_name": "unused",
        }),
        json!({
            "name": "User",
            "is_user": true,
            "is_system": false,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "first message",
            "extra": {},
        }),
        json!({
            "name": "Alice",
            "is_user": false,
            "is_system": false,
            "send_date": "2026-01-01T00:00:01.000Z",
            "mes": "second message",
            "extra": {},
        }),
        json!({
            "name": "System",
            "is_user": false,
            "is_system": true,
            "send_date": "2026-01-01T00:00:02.000Z",
            "mes": "system message",
            "extra": {},
        }),
    ];

    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save payload");

    let result = repository
        .read_character_chat_messages("alice", "session", &[2, 0])
        .await
        .expect("read messages");

    assert_eq!(result.total_messages, 3);
    assert_eq!(result.messages.len(), 2);
    assert_eq!(result.messages[0].index, 0);
    assert_eq!(result.messages[0].role, ChatMessageRole::User);
    assert_eq!(result.messages[0].text, "first message");
    assert_eq!(result.messages[1].index, 2);
    assert_eq!(result.messages[1].role, ChatMessageRole::System);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn tool_role_roundtrips_and_is_distinct_from_system() {
    let (repository, root) = setup_repository().await;
    let payload = vec![
        json!({
            "chat_metadata": { "integrity": "tool-role-a" },
            "user_name": "User",
            "character_name": "Alice",
        }),
        json!({
            "name": "Alice",
            "is_user": false,
            "is_system": false,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "",
            "tool_calls": [{
                "id": "call_weather",
                "name": "lookup_weather",
                "parameters": "{\"city\":\"Paris\"}",
            }],
            "extra": {},
        }),
        json!({
            "role": "tool",
            "name": "lookup_weather",
            "is_user": false,
            "is_system": true,
            "send_date": "2026-01-01T00:00:01.000Z",
            "mes": "weather result: sunny",
            "tool_call_id": "call_weather",
            "error": false,
            "extra": {},
        }),
    ];

    save_chat_payload_from_values(&repository, &root, "alice", "session", &payload, false)
        .await
        .expect("save payload");

    let chat = repository
        .get_chat("alice", "session")
        .await
        .expect("load typed chat");
    let tool_message = &chat.messages[1];
    assert_eq!(
        tool_message.additional.get("role").and_then(Value::as_str),
        Some("tool")
    );
    assert_eq!(
        tool_message
            .additional
            .get("tool_call_id")
            .and_then(Value::as_str),
        Some("call_weather")
    );

    repository
        .save_with_options(&chat, true)
        .await
        .expect("rewrite typed chat");
    let rewritten = repository
        .get_chat_payload("alice", "session")
        .await
        .expect("read rewritten payload");
    assert_eq!(rewritten[2]["role"], json!("tool"));
    assert_eq!(rewritten[2]["tool_call_id"], json!("call_weather"));
    assert_eq!(rewritten[1]["tool_calls"][0]["id"], json!("call_weather"));

    let read = repository
        .read_character_chat_messages("alice", "session", &[1])
        .await
        .expect("read tool message");
    assert_eq!(read.messages[0].role, ChatMessageRole::Tool);

    let tool_hits = repository
        .search_character_chat_messages(
            "alice",
            "session",
            ChatMessageSearchQuery {
                query: "weather result".to_string(),
                limit: 10,
                filters: Some(ChatMessageSearchFilters {
                    role: Some(ChatMessageRole::Tool),
                    start_index: None,
                    end_index: None,
                    scan_limit: None,
                }),
            },
        )
        .await
        .expect("search tool messages");
    assert_eq!(tool_hits.len(), 1);
    assert_eq!(tool_hits[0].index, 1);
    assert_eq!(tool_hits[0].role, ChatMessageRole::Tool);

    let system_hits = repository
        .search_character_chat_messages(
            "alice",
            "session",
            ChatMessageSearchQuery {
                query: "weather result".to_string(),
                limit: 10,
                filters: Some(ChatMessageSearchFilters {
                    role: Some(ChatMessageRole::System),
                    start_index: None,
                    end_index: None,
                    scan_limit: None,
                }),
            },
        )
        .await
        .expect("search system messages");
    assert!(system_hits.is_empty());

    let located = repository
        .find_last_character_chat_message(
            "alice",
            "session",
            FindLastMessageQuery {
                role: Some(ChatMessageRole::Tool),
                has_top_level_keys: None,
                has_extra_keys: None,
                scan_limit: None,
            },
        )
        .await
        .expect("locate tool message")
        .expect("tool message should exist");
    assert_eq!(located.index, 1);

    let system = repository
        .find_last_character_chat_message(
            "alice",
            "session",
            FindLastMessageQuery {
                role: Some(ChatMessageRole::System),
                has_top_level_keys: None,
                has_extra_keys: None,
                scan_limit: None,
            },
        )
        .await
        .expect("locate system message");
    assert!(system.is_none());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn read_group_chat_messages_uses_message_indexes_without_header() {
    let (repository, root) = setup_repository().await;

    let payload = vec![
        json!({
            "chat_metadata": {},
            "user_name": "unused",
            "character_name": "unused",
        }),
        json!({
            "name": "User",
            "is_user": true,
            "is_system": false,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "group first",
            "extra": {},
        }),
        json!({
            "name": "Alice",
            "is_user": false,
            "is_system": false,
            "send_date": "2026-01-01T00:00:01.000Z",
            "mes": "group second",
            "extra": {},
        }),
    ];

    save_group_chat_payload_from_values(&repository, &root, "group-session", &payload, false)
        .await
        .expect("save group payload");

    let result = repository
        .read_group_chat_messages("group-session", &[1])
        .await
        .expect("read group message");

    assert_eq!(result.total_messages, 2);
    assert_eq!(result.messages.len(), 1);
    assert_eq!(result.messages[0].index, 1);
    assert_eq!(result.messages[0].text, "group second");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn search_group_chat_messages_respects_scan_limit() {
    let (repository, root) = setup_repository().await;

    let payload = vec![
        json!({
            "chat_metadata": {
                "integrity": "group-search-a",
            },
            "user_name": "User",
            "character_name": "unused",
        }),
        json!({
            "name": "Narrator",
            "is_user": false,
            "is_system": false,
            "send_date": "2026-01-01T00:00:00.000Z",
            "mes": "dragon appears",
            "extra": {},
        }),
        json!({
            "name": "Narrator",
            "is_user": false,
            "is_system": false,
            "send_date": "2026-01-01T00:00:01.000Z",
            "mes": "unicorn appears",
            "extra": {},
        }),
    ];

    save_group_chat_payload_from_values(&repository, &root, "group-one", &payload, false)
        .await
        .expect("save group payload");

    let limited = repository
        .search_group_chat_messages(
            "group-one",
            ChatMessageSearchQuery {
                query: "dragon".to_string(),
                limit: 10,
                filters: Some(ChatMessageSearchFilters {
                    role: None,
                    start_index: None,
                    end_index: None,
                    scan_limit: Some(1),
                }),
            },
        )
        .await
        .expect("search group messages with scan limit");

    assert!(limited.is_empty());

    let full = repository
        .search_group_chat_messages(
            "group-one",
            ChatMessageSearchQuery {
                query: "dragon".to_string(),
                limit: 10,
                filters: Some(ChatMessageSearchFilters {
                    role: None,
                    start_index: None,
                    end_index: None,
                    scan_limit: Some(10),
                }),
            },
        )
        .await
        .expect("search group messages without scan limit");

    assert_eq!(full.len(), 1);
    assert_eq!(full[0].index, 0);

    let _ = fs::remove_dir_all(&root).await;
}
