use async_trait::async_trait;

use tt_domain::errors::DomainError;
use tt_domain::models::quick_reply::QuickReplySet;

#[async_trait]
pub trait QuickReplyRepository: Send + Sync {
    async fn list_quick_reply_sets(&self) -> Result<Vec<(String, String)>, DomainError>;
    async fn quick_reply_set_exists(&self, name: &str) -> Result<bool, DomainError>;
    async fn save_quick_reply_set(&self, set: &QuickReplySet) -> Result<(), DomainError>;
    async fn delete_quick_reply_set(&self, name: &str) -> Result<(), DomainError>;
}
