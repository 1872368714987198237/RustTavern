use std::sync::Arc;
use std::sync::atomic::AtomicU64;

use tokio_util::sync::CancellationToken;

use crate::app::context::AppContext;
use crate::app::host_handles::HostHandles;
use crate::infrastructure::paths::RuntimePaths;
use crate::server::api::sync_events::{RESOURCE_EVENT_CAPACITY, ResourceChangeEvent};
use tt_application::services::avatar_service::AvatarService;
use tt_application::services::background_service::BackgroundService;
use tt_application::services::character_service::CharacterService;
use tt_application::services::chat_completion_service::ChatCompletionService;
use tt_application::services::chat_history_coordinator::ChatHistoryCoordinator;
use tt_application::services::chat_payload_commit_service::ChatPayloadCommitService;
use tt_application::services::chat_service::ChatService;
use tt_application::services::content_service::ContentService;
use tt_application::services::generation::GenerationService;
use tt_application::services::group_chat_service::GroupChatService;
use tt_application::services::group_service::GroupService;
use tt_application::services::message_renderer::MessageRenderer;
use tt_application::services::native_regex_service::NativeRegexService;
use tt_application::services::preset_service::PresetService;
use tt_application::services::regex_service::RegexService;
use tt_application::services::quick_reply_service::QuickReplyService;
use tt_application::services::secret_service::SecretService;
use tt_application::services::settings_service::SettingsService;
use tt_application::services::slash_command::SlashCommandService;
use tt_application::services::theme_service::ThemeService;
use tt_application::services::tokenization_service::TokenizationService;
use tt_application::services::user_directory_service::UserDirectoryService;
use tt_application::services::world_info_service::WorldInfoService;
use tt_domain::errors::DomainError;

use super::{StartupProfile, composition};

pub struct AppState {
    pub(crate) services: AppServices,
    pub(crate) lifecycle: AppLifecycle,
    /// Host-bound handles used by presentation commands.
    pub(crate) host: HostHandles,
    /// Committed resource changes for multi-client invalidation.
    pub(crate) resource_events: tokio::sync::broadcast::Sender<ResourceChangeEvent>,
    /// Ring buffer of the newest resource changes for resumable sync replay.
    pub resource_history:
        Arc<std::sync::Mutex<std::collections::VecDeque<crate::server::api::sync_events::ResourceChangeEvent>>>,
    pub(crate) resource_revision: AtomicU64,
}

pub(crate) struct AppLifecycle {
    pub(crate) chat_history_cancel: CancellationToken,
}

impl AppLifecycle {
    fn new() -> Self {
        Self {
            chat_history_cancel: CancellationToken::new(),
        }
    }
}

pub(crate) struct AppServices {
    pub(crate) avatar_service: Arc<AvatarService>,
    pub(crate) background_service: Arc<BackgroundService>,
    pub(crate) character_service: Arc<CharacterService>,
    pub(crate) chat_completion_service: Arc<ChatCompletionService>,
    pub(crate) chat_history_coordinator: Arc<ChatHistoryCoordinator>,
    pub(crate) chat_payload_commit_service: Arc<ChatPayloadCommitService>,
    pub(crate) chat_service: Arc<ChatService>,
    pub(crate) content_service: Arc<ContentService>,
    /// The generation state machine behind `/api/v1/generation/*`.
    pub(crate) generation_service: Arc<GenerationService>,
    pub(crate) group_chat_service: Arc<GroupChatService>,
    pub(crate) group_service: Arc<GroupService>,
    pub(crate) native_regex_service: Arc<NativeRegexService>,
    /// The regex feature of the new frontend: whose scripts apply, and
    /// running them over display or prompt text.
    pub(crate) regex_service: Arc<RegexService>,
    /// Stored message to display HTML: display rules, Markdown, sanitising.
    pub(crate) message_renderer: Arc<MessageRenderer>,
    pub(crate) preset_service: Arc<PresetService>,
    pub(crate) quick_reply_service: Arc<QuickReplyService>,
    pub(crate) secret_service: Arc<SecretService>,
    pub(crate) settings_service: Arc<SettingsService>,
    /// Slash commands: `POST /api/v1/slash/execute` and the command catalog.
    pub(crate) slash_command_service: Arc<SlashCommandService>,
    pub(crate) theme_service: Arc<ThemeService>,
    pub(crate) tokenization_service: Arc<TokenizationService>,
    pub(crate) user_directory_service: Arc<UserDirectoryService>,
    pub(crate) world_info_service: Arc<WorldInfoService>,
}

impl AppState {
    pub(crate) async fn new(
        app_context: Arc<AppContext>,
        runtime_paths: RuntimePaths,
        startup_profile: StartupProfile,
        host_handles: HostHandles,
    ) -> Result<Self, DomainError> {
        tracing::info!(
            "Initializing application with data root: {:?}",
            runtime_paths.data_root
        );

        let data_directory =
            composition::initialize_data_directory(&runtime_paths.data_root).await?;
        let services =
            composition::build_services(&app_context, &data_directory, &startup_profile).await?;

        tracing::info!("Application initialized successfully");

        let (resource_events, _) = tokio::sync::broadcast::channel(RESOURCE_EVENT_CAPACITY);
        Ok(Self {
            services,
            lifecycle: AppLifecycle::new(),
            host: host_handles,
            resource_events,
            resource_history: Arc::new(std::sync::Mutex::new(std::collections::VecDeque::new())),
            resource_revision: AtomicU64::new(0),
        })
    }
}
