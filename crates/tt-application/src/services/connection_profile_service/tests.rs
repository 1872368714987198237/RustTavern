use serde_json::json;

use super::probe::{extract_model_ids, validate_secret_probe_origins};
use super::*;
use crate::errors::ApplicationError;

#[test]
fn model_list_parser_handles_openai_claude_gemini_and_array_shapes() {
    assert_eq!(
        extract_model_ids(&json!({
            "data": [
                { "id": "gpt-4o" },
                { "id": "gpt-4o-mini" },
                { "id": "gpt-4o" }
            ]
        })),
        vec!["gpt-4o", "gpt-4o-mini"]
    );
    assert_eq!(
        extract_model_ids(&json!({
            "data": [{ "id": "claude-sonnet-4", "type": "model" }]
        })),
        vec!["claude-sonnet-4"]
    );
    assert_eq!(
        extract_model_ids(&json!({
            "models": [
                { "name": "models/gemini-2.5-pro" },
                { "name": "models/gemini-2.5-flash" }
            ]
        })),
        vec!["gemini-2.5-flash", "gemini-2.5-pro"]
    );
    assert_eq!(
        extract_model_ids(&json!({ "data": ["z-model", "a-model"] })),
        vec!["a-model", "z-model"]
    );
    assert_eq!(
        extract_model_ids(&json!(["b-model", "a-model"])),
        vec!["a-model", "b-model"]
    );
}

#[test]
fn validate_format_accepts_supported_formats_and_rejects_unknown() {
    for format in [
        "openai_compat",
        "openai_responses",
        "claude_messages",
        "gemini_interactions",
    ] {
        assert_eq!(validate_format(format).expect("valid format"), format);
    }
    assert_eq!(
        validate_format("  openai_compat  ").expect("trimmed format"),
        "openai_compat"
    );
    let error = validate_format("not_a_format").expect_err("invalid format");
    assert!(matches!(error, ApplicationError::ValidationError(_)));
}

#[test]
fn mask_secret_value_hides_short_values_and_exposes_only_suffix() {
    assert_eq!(mask_secret_value("short"), "**********");
    assert_eq!(mask_secret_value("1234567890"), "**********");
    let masked = mask_secret_value("sk-secret-abcdefghij");
    assert_eq!(masked, "*******hij");
    assert!(!masked.contains("abcdefg"));
}

#[test]
fn read_profiles_handles_missing_null_array_and_invalid_documents() {
    assert!(read_profiles(&json!({})).expect("missing").is_empty());
    assert!(read_profiles(&json!({ "rusttavern_connection_profiles": null }))
        .expect("null")
        .is_empty());

    let profiles = read_profiles(&json!({
        "rusttavern_connection_profiles": [{
            "id": "p1",
            "name": "Primary",
            "format": "openai_compat",
            "url": "https://api.example.com/v1",
            "model": "gpt-4o"
        }]
    }))
    .expect("array");
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].id, "p1");
    assert!(profiles[0].models_cache.is_empty());

    let error = read_profiles(&json!({ "rusttavern_connection_profiles": "bad" }))
        .expect_err("non-array");
    assert!(matches!(error, ApplicationError::InternalError(_)));
}

#[test]
fn build_profile_preserves_existing_fields_unless_overridden() {
    let existing = ConnectionProfile {
        id: "p1".to_string(),
        name: "Old".to_string(),
        format: "openai_compat".to_string(),
        url: "https://old/v1".to_string(),
        model: "old-model".to_string(),
        reverse_proxy: Some("http://proxy:8080".to_string()),
        secret_id: Some("secret-old".to_string()),
        reasoning_effort: Some("low".to_string()),
        show_thoughts: Some(false),
        models_cache: vec!["cached-model".to_string()],
    };
    let request = ConnectionProfileUpsertRequest {
        name: "  New  ".to_string(),
        format: "openai_compat".to_string(),
        url: " https://new/v1 ".to_string(),
        model: " new-model ".to_string(),
        ..Default::default()
    };
    let built = build_profile("p1", &request, "openai_compat", None, Some(&existing));
    assert_eq!(built.name, "New");
    assert_eq!(built.url, "https://new/v1");
    assert_eq!(built.model, "new-model");
    assert_eq!(built.reverse_proxy.as_deref(), Some("http://proxy:8080"));
    assert_eq!(built.secret_id.as_deref(), Some("secret-old"));
    assert_eq!(built.reasoning_effort.as_deref(), Some("low"));
    assert_eq!(built.show_thoughts, Some(false));
    assert_eq!(built.models_cache, vec!["cached-model".to_string()]);

    let rotated = build_profile(
        "p1",
        &request,
        "openai_compat",
        Some("secret-new"),
        Some(&existing),
    );
    assert_eq!(rotated.secret_id.as_deref(), Some("secret-new"));
}

#[test]
fn validate_secret_probe_origins_allows_saved_origin_and_blocks_cross_origin_exfiltration() {
    let profile = ConnectionProfile {
        id: "p1".to_string(),
        name: "Primary".to_string(),
        format: "openai_compat".to_string(),
        url: "https://api.example.com/v1".to_string(),
        model: "gpt-4o".to_string(),
        reverse_proxy: Some("https://proxy.example.com/openai".to_string()),
        secret_id: Some("sec-1".to_string()),
        reasoning_effort: None,
        show_thoughts: None,
        models_cache: Vec::new(),
    };
    let active = ActiveConnectionSummary {
        source: "custom".to_string(),
        format: "openai_compat".to_string(),
        url: "https://active.example.com/v1".to_string(),
        model: "gpt-4o".to_string(),
        preset: None,
        reverse_proxy: String::new(),
        secret_id: Some("sec-2".to_string()),
        reasoning_effort: None,
        show_thoughts: None,
    };

    // Same origin (different path) is allowed for both url and reverse_proxy.
    assert!(validate_secret_probe_origins(
        "sec-1",
        "https://api.example.com/v1/models",
        Some("https://proxy.example.com/v2"),
        std::slice::from_ref(&profile),
        &active,
    )
    .is_ok());

    // Active connection origin is allowed for active's own secret_id.
    assert!(validate_secret_probe_origins(
        "sec-2",
        "https://active.example.com/v1",
        None,
        std::slice::from_ref(&profile),
        &active,
    )
    .is_ok());

    // Cross-origin URL override with a stored secret_id is rejected.
    let err = validate_secret_probe_origins(
        "sec-1",
        "https://attacker.example.net/collect",
        None,
        std::slice::from_ref(&profile),
        &active,
    )
    .expect_err("cross-origin url must be rejected");
    assert!(matches!(err, ApplicationError::ValidationError(_)));

    // Cross-origin reverse_proxy override with a stored secret_id is rejected.
    let err = validate_secret_probe_origins(
        "sec-1",
        "https://api.example.com/v1",
        Some("https://attacker.example.net/proxy"),
        std::slice::from_ref(&profile),
        &active,
    )
    .expect_err("cross-origin proxy must be rejected");
    assert!(matches!(err, ApplicationError::ValidationError(_)));

    // Different port or unbound secret_id is rejected.
    assert!(validate_secret_probe_origins(
        "sec-1",
        "https://api.example.com:8443/v1",
        None,
        std::slice::from_ref(&profile),
        &active,
    )
    .is_err());
    assert!(validate_secret_probe_origins(
        "sec-unbound",
        "https://api.example.com/v1",
        None,
        std::slice::from_ref(&profile),
        &active,
    )
    .is_err());
}
