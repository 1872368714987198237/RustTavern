//! Connection profile & secret orchestration service (`TODO(swarm)` fill-in).

use std::sync::Arc;

use crate::services::chat_completion_service::ChatCompletionService;
use crate::services::secret_service::SecretService;
use crate::services::settings_service::SettingsService;

#[allow(dead_code)]
pub struct ConnectionProfileService {
    settings_service: Arc<SettingsService>,
    secret_service: Arc<SecretService>,
    chat_completion_service: Arc<ChatCompletionService>,
}

impl ConnectionProfileService {
    pub fn new(
        settings_service: Arc<SettingsService>,
        secret_service: Arc<SecretService>,
        chat_completion_service: Arc<ChatCompletionService>,
    ) -> Self {
        Self {
            settings_service,
            secret_service,
            chat_completion_service,
        }
    }
}
