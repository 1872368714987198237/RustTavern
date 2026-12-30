//! Token-counting adapter for prompt assembly: counts with the app's tokenizer
//! and falls back to the character-based estimate, scaling by calibration.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use serde_json::json;
use tt_application::dto::tokenization_dto::OpenAiTokenCountRequestDto;
use tt_application::services::generation::calibration;
use tt_application::services::prompt_assembly::breakdown::{
    MessageKey, PromptTokenBreakdown, compute_breakdown, message_key,
};
use tt_application::services::prompt_assembly::{OutgoingMessage, TokenCounter, image_token_estimate};
use tt_application::services::world_info_activation::estimate_tokens;

/// Counts with the app's tokenizer; the estimate when it is not available.
pub(crate) struct ModelTokenCounter {
    pub(crate) tokenization: Arc<tt_application::services::tokenization_service::TokenizationService>,
    pub(crate) model: String,
    /// The connection's calibration multiplier (1.0 while uncalibrated).
    pub(crate) multiplier: f64,
    pub(crate) estimated: std::sync::atomic::AtomicBool,
    /// The unscaled count of every message seen, keyed by what the API receives.
    pub(crate) raw: Mutex<HashMap<MessageKey, usize>>,
}

impl ModelTokenCounter {
    fn scale(&self, raw: usize) -> usize {
        calibration::scale(raw, self.multiplier)
    }

    /// The unscaled sum of the final prompt messages. Candidate messages that
    /// were dropped by the budget do not count because they are not in
    /// `messages`.
    pub(crate) fn raw_prompt_tokens(&self, messages: &[OutgoingMessage]) -> usize {
        let raw = self.raw.lock().unwrap_or_else(PoisonError::into_inner);
        messages
            .iter()
            .map(|message| raw.get(&message_key(message)).copied().unwrap_or(0) + image_token_estimate(&message.attachments))
            .sum()
    }

    /// The assembled prompt's tokens grouped by what produced each message.
    /// Uses the same scaled counts `count` returned, so the buckets add up to
    /// `prompt.total_tokens`.
    pub(crate) fn breakdown(&self, messages: &[OutgoingMessage], max_context: usize, total: usize) -> PromptTokenBreakdown {
        let raw = self.raw.lock().unwrap_or_else(PoisonError::into_inner);
        compute_breakdown(messages, &raw, self.multiplier, max_context, total)
    }
}

#[async_trait]
impl TokenCounter for ModelTokenCounter {
    async fn count(&self, message: &OutgoingMessage) -> usize {
        let images = image_token_estimate(&message.attachments);
        if message.content.is_empty() {
            return images;
        }
        let mut value = json!({ "role": message.role, "content": message.content });
        if let Some(name) = &message.name {
            value["name"] = json!(name);
        }
        let raw = match self
            .tokenization
            .count_openai_tokens(OpenAiTokenCountRequestDto {
                model: self.model.clone(),
                messages: vec![value],
            })
            .await
        {
            Ok(count) => count.token_count,
            Err(error) => {
                self.estimated.store(true, std::sync::atomic::Ordering::Relaxed);
                tracing::warn!(%error, "token counting fell back to the estimate");
                estimate_tokens(&message.content) as usize + 4
            }
        };
        self.raw.lock().unwrap_or_else(PoisonError::into_inner).insert(message_key(message), raw);
        self.scale(raw) + images
    }
}
