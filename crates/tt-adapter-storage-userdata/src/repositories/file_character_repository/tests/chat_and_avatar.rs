use super::*;

#[tokio::test]
async fn rename_sanitizes_target_file_name_and_moves_chat_directory() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Source".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");

    let old_chat_dir = root.join("chats").join("Source");
    fs::create_dir_all(&old_chat_dir)
        .await
        .expect("create old chat directory");
    fs::write(old_chat_dir.join("session.jsonl"), b"{}\n")
        .await
        .expect("write chat file");

    let renamed = repository
        .rename("Source", "Renamed:/Name")
        .await
        .expect("rename character");

    assert_eq!(renamed.name, "Renamed:/Name");
    assert_eq!(renamed.avatar, "RenamedName.png");
    assert!(root.join("characters").join("RenamedName.png").exists());
    assert!(!root.join("characters").join("Source.png").exists());
    assert!(root.join("chats").join("RenamedName").exists());
    assert!(!root.join("chats").join("Source").exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn character_chat_listing_reads_legacy_alias_directory() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Alice#1".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");

    let legacy_chat_dir = root.join("chats").join("Alice");
    fs::create_dir_all(&legacy_chat_dir)
        .await
        .expect("create legacy chat directory");
    fs::write(
        legacy_chat_dir.join("session.jsonl"),
        b"{\"chat_metadata\":{}}\n{\"mes\":\"hello\",\"send_date\":\"2026-01-01T00:00:00.000Z\"}\n",
    )
    .await
    .expect("write legacy chat file");

    let chats = repository
        .get_character_chats("Alice#1", false)
        .await
        .expect("list legacy character chats");
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].file_name, "session.jsonl");
    assert_eq!(chats[0].last_message, "hello");

    repository
        .clear_cache()
        .await
        .expect("clear character cache");
    let characters = repository
        .find_all(true)
        .await
        .expect("list shallow characters");
    let alice = characters
        .iter()
        .find(|character| character.avatar == "Alice#1.png")
        .expect("find exact character");
    assert!(alice.chat_size > 0);
    assert!(alice.date_last_chat > 0);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn character_chat_simple_listing_does_not_build_summary_cache() {
    let (repository, root) = setup_repository().await;

    let chat_dir = root.join("chats").join("Alice");
    fs::create_dir_all(&chat_dir)
        .await
        .expect("create chat dir");
    fs::write(
        chat_dir.join("session.jsonl"),
        b"{}\n{\"mes\":\"hello\",\"send_date\":\"2026-01-01T00:00:00.000Z\"}\n",
    )
    .await
    .expect("write chat file");

    let chats = repository
        .get_character_chats("Alice", true)
        .await
        .expect("list simple character chats");
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].file_name, "session.jsonl");
    assert_eq!(chats[0].file_size, "");
    assert_eq!(chats[0].chat_items, 0);
    assert_eq!(chats[0].last_message, "");
    assert_eq!(chats[0].last_message_date, 0);
    assert!(
        !chat_summary_index_path(&root).exists(),
        "simple listing should not scan chat payloads"
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn character_chat_listing_uses_shared_summary_cache() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Alice".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");

    let chat_dir = root.join("chats").join("Alice");
    fs::create_dir_all(&chat_dir)
        .await
        .expect("create chat dir");
    let long_tail = format!("{} complete tail", "x".repeat(450));
    let payload = format!(
        "{{}}\n{{\"mes\":{},\"send_date\":\"2026-01-01T00:00:00.000Z\"}}\n",
        serde_json::to_string(&long_tail).expect("serialize long message")
    );
    fs::write(chat_dir.join("session.jsonl"), payload)
        .await
        .expect("write chat file");

    let chats = repository
        .get_character_chats("Alice", false)
        .await
        .expect("list character chats");
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].file_name, "session.jsonl");
    assert_eq!(chats[0].chat_items, 1);
    assert_eq!(chats[0].last_message, long_tail);
    assert_eq!(
        chats[0].last_message_date,
        DateTime::parse_from_rfc3339("2026-01-01T00:00:00.000Z")
            .expect("parse chat timestamp")
            .timestamp_millis()
    );

    let index_path = chat_summary_index_path(&root);
    assert!(index_path.exists(), "summary listing should persist cache");
    let index_text = fs::read_to_string(&index_path)
        .await
        .expect("read chat summary index");
    assert!(index_text.contains("session.jsonl"));
    assert!(index_text.contains("complete tail"));
    assert!(
        !index_text.contains(&long_tail),
        "summary index should keep bounded previews, not full compatibility messages"
    );

    let restarted = repository_for_root(&root).await;
    let reloaded = restarted
        .get_character_chats("Alice", false)
        .await
        .expect("list character chats from persistent cache");
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded[0].last_message, long_tail);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn character_chat_listing_refreshes_shared_summary_cache_after_file_change() {
    let (repository, root) = setup_repository().await;

    let chat_dir = root.join("chats").join("Alice");
    fs::create_dir_all(&chat_dir)
        .await
        .expect("create chat dir");
    let chat_path = chat_dir.join("session.jsonl");
    fs::write(
        &chat_path,
        b"{}\n{\"mes\":\"old message\",\"send_date\":\"2026-01-01T00:00:00.000Z\"}\n",
    )
    .await
    .expect("write initial chat file");

    let initial = repository
        .get_character_chats("Alice", false)
        .await
        .expect("list initial character chats");
    assert_eq!(initial.len(), 1);
    assert_eq!(initial[0].last_message, "old message");

    fs::write(
        &chat_path,
        b"{}\n{\"mes\":\"old message\",\"send_date\":\"2026-01-01T00:00:00.000Z\"}\n{\"mes\":\"new message with a larger payload\",\"send_date\":\"2026-01-02T00:00:00.000Z\"}\n",
    )
    .await
    .expect("update chat file");

    let refreshed = repository
        .get_character_chats("Alice", false)
        .await
        .expect("list refreshed character chats");
    assert_eq!(refreshed.len(), 1);
    assert_eq!(refreshed[0].chat_items, 2);
    assert_eq!(
        refreshed[0].last_message,
        "new message with a larger payload"
    );
    assert_eq!(
        refreshed[0].last_message_date,
        DateTime::parse_from_rfc3339("2026-01-02T00:00:00.000Z")
            .expect("parse chat timestamp")
            .timestamp_millis()
    );

    let index_text = fs::read_to_string(chat_summary_index_path(&root))
        .await
        .expect("read refreshed chat summary index");
    assert!(index_text.contains("new message with a larger payload"));
    assert!(!index_text.contains("old message"));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn rename_moves_legacy_alias_chat_directory_to_new_canonical_dir() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Alice#1".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");

    let legacy_chat_dir = root.join("chats").join("Alice");
    fs::create_dir_all(&legacy_chat_dir)
        .await
        .expect("create legacy chat directory");
    fs::write(
        legacy_chat_dir.join("session.jsonl"),
        b"{}\n{\"mes\":\"cached before rename\",\"send_date\":\"2026-01-01T00:00:00.000Z\"}\n",
    )
    .await
    .expect("write legacy chat file");
    let listed = repository
        .get_character_chats("Alice#1", false)
        .await
        .expect("build shared summary cache");
    assert_eq!(listed.len(), 1);
    assert!(chat_summary_index_path(&root).exists());

    let renamed = repository
        .rename("Alice#1", "Renamed")
        .await
        .expect("rename character");

    assert_eq!(renamed.avatar, "Renamed.png");
    assert!(
        root.join("chats")
            .join("Renamed")
            .join("session.jsonl")
            .exists()
    );
    assert!(!legacy_chat_dir.exists());
    let index_text = fs::read_to_string(chat_summary_index_path(&root))
        .await
        .expect("read chat summary index after rename");
    let index_json: Value =
        serde_json::from_str(&index_text).expect("parse chat summary index after rename");
    assert!(
        index_json
            .get("entries")
            .and_then(Value::as_array)
            .expect("summary entries array")
            .is_empty()
    );
    assert!(!index_text.contains("cached before rename"));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn delete_with_chats_removes_legacy_alias_chat_directory() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Alice#1".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");

    let legacy_chat_dir = root.join("chats").join("Alice");
    fs::create_dir_all(&legacy_chat_dir)
        .await
        .expect("create legacy chat directory");
    fs::write(
        legacy_chat_dir.join("session.jsonl"),
        b"{}\n{\"mes\":\"cached before delete\",\"send_date\":\"2026-01-01T00:00:00.000Z\"}\n",
    )
    .await
    .expect("write legacy chat file");
    let listed = repository
        .get_character_chats("Alice#1", false)
        .await
        .expect("build shared summary cache");
    assert_eq!(listed.len(), 1);
    assert!(chat_summary_index_path(&root).exists());

    repository
        .delete("Alice#1", true)
        .await
        .expect("delete exact character and chats");

    assert!(!root.join("characters").join("Alice#1.png").exists());
    assert!(!legacy_chat_dir.exists());
    let index_text = fs::read_to_string(chat_summary_index_path(&root))
        .await
        .expect("read chat summary index after delete");
    let index_json: Value =
        serde_json::from_str(&index_text).expect("parse chat summary index after delete");
    assert!(
        index_json
            .get("entries")
            .and_then(Value::as_array)
            .expect("summary entries array")
            .is_empty()
    );
    assert!(!index_text.contains("cached before delete"));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn rename_uses_next_available_file_stem_when_target_exists() {
    let (repository, root) = setup_repository().await;

    let source = Character::new(
        "Source".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&source).await.expect("save source");

    let existing = Character::new(
        "Taken".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&existing).await.expect("save existing");

    let renamed = repository
        .rename("Source", "Taken")
        .await
        .expect("rename character with conflict");

    assert_eq!(renamed.name, "Taken");
    assert_eq!(renamed.avatar, "Taken1.png");
    assert!(root.join("characters").join("Taken.png").exists());
    assert!(root.join("characters").join("Taken1.png").exists());
    assert!(!root.join("characters").join("Source.png").exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn rename_preserves_avatar_pixel_data() {
    let (repository, root) = setup_repository().await;

    let avatar_path = root.join("custom.png");
    fs::write(&avatar_path, build_distinct_png())
        .await
        .expect("write custom avatar png");

    let character = Character::new(
        "Original".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );

    let created = repository
        .create_with_avatar(&character, Some(&avatar_path), None)
        .await
        .expect("create character with avatar")
        .character;

    let old_file_path = root.join("characters").join(&created.avatar);
    let old_bytes = fs::read(&old_file_path)
        .await
        .expect("read old character file");

    let renamed = repository
        .rename("Original", "Renamed")
        .await
        .expect("rename character");

    let new_file_path = root.join("characters").join(&renamed.avatar);
    let new_bytes = fs::read(&new_file_path)
        .await
        .expect("read renamed character file");

    let old_image = image::load_from_memory(&old_bytes).expect("decode old avatar png");
    let new_image = image::load_from_memory(&new_bytes).expect("decode renamed avatar png");
    assert_eq!(old_image.to_rgba8(), new_image.to_rgba8());

    assert!(!old_file_path.exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn update_avatar_replaces_stored_image() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Avatar Target".to_string(),
        "desc".to_string(),
        "personality".to_string(),
        "hello".to_string(),
    );
    let created = repository
        .create_with_avatar(&character, None, None)
        .await
        .expect("create character")
        .character;

    let replacement_path = root.join("replacement.png");
    fs::write(&replacement_path, build_distinct_png())
        .await
        .expect("write replacement avatar");

    repository
        .update_avatar(&created, &replacement_path, None)
        .await
        .expect("update avatar");

    let stored_png = fs::read(root.join("characters").join(&created.avatar))
        .await
        .expect("read updated character png");
    let stored_image = image::load_from_memory(&stored_png).expect("decode updated avatar");
    assert_eq!(stored_image.width(), 2);
    assert_eq!(stored_image.height(), 2);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn update_avatar_keeps_invalid_avatar_bytes_as_failure() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Strict Avatar Target".to_string(),
        "desc".to_string(),
        "personality".to_string(),
        "hello".to_string(),
    );
    let created = repository
        .create_with_avatar(&character, None, None)
        .await
        .expect("create character")
        .character;

    let invalid_avatar_path = root.join("invalid-replacement.bin");
    fs::write(&invalid_avatar_path, b"not an image")
        .await
        .expect("write invalid avatar");

    let result = repository
        .update_avatar(&created, &invalid_avatar_path, None)
        .await;

    assert!(result.is_err(), "invalid avatar replacement should fail");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn rename_allocates_new_file_stem_even_when_base_matches_current() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Source".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");

    let renamed = repository
        .rename("Source", "Source. ")
        .await
        .expect("rename character with trimmed stem");

    assert_eq!(renamed.avatar, "Source1.png");
    assert!(root.join("characters").join("Source1.png").exists());
    assert!(!root.join("characters").join("Source.png").exists());

    let _ = fs::remove_dir_all(&root).await;
}
