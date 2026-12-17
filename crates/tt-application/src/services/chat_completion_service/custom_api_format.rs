use crate::errors::ApplicationError;
use tt_ports::repositories::chat_completion_repository::ModelListTransport;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum CustomApiFormat {
    #[default]
    OpenAiCompat,
    OpenAiResponses,
    ClaudeMessages,
    GeminiInteractions,
}

impl CustomApiFormat {
    pub(super) fn parse(raw: &str) -> Result<Self, ApplicationError> {
        match raw.trim() {
            "" | "openai_compat" => Ok(Self::OpenAiCompat),
            "openai_responses" => Ok(Self::OpenAiResponses),
            "claude_messages" => Ok(Self::ClaudeMessages),
            "gemini_interactions" => Ok(Self::GeminiInteractions),
            other => Err(ApplicationError::ValidationError(format!(
                "Unsupported custom_api_format: {other}"
            ))),
        }
    }

    /// Which protocol `GET models` speaks for this format.
    pub(super) fn model_list_transport(self) -> ModelListTransport {
        match self {
            Self::OpenAiCompat | Self::OpenAiResponses => ModelListTransport::OpenAi,
            Self::ClaudeMessages => ModelListTransport::Claude,
            Self::GeminiInteractions => ModelListTransport::Gemini,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CustomApiFormat;

    #[test]
    fn empty_value_defaults_to_openai_compat() {
        assert_eq!(
            CustomApiFormat::parse("").expect("format should parse"),
            CustomApiFormat::OpenAiCompat
        );
    }

    #[test]
    fn invalid_value_fails_fast() {
        let error = CustomApiFormat::parse("invalid").expect_err("format should fail");
        assert!(
            error
                .to_string()
                .contains("Unsupported custom_api_format: invalid")
        );
    }

    #[test]
    fn each_format_lists_models_with_its_own_protocol() {
        use tt_ports::repositories::chat_completion_repository::ModelListTransport;
        assert_eq!(CustomApiFormat::OpenAiCompat.model_list_transport(), ModelListTransport::OpenAi);
        assert_eq!(CustomApiFormat::OpenAiResponses.model_list_transport(), ModelListTransport::OpenAi);
        assert_eq!(CustomApiFormat::ClaudeMessages.model_list_transport(), ModelListTransport::Claude);
        assert_eq!(CustomApiFormat::GeminiInteractions.model_list_transport(), ModelListTransport::Gemini);
    }
}
