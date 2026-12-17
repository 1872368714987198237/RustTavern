use async_trait::async_trait;
use tt_domain::errors::DomainError;

/// Reconciles in-memory caches with the on-disk data after an external change.
#[async_trait]
pub trait DataChangeReconciler: Send + Sync {
    async fn reconcile(&self, reason: &str) -> Result<(), DomainError>;
}
