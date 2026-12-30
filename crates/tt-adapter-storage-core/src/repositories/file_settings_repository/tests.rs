use super::FileSettingsRepository;
use rand::random;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use tt_ports::repositories::settings_repository::{SettingsRepository, UserSettingsRevision};

struct TestDir {
    path: PathBuf,
}

impl TestDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "rusttavern-settings-repo-test-{}-{}",
            std::process::id(),
            random::<u64>()
        ));
        fs::create_dir_all(&path).expect("failed to create temp dir");

        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[tokio::test]
async fn load_user_settings_reads_disk_each_time() {
    let dir = TestDir::new();
    let repository = FileSettingsRepository::new(dir.path().to_path_buf());

    let first = repository
        .load_user_settings()
        .await
        .expect("load default user settings");
    assert_eq!(first.data, json!({}));

    fs::write(dir.path().join("settings.json"), r#"{"hello":"world"}"#)
        .expect("write external settings.json");

    let second = repository
        .load_user_settings()
        .await
        .expect("load externally updated user settings");
    assert_eq!(second.data, json!({"hello":"world"}));
}

#[tokio::test]
async fn user_settings_revision_cache_uses_user_cache_directory_and_expires_on_file_change() {
    let dir = TestDir::new();
    let repository = FileSettingsRepository::new(dir.path().to_path_buf());

    repository
        .save_user_settings(&tt_domain::models::settings::UserSettings {
            data: json!({"hello":"world"}),
        })
        .await
        .expect("save user settings");
    repository
        .save_user_settings_revision(&UserSettingsRevision {
            hash_algorithm: "test-hash".to_string(),
            settings_hash: "abc".to_string(),
        })
        .await
        .expect("save revision");

    let cache_path = dir
        .path()
        .join("user")
        .join("cache")
        .join("settings_revision_v1.json");
    assert!(cache_path.is_file());

    let revision = repository
        .load_user_settings_revision()
        .await
        .expect("load revision")
        .expect("revision should be fresh");
    assert_eq!(revision.settings_hash, "abc");

    std::thread::sleep(std::time::Duration::from_millis(2));
    fs::write(dir.path().join("settings.json"), r#"{"hello":"changed"}"#)
        .expect("change settings file");

    let stale = repository
        .load_user_settings_revision()
        .await
        .expect("load stale revision");
    assert!(stale.is_none());
}

#[tokio::test]
async fn load_tauritavern_settings_reads_disk_each_time() {
    let dir = TestDir::new();
    let repository = FileSettingsRepository::new(dir.path().to_path_buf());

    let _ = repository
        .load_tauritavern_settings()
        .await
        .expect("load default rusttavern settings");

    fs::write(
        dir.path().join("tauritavern-settings.json"),
        r#"{"updates":{"startup_popup":{"dismissed_release_token":"token"}}}"#,
    )
    .expect("write external tauritavern-settings.json");

    let second = repository
        .load_tauritavern_settings()
        .await
        .expect("load externally updated rusttavern settings");
    assert_eq!(
        second
            .updates
            .startup_popup
            .dismissed_release_token
            .as_deref(),
        Some("token")
    );
}

#[tokio::test]
async fn sillytavern_settings_signature_changes_when_source_file_changes() {
    let dir = TestDir::new();
    let repository = FileSettingsRepository::new(dir.path().to_path_buf());

    fs::write(dir.path().join("settings.json"), r#"{"a":1}"#).expect("write settings.json");
    let first = repository
        .get_sillytavern_settings_signature()
        .await
        .expect("read first signature");

    let themes_dir = dir.path().join("themes");
    fs::create_dir_all(&themes_dir).expect("create themes dir");
    fs::write(themes_dir.join("theme.json"), r#"{"theme":"one"}"#).expect("write theme");
    let second = repository
        .get_sillytavern_settings_signature()
        .await
        .expect("read second signature");

    fs::write(dir.path().join("settings.json"), r#"{"a":123}"#).expect("update settings.json");
    let third = repository
        .get_sillytavern_settings_signature()
        .await
        .expect("read third signature");

    assert_ne!(first, second);
    assert_ne!(second, third);
}

#[test]
fn load_rusttavern_settings_sync_creates_default_file() {
    let dir = TestDir::new();
    let repository = FileSettingsRepository::new(dir.path().to_path_buf());

    repository
        .load_rusttavern_settings_sync()
        .expect("load default rusttavern settings synchronously");

    assert!(dir.path().join("tauritavern-settings.json").is_file());
}

#[tokio::test]
async fn get_openai_settings_uses_embedded_name_from_deprecated_legacy_file() {
    let dir = TestDir::new();
    let repository = FileSettingsRepository::new(dir.path().to_path_buf());
    let openai_dir = dir.path().join("OpenAI Settings");
    fs::create_dir_all(&openai_dir).expect("create OpenAI Settings dir");
    fs::write(
        openai_dir.join("_明月青秋_.json"),
        r#"{"name":"【明月青秋】","temperature":0.7}"#,
    )
    .expect("write legacy preset file");

    let (settings, names) = repository
        .get_openai_settings()
        .await
        .expect("load openai settings");

    assert_eq!(names, vec!["【明月青秋】".to_string()]);
    assert_eq!(settings.len(), 1);
    assert!(settings[0].contains(r#""temperature":0.7"#));
}

#[tokio::test]
async fn get_openai_settings_prefers_canonical_file_over_deprecated_legacy_duplicate() {
    let dir = TestDir::new();
    let repository = FileSettingsRepository::new(dir.path().to_path_buf());
    let openai_dir = dir.path().join("OpenAI Settings");
    fs::create_dir_all(&openai_dir).expect("create OpenAI Settings dir");
    fs::write(
        openai_dir.join("_明月青秋_.json"),
        r#"{"name":"【明月青秋】","temperature":0.1}"#,
    )
    .expect("write legacy preset file");
    fs::write(
        openai_dir.join("【明月青秋】.json"),
        r#"{"name":"【明月青秋】","temperature":0.9}"#,
    )
    .expect("write canonical preset file");

    let (settings, names) = repository
        .get_openai_settings()
        .await
        .expect("load openai settings");

    assert_eq!(names, vec!["【明月青秋】".to_string()]);
    assert_eq!(settings.len(), 1);
    assert!(settings[0].contains(r#""temperature":0.9"#));
}

#[tokio::test]
async fn get_openai_settings_sorts_like_upstream_locale_compare() {
    let dir = TestDir::new();
    let repository = FileSettingsRepository::new(dir.path().to_path_buf());
    let openai_dir = dir.path().join("OpenAI Settings");
    fs::create_dir_all(&openai_dir).expect("create OpenAI Settings dir");
    fs::write(
        openai_dir.join("😀Book.json"),
        r#"{"name":"😀Book","temperature":0.1}"#,
    )
    .expect("write emoji preset");
    fs::write(
        openai_dir.join("Abook.json"),
        r#"{"name":"Abook","temperature":0.2}"#,
    )
    .expect("write latin preset");
    fs::write(
        openai_dir.join("#Book.json"),
        r##"{"name":"#Book","temperature":0.3}"##,
    )
    .expect("write symbol preset");

    let (_settings, names) = repository
        .get_openai_settings()
        .await
        .expect("load openai settings");

    assert_eq!(
        names,
        vec![
            "#Book".to_string(),
            "😀Book".to_string(),
            "Abook".to_string(),
        ]
    );
}

#[tokio::test]
async fn get_world_names_sorts_like_upstream_locale_compare() {
    let dir = TestDir::new();
    let repository = FileSettingsRepository::new(dir.path().to_path_buf());
    let worlds_dir = dir.path().join("worlds");
    fs::create_dir_all(&worlds_dir).expect("create worlds dir");
    fs::write(worlds_dir.join("😀Book.json"), "{}").expect("write emoji world");
    fs::write(worlds_dir.join("Abook.json"), "{}").expect("write latin world");
    fs::write(worlds_dir.join("#Book.json"), "{}").expect("write symbol world");
    fs::write(worlds_dir.join("🧠Lore.json"), "{}").expect("write brain world");
    fs::write(worlds_dir.join("✨Lore.json"), "{}").expect("write sparkles world");
    fs::write(worlds_dir.join("_Book.json"), "{}").expect("write underscore world");
    fs::write(worlds_dir.join("-Book.json"), "{}").expect("write dash world");

    let names = repository
        .get_world_names()
        .await
        .expect("load world names");

    assert_eq!(
        names,
        vec![
            "_Book".to_string(),
            "-Book".to_string(),
            "#Book".to_string(),
            "✨Lore".to_string(),
            "🧠Lore".to_string(),
            "😀Book".to_string(),
            "Abook".to_string(),
        ]
    );
}

#[tokio::test]
async fn get_themes_preserves_upstream_js_default_file_name_order() {
    let dir = TestDir::new();
    let repository = FileSettingsRepository::new(dir.path().to_path_buf());
    let themes_dir = dir.path().join("themes");
    fs::create_dir_all(&themes_dir).expect("create themes dir");
    fs::write(themes_dir.join("😀Theme.json"), r#"{"id":"emoji"}"#).expect("write emoji theme");
    fs::write(themes_dir.join("ATheme.json"), r#"{"id":"latin"}"#).expect("write latin theme");
    fs::write(themes_dir.join("#Theme.json"), r#"{"id":"symbol"}"#)
        .expect("write symbol theme");

    let themes = repository.get_themes().await.expect("load themes");
    let ids: Vec<&str> = themes
        .iter()
        .map(|theme| {
            theme
                .data
                .get("id")
                .and_then(|value| value.as_str())
                .expect("theme id should be string")
        })
        .collect();

    assert_eq!(ids, vec!["symbol", "latin", "emoji"]);
}
