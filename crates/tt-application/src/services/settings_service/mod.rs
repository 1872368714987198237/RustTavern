use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

use super::settings_repair::repair_sillytavern_prompt_manager_settings;
use {
    crate::dto::settings_dto::SettingsSnapshotDto,
    crate::dto::settings_dto::SillyTavernSettingsResponseDto,
    crate::dto::settings_dto::RustTavernSettingsDto,
    crate::dto::settings_dto::UpdateChatBackupSettingsDto,
    crate::dto::settings_dto::UpdateRustTavernSettingsDto,
    crate::dto::settings_dto::UserSettingsDto,
    crate::dto::settings_dto::UserSettingsPatchDto,
    crate::dto::settings_dto::UserSettingsRevisionDto,
    crate::dto::settings_dto::UserSettingsSaveResultDto,
};
use crate::errors::ApplicationError;
use {
    tt_domain::models::settings::ChatBackupSettings,
    tt_domain::models::settings::DevLoggingSettings,
    tt_domain::models::settings::RequestProxySettings,
    tt_domain::models::settings::UserSettings,
};
use tt_ports::repositories::settings_repository::{
    SettingsAggregateSignature, SettingsRepository, UserSettingsRevision,
};
pub use tt_ports::settings::{ChatBackupRuntime, ChatBackupStorageStats, RequestProxyRuntime};

mod patch;
pub use self::patch::USER_SETTINGS_HASH_ALGORITHM;

#[cfg(test)]
mod tests;

#[derive(Clone)]
struct SettingsAggregateCacheEntry {
    signature: SettingsAggregateSignature,
    response: SillyTavernSettingsResponseDto,
    /// The same settings as a parsed document, for the backend features that
    /// read the settings on a hot path (regex sources, prompt assembly).
    document: Arc<Value>,
    /// When `signature` was last read from disk; see
    /// `current_sillytavern_settings_signature`.
    signature_checked_at: Instant,
}

pub struct SettingsService {
    settings_repository: Arc<dyn SettingsRepository>,
    request_proxy_runtime: Arc<dyn RequestProxyRuntime>,
    chat_backup_runtime: Arc<dyn ChatBackupRuntime>,
    pending_user_settings_repair_writeback: Arc<AtomicBool>,
    sillytavern_settings_cache: Arc<Mutex<Option<SettingsAggregateCacheEntry>>>,
    user_settings_save_lock: Arc<Mutex<()>>,
}

impl SettingsService {
    pub fn new(
        settings_repository: Arc<dyn SettingsRepository>,
        request_proxy_runtime: Arc<dyn RequestProxyRuntime>,
        chat_backup_runtime: Arc<dyn ChatBackupRuntime>,
    ) -> Self {
        Self {
            settings_repository,
            request_proxy_runtime,
            chat_backup_runtime,
            pending_user_settings_repair_writeback: Arc::new(AtomicBool::new(false)),
            sillytavern_settings_cache: Arc::new(Mutex::new(None)),
            user_settings_save_lock: Arc::new(Mutex::new(())),
        }
    }

    async fn clear_sillytavern_settings_cache(&self) {
        *self.sillytavern_settings_cache.lock().await = None;
    }

    pub async fn clear_cache(&self) {
        self.clear_sillytavern_settings_cache().await;
    }

    pub fn schedule_chat_backup_reconciliation(&self) {
        const RETRY_DELAY: Duration = Duration::from_secs(1);

        let runtime = Arc::clone(&self.chat_backup_runtime);
        tokio::spawn(async move {
            if let Err(first_error) = runtime.reconcile_chat_backups().await {
                tracing::warn!(
                    "Chat backup maintenance failed; retrying once: {}",
                    first_error
                );
                tokio::time::sleep(RETRY_DELAY).await;
                if let Err(error) = runtime.reconcile_chat_backups().await {
                    tracing::error!(
                        target: tt_contracts::observability::USER_VISIBLE_ERROR,
                        "Chat backup maintenance failed: {}",
                        error
                    );
                }
            }
        });
    }

    fn schedule_delayed_user_settings_repair_writeback(&self) {
        const DELAY: Duration = Duration::from_secs(20);

        if self
            .pending_user_settings_repair_writeback
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }

        let settings_repository = Arc::clone(&self.settings_repository);
        let pending = Arc::clone(&self.pending_user_settings_repair_writeback);
        let settings_cache = Arc::clone(&self.sillytavern_settings_cache);
        let save_lock = Arc::clone(&self.user_settings_save_lock);

        tokio::spawn(async move {
            tokio::time::sleep(DELAY).await;

            let result: Result<bool, tt_domain::errors::DomainError> = async {
                let _guard = save_lock.lock().await;
                let mut settings = settings_repository.load_user_settings().await?;
                let repair_report = repair_sillytavern_prompt_manager_settings(&mut settings);

                if !repair_report.changed() {
                    return Ok(false);
                }

                tracing::warn!(
                    "Persisting delayed SillyTavern PromptManager settings repair: {}",
                    repair_report
                );
                settings_repository.save_user_settings(&settings).await?;
                let settings_hash =
                    Self::stable_user_settings_hash(&settings.data).map_err(|error| {
                        tt_domain::errors::DomainError::InternalError(error.to_string())
                    })?;
                let revision = UserSettingsRevision {
                    hash_algorithm: USER_SETTINGS_HASH_ALGORITHM.to_string(),
                    settings_hash,
                };
                if let Err(error) = settings_repository
                    .save_user_settings_revision(&revision)
                    .await
                {
                    tracing::warn!(
                        "Failed to refresh user settings revision after delayed repair: {}",
                        error
                    );
                }
                Ok(true)
            }
            .await;

            match result {
                Ok(true) => {
                    *settings_cache.lock().await = None;
                }
                Ok(false) => {}
                Err(error) => {
                    tracing::error!(
                        target: tt_contracts::observability::USER_VISIBLE_ERROR,
                        "Failed delayed SillyTavern PromptManager settings repair: {}",
                        error
                    );
                }
            }

            pending.store(false, Ordering::Release);
        });
    }

    pub async fn get_rusttavern_settings(
        &self,
    ) -> Result<RustTavernSettingsDto, ApplicationError> {
        tracing::debug!("Getting RustTavern settings");

        let settings = self.settings_repository.load_tauritavern_settings().await?;

        Ok(RustTavernSettingsDto::from(settings))
    }

    pub async fn get_chat_backup_storage_stats(
        &self,
    ) -> Result<Option<ChatBackupStorageStats>, ApplicationError> {
        match self
            .chat_backup_runtime
            .get_chat_backup_storage_stats()
            .await
        {
            Ok(stats) => Ok(stats),
            Err(error) => {
                tracing::warn!("Chat backup storage stats are unavailable: {error}");
                Ok(None)
            }
        }
    }

    pub async fn update_rusttavern_settings(
        &self,
        dto: UpdateRustTavernSettingsDto,
    ) -> Result<RustTavernSettingsDto, ApplicationError> {
        tracing::debug!("Updating RustTavern settings");

        let request_proxy_update = dto.request_proxy.clone().map(RequestProxySettings::from);
        if let Some(settings) = request_proxy_update.as_ref() {
            self.request_proxy_runtime
                .validate_request_proxy_settings(settings)?;
        }

        let mut settings = self.settings_repository.load_tauritavern_settings().await?;

        if let Some(updates) = dto.updates {            settings.updates.startup_popup.dismissed_release_token =
                updates.startup_popup.dismissed_release_token;
        }

        if let Some(perf_profile) = dto.perf_profile {
            settings.perf_profile = perf_profile;
        }

        if let Some(panel_runtime_profile) = dto.panel_runtime_profile {
            settings.panel_runtime_profile = panel_runtime_profile;
        }

        if let Some(embedded_runtime_profile) = dto.embedded_runtime_profile {
            settings.embedded_runtime_profile = embedded_runtime_profile;
        }

        if let Some(chat_virtualization_enabled) = dto.chat_virtualization_enabled {
            settings.chat_virtualization_enabled = chat_virtualization_enabled;
        }

        let previous_chat_backups = settings.chat_backups;
        if let Some(chat_backups) = dto.chat_backups {
            Self::apply_chat_backup_settings_update(&mut settings.chat_backups, chat_backups)?;
        }
        let chat_backups_changed = settings.chat_backups != previous_chat_backups;
        let chat_backup_reconciliation_required = settings.chat_backups.zstd_compression_enabled
            != previous_chat_backups.zstd_compression_enabled
            || settings.chat_backups.max_files_per_prefix
                != previous_chat_backups.max_files_per_prefix
            || settings.chat_backups.max_total_files != previous_chat_backups.max_total_files
            || settings.chat_backups.max_total_bytes != previous_chat_backups.max_total_bytes;

        if let Some(close_to_tray_on_close) = dto.close_to_tray_on_close {
            settings.close_to_tray_on_close = close_to_tray_on_close;
        }

        if let Some(request_proxy) = dto.request_proxy {
            settings.request_proxy = request_proxy.into();
        }

        if let Some(allow_keys_exposure) = dto.allow_keys_exposure {
            settings.allow_keys_exposure = allow_keys_exposure;
        }

        if let Some(avatar_persona_original_images_enabled) =
            dto.avatar_persona_original_images_enabled
        {
            settings.avatar_persona_original_images_enabled =
                avatar_persona_original_images_enabled;
        }

        if let Some(native_regex_backend_enabled) = dto.native_regex_backend_enabled {
            settings.native_regex_backend_enabled = native_regex_backend_enabled;
        }

        if let Some(dev) = dto.dev {
            if let Some(frontend_console_capture) = dev.frontend_console_capture {
                settings.dev.frontend_console_capture = frontend_console_capture;
            }

            if let Some(llm_api_keep) = dev.llm_api_keep {
                if !DevLoggingSettings::is_valid_llm_api_keep(llm_api_keep) {
                    return Err(ApplicationError::ValidationError(
                        "LLM API keep must be a positive number".to_string(),
                    ));
                }
                settings.dev.llm_api_keep = llm_api_keep;
            }
        }

        if let Some(dynamic_theme) = dto.dynamic_theme {
            if let Some(enabled) = dynamic_theme.enabled {
                settings.dynamic_theme.enabled = enabled;
            }

            if let Some(day_theme) = dynamic_theme.day_theme {
                settings.dynamic_theme.day_theme = day_theme;
            }

            if let Some(night_theme) = dynamic_theme.night_theme {
                settings.dynamic_theme.night_theme = night_theme;
            }

            if let Some(wallpaper_enabled) = dynamic_theme.wallpaper_enabled {
                settings.dynamic_theme.wallpaper_enabled = wallpaper_enabled;
            }

            if let Some(day_wallpaper) = dynamic_theme.day_wallpaper {
                settings.dynamic_theme.day_wallpaper = day_wallpaper;
            }

            if let Some(night_wallpaper) = dynamic_theme.night_wallpaper {
                settings.dynamic_theme.night_wallpaper = night_wallpaper;
            }

            if settings.dynamic_theme.enabled {
                if settings.dynamic_theme.day_theme.trim().is_empty() {
                    return Err(ApplicationError::ValidationError(
                        "Dynamic theme day theme is required".to_string(),
                    ));
                }

                if settings.dynamic_theme.night_theme.trim().is_empty() {
                    return Err(ApplicationError::ValidationError(
                        "Dynamic theme night theme is required".to_string(),
                    ));
                }
            }

            if settings.dynamic_theme.wallpaper_enabled {
                if settings.dynamic_theme.day_wallpaper.trim().is_empty() {
                    return Err(ApplicationError::ValidationError(
                        "Dynamic wallpaper day wallpaper is required".to_string(),
                    ));
                }

                if settings.dynamic_theme.night_wallpaper.trim().is_empty() {
                    return Err(ApplicationError::ValidationError(
                        "Dynamic wallpaper night wallpaper is required".to_string(),
                    ));
                }
            }
        }

        if let Some(models) = dto.models
            && let Some(claude) = models.claude
            && let Some(prompt_cache_ttl) = claude.prompt_cache_ttl
        {
            settings.models.claude.prompt_cache_ttl = prompt_cache_ttl;
        }

        self.settings_repository
            .save_tauritavern_settings(&settings)
            .await?;

        let request_proxy_result = request_proxy_update.is_some().then(|| {
            self.request_proxy_runtime
                .apply_request_proxy_settings(&settings.request_proxy)
        });
        let chat_backup_result = if chat_backups_changed {
            let result = self
                .chat_backup_runtime
                .apply_chat_backup_settings(settings.chat_backups)
                .await;
            if result.is_ok() && chat_backup_reconciliation_required {
                self.schedule_chat_backup_reconciliation();
            }
            Some(result)
        } else {
            None
        };
        if let Some(result) = request_proxy_result {
            result?;
        }
        if let Some(result) = chat_backup_result {
            result?;
        }

        Ok(RustTavernSettingsDto::from(settings))
    }

    fn apply_chat_backup_settings_update(
        settings: &mut ChatBackupSettings,
        dto: UpdateChatBackupSettingsDto,
    ) -> Result<(), ApplicationError> {
        let mut next = *settings;
        if let Some(automatic_enabled) = dto.automatic_enabled {
            next.automatic_enabled = automatic_enabled;
        }
        if let Some(zstd_compression_enabled) = dto.zstd_compression_enabled {
            next.zstd_compression_enabled = zstd_compression_enabled;
        }
        if let Some(max_files_per_prefix) = dto.max_files_per_prefix {
            next.max_files_per_prefix = max_files_per_prefix;
        }
        if let Some(max_total_files) = dto.max_total_files {
            next.max_total_files = max_total_files;
        }
        if let Some(max_total_bytes) = dto.max_total_bytes {
            next.max_total_bytes = max_total_bytes;
        }
        next.validate()
            .map_err(|error| ApplicationError::ValidationError(error.message()))?;
        *settings = next;
        Ok(())
    }

    pub async fn save_user_settings(
        &self,
        settings: UserSettingsDto,
    ) -> Result<(), ApplicationError> {
        tracing::info!("Saving user settings");

        let mut user_settings = settings.into();
        Self::repair_user_settings_before_save(&mut user_settings, "before save");
        let next_hash = Self::stable_user_settings_hash(&user_settings.data)?;

        let _guard = self.user_settings_save_lock.lock().await;
        if self.cached_user_settings_hash_matches(&next_hash).await? {
            tracing::debug!("Skipping unchanged user settings save from revision cache");
            return Ok(());
        }

        let current_settings = self.settings_repository.load_user_settings().await?;
        let current_hash = Self::stable_user_settings_hash(&current_settings.data)?;
        if current_hash == next_hash {
            tracing::debug!("Skipping unchanged user settings save");
            self.refresh_user_settings_revision(&next_hash).await;
            return Ok(());
        }

        self.persist_user_settings(&user_settings, &next_hash)
            .await?;

        Ok(())
    }

    pub async fn save_user_settings_patch(
        &self,
        patch: UserSettingsPatchDto,
    ) -> Result<UserSettingsSaveResultDto, ApplicationError> {
        tracing::info!("Saving user settings patch");

        Self::validate_user_settings_patch(&patch)?;

        let _guard = self.user_settings_save_lock.lock().await;
        let mut current_settings = self.settings_repository.load_user_settings().await?;
        let current_repaired =
            Self::repair_user_settings_before_save(&mut current_settings, "before patch save");

        let current_hash = Self::stable_user_settings_hash(&current_settings.data)?;
        if current_hash != patch.base_hash {
            return Err(ApplicationError::Conflict(format!(
                "Settings changed since patch baseline: expected {}, current {}",
                patch.base_hash, current_hash
            )));
        }

        let mut patched_settings = current_settings;
        Self::apply_user_settings_patch(&mut patched_settings.data, &patch.ops)?;
        let patched_repaired =
            Self::repair_user_settings_before_save(&mut patched_settings, "after patch save");
        let patched_hash = Self::stable_user_settings_hash(&patched_settings.data)?;

        if patched_hash == current_hash && !current_repaired && !patched_repaired {
            tracing::debug!("Skipping unchanged user settings patch save");
            self.refresh_user_settings_revision(&patched_hash).await;
            return Ok(Self::user_settings_save_result("patch-noop", patched_hash));
        }

        let mode = if patched_hash == current_hash {
            "patch-noop"
        } else {
            "patch"
        };
        self.persist_user_settings(&patched_settings, &patched_hash)
            .await?;

        Ok(Self::user_settings_save_result(mode, patched_hash))
    }

    async fn persist_user_settings(
        &self,
        user_settings: &UserSettings,
        settings_hash: &str,
    ) -> Result<(), ApplicationError> {
        self.settings_repository
            .save_user_settings(user_settings)
            .await?;
        self.refresh_user_settings_revision(settings_hash).await;
        self.clear_sillytavern_settings_cache().await;

        Ok(())
    }

    async fn cached_user_settings_hash_matches(
        &self,
        settings_hash: &str,
    ) -> Result<bool, ApplicationError> {
        let Some(revision) = self
            .settings_repository
            .load_user_settings_revision()
            .await?
        else {
            return Ok(false);
        };

        Ok(revision.hash_algorithm == USER_SETTINGS_HASH_ALGORITHM
            && revision.settings_hash == settings_hash)
    }

    async fn refresh_user_settings_revision(&self, settings_hash: &str) {
        let revision = UserSettingsRevision {
            hash_algorithm: USER_SETTINGS_HASH_ALGORITHM.to_string(),
            settings_hash: settings_hash.to_string(),
        };

        if let Err(error) = self
            .settings_repository
            .save_user_settings_revision(&revision)
            .await
        {
            tracing::warn!("Failed to refresh user settings revision: {}", error);
        }
    }

    fn repair_user_settings_before_save(settings: &mut UserSettings, context: &str) -> bool {
        let repair_report = repair_sillytavern_prompt_manager_settings(settings);
        let changed = repair_report.changed();
        if changed {
            tracing::warn!(
                "Repaired SillyTavern PromptManager settings {}: {}",
                context,
                repair_report
            );
        }
        changed
    }

    fn user_settings_save_result(
        mode: impl Into<String>,
        settings_hash: String,
    ) -> UserSettingsSaveResultDto {
        UserSettingsSaveResultDto {
            result: "ok".to_string(),
            mode: mode.into(),
            hash_algorithm: USER_SETTINGS_HASH_ALGORITHM.to_string(),
            settings_hash,
        }
    }

    /// The on-disk aggregate signature, reusing a recent one.
    ///
    /// Computing it opens settings.json and walks every preset, theme and
    /// lorebook file (twelve directories of them), and callers ask for the
    /// aggregate in bursts — boot, world-info refresh, quick replies. Only a
    /// change made by something other than this process can be missed, and only
    /// for this window; a save through the app clears the entry outright.
    async fn current_sillytavern_settings_signature(
        &self,
    ) -> Result<SettingsAggregateSignature, ApplicationError> {
        const SIGNATURE_REUSE_WINDOW: Duration = Duration::from_secs(3);

        if let Some(entry) = self.sillytavern_settings_cache.lock().await.as_ref()
            && entry.signature_checked_at.elapsed() < SIGNATURE_REUSE_WINDOW
        {
            return Ok(entry.signature.clone());
        }

        Ok(self
            .settings_repository
            .get_sillytavern_settings_signature()
            .await?)
    }

    pub async fn get_sillytavern_settings(
        &self,
    ) -> Result<SillyTavernSettingsResponseDto, ApplicationError> {
        tracing::info!("Getting SillyTavern settings");

        let (response, _) = self.cached_sillytavern_aggregate().await?;
        Ok(response)
    }

    /// The SillyTavern settings document, parsed once per file revision.
    ///
    /// The file is half a megabyte of JSON; features that read it per message
    /// (which scripts apply, which macros exist) go through here instead of
    /// parsing it again.
    pub async fn sillytavern_document(&self) -> Result<Arc<Value>, ApplicationError> {
        let (_, document) = self.cached_sillytavern_aggregate().await?;
        Ok(document)
    }

    /// The cached aggregate for the current file revision, rebuilt when the
    /// file changed.
    async fn cached_sillytavern_aggregate(
        &self,
    ) -> Result<(SillyTavernSettingsResponseDto, Arc<Value>), ApplicationError> {
        let signature = self.current_sillytavern_settings_signature().await?;
        let mut cache = self.sillytavern_settings_cache.lock().await;
        if let Some(entry) = cache.as_ref()
            && entry.signature == signature
        {
            tracing::debug!("Using cached SillyTavern settings aggregate");
            return Ok((entry.response.clone(), Arc::clone(&entry.document)));
        }

        let (response, document) = self.build_sillytavern_settings_response().await?;
        *cache = Some(SettingsAggregateCacheEntry {
            signature,
            response: response.clone(),
            document: Arc::clone(&document),
            signature_checked_at: Instant::now(),
        });

        Ok((response, document))
    }

    async fn build_sillytavern_settings_response(
        &self,
    ) -> Result<(SillyTavernSettingsResponseDto, Arc<Value>), ApplicationError> {
        let settings_json = async {
            let mut user_settings = self.settings_repository.load_user_settings().await?;
            let repair_report = repair_sillytavern_prompt_manager_settings(&mut user_settings);
            let repaired = repair_report.changed();
            if repaired {
                tracing::warn!(
                    "Repaired SillyTavern PromptManager settings while loading: {}",
                    repair_report
                );
                self.schedule_delayed_user_settings_repair_writeback();
            }

            let cached_revision = if repaired {
                None
            } else {
                self.settings_repository
                    .load_user_settings_revision()
                    .await?
            };
            let revision = if let Some(revision) = cached_revision
                && revision.hash_algorithm == USER_SETTINGS_HASH_ALGORITHM
                && Self::validate_user_settings_hash("settings_hash", &revision.settings_hash)
                    .is_ok()
            {
                UserSettingsRevisionDto {
                    hash_algorithm: revision.hash_algorithm,
                    settings_hash: revision.settings_hash,
                }
            } else {
                UserSettingsRevisionDto {
                    hash_algorithm: USER_SETTINGS_HASH_ALGORITHM.to_string(),
                    settings_hash: Self::stable_user_settings_hash(&user_settings.data)?,
                }
            };
            let settings_json = serde_json::to_string(&user_settings.data).map_err(|error| {
                ApplicationError::InternalError(format!("Failed to serialize settings: {}", error))
            })?;

            Ok::<_, ApplicationError>((settings_json, revision, user_settings.data))
        };

        let ai_settings = async {
            let (koboldai, novelai, openai, textgen) = tokio::try_join!(
                self.settings_repository.get_koboldai_settings(),
                self.settings_repository.get_novelai_settings(),
                self.settings_repository.get_openai_settings(),
                self.settings_repository.get_textgen_settings(),
            )?;

            Ok::<_, ApplicationError>((koboldai, novelai, openai, textgen))
        };

        let presets = async {
            let (
                themes,
                moving_ui_presets,
                quick_reply_presets,
                instruct_presets,
                context_presets,
                sysprompt_presets,
                reasoning_presets,
            ) = tokio::try_join!(
                self.settings_repository.get_themes(),
                self.settings_repository.get_moving_ui_presets(),
                self.settings_repository.get_quick_reply_presets(),
                self.settings_repository.get_instruct_presets(),
                self.settings_repository.get_context_presets(),
                self.settings_repository.get_sysprompt_presets(),
                self.settings_repository.get_reasoning_presets(),
            )?;

            Ok::<_, ApplicationError>((
                themes,
                moving_ui_presets,
                quick_reply_presets,
                instruct_presets,
                context_presets,
                sysprompt_presets,
                reasoning_presets,
            ))
        };

        let world_names =
            async { Ok::<_, ApplicationError>(self.settings_repository.get_world_names().await?) };

        let (
            (settings_json, rusttavern_settings_revision, document),
            (
                (koboldai_settings, koboldai_setting_names),
                (novelai_settings, novelai_setting_names),
                (openai_settings, openai_setting_names),
                (textgen_settings, textgen_setting_names),
            ),
            world_names,
            (
                themes,
                moving_ui_presets,
                quick_reply_presets,
                instruct_presets,
                context_presets,
                sysprompt_presets,
                reasoning_presets,
            ),
        ) = tokio::try_join!(settings_json, ai_settings, world_names, presets)?;

        let themes_json = Self::settings_values(themes);
        let moving_ui_presets_json = Self::settings_values(moving_ui_presets);
        let quick_reply_presets_json = Self::settings_values(quick_reply_presets);
        let instruct_presets_json = Self::settings_values(instruct_presets);
        let context_presets_json = Self::settings_values(context_presets);
        let sysprompt_presets_json = Self::settings_values(sysprompt_presets);
        let reasoning_presets_json = Self::settings_values(reasoning_presets);

        let response = SillyTavernSettingsResponseDto {
            settings: settings_json,
            rusttavern_settings_revision,
            koboldai_settings,
            koboldai_setting_names,
            world_names,
            novelai_settings,
            novelai_setting_names,
            openai_settings,
            openai_setting_names,
            textgenerationwebui_presets: textgen_settings,
            textgenerationwebui_preset_names: textgen_setting_names,
            themes: themes_json,
            moving_ui_presets: moving_ui_presets_json,
            quick_reply_presets: quick_reply_presets_json,
            instruct: instruct_presets_json,
            context: context_presets_json,
            sysprompt: sysprompt_presets_json,
            reasoning: reasoning_presets_json,
            enable_extensions: true,
            enable_extensions_auto_update: true,
            enable_accounts: false,
        };

        Ok((response, Arc::new(document)))
    }

    fn settings_values(settings: Vec<UserSettings>) -> Vec<Value> {
        settings.into_iter().map(|settings| settings.data).collect()
    }

    pub async fn create_snapshot(&self) -> Result<(), ApplicationError> {
        tracing::info!("Creating settings snapshot");

        self.settings_repository.create_snapshot().await?;

        Ok(())
    }

    pub async fn get_snapshots(&self) -> Result<Vec<SettingsSnapshotDto>, ApplicationError> {
        tracing::info!("Getting settings snapshots");

        let snapshots = self.settings_repository.get_snapshots().await?;
        let snapshot_dtos = snapshots
            .into_iter()
            .map(SettingsSnapshotDto::from)
            .collect();

        Ok(snapshot_dtos)
    }

    pub async fn load_snapshot(&self, name: &str) -> Result<UserSettingsDto, ApplicationError> {
        tracing::info!("Loading settings snapshot: {}", name);

        let settings = self.settings_repository.load_snapshot(name).await?;

        Ok(UserSettingsDto::from(settings))
    }

    pub async fn restore_snapshot(&self, name: &str) -> Result<(), ApplicationError> {
        tracing::info!("Restoring settings snapshot: {}", name);

        let _guard = self.user_settings_save_lock.lock().await;
        self.settings_repository.restore_snapshot(name).await?;
        let settings = self.settings_repository.load_user_settings().await?;
        let settings_hash = Self::stable_user_settings_hash(&settings.data)?;
        self.refresh_user_settings_revision(&settings_hash).await;
        self.clear_sillytavern_settings_cache().await;

        Ok(())
    }
}
