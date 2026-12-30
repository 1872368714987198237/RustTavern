use crate::dto::settings_dto::UserSettingsRevisionDto;

use super::*;

impl SettingsService {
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
}
