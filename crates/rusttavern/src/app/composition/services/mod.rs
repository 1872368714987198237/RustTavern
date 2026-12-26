use std::sync::Arc;

use crate::app::context::AppContext;
use crate::app::{AppServices, StartupProfile};
use tt_adapter_storage_core::file_system::DataDirectory;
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
use tt_application::services::regex_service::{BasicMacroExpander, RegexService};
use tt_application::services::quick_reply_service::QuickReplyService;
use tt_application::services::secret_service::SecretService;
use tt_application::services::settings_service::{RequestProxyRuntime, SettingsService};
use tt_application::services::slash_command::{NoGeneration, SlashCommandService};
use tt_application::services::theme_service::ThemeService;
use tt_application::services::tokenization_service::TokenizationService;
use tt_application::services::user_directory_service::UserDirectoryService;
use tt_application::services::world_info_service::WorldInfoService;
use tt_domain::errors::DomainError;

use super::repositories;

/// Composition root for the application services: the one place that knows
/// every concrete service and the repository each is built on.
pub(super) async fn build(
    app_context: &Arc<AppContext>,
    data_directory: &DataDirectory,
    startup_profile: &StartupProfile,
) -> Result<AppServices, DomainError> {
    let rusttavern_settings = &startup_profile.rusttavern_settings;
    let repositories = repositories::build(
        app_context,
        data_directory,
        rusttavern_settings.chat_backups,
    )
    .await?;

    let request_proxy_runtime: Arc<dyn RequestProxyRuntime> = app_context.http_client_pool.clone();

    let content_service = Arc::new(ContentService::new(
        repositories.content_repository.clone(),
    ));
    let avatar_service = Arc::new(AvatarService::new(repositories.avatar_repository.clone()));
    let background_service = Arc::new(BackgroundService::new(
        repositories.background_repository.clone(),
    ));
    let theme_service = Arc::new(ThemeService::new(repositories.theme_repository.clone()));
    let preset_service = Arc::new(PresetService::new(repositories.preset_repository.clone()));
    let quick_reply_service = Arc::new(QuickReplyService::new(
        repositories.quick_reply_repository.clone(),
    ));
    let chat_completion_service = Arc::new(ChatCompletionService::new(
        repositories.chat_completion_repository.clone(),
        repositories.secret_repository.clone(),
        repositories.settings_repository.clone(),
        repositories.prompt_cache_repository.clone(),
    ));
    let tokenization_service = Arc::new(TokenizationService::new(
        repositories.tokenizer_repository.clone(),
    ));
    let native_regex_service = Arc::new(NativeRegexService::new());
    // Macros know the two names for now; prompt assembly brings the full set.
    let regex_service = Arc::new(RegexService::new(Arc::new(BasicMacroExpander)));
    // Markdown and HTML sanitising live behind a port in their own adapter crate.
    let message_renderer = Arc::new(MessageRenderer::new(
        Arc::clone(&regex_service),
        Arc::new(tt_adapter_render::MessageRenderer),
    ));
    let world_info_service = Arc::new(WorldInfoService::new(
        repositories.world_info_repository.clone(),
    ));

    let chat_history_coordinator = Arc::new(ChatHistoryCoordinator::new(
        repositories.chat_repository.clone(),
        repositories.group_chat_repository.clone(),
    ));
    let chat_payload_commit_service = Arc::new(ChatPayloadCommitService::new(
        repositories.chat_payload_commit_repository.clone(),
        chat_history_coordinator.clone(),
    ));

    let group_service = Arc::new(GroupService::new(
        repositories.group_repository.clone(),
        chat_history_coordinator.clone(),
    ));
    let character_service = Arc::new(CharacterService::new(
        repositories.character_repository.clone(),
        repositories.world_info_repository.clone(),
        chat_history_coordinator.clone(),
    ));
    let chat_service = Arc::new(ChatService::new(
        repositories.chat_repository.clone(),
        repositories.character_repository.clone(),
        chat_history_coordinator.clone(),
    ));
    let group_chat_service = Arc::new(GroupChatService::new(
        repositories.group_chat_repository.clone(),
        chat_history_coordinator.clone(),
    ));
    let secret_service = Arc::new(SecretService::new(
        repositories.secret_repository.clone(),
        rusttavern_settings.allow_keys_exposure,
    ));
    let settings_service = Arc::new(SettingsService::new(
        repositories.settings_repository.clone(),
        request_proxy_runtime,
        repositories.chat_backup_runtime.clone(),
    ));
    let user_directory_service = Arc::new(UserDirectoryService::new(
        repositories.user_directory_repository.clone(),
    ));
    let generation_service = Arc::new(GenerationService::new(
        chat_completion_service.clone(),
        repositories.chat_repository.clone(),
        Some(chat_history_coordinator.clone()),
        settings_service.clone(),
        message_renderer.clone(),
        Some(tokenization_service.clone()),
    ));
    let slash_command_service = Arc::new(
        SlashCommandService::new(
            repositories.chat_repository.clone(),
            Arc::new(NoGeneration),
            settings_service.clone(),
        )
        .with_regex(regex_service.clone())
        .with_characters(character_service.clone()),
    );

    Ok(AppServices {
        character_service,
        chat_service,
        group_chat_service,
        chat_history_coordinator,
        chat_payload_commit_service,
        settings_service,
        slash_command_service,
        user_directory_service,
        secret_service,
        content_service,
        generation_service,
        avatar_service,
        group_service,
        background_service,
        theme_service,
        preset_service,
        quick_reply_service,
        chat_completion_service,
        tokenization_service,
        world_info_service,
        native_regex_service,
        regex_service,
        message_renderer,
    })
}
