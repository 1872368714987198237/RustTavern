//! Prompt token breakdown helpers: how the assembled tokens split across
//! system, character, world info, chat history and everything else.

use std::collections::HashMap;

use serde::Serialize;
use ts_rs::TS;

use super::attachment::image_token_estimate;
use super::budget::OutgoingMessage;
use crate::services::generation::calibration;

/// Where the assembled tokens went, computed from each outgoing message's
/// `source` (the prompt identifier that produced it).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, TS)]
pub struct PromptTokenBreakdown {
    /// System prompt and control messages.
    pub system: usize,
    /// Character card description, personality and scenario.
    pub character: usize,
    /// World info before/after and in-chat world info.
    pub world_info: usize,
    /// Sent chat history (and its framing messages).
    pub history: usize,
    /// Everything else: examples, bias, persona, author's note, ...
    pub other: usize,
    /// The same total as `total_tokens`.
    pub total: usize,
    /// The context window the prompt was budgeted against.
    pub max_context: usize,
}

/// Identifies an outgoing message in the tokenizer's raw-count map.
pub type MessageKey = (String, Option<String>, String);

pub fn message_key(message: &OutgoingMessage) -> MessageKey {
    (message.role.clone(), message.name.clone(), message.content.clone())
}

pub enum TokenBucket {
    System,
    Character,
    WorldInfo,
    History,
    Other,
}

pub fn token_bucket(source: &str, role: &str) -> TokenBucket {
    match source {
        "charDescription" | "charPersonality" | "scenario" => TokenBucket::Character,
        _ if source.starts_with("worldInfo") || source.starts_with("customDepthWI") => TokenBucket::WorldInfo,
        "newMainChat" | "emptyUserMessageReplacement" | "groupNudge" | "continueNudge" | "continuePrefill" => TokenBucket::History,
        _ if source.starts_with("chatHistory") => TokenBucket::History,
        "main" | "nsfw" | "jailbreak" | "quietPrompt" | "impersonate" | "enhanceDefinitions" => TokenBucket::System,
        _ if role == "system" => TokenBucket::System,
        _ => TokenBucket::Other,
    }
}

/// Groups the unscaled token counts in `raw` into buckets, scaling them by the
/// connection's calibration multiplier and adding image attachment estimates.
pub fn compute_breakdown(
    messages: &[OutgoingMessage],
    raw: &HashMap<MessageKey, usize>,
    multiplier: f64,
    max_context: usize,
    total: usize,
) -> PromptTokenBreakdown {
    let mut breakdown = PromptTokenBreakdown { total, max_context, ..Default::default() };
    for message in messages {
        let unscaled = raw.get(&message_key(message)).copied().unwrap_or(0);
        let tokens = calibration::scale(unscaled, multiplier) + image_token_estimate(&message.attachments);
        match token_bucket(&message.source, &message.role) {
            TokenBucket::System => breakdown.system += tokens,
            TokenBucket::Character => breakdown.character += tokens,
            TokenBucket::WorldInfo => breakdown.world_info += tokens,
            TokenBucket::History => breakdown.history += tokens,
            TokenBucket::Other => breakdown.other += tokens,
        }
    }
    breakdown
}
