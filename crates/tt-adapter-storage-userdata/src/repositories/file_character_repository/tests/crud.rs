use super::*;

#[tokio::test]
async fn create_with_avatar_allocates_unique_file_stems() {
    let (repository, root) = setup_repository().await;

    let first = Character::new(
        "Duplicate".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "First greeting".to_string(),
    );
    let created_first = repository
        .create_with_avatar(&first, None, None)
        .await
        .expect("create first character")
        .character;

    let second = Character::new(
        "Duplicate".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "Second greeting".to_string(),
    );
    let created_second = repository
        .create_with_avatar(&second, None, None)
        .await
        .expect("create second character")
        .character;

    assert_eq!(created_first.avatar, "Duplicate.png");
    assert_eq!(created_second.avatar, "Duplicate1.png");

    let loaded_first = repository
        .find_by_name("Duplicate")
        .await
        .expect("load first character");
    let loaded_second = repository
        .find_by_name("Duplicate1")
        .await
        .expect("load second character");

    assert_eq!(loaded_first.first_mes, "First greeting");
    assert_eq!(loaded_second.first_mes, "Second greeting");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn create_with_avatar_sanitizes_file_stem_like_sillytavern() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Unsafe/Name".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "Hi".to_string(),
    );
    let created = repository
        .create_with_avatar(&character, None, None)
        .await
        .expect("create character")
        .character;

    assert_eq!(created.avatar, "UnsafeName.png");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn create_with_avatar_prefers_explicit_file_stem() {
    let (repository, root) = setup_repository().await;

    let mut character = Character::new(
        "Display Name".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "Hi".to_string(),
    );
    character.file_name = Some("Permanent Assistant".to_string());

    let created = repository
        .create_with_avatar(&character, None, None)
        .await
        .expect("create character")
        .character;

    assert_eq!(created.avatar, "Permanent Assistant.png");
    assert_eq!(created.file_name, Some("Permanent Assistant".to_string()));

    let loaded = repository
        .find_by_name("Permanent Assistant")
        .await
        .expect("load character by file stem");
    assert_eq!(loaded.name, "Display Name");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn create_with_avatar_missing_avatar_file_falls_back_to_default_avatar() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Missing Avatar".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    let missing_avatar_path = root.join("missing-upload.png");

    let result = repository
        .create_with_avatar(&character, Some(&missing_avatar_path), None)
        .await
        .expect("create character with default avatar fallback");
    assert_eq!(result.warnings.len(), 1);
    assert_eq!(
        result.warnings[0].code,
        CHARACTER_CREATE_WARNING_AVATAR_IMPORT_FAILED
    );
    let created = result.character;

    let stored_path = root.join("characters").join(&created.avatar);
    let stored_bytes = fs::read(&stored_path)
        .await
        .expect("read stored character png");
    let stored_image = image::load_from_memory(&stored_bytes).expect("decode fallback avatar");
    assert_eq!(stored_image.width(), 1);
    assert_eq!(stored_image.height(), 1);

    let stored_json =
        read_character_data_from_png(&stored_bytes).expect("extract stored character data");
    let stored_value: serde_json::Value =
        serde_json::from_str(&stored_json).expect("parse stored character data");
    assert_eq!(
        stored_value.get("name").and_then(|value| value.as_str()),
        Some("Missing Avatar")
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn create_with_avatar_invalid_avatar_bytes_falls_back_to_default_avatar() {
    let (repository, root) = setup_repository().await;

    let invalid_avatar_path = root.join("invalid-upload.bin");
    fs::write(&invalid_avatar_path, b"not an image")
        .await
        .expect("write invalid avatar");

    let character = Character::new(
        "Invalid Avatar".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );

    let result = repository
        .create_with_avatar(&character, Some(&invalid_avatar_path), None)
        .await
        .expect("create character with invalid avatar fallback");
    assert_eq!(result.warnings.len(), 1);
    assert_eq!(
        result.warnings[0].code,
        CHARACTER_CREATE_WARNING_AVATAR_IMPORT_FAILED
    );
    let created = result.character;

    let stored_path = root.join("characters").join(&created.avatar);
    let stored_bytes = fs::read(&stored_path)
        .await
        .expect("read stored character png");
    let stored_image = image::load_from_memory(&stored_bytes).expect("decode fallback avatar");
    assert_eq!(stored_image.width(), 1);
    assert_eq!(stored_image.height(), 1);

    let stored_json =
        read_character_data_from_png(&stored_bytes).expect("extract stored character data");
    let stored_value: serde_json::Value =
        serde_json::from_str(&stored_json).expect("parse stored character data");
    assert_eq!(
        stored_value.get("name").and_then(|value| value.as_str()),
        Some("Invalid Avatar")
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn create_with_avatar_png_without_crop_preserves_png_metadata_fast_path() {
    let (repository, root) = setup_repository().await;

    let avatar_path = root.join("metadata-avatar.png");
    fs::write(
        &avatar_path,
        insert_text_chunk_before_iend(build_distinct_png(), "rusttavern-fast-path", "preserve me"),
    )
    .await
    .expect("write metadata avatar");

    let character = Character::new(
        "Fast Path Avatar".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );

    let result = repository
        .create_with_avatar(&character, Some(&avatar_path), None)
        .await
        .expect("create character with png fast path");
    assert!(result.warnings.is_empty());

    let stored_path = root.join("characters").join(&result.character.avatar);
    let stored_bytes = fs::read(&stored_path)
        .await
        .expect("read stored character png");
    let text_chunks = read_text_chunks_from_png(&stored_bytes).expect("read png text chunks");

    assert!(
        text_chunks.iter().any(|chunk| {
            chunk.keyword == "rusttavern-fast-path" && chunk.text == "preserve me"
        })
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn duplicate_copies_png_bytes_and_uses_upstream_suffix() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "name": "Display Name",
        "description": "desc",
        "personality": "persona",
        "first_mes": "hello",
        "x_custom_root": { "keep": true },
        "data": {
            "name": "Display Name",
            "description": "desc",
            "personality": "persona",
            "first_mes": "hello",
            "extensions": {
                "world": "Shared Lore"
            }
        }
    });
    let source_png = write_character_data_to_png(
        &build_distinct_png(),
        &serde_json::to_string(&card_payload).expect("serialize card"),
    )
    .expect("embed card in png");

    let source_path = root.join("characters").join("Alice_1.png");
    let occupied_path = root.join("characters").join("Alice_2.png");
    fs::write(&source_path, &source_png)
        .await
        .expect("write source character png");
    fs::write(
        &occupied_path,
        write_character_data_to_png(
            &build_minimal_png(),
            &serde_json::to_string(&json!({ "name": "Occupied", "first_mes": "hi" }))
                .expect("serialize occupied card"),
        )
        .expect("embed occupied card"),
    )
    .await
    .expect("write occupied duplicate target");

    let duplicated = repository
        .duplicate("Alice_1")
        .await
        .expect("duplicate character");

    assert_eq!(duplicated.avatar, "Alice_3.png");
    assert_eq!(duplicated.file_name, Some("Alice_3".to_string()));

    let duplicated_path = root.join("characters").join("Alice_3.png");
    let duplicated_bytes = fs::read(&duplicated_path)
        .await
        .expect("read duplicated character png");
    assert_eq!(duplicated_bytes, source_png);

    let duplicated_json =
        read_character_data_from_png(&duplicated_bytes).expect("extract duplicated card json");
    let duplicated_value: serde_json::Value =
        serde_json::from_str(&duplicated_json).expect("parse duplicated card json");
    assert_eq!(
        duplicated_value["x_custom_root"]["keep"].as_bool(),
        Some(true)
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_png_does_not_eagerly_create_chat_file() {
    let (repository, root) = setup_repository().await;

    let mut character = Character::new(
        "Test Character".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "Hello from import".to_string(),
    );
    character.chat = "Imported Chat".to_string();

    let source_png = write_character_data_to_png(
        &build_minimal_png(),
        &serde_json::to_string(&character.to_v2()).expect("serialize card"),
    )
    .expect("embed card in png");
    let import_path = root.join("upload.png");
    fs::write(&import_path, source_png)
        .await
        .expect("write import png");

    let imported = repository
        .import_character(&import_path, None)
        .await
        .expect("import png character");

    let character_id = imported.avatar.trim_end_matches(".png").to_string();
    let chat_path = root
        .join("chats")
        .join(character_id)
        .join(format!("{}.jsonl", imported.chat));

    assert!(
        !chat_path.exists(),
        "character import should not eagerly create chat files"
    );
    assert_eq!(imported.avatar, "Test Character.png");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_json_uses_exact_preserved_file_name() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Another Character".to_string(),
        "".to_string(),
        "".to_string(),
        "Hi".to_string(),
    );
    let import_path = root.join("upload.json");
    fs::write(
        &import_path,
        serde_json::to_vec(&character.to_v2()).expect("serialize json card"),
    )
    .await
    .expect("write import json");

    let imported = repository
        .import_character(&import_path, Some("Preserved.png".to_string()))
        .await
        .expect("import json character");

    assert_eq!(imported.avatar, "Preserved.png");
    assert!(root.join("characters").join("Preserved.png").exists());
    assert!(!root.join("characters").join("Preserved.png.png").exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_preserved_json_replaces_cached_full_card() {
    let (repository, root) = setup_repository().await;

    let old_character = Character::new(
        "Preserved".to_string(),
        "old description".to_string(),
        "old personality".to_string(),
        "old first message".to_string(),
    );
    repository
        .save(&old_character)
        .await
        .expect("save old character");
    repository
        .find_by_name("Preserved")
        .await
        .expect("load old character into full cache");

    let new_character = Character::new(
        "Imported Json Replacement".to_string(),
        "new json description".to_string(),
        "new json personality".to_string(),
        "new json first message".to_string(),
    );
    let import_path = root.join("replacement.json");
    fs::write(
        &import_path,
        serde_json::to_vec(&new_character.to_v2()).expect("serialize replacement json"),
    )
    .await
    .expect("write replacement json");

    let imported = repository
        .import_character(&import_path, Some("Preserved.png".to_string()))
        .await
        .expect("import preserved json replacement");
    assert_eq!(imported.avatar, "Preserved.png");
    assert_eq!(imported.first_mes, "new json first message");

    let reloaded = repository
        .find_by_name("Preserved")
        .await
        .expect("reload replacement");
    assert_eq!(reloaded.name, "Imported Json Replacement");
    assert_eq!(reloaded.first_mes, "new json first message");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_preserved_character_replaces_cached_full_card() {
    let (repository, root) = setup_repository().await;

    let old_character = Character::new(
        "Preserved".to_string(),
        "old description".to_string(),
        "old personality".to_string(),
        "old first message".to_string(),
    );
    repository
        .save(&old_character)
        .await
        .expect("save old character");

    let cached_old = repository
        .find_by_name("Preserved")
        .await
        .expect("load old character into full cache");
    assert_eq!(cached_old.first_mes, "old first message");

    let new_character = Character::new(
        "Imported Replacement".to_string(),
        "new description".to_string(),
        "new personality".to_string(),
        "new first message".to_string(),
    );
    let source_png = write_character_data_to_png(
        &build_distinct_png(),
        &serde_json::to_string(&new_character.to_v2()).expect("serialize replacement card"),
    )
    .expect("embed replacement card in png");
    let import_path = root.join("replacement.png");
    fs::write(&import_path, source_png)
        .await
        .expect("write replacement png");

    let imported = repository
        .import_character(&import_path, Some("Preserved.png".to_string()))
        .await
        .expect("import preserved replacement");
    assert_eq!(imported.avatar, "Preserved.png");
    assert_eq!(imported.name, "Imported Replacement");
    assert_eq!(imported.first_mes, "new first message");
    let mut reloaded = repository
        .find_by_name("Preserved")
        .await
        .expect("reload replacement from full cache");
    assert_eq!(reloaded.name, "Imported Replacement");
    assert_eq!(reloaded.first_mes, "new first message");

    reloaded.chat = "Restored Existing Chat".to_string();
    let post_replace_json =
        serde_json::to_string(&reloaded.to_v2()).expect("serialize post-replace save");
    repository
        .write_character_card_json("Preserved", &post_replace_json, None, None)
        .await
        .expect("post-replace save should keep replacement metadata");

    let final_character = repository
        .find_by_name("Preserved")
        .await
        .expect("reload final character");
    assert_eq!(final_character.name, "Imported Replacement");
    assert_eq!(final_character.first_mes, "new first message");
    assert_eq!(final_character.chat, "Restored Existing Chat");

    let stored_json = repository
        .read_character_card_json("Preserved")
        .await
        .expect("read stored replacement card");
    let stored_value: serde_json::Value =
        serde_json::from_str(&stored_json).expect("parse stored replacement card");
    assert_eq!(
        stored_value.pointer("/data/first_mes"),
        Some(&json!("new first message"))
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn replace_character_preserves_requested_primary_lorebook_in_single_import_write() {
    let (repository, root) = setup_repository().await;
    let mut old_character = Character::new(
        "Preserved".to_string(),
        "old description".to_string(),
        "old personality".to_string(),
        "old first message".to_string(),
    );
    old_character.data.extensions.world = "Local Lore".to_string();
    repository
        .save(&old_character)
        .await
        .expect("save old character");

    let mut replacement = Character::new(
        "Replacement".to_string(),
        "new description".to_string(),
        "new personality".to_string(),
        "new first message".to_string(),
    );
    replacement.data.extensions.world = "Incoming Lore".to_string();
    let source_png = write_character_data_to_png(
        &build_distinct_png(),
        &serde_json::to_string(&replacement.to_v2()).expect("serialize replacement card"),
    )
    .expect("embed replacement card in png");
    let import_path = root.join("replacement.png");
    fs::write(&import_path, source_png)
        .await
        .expect("write replacement png");

    let imported = repository
        .replace_character(&import_path, "Preserved", Some("Local Lore"))
        .await
        .expect("replace character");
    assert_eq!(imported.avatar, "Preserved.png");
    assert_eq!(imported.name, "Replacement");
    assert_eq!(imported.data.extensions.world, "Local Lore");

    let stored_json = repository
        .read_character_card_json("Preserved")
        .await
        .expect("read stored replacement card");
    let stored_value: Value = serde_json::from_str(&stored_json).expect("parse stored card");
    assert_eq!(
        stored_value.pointer("/data/extensions/world"),
        Some(&json!("Local Lore"))
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn failed_replace_keeps_existing_character() {
    let (repository, root) = setup_repository().await;
    let character = Character::new(
        "Preserved".to_string(),
        "old description".to_string(),
        "old personality".to_string(),
        "old first message".to_string(),
    );
    repository.save(&character).await.expect("save character");

    let import_path = root.join("invalid.png");
    fs::write(&import_path, b"not a character card")
        .await
        .expect("write invalid card");

    repository
        .replace_character(&import_path, "Preserved", None)
        .await
        .expect_err("invalid replacement must fail");

    let reloaded = repository
        .find_by_name("Preserved")
        .await
        .expect("reload existing character");
    assert_eq!(reloaded.first_mes, "old first message");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn replace_character_rejects_non_segment_storage_identity() {
    let (repository, root) = setup_repository().await;
    let import_path = root.join("replacement.json");
    fs::write(&import_path, b"{}")
        .await
        .expect("write replacement");

    let error = repository
        .replace_character(&import_path, "../outside", None)
        .await
        .expect_err("path-like replacement identity must fail");

    assert!(matches!(error, DomainError::InvalidData(_)));
    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_json_with_alternate_greetings_does_not_create_initial_chat_file() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "name": "No Eager Chat Character",
        "description": "desc",
        "personality": "persona",
        "first_mes": "Primary greeting",
        "alternate_greetings": ["Alt A", "Alt B"],
    });

    let import_path = root.join("no-eager-chat.json");
    fs::write(
        &import_path,
        serde_json::to_vec(&card_payload).expect("serialize card"),
    )
    .await
    .expect("write import json");

    let imported = repository
        .import_character(&import_path, None)
        .await
        .expect("import json character");

    let character_id = imported.avatar.trim_end_matches(".png").to_string();
    let chat_path = root
        .join("chats")
        .join(character_id)
        .join(format!("{}.jsonl", imported.chat));

    assert_eq!(
        imported.data.alternate_greetings,
        vec!["Alt A".to_string(), "Alt B".to_string()]
    );
    assert!(
        !chat_path.exists(),
        "character import should not write initial chat payload"
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_json_with_only_alternate_greetings_keeps_payload_for_first_open() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "name": "Alternate Only Character",
        "description": "desc",
        "personality": "persona",
        "first_mes": "",
        "alternate_greetings": ["Only Alt"],
    });

    let import_path = root.join("alternate-only.json");
    fs::write(
        &import_path,
        serde_json::to_vec(&card_payload).expect("serialize card"),
    )
    .await
    .expect("write import json");

    let imported = repository
        .import_character(&import_path, None)
        .await
        .expect("import json character");

    let character_id = imported.avatar.trim_end_matches(".png").to_string();
    let chat_path = root
        .join("chats")
        .join(character_id)
        .join(format!("{}.jsonl", imported.chat));

    assert_eq!(imported.first_mes, "");
    assert_eq!(
        imported.data.alternate_greetings,
        vec!["Only Alt".to_string()]
    );
    assert!(
        !chat_path.exists(),
        "character import should keep first-message selection for chat open flow"
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn save_character_cache_exposes_real_avatar_file_name() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Invalid:Name".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );

    repository.save(&character).await.expect("save character");

    let loaded = repository
        .find_all(false)
        .await
        .expect("load characters from cache-backed list");
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].avatar, "InvalidName.png");

    assert!(root.join("characters").join("InvalidName.png").exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn list_avatar_filenames_uses_directory_entries_without_card_parsing() {
    let (repository, root) = setup_repository().await;

    fs::write(root.join("characters").join("Broken.png"), b"not a card")
        .await
        .expect("write placeholder png");
    fs::write(root.join("characters").join("Notes.json"), b"{}")
        .await
        .expect("write non-character file");

    let mut avatars = repository
        .list_avatar_filenames()
        .await
        .expect("list avatar filenames");
    avatars.sort();

    assert_eq!(avatars, vec!["Broken.png".to_string()]);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn find_by_name_resolves_card_name_avatar_and_file_stem() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "name": "Seraphina",
        "description": "desc",
        "first_mes": "hello",
    });
    let source_png = write_character_data_to_png(
        &build_minimal_png(),
        &serde_json::to_string(&card_payload).expect("serialize card"),
    )
    .expect("embed card in png");
    let stored_path = root.join("characters").join("default_Seraphina.png");
    fs::write(&stored_path, source_png)
        .await
        .expect("write character png");

    for identifier in ["Seraphina", "default_Seraphina", "default_Seraphina.png"] {
        let loaded = repository
            .find_by_name(identifier)
            .await
            .unwrap_or_else(|error| panic!("{identifier}: {error}"));
        assert_eq!(loaded.name, "Seraphina");
        assert_eq!(loaded.file_name.as_deref(), Some("default_Seraphina"));
        assert_eq!(loaded.avatar, "default_Seraphina.png");
    }

    let case_insensitive = repository
        .find_by_name("seraphina")
        .await
        .expect("unique case-insensitive match");
    assert_eq!(
        case_insensitive.file_name.as_deref(),
        Some("default_Seraphina")
    );

    let raw_json = repository
        .read_character_card_json("Seraphina")
        .await
        .expect("read card by display name");
    assert!(raw_json.contains("Seraphina"));

    let updated = repository
        .write_character_card_json(
            "Seraphina",
            r#"{"name":"Seraphina","description":"updated"}"#,
            None,
            None,
        )
        .await
        .expect("update card by display name");
    assert_eq!(updated.file_name.as_deref(), Some("default_Seraphina"));
    assert!(!root.join("characters").join("Seraphina.png").exists());

    repository
        .delete("Seraphina", false)
        .await
        .expect("delete card by display name");
    assert!(!stored_path.exists());

    let missing = repository
        .find_by_name("__no_such_character__")
        .await
        .expect_err("unknown character must fail");
    assert!(matches!(missing, DomainError::NotFound(_)));

    let traversal = repository
        .find_by_name("../escape")
        .await
        .expect_err("path traversal must be rejected");
    assert!(matches!(traversal, DomainError::InvalidData(_)));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn find_by_name_rejects_ambiguous_case_insensitive_matches() {
    let (repository, root) = setup_repository().await;

    for (stem, name) in [("TwinA", "Twin"), ("TwinB", "twin")] {
        let card_payload = json!({
            "name": name,
            "first_mes": "hello",
        });
        let source_png = write_character_data_to_png(
            &build_minimal_png(),
            &serde_json::to_string(&card_payload).expect("serialize card"),
        )
        .expect("embed card in png");
        fs::write(
            root.join("characters").join(format!("{stem}.png")),
            source_png,
        )
        .await
        .expect("write character png");
    }

    let error = repository
        .find_by_name("TWIN")
        .await
        .expect_err("ambiguous case-insensitive matches must fail");
    assert!(matches!(error, DomainError::InvalidData(_)));

    let exact = repository
        .find_by_name("Twin")
        .await
        .expect("exact match wins over ambiguous case-insensitive matches");
    assert_eq!(exact.file_name.as_deref(), Some("TwinA"));

    let _ = fs::remove_dir_all(&root).await;
}
