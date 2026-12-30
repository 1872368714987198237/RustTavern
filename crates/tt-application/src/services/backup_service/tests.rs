use tt_ports::backup_store::validate_backup_id;

use super::naming::{
    classify_backup_file, is_chat_backup_file, logical_chat_name, parse_chat_backup_name,
    sanitize_backup_component, validate_settings_target,
};

#[test]
fn settings_target_only_accepts_settings_json_names() {
    assert_eq!(validate_settings_target("settings.json").expect("settings"), "settings.json");
    assert_eq!(validate_settings_target(" settings-prod.json ").expect("settings-prod"), "settings-prod.json");
    assert_eq!(validate_settings_target("settings").expect("bare settings"), "settings.json");
    for invalid in ["other.json", "my-settings.json", "settings/other.json", "../settings.json", "settings.txt"] {
        assert!(validate_settings_target(invalid).is_err(), "{invalid} must be rejected");
    }
}

#[test]
fn backup_ids_reject_traversal_and_unknown_prefixes() {
    assert!(validate_backup_id("../settings.json").is_err());
    assert!(validate_backup_id("chat_a/20260101-000000.jsonl").is_err());
    assert!(validate_backup_id("random_file.json").is_err());
    assert!(validate_backup_id("chat_alice_20260101-000000.jsonl").is_ok());
    assert!(validate_backup_id("settings_20260101-000000.json").is_ok());
    assert!(validate_backup_id("character_alice_20260101-000000.png").is_ok());
}

#[test]
fn chat_backup_names_classify_and_parse() {
    assert_eq!(classify_backup_file("chat_alice_20260101-000000.jsonl"), Some("chat"));
    assert_eq!(classify_backup_file("chat_alice_20260101-000000.jsonl.zst"), Some("chat"));
    assert_eq!(classify_backup_file("character_alice_20260101-000000.png"), Some("character"));
    assert_eq!(classify_backup_file("settings_20260101-000000.json"), Some("settings"));
    assert_eq!(classify_backup_file("notes.txt"), None);
    assert!(is_chat_backup_file("chat_alice_20260101-000000.jsonl"));
    assert!(!is_chat_backup_file("character_alice_20260101-000000.png"));
    assert_eq!(
        logical_chat_name("chat_alice_20260101-000000.jsonl.zst"),
        "chat_alice_20260101-000000.jsonl"
    );

    let parsed = parse_chat_backup_name("chat_alice_20260101-000000.jsonl")
        .expect("chat backup name");
    assert_eq!(parsed.character_hint, "alice");
    assert!(parsed.created_at.starts_with("2026-01-01T00:00:00"));
    assert!(parse_chat_backup_name("chat_alice_not-a-timestamp.jsonl").is_none());
}

#[test]
fn backup_components_are_sanitized_and_bounded() {
    assert_eq!(sanitize_backup_component("Alice"), "Alice");
    assert_eq!(sanitize_backup_component("a/b c"), "a_b_c");
    assert_eq!(sanitize_backup_component("///"), "backup");
    assert!(sanitize_backup_component(&"x".repeat(100)).len() <= 64);
}
