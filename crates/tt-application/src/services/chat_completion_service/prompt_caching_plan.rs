use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::errors::ApplicationError;
use crate::services::hashing::hex_lower;
use tt_ports::repositories::chat_completion_repository::{
    AnthropicBetaHeaderMode, ChatCompletionApiConfig, ChatCompletionSource,
};
use tt_ports::repositories::prompt_cache_repository::PromptCacheKey;



#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct PromptCachingRequestHints {
    pub custom_claude_prompt_caching: bool,
}

impl PromptCachingRequestHints {
    pub(super) fn from_payload(payload: &Map<String, Value>) -> Result<Self, ApplicationError> {
        let custom_claude_prompt_caching = payload
            .get(CUSTOM_CLAUDE_PROMPT_CACHING_FIELD)
            .map(|value| {
                value.as_bool().ok_or_else(|| {
                    ApplicationError::ValidationError(format!(
                        "Chat completion request field must be a boolean: {}",
                        CUSTOM_CLAUDE_PROMPT_CACHING_FIELD
                    ))
                })
            })
            .transpose()?
            .unwrap_or(false);

        Ok(Self {
            custom_claude_prompt_caching,
        })
    }
}

/// Claude-style automatic prompt caching, applied to a Custom Claude
/// Messages endpoint when the user turns it on for the connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PromptCachingPlan {
    Claude {
        key: PromptCacheKey,
        anthropic_beta_header_mode: AnthropicBetaHeaderMode,
    },
}

pub(super) fn resolve_prompt_caching_plan(
    source: ChatCompletionSource,
    endpoint_path: &str,
    config: &ChatCompletionApiConfig,
    hints: PromptCachingRequestHints,
) -> Result<Option<PromptCachingPlan>, ApplicationError> {
    match source {
        ChatCompletionSource::Custom => {
            resolve_custom_claude_prompt_caching_plan(endpoint_path, config, hints)
        }
    }
}

fn resolve_custom_claude_prompt_caching_plan(
    endpoint_path: &str,
    config: &ChatCompletionApiConfig,
    hints: PromptCachingRequestHints,
) -> Result<Option<PromptCachingPlan>, ApplicationError> {
    if !hints.custom_claude_prompt_caching {
        return Ok(None);
    }

    if endpoint_path != "/messages" {
        return Err(ApplicationError::ValidationError(
            "Custom Claude prompt caching requires custom_api_format=claude_messages".to_string(),
        ));
    }

    let scope = custom_prompt_cache_scope(&config.base_url);
    Ok(Some(PromptCachingPlan::Claude {
        key: PromptCacheKey::CustomClaudeMessages { scope },
        anthropic_beta_header_mode: AnthropicBetaHeaderMode::PromptCachingOnly,
    }))
}

fn custom_prompt_cache_scope(base_url: &str) -> String {
    let normalized = base_url.trim().trim_end_matches('/');
    let digest = Sha256::digest(normalized.as_bytes());
    hex_lower(&digest)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::{
        PromptCachingPlan, PromptCachingRequestHints, custom_prompt_cache_scope,
        resolve_prompt_caching_plan,
    };
    use serde_json::{Map, json};
    use tt_ports::repositories::chat_completion_repository::{
        AnthropicBetaHeaderMode, ChatCompletionApiConfig, ChatCompletionSource,
    };
    use tt_ports::repositories::prompt_cache_repository::PromptCacheKey;

    fn custom_config(base_url: &str) -> ChatCompletionApiConfig {
        ChatCompletionApiConfig {
            base_url: base_url.to_string(),
            api_key: String::new(),
            authorization_header: None,
            vertexai_service_account_json: None,
            extra_headers: HashMap::new(),
            additional_headers: HashMap::new(),
            anthropic_beta_header_mode: AnthropicBetaHeaderMode::None,
            aws_bedrock_custom_response_path: None,
            aws_bedrock_custom_stream_path: None,
        }
    }
    #[test]
    fn parses_custom_prompt_caching_hint() {
        let payload = Map::from_iter([("custom_claude_prompt_caching".to_string(), json!(true))]);

        let hints = PromptCachingRequestHints::from_payload(&payload).expect("hint should parse");
        assert!(hints.custom_claude_prompt_caching);
    }

    #[test]
    fn custom_claude_prompt_caching_requires_messages_endpoint() {
        let config = custom_config("https://example.com/v1");
        let hints = PromptCachingRequestHints {
            custom_claude_prompt_caching: true,
        };

        let error = resolve_prompt_caching_plan(
            ChatCompletionSource::Custom,
            "/chat/completions",
            &config,
            &json!({}),
            hints,
        )
        .expect_err("non-Claude custom endpoint should fail");

        assert!(
            error
                .to_string()
                .contains("custom_api_format=claude_messages")
        );
    }

    #[test]
    fn custom_claude_prompt_caching_uses_scoped_storage_key() {
        let base_url = "https://example.com/v1/";
        let config = custom_config(base_url);
        let hints = PromptCachingRequestHints {
            custom_claude_prompt_caching: true,
        };

        let plan = resolve_prompt_caching_plan(
            ChatCompletionSource::Custom,
            "/messages",
            &config,
            &json!({}),
            hints,
        )
        .expect("resolution should succeed")
        .expect("plan should exist");

        assert_eq!(
            plan,
            PromptCachingPlan::Claude {
                key: PromptCacheKey::CustomClaudeMessages {
                    scope: custom_prompt_cache_scope(base_url),
                },
                anthropic_beta_header_mode: AnthropicBetaHeaderMode::PromptCachingOnly,
            }
        );
    }

}
