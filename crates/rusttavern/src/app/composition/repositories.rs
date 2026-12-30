use std::sync::Arc;

use crate::app::context::AppContext;
use crate::infrastructure::logging::llm_api_logs::LoggingChatCompletionRepository;
use crate::infrastructure::repositories::file_content_repository::FileContentRepository;
use crate::infrastructure::repositories::file_preset_repository::FilePresetRepository;
use tt_adapter_media::FileAvatarRepository;
use tt_adapter_provider_http::HttpChatCompletionRepository;
use {
    tt_adapter_storage_core::DataDirectory,
    tt_adapter_storage_core::FileBackupStore,
    tt_adapter_storage_core::FileChatRepository,
    tt_adapter_storage_core::FileGroupRepository,
    tt_adapter_storage_core::FilePiExtensionStore,
    tt_adapter_storage_core::FilePromptCacheRepository,
    tt_adapter_storage_core::FileQuickReplyRepository,
    tt_adapter_storage_core::FileSecretRepository,
    tt_adapter_storage_core::FileSettingsRepository,
    tt_adapter_storage_core::chat_directory_identity::new_shared_chat_alias_store_for_user_dir,
};
use tt_adapter_storage_userdata::FileCharacterRepository;
use tt_adapter_storage_userdata::FileWorldInfoRepository;
use tt_adapter_tokenization::MiktikTokenizerRepository;
use tt_domain::errors::DomainError;
use tt_domain::models::settings::ChatBackupSettings;
use tt_ports::backup_store::BackupStore;
use tt_ports::pi_extension_store::PiExtensionStore;
use tt_ports::repositories::avatar_repository::AvatarRepository;
use tt_ports::repositories::character_repository::CharacterRepository;
use tt_ports::repositories::chat_completion_repository::ChatCompletionRepository;
use tt_ports::repositories::chat_payload_commit_repository::ChatPayloadCommitRepository;
use tt_ports::repositories::chat_repository::ChatRepository;
use tt_ports::repositories::content_repository::ContentRepository;
use tt_ports::repositories::group_chat_repository::GroupChatRepository;
use tt_ports::repositories::group_repository::GroupRepository;
use tt_ports::repositories::preset_repository::PresetRepository;
use tt_ports::repositories::prompt_cache_repository::PromptCacheRepository;
use tt_ports::repositories::quick_reply_repository::QuickReplyRepository;
use tt_ports::repositories::secret_repository::SecretRepository;
use tt_ports::repositories::settings_repository::SettingsRepository;
use tt_ports::repositories::tokenizer_repository::TokenizerRepository;
use tt_ports::repositories::world_info_repository::WorldInfoRepository;
use tt_ports::settings::ChatBackupRuntime;

/// Every repository the services are built on, wired to its concrete
/// implementation. This is the only place outside the adapters that names
/// the concrete types.
pub(in crate::app::composition) struct AppRepositories {
    pub(in crate::app::composition) character_repository: Arc<dyn CharacterRepository>,
    pub(in crate::app::composition) chat_repository: Arc<dyn ChatRepository>,
    pub(in crate::app::composition) group_chat_repository: Arc<dyn GroupChatRepository>,
    pub(in crate::app::composition) chat_payload_commit_repository:
        Arc<dyn ChatPayloadCommitRepository>,
    pub(in crate::app::composition) chat_backup_runtime: Arc<dyn ChatBackupRuntime>,
    pub(in crate::app::composition) settings_repository: Arc<dyn SettingsRepository>,
    pub(in crate::app::composition) prompt_cache_repository: Arc<dyn PromptCacheRepository>,
    pub(in crate::app::composition) secret_repository: Arc<dyn SecretRepository>,
    pub(in crate::app::composition) content_repository: Arc<dyn ContentRepository>,
    pub(in crate::app::composition) avatar_repository: Arc<dyn AvatarRepository>,
    pub(in crate::app::composition) backup_store: Arc<dyn BackupStore>,
    pub(in crate::app::composition) pi_extension_store: Arc<dyn PiExtensionStore>,
    pub(in crate::app::composition) group_repository: Arc<dyn GroupRepository>,
    pub(in crate::app::composition) preset_repository: Arc<dyn PresetRepository>,
    pub(in crate::app::composition) quick_reply_repository: Arc<dyn QuickReplyRepository>,
    pub(in crate::app::composition) chat_completion_repository: Arc<dyn ChatCompletionRepository>,
    pub(in crate::app::composition) tokenizer_repository: Arc<dyn TokenizerRepository>,
    pub(in crate::app::composition) world_info_repository: Arc<dyn WorldInfoRepository>,
}

pub(super) async fn build(
    app_context: &Arc<AppContext>,
    data_directory: &DataDirectory,
    chat_backup_settings: ChatBackupSettings,
) -> Result<AppRepositories, DomainError> {
    let http_client_pool = app_context.http_client_pool.clone();
    let data_root = data_directory.root().to_path_buf();
    let default_user_dir = data_directory.default_user().to_path_buf();
    let chat_aliases = new_shared_chat_alias_store_for_user_dir(data_directory.default_user());

    let file_chat_repository = Arc::new(FileChatRepository::with_chat_aliases_and_backup_settings(
        data_directory.characters().to_path_buf(),
        data_directory.chats().to_path_buf(),
        data_directory.group_chats().to_path_buf(),
        data_directory.backups().to_path_buf(),
        chat_aliases.clone(),
        chat_backup_settings,
    ));
    if let Err(error) = file_chat_repository
        .cleanup_orphaned_chat_commit_staging()
        .await
    {
        tracing::warn!(%error, "Failed to clean orphaned chat commit staging");
    }
    let character_repository: Arc<dyn CharacterRepository> =
        Arc::new(FileCharacterRepository::with_chat_repository(
            data_directory.characters().to_path_buf(),
            data_directory.chats().to_path_buf(),
            data_directory.default_avatar().to_path_buf(),
            chat_aliases,
            file_chat_repository.clone(),
        ));
    let chat_repository: Arc<dyn ChatRepository> = file_chat_repository.clone();
    let chat_payload_commit_repository: Arc<dyn ChatPayloadCommitRepository> =
        file_chat_repository.clone();
    let chat_backup_runtime: Arc<dyn ChatBackupRuntime> = file_chat_repository.clone();
    let group_chat_repository: Arc<dyn GroupChatRepository> = file_chat_repository;

    let settings_repository: Arc<dyn SettingsRepository> = Arc::new(FileSettingsRepository::new(
        data_directory.settings().to_path_buf(),
    ));

    let prompt_cache_repository: Arc<dyn PromptCacheRepository> = Arc::new(
        FilePromptCacheRepository::new(data_root.join("_tauritavern").join("prompt-cache")),
    );

    let secret_repository: Arc<dyn SecretRepository> = Arc::new(FileSecretRepository::new(
        default_user_dir.join("secrets.json"),
    ));

    let content_repository: Arc<dyn ContentRepository> = Arc::new(FileContentRepository::new(
        app_context.resources.clone(),
        data_root.clone(),
        default_user_dir.clone(),
    ));

    let avatar_repository: Arc<dyn AvatarRepository> = Arc::new(FileAvatarRepository::new(
        default_user_dir.join("User Avatars"),
    ));

    let group_repository: Arc<dyn GroupRepository> = Arc::new(FileGroupRepository::new(
        data_directory.groups().to_path_buf(),
        data_directory.group_chats().to_path_buf(),
    ));

    let preset_repository: Arc<dyn PresetRepository> = Arc::new(FilePresetRepository::new(
        app_context.resources.clone(),
        default_user_dir.clone(),
        content_repository.clone(),
    ));
    let quick_reply_repository: Arc<dyn QuickReplyRepository> = Arc::new(
        FileQuickReplyRepository::new(data_directory.default_user().join("QuickReplies")),
    );

    let llm_api_log_store = app_context.llm_api_log_store.clone();
    let chat_completion_repository: Arc<dyn ChatCompletionRepository> =
        Arc::new(LoggingChatCompletionRepository::new(
            Arc::new(HttpChatCompletionRepository::new(http_client_pool.clone())),
            llm_api_log_store,
        ));

    let tokenizer_cache_dir = data_root.join("_cache").join("tokenizers");
    let tokenizer_repository: Arc<dyn TokenizerRepository> =
        Arc::new(MiktikTokenizerRepository::new(tokenizer_cache_dir));

    let world_info_repository: Arc<dyn WorldInfoRepository> = Arc::new(
        FileWorldInfoRepository::new(data_directory.default_user().join("worlds")),
    );
    let backup_store: Arc<dyn BackupStore> =
        Arc::new(FileBackupStore::new(default_user_dir.clone()));
    let pi_extension_store: Arc<dyn PiExtensionStore> =
        Arc::new(FilePiExtensionStore::new(data_root.clone()));

    Ok(AppRepositories {
        character_repository,
        chat_repository,
        group_chat_repository,
        chat_payload_commit_repository,
        chat_backup_runtime,
        settings_repository,
        prompt_cache_repository,
        secret_repository,
        content_repository,
        avatar_repository,
        backup_store,
        pi_extension_store,
        group_repository,
        preset_repository,
        quick_reply_repository,
        chat_completion_repository,
        tokenizer_repository,
        world_info_repository,
    })
}
