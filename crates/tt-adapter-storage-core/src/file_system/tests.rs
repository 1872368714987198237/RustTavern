use super::*;
use super::replace::copy_file_no_replace;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::Read;
use tokio::fs as tokio_fs;

fn unique_temp_root() -> PathBuf {
    use rand::random;
    std::env::temp_dir().join(format!("rusttavern-file-system-{}", random::<u64>()))
}

#[test]
fn unique_temp_path_is_unique_and_adjacent() {
    let root = unique_temp_root();
    let target = root.join("a".repeat(255));

    let a = unique_temp_path(&target);
    let b = unique_temp_path(&target);

    assert_ne!(a, b);
    assert_eq!(a.parent(), target.parent());
    assert_eq!(b.parent(), target.parent());

    let a_name = a.file_name().and_then(|value| value.to_str()).unwrap_or("");
    assert!(a_name.starts_with(".tauritavern-"));
    assert!(a_name.ends_with(".tmp"));
    assert!(a_name.len() <= 255);
}

#[tokio::test]
async fn replace_file_with_fallback_overwrites_existing_file() {
    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;
    tokio_fs::create_dir_all(&root)
        .await
        .expect("create temp root");

    let target = root.join("target.txt");
    tokio_fs::write(&target, b"old")
        .await
        .expect("write existing target");

    let temp = root.join("temp.txt");
    tokio_fs::write(&temp, b"new")
        .await
        .expect("write temp file");

    replace_file_with_fallback(&temp, &target)
        .await
        .expect("replace file");

    let bytes = tokio_fs::read(&target).await.expect("read target");
    assert_eq!(&bytes, b"new");
    assert!(!temp.exists(), "temp file should be moved/removed");

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}

#[tokio::test]
async fn replace_file_with_fallback_rejects_missing_temp() {
    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;
    tokio_fs::create_dir_all(&root)
        .await
        .expect("create temp root");

    let temp = root.join("missing.txt");
    let target = root.join("target.txt");

    let error = replace_file_with_fallback(&temp, &target)
        .await
        .expect_err("missing temp should fail");

    assert!(matches!(
        error,
        DomainError::NotFound(message) if message.contains("Temp file not found")
    ));
    assert!(!target.exists(), "target should not be created");

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}

#[tokio::test]
async fn replace_file_with_fallback_copies_when_target_parent_is_missing() {
    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;
    tokio_fs::create_dir_all(&root)
        .await
        .expect("create temp root");

    let temp = root.join("temp.txt");
    let target = root.join("nested").join("target.txt");
    tokio_fs::write(&temp, b"new")
        .await
        .expect("write temp file");

    replace_file_with_fallback(&temp, &target)
        .await
        .expect("replace file through fallback");

    let bytes = tokio_fs::read(&target).await.expect("read target");
    assert_eq!(&bytes, b"new");
    assert!(!temp.exists(), "temp file should be removed");

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}

#[tokio::test]
async fn replace_file_with_fallback_rejects_directory_target_after_failed_rename() {
    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;
    tokio_fs::create_dir_all(&root)
        .await
        .expect("create temp root");

    let temp = root.join("temp.txt");
    let target = root.join("target");
    tokio_fs::write(&temp, b"new")
        .await
        .expect("write temp file");
    tokio_fs::create_dir_all(&target)
        .await
        .expect("create target directory");

    let error = replace_file_with_fallback(&temp, &target)
        .await
        .expect_err("directory target should fail");

    assert!(
        matches!(error, DomainError::InvalidData(message) if message.contains("Target path is not a file"))
    );
    assert!(temp.exists(), "temp file should remain for diagnosis");
    assert!(target.is_dir(), "target directory should remain intact");

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}

#[tokio::test]
async fn move_file_no_replace_with_fallback_moves_file() {
    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;
    tokio_fs::create_dir_all(&root)
        .await
        .expect("create temp root");

    let source = root.join("source.txt");
    let target = root.join("nested").join("target.txt");
    tokio_fs::write(&source, b"payload")
        .await
        .expect("write source file");

    move_file_no_replace_with_fallback(&source, &target)
        .await
        .expect("move file");

    let bytes = tokio_fs::read(&target).await.expect("read target");
    assert_eq!(&bytes, b"payload");
    assert!(!source.exists(), "source file should be moved/removed");

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}

#[tokio::test]
async fn move_file_no_replace_with_fallback_rejects_existing_target() {
    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;
    tokio_fs::create_dir_all(&root)
        .await
        .expect("create temp root");

    let source = root.join("source.txt");
    let target = root.join("target.txt");
    tokio_fs::write(&source, b"source")
        .await
        .expect("write source file");
    tokio_fs::write(&target, b"target")
        .await
        .expect("write target file");

    let error = move_file_no_replace_with_fallback(&source, &target)
        .await
        .expect_err("existing target should fail");

    assert!(
        matches!(error, DomainError::InvalidData(message) if message.contains("Target file already exists"))
    );
    assert_eq!(
        tokio_fs::read(&source).await.expect("read source"),
        b"source"
    );
    assert_eq!(
        tokio_fs::read(&target).await.expect("read target"),
        b"target"
    );

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}

#[tokio::test]
async fn copy_file_no_replace_keeps_existing_target() {
    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;
    tokio_fs::create_dir_all(&root)
        .await
        .expect("create temp root");

    let source = root.join("source.txt");
    let target = root.join("target.txt");
    tokio_fs::write(&source, b"source")
        .await
        .expect("write source file");
    tokio_fs::write(&target, b"target")
        .await
        .expect("write target file");

    let error = copy_file_no_replace(&source, &target)
        .await
        .expect_err("existing target should fail");

    assert!(!error.target_created);
    assert_eq!(
        tokio_fs::read(&source).await.expect("read source"),
        b"source"
    );
    assert_eq!(
        tokio_fs::read(&target).await.expect("read target"),
        b"target"
    );

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn replace_file_with_fallback_sync_overwrites_existing_file() {
    let root = unique_temp_root();
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create temp root");

    let target = root.join("target.txt");
    std::fs::write(&target, b"old").expect("write existing target");

    let temp = root.join("temp.txt");
    std::fs::write(&temp, b"new").expect("write temp file");

    replace_file_with_fallback_sync(&temp, &target).expect("replace file");

    let bytes = std::fs::read(&target).expect("read target");
    assert_eq!(&bytes, b"new");
    assert!(!temp.exists(), "temp file should be moved/removed");

    std::fs::remove_dir_all(&root).expect("remove temp root");
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn replace_file_with_fallback_sync_copies_when_target_parent_is_missing() {
    let root = unique_temp_root();
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create temp root");

    let temp = root.join("temp.txt");
    let target = root.join("nested").join("target.txt");
    std::fs::write(&temp, b"new").expect("write temp file");

    replace_file_with_fallback_sync(&temp, &target).expect("replace file through fallback");

    let bytes = std::fs::read(&target).expect("read target");
    assert_eq!(&bytes, b"new");
    assert!(!temp.exists(), "temp file should be removed");

    std::fs::remove_dir_all(&root).expect("remove temp root");
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn replace_file_with_fallback_sync_rejects_directory_target_after_failed_rename() {
    let root = unique_temp_root();
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create temp root");

    let temp = root.join("temp.txt");
    let target = root.join("target");
    std::fs::write(&temp, b"new").expect("write temp file");
    std::fs::create_dir_all(&target).expect("create target directory");

    let error = replace_file_with_fallback_sync(&temp, &target)
        .expect_err("directory target should fail");

    assert!(
        matches!(error, DomainError::InvalidData(message) if message.contains("Target path is not a file"))
    );
    assert!(temp.exists(), "temp file should remain for diagnosis");
    assert!(target.is_dir(), "target directory should remain intact");

    std::fs::remove_dir_all(&root).expect("remove temp root");
}

#[tokio::test]
async fn write_json_file_creates_parent_directory_and_round_trips() {
    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Sample {
        version: u32,
        name: String,
    }

    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;

    let path = root.join("a").join("b").join("c").join("settings.json");
    let sample = Sample {
        version: 1,
        name: "demo".to_string(),
    };

    write_json_file(&path, &sample)
        .await
        .expect("write json file");

    let loaded: Sample = read_json_file(&path).await.expect("read json file");
    assert_eq!(loaded, sample);

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}

#[tokio::test]
async fn write_json_file_replaces_target_entry_so_open_handles_keep_old_bytes() {
    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;
    tokio_fs::create_dir_all(&root)
        .await
        .expect("create temp root");

    let path = root.join("settings.json");
    write_json_file(&path, &json!({ "version": 1u32, "payload": "old" }))
        .await
        .expect("write initial json");

    // Keep the original file handle open across the rewrite. If the write is implemented
    // as temp+rename replacement, the open handle continues to point at the old inode.
    let mut old_handle = std::fs::File::open(&path).expect("open old handle");

    write_json_file(&path, &json!({ "version": 2u32, "payload": "new" }))
        .await
        .expect("write updated json");

    let mut old_contents = String::new();
    old_handle
        .read_to_string(&mut old_contents)
        .expect("read from old handle");

    let on_disk_contents = tokio_fs::read_to_string(&path)
        .await
        .expect("read via path");

    let old_json: Value = serde_json::from_str(&old_contents).expect("parse old json");
    let new_json: Value = serde_json::from_str(&on_disk_contents).expect("parse new json");

    assert_eq!(old_json.get("version"), Some(&json!(1u32)));
    assert_eq!(new_json.get("version"), Some(&json!(2u32)));

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}

#[tokio::test]
async fn write_json_file_does_not_modify_target_on_serialization_error() {
    struct FailingSerialize;

    impl Serialize for FailingSerialize {
        fn serialize<S>(&self, _serializer: S) -> Result<S::Ok, S::Error>
        where
            S: serde::Serializer,
        {
            Err(serde::ser::Error::custom("intentional serialization error"))
        }
    }

    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;
    tokio_fs::create_dir_all(&root)
        .await
        .expect("create temp root");

    let path = root.join("settings.json");
    write_json_file(&path, &json!({ "ok": true }))
        .await
        .expect("write initial json");

    let before: Value = read_json_file(&path).await.expect("read initial json");

    let err = write_json_file(&path, &FailingSerialize)
        .await
        .expect_err("expected serialization failure");

    match err {
        DomainError::InvalidData(_) => {}
        other => panic!("expected InvalidData, got {:?}", other),
    }

    let after: Value = read_json_file(&path).await.expect("read json after error");
    assert_eq!(after, before);

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}

#[tokio::test]
async fn read_json_file_returns_invalid_data_for_malformed_json() {
    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;
    tokio_fs::create_dir_all(&root)
        .await
        .expect("create temp root");

    let path = root.join("bad.json");
    tokio_fs::write(&path, b"{")
        .await
        .expect("write malformed json");

    let err = read_json_file::<Value>(&path)
        .await
        .expect_err("expected invalid json error");

    match err {
        DomainError::InvalidData(_) => {}
        other => panic!("expected InvalidData, got {:?}", other),
    }

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}

#[tokio::test]
async fn list_files_with_extension_filters_non_matching_entries() {
    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;
    tokio_fs::create_dir_all(&root)
        .await
        .expect("create temp root");

    tokio_fs::write(root.join("a.json"), b"{}")
        .await
        .expect("write a.json");
    tokio_fs::write(root.join("b.txt"), b"ok")
        .await
        .expect("write b.txt");
    tokio_fs::write(root.join("c.json"), b"{}")
        .await
        .expect("write c.json");

    tokio_fs::create_dir_all(root.join("sub"))
        .await
        .expect("create subdir");
    tokio_fs::write(root.join("sub").join("d.json"), b"{}")
        .await
        .expect("write sub/d.json");

    let mut results = list_files_with_extension(&root, "json")
        .await
        .expect("list json files");

    results.sort();

    let expected = vec![root.join("a.json"), root.join("c.json")];
    assert_eq!(results, expected);

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}

#[tokio::test]
async fn delete_file_is_idempotent() {
    let root = unique_temp_root();
    let _ = tokio_fs::remove_dir_all(&root).await;
    tokio_fs::create_dir_all(&root)
        .await
        .expect("create temp root");

    let path = root.join("to-delete.txt");
    tokio_fs::write(&path, b"hello").await.expect("write file");

    delete_file(&path).await.expect("delete file");
    assert!(!path.exists());

    delete_file(&path).await.expect("delete file again");
    assert!(!path.exists());

    tokio_fs::remove_dir_all(&root)
        .await
        .expect("remove temp root");
}
