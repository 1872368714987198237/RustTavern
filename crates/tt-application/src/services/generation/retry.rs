use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::TokenUsage;

/// Controllable retry policy for one generation (`rusttavern_auto_retry`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
#[serde(default)]
pub struct AutoRetryConfig {
    pub enabled: bool,
    pub max_retries: u32,
    pub min_tokens: u32,
    pub retry_on_error: bool,
    pub retry_on_empty: bool,
    pub retry_delay_ms: u64,
    pub backoff_multiplier: f64,
}

impl Default for AutoRetryConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_retries: 3,
            min_tokens: 0,
            retry_on_error: true,
            retry_on_empty: true,
            retry_delay_ms: 1500,
            backoff_multiplier: 1.5,
        }
    }
}

impl AutoRetryConfig {
    /// Clamps the numeric fields to their supported ranges.
    pub fn normalized(&self) -> Self {
        Self {
            enabled: self.enabled,
            max_retries: self.max_retries.min(10),
            min_tokens: self.min_tokens,
            retry_on_error: self.retry_on_error,
            retry_on_empty: self.retry_on_empty,
            retry_delay_ms: self.retry_delay_ms.clamp(200, 30_000),
            backoff_multiplier: if self.backoff_multiplier.is_finite() {
                self.backoff_multiplier.clamp(1.0, 3.0)
            } else {
                AutoRetryConfig::default().backoff_multiplier
            },
        }
    }
}

/// Fallback completion-token estimate when the provider omits `usage`:
/// non-ASCII (CJK/Kana/Hangul) characters count as about one token each and
/// ASCII characters as about four per token.
fn estimated_fallback_tokens(text: &str) -> u32 {
    let mut ascii = 0usize;
    let mut non_ascii = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii += 1;
        } else {
            non_ascii += 1;
        }
    }
    u32::try_from(ascii.div_ceil(4).saturating_add(non_ascii)).unwrap_or(u32::MAX)
}

pub(super) fn observed_completion_tokens(usage: Option<TokenUsage>, text: &str) -> u32 {
    usage
        .map(|usage| usage.completion_tokens)
        .filter(|tokens| *tokens > 0)
        .unwrap_or_else(|| estimated_fallback_tokens(text))
}

pub(super) fn is_retryable_error_code(code: &str) -> bool {
    matches!(code, "upstream_failure" | "invalid_stream" | "too_many_requests" | "internal")
}
