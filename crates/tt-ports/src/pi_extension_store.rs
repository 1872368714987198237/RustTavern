use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tt_domain::errors::DomainError;

pub const DEFAULT_PI_EXTENSION_SCOPE: &str = "global";

fn default_scope() -> String {
    DEFAULT_PI_EXTENSION_SCOPE.to_string()
}

/// One persisted entry in `<data_root>/_tauritavern/pi-extensions/registry.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PiExtensionRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub version: String,
    pub enabled: bool,
    pub builtin: bool,
    #[serde(default = "default_scope")]
    pub scope: String,
    pub updated_at: String,
}

/// Outbound storage port for Pi single-file JavaScript extensions.
#[async_trait]
pub trait PiExtensionStore: Send + Sync {
    async fn read_registry(&self) -> Result<Option<Vec<PiExtensionRecord>>, DomainError>;
    async fn write_registry(&self, records: &[PiExtensionRecord]) -> Result<(), DomainError>;
    async fn read_code(&self, id: &str) -> Result<Option<String>, DomainError>;
    async fn write_code(&self, id: &str, code: &str) -> Result<(), DomainError>;
    async fn delete_code(&self, id: &str) -> Result<(), DomainError>;
}
