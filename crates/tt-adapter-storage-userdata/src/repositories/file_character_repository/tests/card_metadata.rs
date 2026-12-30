use super::*;

#[test]
fn calculate_data_size_uses_js_string_length_semantics() {
    let data = CharacterData {
        name: "😀".to_string(),
        description: "abc".to_string(),
        tags: vec!["x".to_string(), "😀".to_string()],
        ..Default::default()
    };

    assert_eq!(FileCharacterRepository::calculate_data_size(&data), 28);
}

#[tokio::test]
async fn find_by_name_repairs_invalid_create_date_and_persists_patch() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "name": "Invalid Date Character",
        "description": "desc",
        "personality": "persona",
        "first_mes": "hello",
        "create_date": "not-a-date",
    });

    let source_png = write_character_data_to_png(
        &build_minimal_png(),
        &serde_json::to_string(&card_payload).expect("serialize card"),
    )
    .expect("embed card in png");

    let character_path = root.join("characters").join("InvalidDate.png");
    fs::write(&character_path, source_png)
        .await
        .expect("write character png");

    let loaded = repository
        .find_by_name("InvalidDate")
        .await
        .expect("load repaired character");

    assert_ne!(loaded.create_date, "not-a-date");
    assert!(
        DateTime::parse_from_rfc3339(&loaded.create_date).is_ok(),
        "expected repaired create_date to be RFC3339"
    );

    let updated_png = fs::read(&character_path)
        .await
        .expect("read updated character png");
    let updated_json =
        read_character_data_from_png(&updated_png).expect("extract updated card json");
    let updated_value: serde_json::Value =
        serde_json::from_str(&updated_json).expect("parse updated card json");

    assert_eq!(
        updated_value
            .get("create_date")
            .and_then(|value| value.as_str()),
        Some(loaded.create_date.as_str())
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn find_by_name_repairs_legacy_utc_create_date_format() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "name": "Legacy Date Character",
        "description": "desc",
        "personality": "persona",
        "first_mes": "hello",
        "create_date": "2026-03-16 12:34:56 UTC",
    });

    let source_png = write_character_data_to_png(
        &build_minimal_png(),
        &serde_json::to_string(&card_payload).expect("serialize card"),
    )
    .expect("embed card in png");

    let character_path = root.join("characters").join("LegacyDate.png");
    fs::write(&character_path, source_png)
        .await
        .expect("write character png");

    let loaded = repository
        .find_by_name("LegacyDate")
        .await
        .expect("load repaired character");

    assert_eq!(loaded.create_date, "2026-03-16T12:34:56.000Z");

    let updated_png = fs::read(&character_path)
        .await
        .expect("read updated character png");
    let updated_json =
        read_character_data_from_png(&updated_png).expect("extract updated card json");
    let updated_value: serde_json::Value =
        serde_json::from_str(&updated_json).expect("parse updated card json");

    assert_eq!(
        updated_value
            .get("create_date")
            .and_then(|value| value.as_str()),
        Some("2026-03-16T12:34:56.000Z")
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn shallow_index_repairs_create_date_without_persisting_patch() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "name": "Shallow Legacy Date",
        "description": "desc",
        "personality": "persona",
        "first_mes": "hello",
        "create_date": "2026-03-16 12:34:56 UTC",
    });

    let source_png = write_character_data_to_png(
        &build_minimal_png(),
        &serde_json::to_string(&card_payload).expect("serialize card"),
    )
    .expect("embed card in png");

    let character_path = root.join("characters").join("ShallowLegacyDate.png");
    fs::write(&character_path, source_png)
        .await
        .expect("write character png");

    let shallow = repository
        .find_all(true)
        .await
        .expect("load shallow character list");
    assert_eq!(shallow.len(), 1);
    assert_eq!(shallow[0].create_date, "2026-03-16T12:34:56.000Z");

    let png_after_shallow = fs::read(&character_path)
        .await
        .expect("read shallow character png");
    let json_after_shallow =
        read_character_data_from_png(&png_after_shallow).expect("extract shallow card json");
    let value_after_shallow: serde_json::Value =
        serde_json::from_str(&json_after_shallow).expect("parse shallow card json");
    assert_eq!(
        value_after_shallow
            .get("create_date")
            .and_then(|value| value.as_str()),
        Some("2026-03-16 12:34:56 UTC")
    );

    let full = repository
        .find_by_name("ShallowLegacyDate")
        .await
        .expect("load full character");
    assert_eq!(full.create_date, "2026-03-16T12:34:56.000Z");

    let png_after_full = fs::read(&character_path)
        .await
        .expect("read repaired character png");
    let json_after_full =
        read_character_data_from_png(&png_after_full).expect("extract repaired card json");
    let value_after_full: serde_json::Value =
        serde_json::from_str(&json_after_full).expect("parse repaired card json");
    assert_eq!(
        value_after_full
            .get("create_date")
            .and_then(|value| value.as_str()),
        Some("2026-03-16T12:34:56.000Z")
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn write_character_card_json_skips_when_writer_output_is_unchanged() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Noop Edit".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");
    repository
        .find_all(true)
        .await
        .expect("create persistent shallow index");

    let character_path = root.join("characters").join("Noop Edit.png");
    let before_png = fs::read(&character_path)
        .await
        .expect("read character png before edit");
    let card_json = serde_json::to_string(&character.to_v2()).expect("serialize card");

    let updated = repository
        .write_character_card_json("Noop Edit", &card_json, None, None)
        .await
        .expect("skip byte-identical metadata save");

    let after_png = fs::read(&character_path)
        .await
        .expect("read character png after edit");
    assert_eq!(updated.name, "Noop Edit");
    assert_eq!(after_png, before_png);
    assert!(shallow_index_path(&root).is_file());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn write_character_card_json_rewrites_changed_metadata_and_clears_shallow_index() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Changed Edit".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");
    repository
        .find_all(true)
        .await
        .expect("create persistent shallow index");

    let character_path = root.join("characters").join("Changed Edit.png");
    let before_png = fs::read(&character_path)
        .await
        .expect("read character png before edit");
    let stored_json =
        read_character_data_from_png(&before_png).expect("extract stored character data");
    let mut stored_value: Value = serde_json::from_str(&stored_json).expect("parse stored card");
    stored_value["description"] = Value::String("changed desc".to_string());
    stored_value["data"]["description"] = Value::String("changed desc".to_string());
    let changed_json = serde_json::to_string(&stored_value).expect("serialize changed card");

    let updated = repository
        .write_character_card_json("Changed Edit", &changed_json, None, None)
        .await
        .expect("write changed metadata");

    let after_png = fs::read(&character_path)
        .await
        .expect("read character png after edit");
    let after_json =
        read_character_data_from_png(&after_png).expect("extract updated character data");
    let after_value: Value = serde_json::from_str(&after_json).expect("parse updated card");

    assert_eq!(updated.description, "changed desc");
    assert_ne!(after_png, before_png);
    assert_eq!(
        repository
            .find_by_name("Changed Edit")
            .await
            .expect("load updated cache entry")
            .description,
        "changed desc"
    );
    assert_eq!(
        after_value.get("description").and_then(Value::as_str),
        Some("changed desc")
    );
    assert!(!shallow_index_path(&root).exists());
    assert!(repository.shallow_index_cache.lock().await.is_none());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn write_character_card_json_overwrites_invalid_existing_metadata() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Repair Edit".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");
    repository
        .find_all(true)
        .await
        .expect("create persistent shallow index");

    let character_path = root.join("characters").join("Repair Edit.png");
    let broken_png = insert_text_chunk_before_iend(build_minimal_png(), "chara", "not-base64");
    fs::write(&character_path, broken_png)
        .await
        .expect("replace card with broken metadata");
    let card_json = serde_json::to_string(&character.to_v2()).expect("serialize card");

    let updated = repository
        .write_character_card_json("Repair Edit", &card_json, None, None)
        .await
        .expect("repair broken metadata");

    let repaired_png = fs::read(&character_path)
        .await
        .expect("read repaired character png");
    let repaired_json =
        read_character_data_from_png(&repaired_png).expect("extract repaired character data");
    let repaired_value: Value = serde_json::from_str(&repaired_json).expect("parse repaired card");

    assert_eq!(updated.name, "Repair Edit");
    assert_eq!(
        repaired_value.get("name").and_then(Value::as_str),
        Some("Repair Edit")
    );
    assert!(!shallow_index_path(&root).exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn write_character_card_json_canonicalizes_dirty_metadata_chunks() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Dirty Chunks".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");
    repository
        .find_all(true)
        .await
        .expect("create persistent shallow index");

    let character_path = root.join("characters").join("Dirty Chunks.png");
    let clean_png = fs::read(&character_path)
        .await
        .expect("read clean character png");
    let selected_json =
        read_character_data_from_png(&clean_png).expect("extract selected character data");
    let stale_json = r#"{"spec":"chara_card_v2","spec_version":"2.0","name":"Dirty Chunks","description":"stale"}"#;
    let dirty_png =
        insert_text_chunk_before_iend(clean_png, "chara", &BASE64.encode(stale_json.as_bytes()));
    fs::write(&character_path, dirty_png)
        .await
        .expect("write dirty metadata chunks");

    repository
        .write_character_card_json("Dirty Chunks", &selected_json, None, None)
        .await
        .expect("canonicalize dirty metadata");

    let rewritten_png = fs::read(&character_path)
        .await
        .expect("read rewritten character png");
    let character_chunks_count = read_text_chunks_from_png(&rewritten_png)
        .expect("read text metadata")
        .iter()
        .filter(|chunk| {
            chunk.keyword.eq_ignore_ascii_case("chara")
                || chunk.keyword.eq_ignore_ascii_case("ccv3")
        })
        .count();

    assert_eq!(character_chunks_count, 2);
    assert!(!shallow_index_path(&root).exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn write_character_card_json_replaces_avatar_even_when_metadata_is_unchanged() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Avatar Edit".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");
    repository
        .find_all(true)
        .await
        .expect("create persistent shallow index");

    let avatar_path = root.join("replacement-avatar.png");
    fs::write(&avatar_path, build_distinct_png())
        .await
        .expect("write replacement avatar");
    let card_json = serde_json::to_string(&character.to_v2()).expect("serialize card");

    repository
        .write_character_card_json("Avatar Edit", &card_json, Some(&avatar_path), None)
        .await
        .expect("replace avatar");

    let character_path = root.join("characters").join("Avatar Edit.png");
    let stored_png = fs::read(&character_path)
        .await
        .expect("read updated character png");
    let stored_image = image::load_from_memory(&stored_png).expect("decode stored avatar");

    assert_eq!(stored_image.width(), 2);
    assert_eq!(stored_image.height(), 2);
    assert!(!shallow_index_path(&root).exists());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_png_preserves_unknown_card_fields() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "spec": "chara_card_v3",
        "spec_version": "3.0",
        "name": "Unknown Import",
        "description": "desc",
        "personality": "persona",
        "scenario": "scenario",
        "first_mes": "hello",
        "mes_example": "",
        "creatorcomment": "legacy creator notes",
        "chat": "source-chat",
        "fav": true,
        "x_custom_root": { "nested": true },
        "x_list": [1, 2, 3],
        "x_string": "keep me",
        "unknown_root_array": [{ "id": 1 }],
        "data": {
            "name": "Unknown Import",
            "description": "desc",
            "personality": "persona",
            "scenario": "scenario",
            "first_mes": "hello",
            "mes_example": "",
            "creator_notes": "canonical notes",
            "system_prompt": "",
            "post_history_instructions": "",
            "tags": [],
            "creator": "tester",
            "character_version": "1.0",
            "alternate_greetings": [],
            "extensions": {
                "talkativeness": 0.5,
                "fav": true,
                "world": "",
                "depth_prompt": {
                    "prompt": "",
                    "depth": 4,
                    "role": "system"
                },
                "tavern_helper": {
                    "scripts": [
                        { "id": "script-1" }
                    ]
                }
            },
            "x_data_custom": { "answer": 42 }
        }
    });

    let source_png = write_character_data_to_png(
        &build_minimal_png(),
        &serde_json::to_string(&card_payload).expect("serialize card"),
    )
    .expect("embed card in png");
    let import_path = root.join("unknown-import.png");
    fs::write(&import_path, source_png)
        .await
        .expect("write import png");

    let imported = repository
        .import_character(&import_path, None)
        .await
        .expect("import png character");

    let stored_name = imported.avatar.trim_end_matches(".png");
    let stored_json = repository
        .read_character_card_json(stored_name)
        .await
        .expect("read stored character");
    let stored_value: serde_json::Value =
        serde_json::from_str(&stored_json).expect("parse stored character");

    assert_eq!(
        stored_value.get("x_custom_root"),
        Some(&json!({ "nested": true }))
    );
    assert_eq!(stored_value.get("x_list"), Some(&json!([1, 2, 3])));
    assert_eq!(stored_value.get("x_string"), Some(&json!("keep me")));
    assert_eq!(
        stored_value.get("unknown_root_array"),
        Some(&json!([{ "id": 1 }]))
    );
    assert_eq!(
        stored_value.get("creatorcomment"),
        Some(&json!("legacy creator notes"))
    );
    assert_eq!(
        stored_value.pointer("/data/x_data_custom"),
        Some(&json!({ "answer": 42 }))
    );
    assert_eq!(
        stored_value.pointer("/data/extensions/tavern_helper/scripts/0/id"),
        Some(&json!("script-1"))
    );
    assert_eq!(stored_value.get("fav"), Some(&json!(false)));
    assert_eq!(
        stored_value.pointer("/data/extensions/fav"),
        Some(&json!(false))
    );
    assert_ne!(stored_value.get("chat"), Some(&json!("source-chat")));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_png_updates_create_date_without_dropping_unknown_fields() {
    let (repository, root) = setup_repository().await;

    let source_create_date = "2000-01-02T03:04:05.006Z";
    let card_payload = json!({
        "spec": "chara_card_v3",
        "spec_version": "3.0",
        "name": "Import Date Refresh",
        "description": "desc",
        "first_mes": "hello",
        "create_date": source_create_date,
        "x_custom_root": { "survives": true },
        "data": {
            "name": "Import Date Refresh",
            "description": "desc",
            "first_mes": "hello",
            "extensions": {
                "talkativeness": 0.5,
                "fav": false,
                "tavern_helper": {
                    "script": "keep"
                }
            },
            "x_data_custom": "keep"
        }
    });

    let source_png = write_character_data_to_png(
        &build_minimal_png(),
        &serde_json::to_string(&card_payload).expect("serialize card"),
    )
    .expect("embed card in png");
    let import_path = root.join("date-refresh.png");
    fs::write(&import_path, source_png)
        .await
        .expect("write import png");

    let imported = repository
        .import_character(&import_path, None)
        .await
        .expect("import png character");

    assert_ne!(imported.create_date, source_create_date);
    assert!(
        DateTime::parse_from_rfc3339(&imported.create_date).is_ok(),
        "import create_date should be RFC3339"
    );

    let stored_name = imported.avatar.trim_end_matches(".png");
    let stored_json = repository
        .read_character_card_json(stored_name)
        .await
        .expect("read stored character");
    let stored_value: serde_json::Value =
        serde_json::from_str(&stored_json).expect("parse stored character");

    assert_eq!(
        stored_value
            .get("create_date")
            .and_then(|value| value.as_str()),
        Some(imported.create_date.as_str())
    );
    assert_eq!(
        stored_value.pointer("/x_custom_root/survives"),
        Some(&json!(true))
    );
    assert_eq!(
        stored_value.pointer("/data/x_data_custom"),
        Some(&json!("keep"))
    );
    assert_eq!(
        stored_value.pointer("/data/extensions/tavern_helper/script"),
        Some(&json!("keep"))
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_json_preserves_unknown_card_fields() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "spec": "chara_card_v3",
        "spec_version": "3.0",
        "name": "Unknown Json Import",
        "description": "desc",
        "first_mes": "hello",
        "x_custom_root": true,
        "data": {
            "name": "Unknown Json Import",
            "description": "desc",
            "first_mes": "hello",
            "extensions": {
                "talkativeness": 0.5,
                "fav": false,
                "tavern_helper": {
                    "enabled": true
                }
            },
            "x_data_custom": "data-value"
        }
    });

    let import_path = root.join("unknown-import.json");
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

    let stored_name = imported.avatar.trim_end_matches(".png");
    let stored_json = repository
        .read_character_card_json(stored_name)
        .await
        .expect("read stored character");
    let stored_value: serde_json::Value =
        serde_json::from_str(&stored_json).expect("parse stored character");

    assert_eq!(stored_value.get("x_custom_root"), Some(&json!(true)));
    assert_eq!(
        stored_value.pointer("/data/x_data_custom"),
        Some(&json!("data-value"))
    );
    assert_eq!(
        stored_value.pointer("/data/extensions/tavern_helper/enabled"),
        Some(&json!(true))
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_v3_uses_data_fields_when_top_level_is_stale() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "spec": "chara_card_v3",
        "spec_version": "3.0",
        "name": "Stale Root Name",
        "description": "stale root desc",
        "personality": "stale root persona",
        "scenario": "stale root scenario",
        "first_mes": "stale root hello",
        "mes_example": "stale root example",
        "tags": ["root-tag"],
        "talkativeness": 0.1,
        "data": {
            "name": "Canonical Import",
            "description": "canonical desc",
            "personality": "canonical persona",
            "scenario": "canonical scenario",
            "first_mes": "canonical hello",
            "mes_example": "canonical example",
            "tags": ["data-tag"],
            "extensions": {
                "talkativeness": 0.8,
                "fav": false
            }
        }
    });

    let import_path = root.join("stale-root.json");
    fs::write(
        &import_path,
        serde_json::to_vec(&card_payload).expect("serialize card"),
    )
    .await
    .expect("write import json");

    let imported = repository
        .import_character(&import_path, None)
        .await
        .expect("import stale root character");

    assert_eq!(imported.name, "Canonical Import");
    assert_eq!(imported.description, "canonical desc");
    assert_eq!(imported.personality, "canonical persona");
    assert_eq!(imported.scenario, "canonical scenario");
    assert_eq!(imported.first_mes, "canonical hello");
    assert_eq!(imported.mes_example, "canonical example");
    assert_eq!(imported.tags, vec!["data-tag".to_string()]);
    assert_eq!(imported.talkativeness, 0.8);

    let stored_json = repository
        .read_character_card_json("Canonical Import")
        .await
        .expect("read stored character");
    let stored_value: serde_json::Value =
        serde_json::from_str(&stored_json).expect("parse stored character");

    assert_eq!(stored_value.get("name"), Some(&json!("Canonical Import")));
    assert_eq!(
        stored_value.get("description"),
        Some(&json!("canonical desc"))
    );
    assert_eq!(
        stored_value.pointer("/data/description"),
        Some(&json!("canonical desc"))
    );
    assert_eq!(stored_value.get("tags"), Some(&json!(["data-tag"])));
    assert_eq!(
        stored_value.pointer("/data/extensions/talkativeness"),
        Some(&json!(0.8))
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_png_uses_data_description_when_top_level_is_empty() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "spec": "chara_card_v3",
        "spec_version": "3.0",
        "name": "Data Fallback Character",
        "description": "",
        "data": {
            "name": "Data Fallback Character",
            "description": "Description from data field",
            "first_mes": "Hello",
            "extensions": {
                "talkativeness": 0.5,
                "fav": false,
            },
        },
    });

    let source_png = write_character_data_to_png(
        &build_minimal_png(),
        &serde_json::to_string(&card_payload).expect("serialize card"),
    )
    .expect("embed card in png");

    let import_path = root.join("data-fallback.png");
    fs::write(&import_path, source_png)
        .await
        .expect("write import png");

    let imported = repository
        .import_character(&import_path, None)
        .await
        .expect("import png character");

    assert_eq!(imported.description, "Description from data field");
    assert_eq!(imported.data.description, "Description from data field");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_json_preserves_top_level_alternate_greetings_array() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "name": "Legacy Greeting Character",
        "description": "desc",
        "personality": "persona",
        "first_mes": "Hello",
        "alternate_greetings": [
            "Hi there",
            "Howdy"
        ],
    });

    let import_path = root.join("legacy-alt-array.json");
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

    assert_eq!(
        imported.data.alternate_greetings,
        vec!["Hi there".to_string(), "Howdy".to_string()]
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_json_preserves_top_level_alternate_greetings_string() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "name": "Legacy Greeting String Character",
        "description": "desc",
        "personality": "persona",
        "first_mes": "Hello",
        "alternate_greetings": "Hello, traveler",
    });

    let import_path = root.join("legacy-alt-string.json");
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

    assert_eq!(
        imported.data.alternate_greetings,
        vec!["Hello, traveler".to_string()]
    );

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_json_with_lone_surrogate_escape_sequence_succeeds() {
    let (repository, root) = setup_repository().await;

    let card_payload = r#"{
        "name": "Surrogate Character",
        "description": "desc",
        "personality": "persona",
        "first_mes": "Hello \uD83D"
    }"#;

    let import_path = root.join("surrogate.json");
    fs::write(&import_path, card_payload.as_bytes())
        .await
        .expect("write import json");

    let imported = repository
        .import_character(&import_path, None)
        .await
        .expect("import json character");

    assert_eq!(imported.first_mes, "Hello \u{FFFD}");
    assert_eq!(imported.data.first_mes, "Hello \u{FFFD}");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn import_json_with_valid_surrogate_pair_preserves_emoji() {
    let (repository, root) = setup_repository().await;

    let card_payload = r#"{
        "name": "Emoji Character",
        "description": "desc",
        "personality": "persona",
        "first_mes": "Hello \uD83D\uDE00"
    }"#;

    let import_path = root.join("emoji.json");
    fs::write(&import_path, card_payload.as_bytes())
        .await
        .expect("write import json");

    let imported = repository
        .import_character(&import_path, None)
        .await
        .expect("import json character");

    assert_eq!(imported.first_mes, "Hello 😀");
    assert_eq!(imported.data.first_mes, "Hello 😀");

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn find_all_shallow_preserves_runtime_fields_and_omits_character_book() {
    let (repository, root) = setup_repository().await;

    let mut character = Character::new(
        "Shallow Target".to_string(),
        "very long description".to_string(),
        "very long personality".to_string(),
        "hello there".to_string(),
    );
    character.scenario = "scenario".to_string();
    character.mes_example = "example".to_string();
    character.creator = "tester".to_string();
    character.creator_notes = "notes".to_string();
    character.character_version = "1.0".to_string();
    character.tags = vec!["tag-a".to_string(), "tag-b".to_string()];
    character.fav = true;
    character.talkativeness = 0.7;
    character.data.system_prompt = "system".to_string();
    character.data.post_history_instructions = "post-history".to_string();
    character.data.alternate_greetings = vec!["alt".to_string()];
    character.data.extensions.world = "world".to_string();
    character
        .data
        .extensions
        .additional
        .insert("regex_scripts".to_string(), json!(["rule"]));
    character.data.character_book = Some(json!({
        "entries": [
            { "id": 1, "content": "book-entry" }
        ]
    }));

    repository.save(&character).await.expect("save character");

    let characters = repository
        .find_all(true)
        .await
        .expect("load shallow characters");
    assert_eq!(characters.len(), 1);

    let shallow = &characters[0];
    assert!(shallow.shallow, "expected shallow projection");
    assert_eq!(shallow.name, "Shallow Target");
    assert_eq!(shallow.avatar, "Shallow Target.png");
    assert_eq!(shallow.creator, "tester");
    assert_eq!(shallow.creator_notes, "notes");
    assert_eq!(shallow.tags, vec!["tag-a".to_string(), "tag-b".to_string()]);
    assert!(shallow.fav);
    assert_eq!(shallow.talkativeness, 0.7);
    assert!(shallow.data_size > 0);

    assert!(shallow.description.is_empty());
    assert!(shallow.personality.is_empty());
    assert!(shallow.scenario.is_empty());
    assert!(shallow.first_mes.is_empty());
    assert!(shallow.mes_example.is_empty());
    assert!(shallow.data.system_prompt.is_empty());
    assert!(shallow.data.post_history_instructions.is_empty());
    assert!(shallow.data.alternate_greetings.is_empty());
    assert_eq!(shallow.data.extensions.world, "world");
    assert!(shallow.data.extensions.additional.is_empty());
    assert!(shallow.data.character_book.is_none());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn v2_data_metadata_is_canonical_for_full_and_shallow_reads() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "spec": "chara_card_v2",
        "spec_version": "2.0",
        "name": "Metadata Target",
        "description": "root desc",
        "personality": "root persona",
        "scenario": "root scenario",
        "first_mes": "root hello",
        "mes_example": "root example",
        "creator": "root creator",
        "creator_notes": "root notes",
        "character_version": "1.0-root",
        "tags": ["root-tag"],
        "talkativeness": 0.1,
        "fav": true,
        "data": {
            "name": "Metadata Target",
            "description": "data desc",
            "personality": "data persona",
            "scenario": "data scenario",
            "first_mes": "data hello",
            "mes_example": "data example",
            "creator_notes": "data notes",
            "system_prompt": "",
            "post_history_instructions": "",
            "tags": ["data-tag"],
            "creator": "data creator",
            "character_version": "1.1-data",
            "alternate_greetings": [],
            "extensions": {
                "talkativeness": 0.8,
                "fav": false,
                "world": "",
                "depth_prompt": {
                    "prompt": "",
                    "depth": 4,
                    "role": "system"
                }
            }
        }
    });

    let source_png = write_character_data_to_png(
        &build_minimal_png(),
        &serde_json::to_string(&card_payload).expect("serialize card"),
    )
    .expect("embed card in png");
    fs::write(
        root.join("characters").join("MetadataTarget.png"),
        source_png,
    )
    .await
    .expect("write character png");

    let full = repository
        .find_by_name("MetadataTarget")
        .await
        .expect("load full character");
    assert_eq!(full.description, "data desc");
    assert_eq!(full.personality, "data persona");
    assert_eq!(full.scenario, "data scenario");
    assert_eq!(full.first_mes, "data hello");
    assert_eq!(full.mes_example, "data example");
    assert_eq!(full.tags, vec!["data-tag".to_string()]);
    assert_eq!(full.talkativeness, 0.8);
    assert!(!full.fav);
    assert_eq!(full.creator, "data creator");
    assert_eq!(full.creator_notes, "data notes");
    assert_eq!(full.character_version, "1.1-data");

    let shallow = repository
        .find_all(true)
        .await
        .expect("load shallow character list");
    assert_eq!(shallow.len(), 1);
    assert_eq!(shallow[0].creator, "data creator");
    assert_eq!(shallow[0].data.creator, "data creator");
    assert_eq!(shallow[0].creator_notes, "data notes");
    assert_eq!(shallow[0].data.creator_notes, "data notes");
    assert_eq!(shallow[0].character_version, "1.1-data");
    assert_eq!(shallow[0].data.character_version, "1.1-data");
    assert_eq!(shallow[0].tags, vec!["data-tag".to_string()]);
    assert_eq!(shallow[0].talkativeness, 0.8);
    assert!(!shallow[0].fav);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn legacy_cards_get_data_size_after_normalization() {
    let (repository, root) = setup_repository().await;

    let card_payload = json!({
        "name": "Legacy Size",
        "description": "desc",
        "personality": "persona",
        "first_mes": "hello",
        "tags": ["x", "😀"],
    });
    let source_png = write_character_data_to_png(
        &build_minimal_png(),
        &serde_json::to_string(&card_payload).expect("serialize card"),
    )
    .expect("embed card in png");
    fs::write(root.join("characters").join("LegacySize.png"), source_png)
        .await
        .expect("write character png");

    let full = repository
        .find_by_name("LegacySize")
        .await
        .expect("load full character");
    assert!(full.data_size > 0);

    let shallow = repository
        .find_all(true)
        .await
        .expect("load shallow character list");
    assert_eq!(shallow.len(), 1);
    assert_eq!(shallow[0].data_size, full.data_size);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn find_by_name_promotes_cached_shallow_character_to_full() {
    let (repository, root) = setup_repository().await;

    let mut character = Character::new(
        "cache_promotion".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    character.data.character_book = Some(json!({
        "entries": [
            { "id": 1, "content": "keep me" }
        ]
    }));
    character.data.system_prompt = "system".to_string();
    character.data.alternate_greetings = vec!["alt".to_string()];

    repository.save(&character).await.expect("save character");

    let shallow = repository
        .find_all(true)
        .await
        .expect("load shallow character list");
    assert_eq!(shallow.len(), 1);
    assert!(shallow[0].shallow, "list should be shallow");
    assert!(shallow[0].description.is_empty());
    assert!(shallow[0].data.character_book.is_none());

    let full = repository
        .find_by_name("cache_promotion")
        .await
        .expect("load full character");
    assert!(!full.shallow, "find_by_name should return full character");
    assert_eq!(full.description, "desc");
    assert_eq!(full.personality, "persona");
    assert_eq!(full.first_mes, "hello");
    assert_eq!(full.data.system_prompt, "system");
    assert_eq!(full.data.alternate_greetings, vec!["alt".to_string()]);
    assert!(full.data.character_book.is_some());

    let _ = fs::remove_dir_all(&root).await;
}
