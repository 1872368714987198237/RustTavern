use std::path::{Path, PathBuf};

use async_trait::async_trait;
use tokio::sync::Mutex;
use tt_domain::errors::DomainError;
use tt_ports::pi_extension_store::{PiExtensionRecord, PiExtensionStore};

const METADATA_DIR_NAME: &str = "_tauritavern";
const STORAGE_DIR_NAME: &str = "pi-extensions";
const REGISTRY_FILE_NAME: &str = "registry.json";

/// Filesystem implementation of [`PiExtensionStore`] rooted at `<data_root>`.
pub struct FilePiExtensionStore {
    data_root: PathBuf,
    lock: Mutex<()>,
}

impl FilePiExtensionStore {
    pub fn new(data_root: PathBuf) -> Self {
        Self {
            data_root,
            lock: Mutex::new(()),
        }
    }

    #[allow(dead_code)]
    pub fn data_root(&self) -> &PathBuf {
        &self.data_root
    }

    fn extensions_dir(&self) -> PathBuf {
        self.data_root.join(METADATA_DIR_NAME).join(STORAGE_DIR_NAME)
    }

    fn registry_path(&self) -> PathBuf {
        self.extensions_dir().join(REGISTRY_FILE_NAME)
    }

    fn code_path(&self, id: &str) -> PathBuf {
        self.extensions_dir().join(format!("{id}.js"))
    }
}

fn temp_sibling(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|file_name| file_name.to_os_string())
        .unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

fn io_error(context: &str, error: std::io::Error) -> DomainError {
    DomainError::InternalError(format!("{context}: {error}"))
}

async fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), DomainError> {
    let temp = temp_sibling(path);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| io_error("Failed to create extension storage directory", error))?;
    }
    tokio::fs::write(&temp, bytes)
        .await
        .map_err(|error| io_error("Failed to write extension storage file", error))?;
    if let Err(error) = tokio::fs::rename(&temp, path).await {
        let _ = tokio::fs::remove_file(&temp).await;
        return Err(io_error("Failed to publish extension storage file", error));
    }
    Ok(())
}

#[async_trait]
impl PiExtensionStore for FilePiExtensionStore {
    async fn read_registry(&self) -> Result<Option<Vec<PiExtensionRecord>>, DomainError> {
        let _guard = self.lock.lock().await;
        let bytes = match tokio::fs::read(self.registry_path()).await {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io_error("Failed to read extension registry", error)),
        };
        let records = serde_json::from_slice(&bytes).map_err(|error| {
            DomainError::InternalError(format!("Failed to parse extension registry: {error}"))
        })?;
        Ok(Some(records))
    }

    async fn write_registry(&self, records: &[PiExtensionRecord]) -> Result<(), DomainError> {
        let _guard = self.lock.lock().await;
        let bytes = serde_json::to_vec_pretty(records).map_err(|error| {
            DomainError::InternalError(format!("Failed to serialize extension registry: {error}"))
        })?;
        write_bytes_atomic(&self.registry_path(), &bytes).await
    }

    async fn read_code(&self, id: &str) -> Result<Option<String>, DomainError> {
        let _guard = self.lock.lock().await;
        let bytes = match tokio::fs::read(self.code_path(id)).await {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io_error("Failed to read extension code", error)),
        };
        String::from_utf8(bytes).map(Some).map_err(|_| {
            DomainError::InternalError(format!("Extension {id} code is not valid UTF-8"))
        })
    }

    async fn write_code(&self, id: &str, code: &str) -> Result<(), DomainError> {
        let _guard = self.lock.lock().await;
        write_bytes_atomic(&self.code_path(id), code.as_bytes()).await
    }

    async fn delete_code(&self, id: &str) -> Result<(), DomainError> {
        let _guard = self.lock.lock().await;
        match tokio::fs::remove_file(self.code_path(id)).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io_error("Failed to delete extension code", error)),
        }
    }
}
