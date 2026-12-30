use super::*;

#[tokio::test]
async fn chat_commit_protocol_rejects_invalid_frames_and_abort_is_idempotent() {
    let (repository, root) = setup_repository().await;
    let session = repository
        .begin(character_target("alice", "session"), false, None)
        .await
        .expect("begin chat commit");

    assert!(matches!(
        repository.append(&session.session_id, 0, &[]).await,
        Err(DomainError::InvalidData(_))
    ));
    assert!(matches!(
        repository.append(&session.session_id, 1, b"{}").await,
        Err(DomainError::InvalidData(_))
    ));
    let oversized = vec![0; session.max_frame_bytes as usize + 1];
    assert!(matches!(
        repository.append(&session.session_id, 0, &oversized).await,
        Err(DomainError::InvalidData(_))
    ));

    assert_eq!(
        repository
            .append(&session.session_id, 0, b"{}")
            .await
            .expect("append valid frame"),
        2
    );
    repository
        .abort(&session.session_id)
        .await
        .expect("abort session");
    repository
        .abort(&session.session_id)
        .await
        .expect("repeat abort");
    repository
        .abort(&uuid::Uuid::new_v4().to_string())
        .await
        .expect("abort unknown session");
    assert!(matches!(
        repository.append(&session.session_id, 2, b"{}").await,
        Err(DomainError::NotFound(_))
    ));

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn chat_commit_preserves_exact_bytes_across_multiple_frames() {
    let (repository, root) = setup_repository().await;
    let payload = r#"{"user_name":"User"}
{"name":"Alice","mes":"你好"}"#
        .as_bytes();
    let session = repository
        .begin(character_target("alice", "multi-frame"), false, None)
        .await
        .expect("begin multi-frame commit");
    let boundaries = [1, 13, payload.len()];
    let mut start = 0;
    let mut offset = 0;

    for end in boundaries {
        offset = repository
            .append(&session.session_id, offset, &payload[start..end])
            .await
            .expect("append frame");
        start = end;
    }
    repository
        .finish(&session.session_id, payload.len() as u64)
        .await
        .expect("finish multi-frame commit");

    assert_eq!(
        repository
            .get_chat_payload_bytes("alice", "multi-frame")
            .await
            .expect("read multi-frame payload"),
        payload
    );
    let path = repository
        .get_chat_payload_path("alice", "multi-frame")
        .await
        .expect("resolve multi-frame payload path");
    let signature = repository
        .current_content_signature_for_size(&path, payload.len() as u64)
        .await
        .expect("successful commit records its content signature");
    let expected_digest: [u8; 32] = Sha256::digest(payload).into();
    assert_eq!(signature.sha256, expected_digest);

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn chat_commit_rejects_a_stale_baseline_instead_of_overwriting() {
    let (repository, root) = setup_repository().await;
    let target = character_target("alice", "baseline");
    let payload = payload_to_jsonl(&payload_with_integrity("shared-slug"));

    // Client A would have loaded this file and captured its signature; in the
    // meantime client B commits a newer version of the same chat.
    let first = commit_payload_bytes(&repository, target.clone(), payload.as_bytes(), false)
        .await
        .expect("first commit");

    // A stale baseline (file changed after this client loaded it) must be
    // rejected: the integrity slug is identical on both sides and would have
    // let the older copy silently drop B's messages.
    let stale = ChatPayloadBaseline {
        size: first.size,
        mtime_sec: first.mtime_sec.saturating_sub(1),
    };
    let stale_session = repository
        .begin(target.clone(), false, Some(stale))
        .await
        .expect("begin stale commit");
    repository
        .append(&stale_session.session_id, 0, payload.as_bytes())
        .await
        .expect("append stale payload");
    assert!(matches!(
        repository
            .finish(&stale_session.session_id, payload.len() as u64)
            .await,
        Err(DomainError::Conflict(_))
    ));

    // A baseline matching the file on disk commits and reports the published
    // signature so the client can adopt it without a re-read.
    let matching = ChatPayloadBaseline {
        size: first.size,
        mtime_sec: first.mtime_sec,
    };
    let matching_session = repository
        .begin(target, false, Some(matching))
        .await
        .expect("begin matching commit");
    repository
        .append(&matching_session.session_id, 0, payload.as_bytes())
        .await
        .expect("append payload");
    let second = repository
        .finish(&matching_session.session_id, payload.len() as u64)
        .await
        .expect("commit with matching baseline");
    assert!(second.mtime_sec >= first.mtime_sec);

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn chat_commit_does_not_hash_when_automatic_history_is_disabled() {
    let (repository, root) = setup_repository().await;
    let payload = payload_to_jsonl(&payload_with_integrity("hash-policy"));

    let mut automatic_disabled = backup_policy(-1, -1, -1);
    automatic_disabled.automatic_enabled = false;
    apply_and_reconcile_backups(&repository, automatic_disabled).await;
    commit_payload_bytes(
        &repository,
        character_target("Alice", "automatic-disabled"),
        payload.as_bytes(),
        false,
    )
    .await
    .expect("commit with automatic history disabled");
    let disabled_path = repository
        .get_chat_payload_path("Alice", "automatic-disabled")
        .await
        .expect("resolve disabled current");
    assert!(
        repository
            .current_content_signature_for_size(&disabled_path, payload.len() as u64)
            .await
            .is_none()
    );

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn global_invalidation_prevents_an_inflight_commit_from_restoring_old_provenance() {
    let (repository, root) = setup_repository().await;
    let payload = payload_to_jsonl(&payload_with_integrity("signature-epoch"));
    let session = repository
        .begin(character_target("Alice", "session"), false, None)
        .await
        .expect("begin commit");
    repository
        .append(&session.session_id, 0, payload.as_bytes())
        .await
        .expect("append payload");

    repository.invalidate_all_payload_signatures().await;
    repository
        .finish(&session.session_id, payload.len() as u64)
        .await
        .expect("publish current after invalidation");

    let path = repository
        .get_chat_payload_path("Alice", "session")
        .await
        .expect("resolve current");
    assert!(
        repository
            .current_content_signature_for_size(&path, payload.len() as u64)
            .await
            .is_none()
    );

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn chat_commit_size_mismatch_preserves_current_and_consumes_session() {
    let (repository, root) = setup_repository().await;
    let old_payload = payload_to_jsonl(&payload_with_message(
        "same",
        "2026-01-01T00:00:00.000Z",
        "old",
        "Assistant",
    ));
    commit_payload_bytes(
        &repository,
        character_target("alice", "session"),
        old_payload.as_bytes(),
        false,
    )
    .await
    .expect("commit old current");
    let new_payload = payload_to_jsonl(&payload_with_message(
        "same",
        "2026-01-01T00:00:01.000Z",
        "new",
        "Assistant",
    ));
    let session = repository
        .begin(character_target("alice", "session"), false, None)
        .await
        .expect("begin replacement");
    repository
        .append(&session.session_id, 0, new_payload.as_bytes())
        .await
        .expect("append replacement");

    assert!(matches!(
        repository
            .finish(&session.session_id, new_payload.len() as u64 + 1)
            .await,
        Err(DomainError::InvalidData(_))
    ));
    assert_eq!(
        repository
            .get_chat_payload_bytes("alice", "session")
            .await
            .expect("read preserved current"),
        old_payload.as_bytes()
    );
    assert!(matches!(
        repository
            .finish(&session.session_id, new_payload.len() as u64)
            .await,
        Err(DomainError::NotFound(_))
    ));
    let mut staging_entries = fs::read_dir(&repository.chat_commit_staging_dir)
        .await
        .expect("read staging directory");
    assert!(
        staging_entries
            .next_entry()
            .await
            .expect("read staging entry")
            .is_none()
    );

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn streaming_chat_commit_keeps_old_current_visible_until_finish() {
    let (repository, root) = setup_repository().await;
    let old_payload = payload_to_jsonl(&payload_with_message(
        "same",
        "2026-01-01T00:00:00.000Z",
        "old",
        "Assistant",
    ));
    commit_payload_bytes(
        &repository,
        character_target("alice", "session"),
        old_payload.as_bytes(),
        false,
    )
    .await
    .expect("commit old current");
    let new_payload = payload_to_jsonl(&payload_with_message(
        "same",
        "2026-01-01T00:00:01.000Z",
        "new",
        "Assistant",
    ));
    let session = repository
        .begin(character_target("alice", "session"), false, None)
        .await
        .expect("begin replacement");
    let split = new_payload.len() / 2;
    repository
        .append(&session.session_id, 0, &new_payload.as_bytes()[..split])
        .await
        .expect("append partial replacement");

    assert_eq!(
        repository
            .get_chat_payload_bytes("alice", "session")
            .await
            .expect("read current during streaming"),
        old_payload.as_bytes()
    );
    repository
        .abort(&session.session_id)
        .await
        .expect("abort partial replacement");

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn forced_chat_commit_still_rejects_an_invalid_header() {
    let (repository, root) = setup_repository().await;
    let old_payload = payload_to_jsonl(&payload_with_integrity("old"));
    commit_payload_bytes(
        &repository,
        character_target("alice", "session"),
        old_payload.as_bytes(),
        false,
    )
    .await
    .expect("commit old current");

    let session = repository
        .begin(character_target("alice", "session"), true, None)
        .await
        .expect("begin forced replacement");
    repository
        .append(&session.session_id, 0, b"[]")
        .await
        .expect("append invalid header");
    assert!(matches!(
        repository.finish(&session.session_id, 2).await,
        Err(DomainError::InvalidData(_))
    ));
    assert_eq!(
        repository
            .get_chat_payload_bytes("alice", "session")
            .await
            .expect("read preserved current"),
        old_payload.as_bytes()
    );

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn same_target_sessions_are_complete_and_last_finish_wins() {
    let (repository, root) = setup_repository().await;
    let payload_a = payload_to_jsonl(&payload_with_message(
        "same",
        "2026-01-01T00:00:00.000Z",
        "a",
        "Assistant",
    ));
    let payload_b = payload_to_jsonl(&payload_with_message(
        "same",
        "2026-01-01T00:00:01.000Z",
        "b",
        "Assistant",
    ));
    let target = character_target("alice", "session");
    let session_a = repository
        .begin(target.clone(), false, None)
        .await
        .expect("begin a");
    let session_b = repository.begin(target, false, None).await.expect("begin b");
    repository
        .append(&session_a.session_id, 0, payload_a.as_bytes())
        .await
        .expect("append a");
    repository
        .append(&session_b.session_id, 0, payload_b.as_bytes())
        .await
        .expect("append b");

    repository
        .finish(&session_a.session_id, payload_a.len() as u64)
        .await
        .expect("finish a");
    assert_eq!(
        repository
            .get_chat_payload_bytes("alice", "session")
            .await
            .expect("read a"),
        payload_a.as_bytes()
    );
    repository
        .finish(&session_b.session_id, payload_b.len() as u64)
        .await
        .expect("finish b");
    assert_eq!(
        repository
            .get_chat_payload_bytes("alice", "session")
            .await
            .expect("read b"),
        payload_b.as_bytes()
    );

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn chat_commit_sessions_have_a_small_hard_limit() {
    let (repository, root) = setup_repository().await;
    let target = character_target("alice", "session");
    let mut sessions = Vec::new();

    for _ in 0..MAX_ACTIVE_CHAT_COMMIT_SESSIONS {
        sessions.push(
            repository
                .begin(target.clone(), false, None)
                .await
                .expect("begin within session limit"),
        );
    }

    assert!(matches!(
        repository.begin(target.clone(), false, None).await,
        Err(DomainError::Conflict(_))
    ));

    let released = sessions.pop().expect("session to release");
    repository
        .abort(&released.session_id)
        .await
        .expect("release session capacity");
    let replacement = repository
        .begin(target, false, None)
        .await
        .expect("begin after releasing capacity");

    for session in sessions.into_iter().chain(std::iter::once(replacement)) {
        repository
            .abort(&session.session_id)
            .await
            .expect("abort test session");
    }

    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn stale_chat_commit_sessions_are_reaped_before_the_limit_applies() {
    let (repository, root) = setup_repository().await;
    let target = character_target("alice", "stale");

    for _ in 0..MAX_ACTIVE_CHAT_COMMIT_SESSIONS {
        repository
            .begin(target.clone(), false, None)
            .await
            .expect("begin within session limit");
    }

    // Clients that vanished mid-upload: the sessions sit in the map and nothing
    // will ever finish or abort them.
    {
        let sessions = repository.chat_commit_sessions.lock().await;
        assert_eq!(sessions.len(), MAX_ACTIVE_CHAT_COMMIT_SESSIONS);
        for session in sessions.values() {
            let mut entry = session.lock().await;
            entry.created_at = Instant::now() - CHAT_COMMIT_SESSION_TTL - Duration::from_secs(1);
        }
    }

    let replacement = repository
        .begin(target, false, None)
        .await
        .expect("stale sessions should be reaped instead of blocking the cap");

    let staged = std::fs::read_dir(&repository.chat_commit_staging_dir)
        .expect("staging dir should be readable")
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "partial")
        })
        .count();
    assert_eq!(staged, 1, "only the live session should keep a stage file");

    repository
        .abort(&replacement.session_id)
        .await
        .expect("abort replacement session");
    let _ = fs::remove_dir_all(root).await;
}

#[tokio::test]
async fn startup_cleanup_removes_only_chat_commit_staging() {
    let (repository, root) = setup_repository().await;
    let unrelated = root.join(".staging").join("other-state");
    fs::create_dir_all(&repository.chat_commit_staging_dir)
        .await
        .expect("create commit staging");
    fs::create_dir_all(&unrelated)
        .await
        .expect("create unrelated staging");
    fs::write(
        repository.chat_commit_staging_dir.join("orphan.partial"),
        b"partial",
    )
    .await
    .expect("write orphan");
    fs::write(unrelated.join("keep"), b"keep")
        .await
        .expect("write unrelated file");

    repository
        .cleanup_orphaned_chat_commit_staging()
        .await
        .expect("clean orphan staging");

    assert!(!repository.chat_commit_staging_dir.exists());
    assert!(unrelated.join("keep").exists());
    let _ = fs::remove_dir_all(root).await;
}
