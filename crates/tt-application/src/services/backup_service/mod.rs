//! Cold snapshot & rollback application service (`TODO(swarm)` fill-in).

use std::sync::Arc;

use tt_ports::backup_store::BackupStore;

use crate::services::character_service::CharacterService;
use crate::services::chat_payload_commit_service::ChatPayloadCommitService;
use crate::services::chat_service::ChatService;
use crate::services::settings_service::SettingsService;

#[allow(dead_code)]
pub struct BackupService {
    store: Arc<dyn BackupStore>,
    chat_service: Arc<ChatService>,
    character_service: Arc<CharacterService>,
    settings_service: Arc<SettingsService>,
    chat_payload_commit_service: Arc<ChatPayloadCommitService>,
}

impl BackupService {
    pub fn new(
        store: Arc<dyn BackupStore>,
        chat_service: Arc<ChatService>,
        character_service: Arc<CharacterService>,
        settings_service: Arc<SettingsService>,
        chat_payload_commit_service: Arc<ChatPayloadCommitService>,
    ) -> Self {
        Self {
            store,
            chat_service,
            character_service,
            settings_service,
            chat_payload_commit_service,
        }
    }
}
