use std::error::Error;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const RUNTIME_CONFIG_FILE: &str = "rusttavern-runtime.json";

/// Server runtime paths. `data_root` is resolved from CLI/config (default
/// `<exe_dir>/data`).
#[derive(Debug, Clone)]
pub struct RuntimePaths {
    pub data_root: PathBuf,
    pub log_root: PathBuf,
}

impl RuntimePaths {
    /// Server-mode constructor: defaults `data_root` and `log_root` under the
    /// executable directory; the caller may override `data_root` afterwards.
    pub fn new_for_server(app_root: PathBuf) -> Self {
        let data_root = app_root.join("data");
        let log_root = app_root.join("logs");

        Self {
            data_root,
            log_root,
        }
    }
}

pub fn ensure_startup_paths(paths: &RuntimePaths) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(&paths.data_root)?;
    std::fs::create_dir_all(&paths.log_root)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct RustTavernRuntimeConfig {
    #[serde(default = "runtime_config_version")]
    pub version: u32,
    pub data_root: PathBuf,
}

fn runtime_config_version() -> u32 {
    RUSTTAVERN_RUNTIME_CONFIG_VERSION
}

pub const RUSTTAVERN_RUNTIME_CONFIG_VERSION: u32 = 1;

pub fn runtime_config_path(app_root: impl AsRef<Path>) -> PathBuf {
    app_root.as_ref().join(RUNTIME_CONFIG_FILE)
}

pub(crate) fn load_runtime_config(
    app_root: &Path,
) -> Result<Option<RustTavernRuntimeConfig>, Box<dyn Error>> {
    let path = runtime_config_path(app_root);
    if !path.is_file() {
        return Ok(None);
    }

    let raw = std::fs::read_to_string(&path)?;
    let mut config: RustTavernRuntimeConfig = serde_json::from_str(&raw)?;
    config.data_root = dunce::simplified(&config.data_root).to_path_buf();

    if config.version != runtime_config_version() {
        return Err(Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "Unsupported runtime config version {}, expected {}",
                config.version,
                runtime_config_version()
            ),
        )));
    }

    if !config.data_root.is_absolute() {
        return Err(Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Runtime config data_root must be an absolute path",
        )));
    }

    Ok(Some(config))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use uuid::Uuid;

    fn is_initialized_data_root(path: &Path) -> bool {
        path.join("default-user").is_dir()
    }

    struct TempDirGuard {
        root: PathBuf,
    }

    impl TempDirGuard {
        fn new(prefix: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "rusttavern-runtime-paths-{}-{}",
                prefix,
                Uuid::new_v4()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("create temp root");
            Self { root }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn is_initialized_data_root_detects_default_user() {
        let temp = TempDirGuard::new("initialized-root");
        assert!(!is_initialized_data_root(&temp.root));

        fs::create_dir_all(temp.root.join("default-user")).expect("create default user");
        assert!(is_initialized_data_root(&temp.root));
    }
}
