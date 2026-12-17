use std::path::Path;

use tt_adapter_storage_core::FileSettingsRepository;
use tt_domain::errors::DomainError;
use tt_domain::models::settings::RustTavernSettings;

#[derive(Debug, Clone)]
pub(crate) struct StartupProfile {
    pub rusttavern_settings: RustTavernSettings,
}

impl StartupProfile {
    pub(crate) fn load(data_root: &Path) -> Result<Self, DomainError> {
        let settings_repository = FileSettingsRepository::new(data_root.join("default-user"));
        let rusttavern_settings = settings_repository.load_rusttavern_settings_sync()?;
        rusttavern_settings
            .chat_backups
            .validate()
            .map_err(|error| DomainError::InvalidData(error.message()))?;
        Ok(Self {
            rusttavern_settings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(0);

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "rusttavern-startup-profile-test-{}-{}",
                std::process::id(),
                NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed)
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

    #[test]
    fn load_creates_default_rusttavern_settings_file() {
        let dir = TestDir::new();

        let profile = StartupProfile::load(dir.path()).expect("load startup profile");

        assert!(
            dir.path()
                .join("default-user/tauritavern-settings.json")
                .is_file()
        );    }

    #[test]
    fn load_rejects_invalid_chat_backup_limits() {
        let dir = TestDir::new();
        let default_user = dir.path().join("default-user");
        fs::create_dir_all(&default_user).expect("create default user dir");
        fs::write(
            default_user.join("tauritavern-settings.json"),
            r#"{
                "updates":{"startup_popup":{"dismissed_release_token":null}},
                "chat_backups":{
                    "automatic_enabled":true,
                    "max_files_per_prefix":20,
                    "max_total_files":500,
                    "max_total_bytes":-2
                }
            }"#,
        )
        .expect("write settings");

        assert!(matches!(
            StartupProfile::load(dir.path()),
            Err(DomainError::InvalidData(message)) if message.contains("max_total_bytes")
        ));
    }

}
