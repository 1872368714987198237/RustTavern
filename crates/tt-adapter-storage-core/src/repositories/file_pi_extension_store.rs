use std::path::PathBuf;

use async_trait::async_trait;
use tt_domain::errors::DomainError;
use tt_ports::pi_extension_store::{PiExtensionRecord, PiExtensionStore};

/// Filesystem implementation of [`PiExtensionStore`] rooted at `<data_root>`.
pub struct FilePiExtensionStore {
    data_root: PathBuf,
}

impl FilePiExtensionStore {
    pub fn new(data_root: PathBuf) -> Self {
        Self { data_root }
    }

    #[allow(dead_code)]
    pub fn data_root(&self) -> &PathBuf {
        &self.data_root
    }
}

#[async_trait]
impl PiExtensionStore for FilePiExtensionStore {
    async fn read_registry(&self) -> Result<Option<Vec<PiExtensionRecord>>, DomainError> {
        todo!("TODO(swarm): implement FilePiExtensionStore::read_registry")
    }
    async fn write_registry(&self, _records: &[PiExtensionRecord]) -> Result<(), DomainError> {
        todo!("TODO(swarm): implement FilePiExtensionStore::write_registry")
    }
    async fn read_code(&self, _id: &str) -> Result<Option<String>, DomainError> {
        todo!("TODO(swarm): implement FilePiExtensionStore::read_code")
    }
    async fn write_code(&self, _id: &str, _code: &str) -> Result<(), DomainError> {
        todo!("TODO(swarm): implement FilePiExtensionStore::write_code")
    }
    async fn delete_code(&self, _id: &str) -> Result<(), DomainError> {
        todo!("TODO(swarm): implement FilePiExtensionStore::delete_code")
    }
}
