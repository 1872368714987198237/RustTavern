/// Shared Claude model-id helpers that are intentionally provider-agnostic.
///
/// Google Vertex AI exposes Anthropic partner models as `claude-*` ids, but
/// some catalog entries use an `@YYYYMMDD` revision suffix. The application
/// Claude payload builder resolves capabilities from Anthropic-direct prefixes
/// like `claude-sonnet-4-5` / `claude-sonnet-4-5-20250929`, while Vertex URLs
/// use the catalog id with an optional `@YYYYMMDD` revision suffix.
pub fn supports_one_hour_prompt_cache(model_id: &str) -> bool {
    let model = normalize_vertex_ai_claude_model_id(model_id);
    !model.starts_with("claude-3-7-sonnet")
        && !model.starts_with("claude-3-5-sonnet")
        && !model.starts_with("claude-3-opus")
}

#[cfg(test)]
mod tests {
    use super::supports_one_hour_prompt_cache;

    #[test]
    fn one_hour_prompt_cache_support_excludes_known_old_series() {
        assert!(!supports_one_hour_prompt_cache(
            "claude-3-7-sonnet@20250219"
        ));
        assert!(!supports_one_hour_prompt_cache(
            "claude-3-5-sonnet-v2@20241022"
        ));
        assert!(!supports_one_hour_prompt_cache("claude-3-opus@20240229"));
        assert!(supports_one_hour_prompt_cache("claude-sonnet-4-5@20250929"));
    }
}
