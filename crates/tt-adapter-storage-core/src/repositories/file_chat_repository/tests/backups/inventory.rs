use super::super::*;

#[tokio::test]
async fn truncated_zstd_backup_does_not_poison_healthy_inventory_entries() {
    let (repository, root) = setup_repository().await;
    let mut policy = backup_policy(-1, -1, -1);
    policy.zstd_compression_enabled = true;
    apply_and_reconcile_backups(&repository, policy).await;

    let source = root.join("source.jsonl");
    let healthy_payload = payload_to_jsonl(&payload_with_integrity("healthy"));
    fs::write(&source, &healthy_payload)
        .await
        .expect("write healthy source");
    repository
        .backup_chat_file_explicit(&source, "Alice")
        .await
        .expect("create healthy zstd backup");
    let healthy = repository
        .list_chat_backup_files()
        .await
        .expect("list healthy zstd backup")
        .pop()
        .expect("healthy zstd descriptor");

    fs::write(
        &source,
        payload_to_jsonl(&payload_with_integrity("truncated")),
    )
    .await
    .expect("write source to corrupt");
    repository
        .backup_chat_file_explicit(&source, "Alice")
        .await
        .expect("create zstd backup to corrupt");
    let descriptor = repository
        .list_chat_backup_files()
        .await
        .expect("list zstd backups")
        .into_iter()
        .find(|candidate| candidate.file_name != healthy.file_name)
        .expect("zstd descriptor to corrupt");
    let compressed_len = fs::metadata(&descriptor.path)
        .await
        .expect("read zstd metadata")
        .len();
    fs::OpenOptions::new()
        .write(true)
        .open(&descriptor.path)
        .await
        .expect("open zstd backup for truncation")
        .set_len(compressed_len - 4)
        .await
        .expect("truncate zstd checksum");
    set_backup_modified(&healthy.path, UNIX_EPOCH + Duration::from_secs(1))
        .await
        .expect("age healthy backup");
    set_backup_modified(&descriptor.path, UNIX_EPOCH + Duration::from_secs(2))
        .await
        .expect("make corrupt backup newest");

    assert!(
        repository
            .materialize_chat_backup(&descriptor.file_name)
            .await
            .is_err()
    );
    assert!(
        repository
            .restore_character_chat_backup(&descriptor.file_name, "alice", "Alice")
            .await
            .is_err()
    );
    let mut staging_entries = fs::read_dir(&repository.chat_commit_staging_dir)
        .await
        .expect("read chat staging directory");
    assert!(
        staging_entries
            .next_entry()
            .await
            .expect("read chat staging entry")
            .is_none()
    );

    repository
        .apply_chat_backup_settings(backup_policy(-1, -1, -1))
        .await
        .expect("disable compression");
    assert!(
        repository.reconcile_chat_backups().await.is_err(),
        "corrupt zstd must fail background conversion"
    );
    assert!(descriptor.path.exists());
    assert!(!root.join("backups").join(&descriptor.file_name).exists());
    assert_eq!(
        repository
            .list_chat_backup_files()
            .await
            .expect("list usable inventory after conversion failure")
            .len(),
        2
    );
    assert!(root.join("backups").join(&healthy.file_name).exists());
    assert!(!healthy.path.exists());
    let materialized = repository
        .materialize_chat_backup(&healthy.file_name)
        .await
        .expect("materialize converted healthy backup");
    assert_eq!(
        fs::read(&materialized)
            .await
            .expect("read converted healthy backup"),
        healthy_payload.as_bytes()
    );
    repository
        .discard_chat_backup_materialization(&materialized)
        .await
        .expect("discard healthy materialization");
    let mut backup_entries = fs::read_dir(root.join("backups"))
        .await
        .expect("read backup directory");
    while let Some(entry) = backup_entries
        .next_entry()
        .await
        .expect("read backup entry")
    {
        assert!(
            !entry
                .file_name()
                .to_string_lossy()
                .starts_with(".tmp-chat-backup-")
        );
    }
    repository
        .delete_chat_backup(&descriptor.file_name)
        .await
        .expect("delete failed conversion source");
    repository
        .reconcile_chat_backups()
        .await
        .expect("finish convergence after removing corrupt backup");
    assert_eq!(backup_file_names(&root).await, vec![healthy.file_name]);

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn inventory_recovers_interrupted_conversion_using_the_selected_format() {
    let (repository, root) = setup_repository().await;
    let logical_name = "chat_alice_20260101-000000.jsonl";
    let raw_path = root.join("backups").join(logical_name);
    let compressed_path = root.join("backups").join(format!("{logical_name}.zst"));
    let payload = payload_to_jsonl(&payload_with_integrity("collision"));
    fs::write(&raw_path, payload.as_bytes())
        .await
        .expect("write raw backup");
    let compressed = zstd::stream::encode_all(payload.as_bytes(), 1).expect("compress backup");
    fs::write(&compressed_path, &compressed)
        .await
        .expect("write zstd backup");

    repository
        .reconcile_chat_backups()
        .await
        .expect("raw policy should finish interrupted conversion");
    assert!(raw_path.exists());
    assert!(!compressed_path.exists());

    let raw_modified = fs::metadata(&raw_path)
        .await
        .expect("read raw metadata")
        .modified()
        .expect("read raw mtime");
    fs::write(&compressed_path, compressed)
        .await
        .expect("recreate zstd backup");
    let mut compressed_policy = backup_policy(-1, -1, -1);
    compressed_policy.zstd_compression_enabled = true;
    repository
        .apply_chat_backup_settings(compressed_policy)
        .await
        .expect("enable compression");
    repository
        .reconcile_chat_backups()
        .await
        .expect("zstd policy should finish interrupted conversion");
    assert!(!raw_path.exists());
    assert!(compressed_path.exists());
    assert_eq!(
        fs::metadata(&compressed_path)
            .await
            .expect("read recovered zstd metadata")
            .modified()
            .expect("read recovered zstd mtime"),
        raw_modified
    );
}

#[tokio::test]
async fn inventory_enforces_prefix_and_global_file_limits() {
    let (repository, root) = setup_repository().await;
    apply_and_reconcile_backups(&repository, backup_policy(2, 3, -1)).await;
    let source = root.join("source.jsonl");
    fs::write(&source, payload_to_jsonl(&payload_with_integrity("quota")))
        .await
        .expect("write source");

    for _ in 0..3 {
        repository
            .backup_chat_file_explicit(&source, "Alice")
            .await
            .expect("backup Alice");
    }
    for _ in 0..2 {
        repository
            .backup_chat_file_explicit(&source, "Bob")
            .await
            .expect("backup Bob");
    }

    let names = backup_file_names(&root).await;
    assert_eq!(names.len(), 3);
    assert!(
        names
            .iter()
            .filter(|name| name.starts_with("chat_alice_"))
            .count()
            <= 2
    );
    assert!(
        names
            .iter()
            .filter(|name| name.starts_with("chat_bob_"))
            .count()
            <= 2
    );
}

#[tokio::test]
async fn reconcile_prunes_legacy_overage_and_zero_limit_clears_history() {
    let (repository, root) = setup_repository().await;
    for index in 0..4 {
        fs::write(
            root.join("backups")
                .join(format!("chat_alice_20260101-00000{index}.jsonl")),
            payload_to_jsonl(&payload_with_integrity("legacy")),
        )
        .await
        .expect("write legacy backup");
    }

    apply_and_reconcile_backups(&repository, backup_policy(2, 3, -1)).await;
    assert_eq!(backup_file_names(&root).await.len(), 2);

    apply_and_reconcile_backups(&repository, backup_policy(0, -1, -1)).await;
    assert!(backup_file_names(&root).await.is_empty());
}

#[tokio::test]
async fn reconcile_removes_only_reserved_stale_staging_names() {
    let (repository, root) = setup_repository().await;
    let staging = root.join("backups").join(format!(
        ".tmp-chat-backup-{}",
        uuid::Uuid::new_v4().simple()
    ));
    let unrelated = root
        .join("backups")
        .join(".tmp-chat-backup-not-a-valid-uuid");
    fs::write(&staging, b"partial")
        .await
        .expect("write reserved staging");
    fs::write(&unrelated, b"keep")
        .await
        .expect("write unrelated temp");

    apply_and_reconcile_backups(&repository, backup_policy(-1, -1, -1)).await;

    assert!(!staging.exists());
    assert!(unrelated.exists());
}

#[tokio::test]
async fn automatic_quota_rejection_does_not_fail_current_save() {
    let (repository, root) = setup_repository().await;
    apply_and_reconcile_backups(&repository, backup_policy(-1, -1, 1)).await;
    let source = root.join("source.jsonl");
    let payload = payload_to_jsonl(&payload_with_integrity("too-large"));
    fs::write(&source, &payload).await.expect("write source");

    commit_character_payload_file(&repository, "Alice", "session", &source, false)
        .await
        .expect("current save must succeed");
    assert!(backup_file_names(&root).await.is_empty());

    repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect("automatic quota rejection is an expected skip");
    assert!(backup_file_names(&root).await.is_empty());

    let error = repository
        .backup_chat("Alice", "session")
        .await
        .expect_err("explicit backup must expose quota rejection");
    assert!(matches!(error, DomainError::Conflict(_)));
    assert_eq!(
        repository
            .get_chat_payload_bytes("Alice", "session")
            .await
            .expect("read committed current payload"),
        payload.as_bytes()
    );
}

#[tokio::test]
async fn automatic_character_and_group_snapshots_run_only_when_requested() {
    let (repository, root) = setup_repository().await;
    apply_and_reconcile_backups(&repository, backup_policy(-1, -1, -1)).await;
    let source = root.join("source.jsonl");
    fs::write(
        &source,
        payload_to_jsonl(&payload_with_integrity("automatic")),
    )
    .await
    .expect("write source");

    commit_character_payload_file(&repository, "Alice", "session", &source, false)
        .await
        .expect("save character current");
    commit_group_payload_file(&repository, "group-session", &source, false)
        .await
        .expect("save group current");
    assert!(backup_file_names(&root).await.is_empty());

    repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect("automatic character snapshot");
    repository
        .backup_group_chat_automatic("group-session")
        .await
        .expect("automatic group snapshot");

    assert_eq!(backup_file_names(&root).await.len(), 2);
}

#[tokio::test]
async fn automatic_deduplication_preserves_prefix_and_latest_state() {
    let (repository, root) = setup_repository().await;
    apply_and_reconcile_backups(&repository, backup_policy(-1, -1, -1)).await;
    let payload_a = payload_to_jsonl(&payload_with_message(
        "timeline",
        "2026-01-01T00:00:00.000Z",
        "alpha",
        "Assistant",
    ));
    let payload_b = payload_to_jsonl(&payload_with_message(
        "timeline",
        "2026-01-01T00:00:00.000Z",
        "bravo",
        "Assistant",
    ));
    assert_eq!(payload_a.len(), payload_b.len());

    commit_payload_bytes(
        &repository,
        character_target("Alice", "session-one"),
        payload_a.as_bytes(),
        false,
    )
    .await
    .expect("commit first state");
    repository
        .backup_chat_automatic("Alice", "session-one")
        .await
        .expect("create first automatic snapshot");
    let first_names = backup_file_names(&root).await;
    repository
        .backup_chat_automatic("Alice", "session-one")
        .await
        .expect("skip unchanged automatic snapshot");
    assert_eq!(backup_file_names(&root).await, first_names);

    commit_payload_bytes(
        &repository,
        character_target("Alice", "session-two"),
        payload_a.as_bytes(),
        false,
    )
    .await
    .expect("commit same bytes to another source");
    repository
        .backup_chat_automatic("Alice", "session-two")
        .await
        .expect("same bytes under the latest prefix remain redundant");
    assert_eq!(backup_file_names(&root).await.len(), 1);

    commit_payload_bytes(
        &repository,
        character_target("Alice", "session-one"),
        payload_b.as_bytes(),
        false,
    )
    .await
    .expect("commit second state with the same length");
    repository
        .backup_chat_automatic("Alice", "session-one")
        .await
        .expect("changed digest creates a snapshot");
    commit_payload_bytes(
        &repository,
        character_target("Alice", "session-one"),
        payload_a.as_bytes(),
        false,
    )
    .await
    .expect("restore first state");
    repository
        .backup_chat_automatic("Alice", "session-one")
        .await
        .expect("A-B-A creates the third timeline state");
    assert_eq!(backup_file_names(&root).await.len(), 3);

    let current_path = repository
        .get_chat_payload_path("Alice", "session-one")
        .await
        .expect("resolve current path");
    let _snapshot_guard = repository
        .acquire_payload_snapshot_lock(&current_path)
        .await;
    repository
        .backup_chat_file_automatic(&current_path, "Bob")
        .await
        .expect("same source under a new prefix gets a snapshot");
    assert_eq!(backup_file_names(&root).await.len(), 4);

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn settings_reconciliation_preserves_tracked_backup_provenance() {
    let (repository, root) = setup_repository().await;
    apply_and_reconcile_backups(&repository, backup_policy(-1, -1, -1)).await;
    let payload = payload_to_jsonl(&payload_with_integrity("explicit"));
    commit_payload_bytes(
        &repository,
        character_target("Alice", "session"),
        payload.as_bytes(),
        false,
    )
    .await
    .expect("commit current");

    repository
        .backup_chat("Alice", "session")
        .await
        .expect("first explicit snapshot");
    repository
        .backup_chat("Alice", "session")
        .await
        .expect("second explicit snapshot");
    repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect("automatic snapshot reuses the latest explicit signature");
    assert_eq!(backup_file_names(&root).await.len(), 2);

    repository
        .apply_chat_backup_settings(backup_policy(-1, 10, -1))
        .await
        .expect("change backup quota");
    repository
        .reconcile_chat_backups()
        .await
        .expect("rebuild inventory after a settings change");
    repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect("tracked snapshot still suppresses a duplicate");
    assert_eq!(backup_file_names(&root).await.len(), 2);

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn cache_reconcile_forgets_backup_provenance_before_the_background_rescan() {
    let (repository, root) = setup_repository().await;
    apply_and_reconcile_backups(&repository, backup_policy(-1, -1, -1)).await;
    let payload = payload_to_jsonl(&payload_with_integrity("external-reconcile"));

    commit_payload_bytes(
        &repository,
        character_target("Alice", "session"),
        payload.as_bytes(),
        false,
    )
    .await
    .expect("commit current");
    repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect("create tracked snapshot");
    assert_eq!(backup_file_names(&root).await.len(), 1);

    <FileChatRepository as ChatRepository>::clear_cache(&repository)
        .await
        .expect("clear external content provenance");
    commit_payload_bytes(
        &repository,
        character_target("Alice", "session"),
        payload.as_bytes(),
        false,
    )
    .await
    .expect("recommit current after cache reconcile");
    repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect("unknown backup provenance creates conservatively");
    repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect("newly tracked snapshot suppresses the next duplicate");
    assert_eq!(backup_file_names(&root).await.len(), 2);

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn automatic_duplicate_skip_does_not_rotate_quota_entry() {
    let (repository, root) = setup_repository().await;
    apply_and_reconcile_backups(&repository, backup_policy(1, 1, -1)).await;
    let payload = payload_to_jsonl(&payload_with_integrity("quota-duplicate"));
    commit_payload_bytes(
        &repository,
        character_target("Alice", "session"),
        payload.as_bytes(),
        false,
    )
    .await
    .expect("commit current");
    repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect("create quota entry");
    let names = backup_file_names(&root).await;

    repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect("skip duplicate before eviction");
    assert_eq!(backup_file_names(&root).await, names);

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn non_c2_mutation_fails_closed_and_group_uses_the_same_guard() {
    let (repository, root) = setup_repository().await;
    apply_and_reconcile_backups(&repository, backup_policy(-1, -1, -1)).await;
    let payload = payload_with_integrity("mutation");
    let jsonl = format!("{}\n", payload_to_jsonl(&payload));
    commit_payload_bytes(
        &repository,
        character_target("Alice", "session"),
        jsonl.as_bytes(),
        false,
    )
    .await
    .expect("commit current");
    repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect("create tracked snapshot");

    let current_path = repository
        .get_chat_payload_path("Alice", "session")
        .await
        .expect("resolve current path");
    let write_guard = repository
        .acquire_payload_mutation_lock(&current_path)
        .await;
    repository
        .write_payload_to_path_locked(&write_guard, &current_path, &payload, false)
        .await
        .expect("rewrite the same bytes through a non-C2 mutation");
    // A writer that bypasses the commit protocol holds the payload lock only
    // while it writes. The automatic backup takes that lock itself and defers
    // (Transient) while it is busy, so the guard must be gone by then.
    drop(write_guard);
    assert_eq!(
        fs::read(&current_path)
            .await
            .expect("read rewritten current"),
        jsonl.as_bytes()
    );
    assert!(
        repository
            .current_content_signature_for_size(&current_path, jsonl.len() as u64)
            .await
            .is_none()
    );
    repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect("unknown digest creates a conservative snapshot");
    assert_eq!(backup_file_names(&root).await.len(), 2);

    commit_payload_bytes(
        &repository,
        ChatPayloadTarget::Group {
            chat_id: "group-session".to_string(),
        },
        jsonl.as_bytes(),
        false,
    )
    .await
    .expect("commit group current");
    repository
        .backup_group_chat_automatic("group-session")
        .await
        .expect("create group snapshot");
    repository
        .backup_group_chat_automatic("group-session")
        .await
        .expect("skip unchanged group snapshot");
    assert_eq!(backup_file_names(&root).await.len(), 3);

    let group_path = repository
        .get_group_chat_path("group-session")
        .expect("resolve group path");
    assert!(
        repository
            .current_content_signature_for_size(&group_path, jsonl.len() as u64)
            .await
            .is_some()
    );
    <FileChatRepository as ChatRepository>::clear_cache(&repository)
        .await
        .expect("clear chat runtime cache");
    assert!(
        repository
            .current_content_signature_for_size(&group_path, jsonl.len() as u64)
            .await
            .is_none()
    );

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn automatic_snapshot_defers_instead_of_waiting_for_a_busy_current() {
    let (repository, root) = setup_repository().await;
    apply_and_reconcile_backups(&repository, backup_policy(-1, -1, -1)).await;
    let source = root.join("source.jsonl");
    fs::write(
        &source,
        payload_to_jsonl(&payload_with_integrity("automatic-busy")),
    )
    .await
    .expect("write source");
    commit_character_payload_file(&repository, "Alice", "session", &source, false)
        .await
        .expect("save character current");

    let current_path = repository
        .get_chat_payload_path("Alice", "session")
        .await
        .expect("resolve current path");
    let current_guard = repository
        .acquire_payload_mutation_lock(&current_path)
        .await;
    let error = repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect_err("busy current should defer the automatic snapshot");
    assert!(matches!(error, DomainError::Transient(_)));
    assert!(backup_file_names(&root).await.is_empty());

    drop(current_guard);
    repository
        .backup_chat_automatic("Alice", "session")
        .await
        .expect("automatic snapshot after current writer finishes");
    assert_eq!(backup_file_names(&root).await.len(), 1);
}

#[tokio::test]
async fn automatic_toggle_does_not_disable_explicit_backups() {
    let (repository, root) = setup_repository().await;
    let mut policy = backup_policy(-1, -1, -1);
    policy.automatic_enabled = false;
    apply_and_reconcile_backups(&repository, policy).await;
    let source = root.join("source.jsonl");
    fs::write(&source, payload_to_jsonl(&payload_with_integrity("manual")))
        .await
        .expect("write source");

    commit_character_payload_file(&repository, "Alice", "session", &source, false)
        .await
        .expect("save current chat");
    assert!(backup_file_names(&root).await.is_empty());

    repository
        .backup_chat("Alice", "session")
        .await
        .expect("explicit backup remains enabled");
    assert_eq!(backup_file_names(&root).await.len(), 1);
}

#[tokio::test]
async fn manual_delete_updates_inventory_backed_list() {
    let (repository, root) = setup_repository().await;
    apply_and_reconcile_backups(&repository, backup_policy(-1, -1, -1)).await;
    let source = root.join("source.jsonl");
    fs::write(&source, payload_to_jsonl(&payload_with_integrity("delete")))
        .await
        .expect("write source");
    repository
        .backup_chat_file_explicit(&source, "Alice")
        .await
        .expect("create backup");
    let file_name = repository
        .list_chat_backup_files()
        .await
        .expect("list inventory")
        .pop()
        .expect("backup descriptor")
        .file_name;

    repository
        .delete_chat_backup(&file_name)
        .await
        .expect("delete backup");

    assert!(
        repository
            .list_chat_backup_files()
            .await
            .expect("list inventory after delete")
            .is_empty()
    );
}

#[tokio::test]
async fn backup_list_uses_inventory_until_an_explicit_reconcile() {
    let (repository, root) = setup_repository().await;
    let policy = backup_policy(-1, -1, -1);
    apply_and_reconcile_backups(&repository, policy).await;
    fs::write(
        root.join("backups/chat_external_20260101-000000.jsonl"),
        payload_to_jsonl(&payload_with_integrity("external")),
    )
    .await
    .expect("write external backup");

    assert!(
        repository
            .list_chat_backup_files()
            .await
            .expect("list cached inventory")
            .is_empty()
    );

    repository
        .reconcile_chat_backups()
        .await
        .expect("reconcile external change");
    assert_eq!(
        repository
            .list_chat_backup_files()
            .await
            .expect("list rebuilt inventory")
            .len(),
        1
    );
}

#[tokio::test]
async fn explicit_access_retries_a_failed_inventory_build() {
    let (repository, root) = setup_repository().await;
    fs::write(
        root.join("backups/chat_external_20260101-000000.jsonl"),
        payload_to_jsonl(&payload_with_integrity("external")),
    )
    .await
    .expect("write external backup");
    repository.backup_history.lock().await.inventory =
        BackupInventoryState::Failed("transient scan failure".into());

    assert_eq!(
        repository
            .list_chat_backup_files()
            .await
            .expect("retry inventory build")
            .len(),
        1
    );
}

#[tokio::test]
async fn quota_cleanup_tolerates_an_externally_removed_backup() {
    let (repository, root) = setup_repository().await;
    apply_and_reconcile_backups(&repository, backup_policy(1, -1, -1)).await;
    let source = root.join("source.jsonl");
    fs::write(
        &source,
        payload_to_jsonl(&payload_with_integrity("missing")),
    )
    .await
    .expect("write source");
    repository
        .backup_chat_file_explicit(&source, "Alice")
        .await
        .expect("create first backup");
    let old_name = backup_file_names(&root).await.pop().expect("first backup");
    fs::remove_file(root.join("backups").join(old_name))
        .await
        .expect("remove backup outside repository");

    repository
        .backup_chat_file_explicit(&source, "Alice")
        .await
        .expect("replace stale inventory entry");

    assert_eq!(backup_file_names(&root).await.len(), 1);
}
