use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
use tokio::sync::{mpsc::UnboundedSender, watch};

use tt_domain::errors::DomainError;
pub use tt_domain::models::chat_completion_source::ChatCompletionSource;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnthropicBetaHeaderMode {
    #[default]
    None,
    PromptCachingOnly,
    ClaudeDefaults,
}

/// How a Custom connection lists its models, decided by `custom_api_format`:
/// OpenAI-compatible `GET /models`, the Claude Messages `GET /v1/models`, or
/// the Gemini `GET /v1beta/models`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModelListTransport {
    #[default]
    OpenAi,
    Claude,
    Gemini,
}

#[derive(Debug, Clone)]
pub struct ChatCompletionApiConfig {
    pub base_url: String,
    pub api_key: String,
    pub authorization_header: Option<String>,
    pub extra_headers: HashMap<String, String>,
    pub additional_headers: HashMap<String, String>,
    pub anthropic_beta_header_mode: AnthropicBetaHeaderMode,
    pub model_list_transport: ModelListTransport,
}

pub type ChatCompletionStreamSender = UnboundedSender<String>;
pub type ChatCompletionCancelReceiver = watch::Receiver<bool>;
pub const CHAT_COMPLETION_PROVIDER_STATE_FIELD: &str = "_tauritavern_provider_state";

#[derive(Debug, Clone, Default)]
pub struct ChatCompletionNormalizationReport {
    pub synthetic_tool_call_ids: Vec<String>,
}

impl ChatCompletionNormalizationReport {
    pub fn synthetic_tool_call_ids(&self) -> &[String] {
        &self.synthetic_tool_call_ids
    }

    pub fn record_synthetic_tool_call_id(&mut self, id: impl Into<String>) {
        self.synthetic_tool_call_ids.push(id.into());
    }
}

#[derive(Debug, Clone)]
pub struct ChatCompletionRepositoryGenerateResponse {
    pub body: Value,
    pub normalization_report: ChatCompletionNormalizationReport,
}

impl ChatCompletionRepositoryGenerateResponse {
    pub fn new(body: Value, normalization_report: ChatCompletionNormalizationReport) -> Self {
        Self {
            body,
            normalization_report,
        }
    }

    pub fn from_body(body: Value) -> Self {
        Self::new(body, ChatCompletionNormalizationReport::default())
    }
}

#[async_trait]
pub trait ChatCompletionRepository: Send + Sync {
    async fn list_models(
        &self,
        source: ChatCompletionSource,
        config: &ChatCompletionApiConfig,
    ) -> Result<Value, DomainError>;

    async fn generate(
        &self,
        source: ChatCompletionSource,
        config: &ChatCompletionApiConfig,
        endpoint_path: &str,
        payload: &Value,
    ) -> Result<ChatCompletionRepositoryGenerateResponse, DomainError>;

    async fn generate_stream(
        &self,
        source: ChatCompletionSource,
        config: &ChatCompletionApiConfig,
        endpoint_path: &str,
        payload: &Value,
        sender: ChatCompletionStreamSender,
        cancel: ChatCompletionCancelReceiver,
    ) -> Result<(), DomainError>;

    async fn close_provider_session(&self, session_id: &str);
}

