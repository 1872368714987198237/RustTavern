use serde_json::{Map, Value};

use crate::errors::ApplicationError;
use tt_ports::repositories::chat_completion_repository::ChatCompletionSource;

use super::custom_api_format::CustomApiFormat;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChatCompletionProviderFormat {
    OpenAiCompatible,
    OpenAiResponses,
    ClaudeMessages,
    GeminiInteractions,
}

impl ChatCompletionProviderFormat {
    pub(crate) fn from_payload(
        source: ChatCompletionSource,
        payload: &Map<String, Value>,
    ) -> Result<Self, ApplicationError> {
        // The only source is Custom; the wire format comes from the payload.
        let _ = source;
        let format = CustomApiFormat::parse(
            payload
                .get("custom_api_format")
                .and_then(Value::as_str)
                .unwrap_or_default(),
        )?;

        Ok(match format {
            CustomApiFormat::OpenAiCompat => Self::OpenAiCompatible,
            CustomApiFormat::OpenAiResponses => Self::OpenAiResponses,
            CustomApiFormat::ClaudeMessages => Self::ClaudeMessages,
            CustomApiFormat::GeminiInteractions => Self::GeminiInteractions,
        })
    }

    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::OpenAiCompatible => "openai_compatible",
            Self::OpenAiResponses => "openai_responses",
            Self::ClaudeMessages => "claude_messages",
            Self::GeminiInteractions => "gemini_interactions",
        }
    }
}
