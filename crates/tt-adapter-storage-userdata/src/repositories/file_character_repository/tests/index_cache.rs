use super::*;

#[tokio::test]
async fn shallow_index_signature_tracks_chat_stats_changes() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Indexed".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");

    let first = repository
        .find_all(true)
        .await
        .expect("load initial shallow list");
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].chat_size, 0);
    assert_eq!(first[0].date_last_chat, 0);

    let chat_dir = root.join("chats").join("Indexed");
    fs::create_dir_all(&chat_dir)
        .await
        .expect("create chat dir");
    fs::write(
        chat_dir.join("session.jsonl"),
        b"{}\n{\"mes\":\"hello\",\"send_date\":\"2026-01-02T03:04:05.000Z\"}\n",
    )
    .await
    .expect("write chat");

    let expected_chat_date = DateTime::parse_from_rfc3339("2026-01-02T03:04:05.000Z")
        .expect("parse chat timestamp")
        .timestamp_millis();
    expire_shallow_index_revalidation_window(&repository).await;
    let second = repository
        .find_all(true)
        .await
        .expect("reload shallow list");
    assert_eq!(second.len(), 1);
    assert!(second[0].chat_size > 0);
    assert_eq!(second[0].date_last_chat, expected_chat_date);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn persistent_shallow_index_is_used_after_repository_restart() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Indexed".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");

    let first = repository
        .find_all(true)
        .await
        .expect("create persistent shallow index");
    assert_eq!(first.len(), 1);

    let index_path = shallow_index_path(&root);
    assert!(
        index_path.is_file(),
        "persistent shallow index should be stored under default-user/user/cache"
    );

    let mut index_json: Value = serde_json::from_slice(
        &fs::read(&index_path)
            .await
            .expect("read persistent shallow index"),
    )
    .expect("parse persistent shallow index");
    index_json["entries"][0]["character"]["name"] =
        Value::String("From persistent index".to_string());
    fs::write(
        &index_path,
        serde_json::to_vec(&index_json).expect("serialize patched index"),
    )
    .await
    .expect("patch persistent shallow index");

    let restarted = repository_for_root(&root).await;
    let second = restarted
        .find_all(true)
        .await
        .expect("load persistent shallow index");
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].name, "From persistent index");
    assert!(second[0].shallow);
    assert_eq!(second[0].data_size, first[0].data_size);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn persistent_shallow_index_rebuilds_when_chat_signature_changes() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Indexed".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");
    repository
        .find_all(true)
        .await
        .expect("create persistent shallow index");

    let index_path = shallow_index_path(&root);
    let mut index_json: Value = serde_json::from_slice(
        &fs::read(&index_path)
            .await
            .expect("read persistent shallow index"),
    )
    .expect("parse persistent shallow index");
    index_json["entries"][0]["character"]["name"] = Value::String("Stale".to_string());
    fs::write(
        &index_path,
        serde_json::to_vec(&index_json).expect("serialize stale index"),
    )
    .await
    .expect("write stale persistent shallow index");

    let chat_dir = root.join("chats").join("Indexed");
    fs::create_dir_all(&chat_dir)
        .await
        .expect("create chat dir");
    fs::write(chat_dir.join("session.jsonl"), b"{}\n{\"mes\":\"hello\"}\n")
        .await
        .expect("write chat");

    let restarted = repository_for_root(&root).await;
    let rebuilt = restarted
        .find_all(true)
        .await
        .expect("rebuild stale persistent shallow index");
    assert_eq!(rebuilt.len(), 1);
    assert_eq!(rebuilt[0].name, "Indexed");
    assert!(rebuilt[0].chat_size > 0);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn invalid_persistent_shallow_index_is_ignored_and_rebuilt() {
    let (repository, root) = setup_repository().await;

    let character = Character::new(
        "Indexed".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&character).await.expect("save character");
    repository
        .find_all(true)
        .await
        .expect("create persistent shallow index");

    let index_path = shallow_index_path(&root);
    fs::write(&index_path, b"{not json")
        .await
        .expect("corrupt persistent shallow index");

    let restarted = repository_for_root(&root).await;
    let rebuilt = restarted
        .find_all(true)
        .await
        .expect("rebuild invalid persistent shallow index");
    assert_eq!(rebuilt.len(), 1);
    assert_eq!(rebuilt[0].name, "Indexed");

    let repaired: Value = serde_json::from_slice(
        &fs::read(&index_path)
            .await
            .expect("read rebuilt persistent shallow index"),
    )
    .expect("rebuilt persistent shallow index should be valid JSON");
    assert_eq!(repaired["schema_version"], Value::from(1));

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn persistent_shallow_index_io_errors_do_not_fail_character_operations() {
    let (repository, root) = setup_repository().await;

    let index_path = shallow_index_path(&root);
    fs::create_dir_all(&index_path)
        .await
        .expect("create directory at persistent shallow index path");

    let character = Character::new(
        "Indexed".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository
        .save(&character)
        .await
        .expect("save should ignore persistent shallow index remove failure");

    let characters = repository
        .find_all(true)
        .await
        .expect("shallow list should ignore persistent shallow index read/write failure");
    assert_eq!(characters.len(), 1);
    assert_eq!(characters[0].name, "Indexed");
    assert!(characters[0].shallow);
    assert!(repository.shallow_index_cache.lock().await.is_some());
    assert!(index_path.is_dir());

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn shallow_index_does_not_cache_partial_failures() {
    let (repository, root) = setup_repository().await;

    let good = Character::new(
        "Good".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&good).await.expect("save good character");

    let broken_path = root.join("characters").join("Broken.png");
    fs::write(&broken_path, b"not a png")
        .await
        .expect("write broken character");

    let first = repository
        .find_all(true)
        .await
        .expect("load shallow list with broken card");
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].name, "Good");
    assert!(repository.shallow_index_cache.lock().await.is_none());

    let fixed = Character::new(
        "Broken".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    let fixed_png = write_character_data_to_png(
        &build_minimal_png(),
        &serde_json::to_string(&fixed.to_v2()).expect("serialize fixed card"),
    )
    .expect("embed fixed card in png");
    fs::write(&broken_path, fixed_png)
        .await
        .expect("replace broken character");

    let mut names: Vec<String> = repository
        .find_all(true)
        .await
        .expect("reload shallow list")
        .into_iter()
        .map(|character| character.name)
        .collect();
    names.sort();
    assert_eq!(names, vec!["Broken".to_string(), "Good".to_string()]);

    let _ = fs::remove_dir_all(&root).await;
}

#[tokio::test]
async fn shallow_index_returns_stale_cache_when_refresh_partially_fails() {
    let (repository, root) = setup_repository().await;

    let good = Character::new(
        "Good".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    repository.save(&good).await.expect("save good character");

    let cached = repository
        .find_all(true)
        .await
        .expect("warm shallow index cache");
    assert_eq!(cached.len(), 1);
    assert_eq!(cached[0].name, "Good");
    assert!(repository.shallow_index_cache.lock().await.is_some());

    let broken_path = root.join("characters").join("Broken.png");
    fs::write(&broken_path, b"not a png")
        .await
        .expect("write broken character");

    expire_shallow_index_revalidation_window(&repository).await;
    let stale = repository
        .find_all(true)
        .await
        .expect("load stale shallow index");
    assert_eq!(stale.len(), 1);
    assert_eq!(stale[0].name, "Good");
    assert_eq!(
        repository
            .shallow_index_cache
            .lock()
            .await
            .as_ref()
            .expect("stale cache should remain")
            .characters
            .len(),
        1
    );

    let fixed = Character::new(
        "Broken".to_string(),
        "desc".to_string(),
        "persona".to_string(),
        "hello".to_string(),
    );
    let fixed_png = write_character_data_to_png(
        &build_minimal_png(),
        &serde_json::to_string(&fixed.to_v2()).expect("serialize fixed card"),
    )
    .expect("embed fixed card in png");
    fs::write(&broken_path, fixed_png)
        .await
        .expect("replace broken character");

    expire_shallow_index_revalidation_window(&repository).await;
    let mut names: Vec<String> = repository
        .find_all(true)
        .await
        .expect("reload complete shallow index")
        .into_iter()
        .map(|character| character.name)
        .collect();
    names.sort();
    assert_eq!(names, vec!["Broken".to_string(), "Good".to_string()]);

    let _ = fs::remove_dir_all(&root).await;
}
