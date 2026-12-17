//! The chat completion source.
//!
//! RustTavern talks to models through a user-configured endpoint only
//! (`Custom`). Which wire format that endpoint speaks is a separate setting,
//! `custom_api_format`: OpenAI-compatible chat completions, OpenAI Responses,
//! Claude Messages or Gemini Interactions. The named vendors SillyTavern
//! lists (OpenAI, Claude, Maker Suite, Vertex, Bedrock, …) are reached by
//! pointing a Custom connection at their URL.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatCompletionSource {
    Custom,
}

impl ChatCompletionSource {
    /// SillyTavern leaves the field empty until a source is picked, so `""`
    /// reads as Custom; every other name is a source this server does not
    /// speak and is rejected rather than guessed at.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_lowercase().as_str() {
            "" | "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Custom => "custom",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Custom => "Custom",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ChatCompletionSource;

    #[test]
    fn parses_only_the_custom_source() {
        assert_eq!(ChatCompletionSource::parse("custom"), Some(ChatCompletionSource::Custom));
        assert_eq!(ChatCompletionSource::parse("  "), Some(ChatCompletionSource::Custom));
        assert_eq!(ChatCompletionSource::parse("openai"), None);
        assert_eq!(ChatCompletionSource::parse("claude"), None);
        assert_eq!(ChatCompletionSource::parse("makersuite"), None);
        assert_eq!(ChatCompletionSource::parse("vertexai"), None);
        assert_eq!(ChatCompletionSource::parse("aws_bedrock"), None);
        assert_eq!(ChatCompletionSource::parse("unknown"), None);
    }
}
