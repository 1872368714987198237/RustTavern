use rand::random;
use serde_json::json;
use tokio::fs;

use super::super::FileChatRepository;
use super::parse::SUMMARY_SCAN_BUFFER_BYTES;
use crate::chat_directory_identity::new_shared_chat_alias_store_for_user_dir;

#[tokio::test]
async fn backup_summary_streams_zstd_and_rejects_raw_bytes_with_zstd_suffix() {
    let root =
        std::env::temp_dir().join(format!("rusttavern-zstd-summary-{}", random::<u64>()));
    let backups_dir = root.join("backups");
    fs::create_dir_all(&backups_dir)
        .await
        .expect("create backup directory");

    let logical_file_name = "chat_alice_20260722-120000.jsonl";
    let physical_path = backups_dir.join(format!("{logical_file_name}.zst"));
    let raw_jsonl = [
        json!({
            "chat_metadata": { "chat_id_hash": 42 },
            "user_name": "User",
            "character_name": "Alice",
        })
        .to_string(),
        json!({
            "name": "User",
            "is_user": true,
            "send_date": "2026-07-21T00:00:00.000Z",
            "mes": "x".repeat(SUMMARY_SCAN_BUFFER_BYTES + 17),
            "extra": {},
        })
        .to_string(),
        json!({
            "name": "Alice",
            "is_user": false,
            "send_date": "2026-07-22T00:00:00.000Z",
            "mes": "tail response",
            "extra": {},
        })
        .to_string(),
    ]
    .join("\n");
    let compressed =
        zstd::stream::encode_all(raw_jsonl.as_bytes(), 1).expect("compress summary fixture");
    fs::write(&physical_path, &compressed)
        .await
        .expect("write zstd backup");

    let repository = FileChatRepository::with_chat_aliases(
        root.join("characters"),
        root.join("chats"),
        root.join("group chats"),
        backups_dir,
        new_shared_chat_alias_store_for_user_dir(&root),
    );
    let metadata = fs::metadata(&physical_path)
        .await
        .expect("read zstd backup metadata");
    let summary = repository
        .scan_chat_summary_file(
            &physical_path,
            "",
            logical_file_name,
            FileChatRepository::file_signature_from_metadata(&metadata),
            false,
        )
        .await
        .expect("scan zstd backup summary");

    assert_eq!(summary.summary.file_name, logical_file_name);
    assert_eq!(summary.summary.file_size, compressed.len() as u64);
    assert_eq!(summary.summary.message_count, 2);
    assert_eq!(summary.summary.preview, "tail response");

    fs::write(&physical_path, raw_jsonl)
        .await
        .expect("replace zstd backup with invalid raw bytes");
    assert!(
        repository
            .scan_chat_summary_file(
                &physical_path,
                "",
                logical_file_name,
                FileChatRepository::file_signature_from_metadata(&metadata),
                false,
            )
            .await
            .is_err(),
        "a .jsonl.zst backup must never fall back to raw JSONL"
    );

    let _ = fs::remove_dir_all(root).await;
}
