use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::watch;

use crate::dto::chat_completion_dto::{
    ChatCompletionGenerateRequestDto, ChatCompletionStatusRequestDto,
};
use crate::errors::ApplicationError;
use crate::services::hashing::hex_lower;
use tt_domain::errors::DomainError;
use tt_domain::models::settings::{PromptCacheTtl, RustTavernSettings};
use tt_ports::repositories::chat_completion_repository::{
    CHAT_COMPLETION_PROVIDER_STATE_FIELD, ChatCompletionApiConfig, ChatCompletionCancelReceiver,
    ChatCompletionNormalizationReport, ChatCompletionRepository, ChatCompletionSource,
    ChatCompletionStreamSender,
};
use tt_ports::repositories::prompt_cache_repository::{PromptCacheKey, PromptCacheRepository};
use tt_ports::repositories::secret_repository::SecretRepository;
use tt_ports::repositories::settings_repository::SettingsRepository;

mod additional_parameters;
mod config;
mod custom_api_format;
mod custom_parameters;
pub(crate) mod exchange;
mod model_capabilities;
mod payload;
mod prompt_caching;
mod prompt_caching_plan;

use self::additional_parameters::AdditionalParameters;
use self::exchange::{
    ChatCompletionExchange, ChatCompletionProviderFormat, NormalizedChatCompletionResponse,
};

const AGENT_STRUCTURAL_BODY_OVERRIDE_KEYS: &[&str] = &[
    "messages",
    "input",
    "tools",
    "tool_choice",
    "previous_response_id",
    CHAT_COMPLETION_PROVIDER_STATE_FIELD,
];

struct ChatCompletionExecution {
    source: ChatCompletionSource,
    provider_format: ChatCompletionProviderFormat,
    body: Value,
    normalization_report: ChatCompletionNormalizationReport,
}

pub struct ChatCompletionService {
    chat_completion_repository: Arc<dyn ChatCompletionRepository>,
    secret_repository: Arc<dyn SecretRepository>,
    settings_repository: Arc<dyn SettingsRepository>,
    prompt_cache_repository: Arc<dyn PromptCacheRepository>,
    active_streams: CancellationRegistry,
    active_generations: CancellationRegistry,
}

impl ChatCompletionService {
    pub fn new(
        chat_completion_repository: Arc<dyn ChatCompletionRepository>,
        secret_repository: Arc<dyn SecretRepository>,
        settings_repository: Arc<dyn SettingsRepository>,
        prompt_cache_repository: Arc<dyn PromptCacheRepository>,
    ) -> Self {
        Self {
            chat_completion_repository,
            secret_repository,
            settings_repository,
            prompt_cache_repository,
            active_streams: CancellationRegistry::default(),
            active_generations: CancellationRegistry::default(),
        }
    }

    pub async fn get_status(
        &self,
        dto: ChatCompletionStatusRequestDto,
    ) -> Result<Value, ApplicationError> {
        if dto.bypass_status_check {
            return Ok(json!({
                "bypass": true,
                "data": []
            }));
        }

        let source = self.resolve_source(&dto.chat_completion_source)?;
        let config =
            config::resolve_status_api_config(source, &dto, &self.secret_repository).await?;

        self.chat_completion_repository
            .list_models(source, &config)
            .await
            .map_err(ApplicationError::from)
    }

    async fn execute_generate(
        &self,
        dto: ChatCompletionGenerateRequestDto,
    ) -> Result<ChatCompletionExecution, ApplicationError> {
        let source = self.resolve_source(
            dto.get_string("chat_completion_source")
                .unwrap_or(ChatCompletionSource::Custom.key()),
        )?;
        let additional_parameters = AdditionalParameters::from_payload(&dto.payload)?;
        Self::ensure_agent_body_overrides_allowed(&dto.payload, &additional_parameters)?;
        let provider_format = ChatCompletionProviderFormat::from_payload(source, &dto.payload)?;

        let settings = self.load_tauritavern_settings().await?;
        let prompt_caching_hints =
            prompt_caching_plan::PromptCachingRequestHints::from_payload(&dto.payload)?;

        let mut config = config::resolve_generate_api_config(
            source,
            &dto,
            &additional_parameters,
            &self.secret_repository,
        )
        .await?;
        let payload = dto.payload;
        let (endpoint_path, mut upstream_payload) = payload::build_payload(source, payload)?;
        additional_parameters.apply_body_overrides(&mut upstream_payload)?;
        self.apply_tauritavern_prompt_caching(
            source,
            &endpoint_path,
            &mut config,
            &settings,
            &mut upstream_payload,
            prompt_caching_hints,
        )
        .await?;
        payload::validate_upstream_tool_transcript(&endpoint_path, &upstream_payload)?;

        let response = self
            .chat_completion_repository
            .generate(source, &config, &endpoint_path, &upstream_payload)
            .await
            .map_err(ApplicationError::from)?;

        Ok(ChatCompletionExecution {
            source,
            provider_format,
            body: response.body,
            normalization_report: response.normalization_report,
        })
    }

    pub async fn generate_with_cancel(
        &self,
        dto: ChatCompletionGenerateRequestDto,
        mut cancel: ChatCompletionCancelReceiver,
    ) -> Result<Value, ApplicationError> {
        let generation = self.execute_generate(dto);
        tokio::pin!(generation);

        let execution = tokio::select! {
            result = &mut generation => result,
            _ = cancel.changed() => {
                if *cancel.borrow() {
                    return Err(DomainError::generation_cancelled_by_user().into());
                }

                generation.await
            }
        }?;

        Ok(execution.body)
    }

    pub async fn generate_stream(
        &self,
        dto: ChatCompletionGenerateRequestDto,
        sender: ChatCompletionStreamSender,
        cancel: ChatCompletionCancelReceiver,
    ) -> Result<(), ApplicationError> {
        let source = self.resolve_source(
            dto.get_string("chat_completion_source")
                .unwrap_or(ChatCompletionSource::Custom.key()),
        )?;
        let additional_parameters = AdditionalParameters::from_payload(&dto.payload)?;
        Self::ensure_agent_body_overrides_allowed(&dto.payload, &additional_parameters)?;

        let settings = self.load_tauritavern_settings().await?;
        let prompt_caching_hints =
            prompt_caching_plan::PromptCachingRequestHints::from_payload(&dto.payload)?;

        let mut config = config::resolve_generate_api_config(
            source,
            &dto,
            &additional_parameters,
            &self.secret_repository,
        )
        .await?;
        let payload = dto.payload;
        let (endpoint_path, mut upstream_payload) = payload::build_payload(source, payload)?;
        additional_parameters.apply_body_overrides(&mut upstream_payload)?;
        self.apply_tauritavern_prompt_caching(
            source,
            &endpoint_path,
            &mut config,
            &settings,
            &mut upstream_payload,
            prompt_caching_hints,
        )
        .await?;
        payload::validate_upstream_tool_transcript(&endpoint_path, &upstream_payload)?;

        self.chat_completion_repository
            .generate_stream(
                source,
                &config,
                &endpoint_path,
                &upstream_payload,
                sender,
                cancel,
            )
            .await
            .map_err(ApplicationError::from)
    }

    pub fn register_stream(&self, stream_id: &str) -> watch::Receiver<bool> {
        self.active_streams.register(stream_id)
    }

    pub fn cancel_stream(&self, stream_id: &str) -> bool {
        self.active_streams.cancel(stream_id)
    }

    pub fn complete_stream(&self, stream_id: &str) {
        self.active_streams.complete(stream_id);
    }

    pub fn register_generation(&self, request_id: &str) -> watch::Receiver<bool> {
        self.active_generations.register(request_id)
    }

    pub fn cancel_generation(&self, request_id: &str) -> bool {
        self.active_generations.cancel(request_id)
    }

    pub fn complete_generation(&self, request_id: &str) {
        self.active_generations.complete(request_id);
    }

    pub async fn close_provider_session(&self, session_id: &str) {
        self.chat_completion_repository
            .close_provider_session(session_id)
            .await;
    }

    fn resolve_source(&self, raw: &str) -> Result<ChatCompletionSource, ApplicationError> {
        ChatCompletionSource::parse(raw).ok_or_else(|| {
            ApplicationError::ValidationError(format!(
                "Unsupported chat completion source: {}",
                raw
            ))
        })
    }

    async fn load_tauritavern_settings(&self) -> Result<RustTavernSettings, ApplicationError> {
        self.settings_repository
            .load_tauritavern_settings()
            .await
            .map_err(ApplicationError::from)
    }

    fn ensure_agent_body_overrides_allowed(
        payload: &Map<String, Value>,
        additional_parameters: &AdditionalParameters,
    ) -> Result<(), ApplicationError> {
        if !payload.contains_key(CHAT_COMPLETION_PROVIDER_STATE_FIELD) {
            return Ok(());
        }

        additional_parameters
            .ensure_body_overrides_do_not_touch(AGENT_STRUCTURAL_BODY_OVERRIDE_KEYS)
    }

    async fn apply_tauritavern_prompt_caching(
        &self,
        source: ChatCompletionSource,
        endpoint_path: &str,
        config: &mut ChatCompletionApiConfig,
        settings: &RustTavernSettings,
        upstream_payload: &mut Value,
        hints: prompt_caching_plan::PromptCachingRequestHints,
    ) -> Result<(), ApplicationError> {
        let cache_ttl = settings.models.claude.prompt_cache_ttl;
        if cache_ttl == PromptCacheTtl::Off {
            return Ok(());
        }

        let ttl = match cache_ttl {
            PromptCacheTtl::Off => return Ok(()),
            PromptCacheTtl::FiveMinutes => "5m",
            PromptCacheTtl::OneHour => "1h",
        };

        let plan = prompt_caching_plan::resolve_prompt_caching_plan(
            source,
            endpoint_path,
            config,
            hints,
        )?;
        let Some(plan) = plan else {
            return Ok(());
        };

        if prompt_caching::contains_cache_control(upstream_payload) {
            // User-supplied cache_control wins over automatic prompt caching.
            return Ok(());
        }

        match plan {
            prompt_caching_plan::PromptCachingPlan::Claude {
                key,
                anthropic_beta_header_mode,
            } => {
                let previous = self
                    .prompt_cache_repository
                    .load_prompt_digests(key.clone())
                    .await
                    .map_err(ApplicationError::from)?;
                let snapshot = prompt_caching::apply_claude_prompt_caching(
                    upstream_payload,
                    previous.as_ref(),
                    ttl,
                );
                self.prompt_cache_repository
                    .save_prompt_digests(key, snapshot)
                    .await
                    .map_err(ApplicationError::from)?;
                config.anthropic_beta_header_mode = anthropic_beta_header_mode;
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use tt_ports::repositories::chat_completion_repository::{
        AnthropicBetaHeaderMode, ChatCompletionApiConfig, ChatCompletionSource,
    };
    use tt_ports::repositories::prompt_cache_repository::PromptCacheKey;

}

#[derive(Default)]
struct CancellationRegistry {
    active: std::sync::Mutex<HashMap<String, watch::Sender<bool>>>,
}

impl CancellationRegistry {
    fn register(&self, request_id: &str) -> watch::Receiver<bool> {
        let (sender, receiver) = watch::channel(false);
        let mut active = self.active.lock().expect("registry poisoned");

        if let Some(previous_sender) = active.insert(request_id.to_string(), sender) {
            let _ = previous_sender.send(true);
        }

        receiver
    }

    fn cancel(&self, request_id: &str) -> bool {
        let mut active = self.active.lock().expect("registry poisoned");
        let Some(sender) = active.remove(request_id) else {
            return false;
        };

        let _ = sender.send(true);
        true
    }

    fn complete(&self, request_id: &str) {
        let mut active = self.active.lock().expect("registry poisoned");
        active.remove(request_id);
    }
}
