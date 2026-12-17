use crate::errors::ApplicationError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RequestedReasoningEffort {
    Auto,
    None,
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

impl RequestedReasoningEffort {
    pub(super) fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "auto" => Some(Self::Auto),
            "none" => Some(Self::None),
            "min" | "minimum" | "minimal" => Some(Self::Minimal),
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "xhigh" => Some(Self::XHigh),
            "max" | "maximum" => Some(Self::Max),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GeminiThinkingModel {
    Gemini25FlashLite,
    Gemini25Flash,
    Gemini25Pro,
    Gemini3Flash,
    Gemini3ProLowHigh,
    Gemini3ProMedium,
}

pub(super) fn parse_known_reasoning_effort(
    value: &str,
    provider: &str,
) -> Result<RequestedReasoningEffort, ApplicationError> {
    RequestedReasoningEffort::parse(value)
        .ok_or_else(|| unsupported_reasoning_effort(provider, value))
}

pub(super) fn unsupported_reasoning_effort(provider: &str, value: &str) -> ApplicationError {
    ApplicationError::ValidationError(format!(
        "Unsupported {provider} reasoning_effort: {}",
        value.trim().to_ascii_lowercase()
    ))
}

#[cfg(test)]
mod tests {
    use super::RequestedReasoningEffort;

    #[test]
    fn requested_reasoning_effort_parser_normalizes_project_aliases() {
        for (input, expected) in [
            ("auto", Some(RequestedReasoningEffort::Auto)),
            ("", Some(RequestedReasoningEffort::Auto)),
            ("none", Some(RequestedReasoningEffort::None)),
            ("min", Some(RequestedReasoningEffort::Minimal)),
            ("minimum", Some(RequestedReasoningEffort::Minimal)),
            ("minimal", Some(RequestedReasoningEffort::Minimal)),
            ("low", Some(RequestedReasoningEffort::Low)),
            ("medium", Some(RequestedReasoningEffort::Medium)),
            ("high", Some(RequestedReasoningEffort::High)),
            ("xhigh", Some(RequestedReasoningEffort::XHigh)),
            ("max", Some(RequestedReasoningEffort::Max)),
            ("maximum", Some(RequestedReasoningEffort::Max)),
            ("turbo", None),
        ] {
            assert_eq!(RequestedReasoningEffort::parse(input), expected);
        }
    }

}
