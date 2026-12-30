use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use tt_adapter_http::HttpClientPool;
use tt_application::dto::settings_dto::{UserSettingsPatchDto, UserSettingsPatchOpDto};
use tt_application::errors::ApplicationError;

use crate::app::AppState;
use crate::app::StartupProfile;
use crate::app::context::AppContext;
use crate::app::host_handles::HostHandles;
use crate::infrastructure::assets::ResourceRoots;
use crate::infrastructure::logging::llm_api_logs::LlmApiLogStore;
use crate::infrastructure::paths::RuntimePaths;

use super::*;

async fn test_state(label: &str) -> (Arc<AppState>, PathBuf) {
    let root = std::env::temp_dir().join(format!(
        "rusttavern-connections-api-test-{label}-{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&root).expect("create test root");
    let runtime_paths = RuntimePaths {
        data_root: root.join("data"),
        log_root: root.join("logs"),
    };
    let startup_profile =
        StartupProfile::load(&runtime_paths.data_root).expect("startup profile");
    let llm_api_log_store = Arc::new(LlmApiLogStore::new(runtime_paths.log_root.clone()));
    let resources = Arc::new(ResourceRoots::new(root.clone()));
    let app_context = Arc::new(AppContext {
        http_client_pool: Arc::new(HttpClientPool::new("rusttavern-test")),
        llm_api_log_store: Arc::clone(&llm_api_log_store),
        resources: Arc::clone(&resources),
    });
    let host_handles = HostHandles {
        data_root: runtime_paths.data_root.clone(),
    };
    let state = Arc::new(
        AppState::new(app_context, runtime_paths, startup_profile, host_handles)
            .await
            .expect("app state"),
    );
    (state, root)
}

fn profile_request(
    name: &str,
    format: &str,
    url: &str,
    model: &str,
) -> ConnectionProfileUpsertRequest {
    ConnectionProfileUpsertRequest {
        name: name.to_string(),
        format: format.to_string(),
        url: url.to_string(),
        model: model.to_string(),
        ..Default::default()
    }
}

async fn settings_value(state: &AppState) -> Value {
    let response = state
        .services
        .settings_service
        .get_sillytavern_settings()
        .await
        .expect("settings");
    serde_json::from_str(&response.settings).expect("settings json")
}

async fn seed_preset(state: &AppState, preset: &str) {
    let legacy = state
        .services
        .settings_service
        .get_sillytavern_settings()
        .await
        .expect("settings");
    state
        .services
        .settings_service
        .save_user_settings_patch(UserSettingsPatchDto {
            hash_algorithm: legacy.rusttavern_settings_revision.hash_algorithm,
            base_hash: legacy.rusttavern_settings_revision.settings_hash,
            ops: vec![
                UserSettingsPatchOpDto::Set {
                    path: vec!["preset_settings_openai".to_string()],
                    value: Value::String(preset.to_string()),
                },
                UserSettingsPatchOpDto::Set {
                    path: vec!["oai_settings".to_string()],
                    value: json!({ "custom_model": "old", "keep": true }),
                },
            ],
        })
        .await
        .expect("seed preset");
}

#[tokio::test]
async fn creating_profile_with_api_key_stores_only_the_secret_id() {
    let (state, _root) = test_state("create").await;
    let raw_key = "sk-test-secret-1234567890";
    let request = ConnectionProfileUpsertRequest {
        name: "Primary".to_string(),
        format: "openai_compat".to_string(),
        url: "https://api.example.com/v1".to_string(),
        model: "gpt-4o".to_string(),
        api_key: Some(raw_key.to_string()),
        activate: Some(true),
        ..Default::default()
    };
    let response = state
        .services
        .connection_profile_service
        .upsert_profile(None, request, false)
        .await
        .expect("create profile");

    assert_eq!(response.profile.name, "Primary");
    assert_eq!(response.profile.format, "openai_compat");
    let secret_id = response.profile.secret_id.clone().expect("secret id");
    assert_eq!(
        response.overview.active_profile_id.as_deref(),
        Some(response.profile.id.as_str())
    );
    assert_eq!(response.overview.secrets.len(), 1);
    let secret = &response.overview.secrets[0];
    assert_eq!(secret.id, secret_id);
    assert_eq!(secret.label, "Primary");
    assert_eq!(
        secret.masked_value,
        tt_application::services::connection_profile_service::mask_secret_value(raw_key)
    );
    assert_ne!(secret.masked_value, raw_key);
    assert!(secret.active);

    let settings = settings_value(&state).await;
    assert!(!settings.to_string().contains(raw_key));
    assert_eq!(
        settings["rusttavern_connection_profiles"][0]["secret_id"],
        Value::String(secret_id)
    );
    assert_eq!(settings["chat_completion_source"], "custom");
    assert_eq!(settings["oai_settings"]["custom_model"], "gpt-4o");
    assert_eq!(
        settings["oai_settings"]["custom_url"],
        "https://api.example.com/v1"
    );
}

#[tokio::test]
async fn updating_profile_replaces_fields_and_secret() {
    let (state, _root) = test_state("update").await;
    let created = state
        .services
        .connection_profile_service
        .upsert_profile(
            None,
            profile_request("Primary", "openai_compat", "https://a/v1", "m1"),
            false,
        )
        .await
        .expect("create profile");
    let id = created.profile.id.clone();

    let updated = state
        .services
        .connection_profile_service
        .upsert_profile(
            Some(&id),
            ConnectionProfileUpsertRequest {
                name: "Updated".to_string(),
                format: "claude_messages".to_string(),
                url: "https://b/v1".to_string(),
                model: "m2".to_string(),
                api_key: Some("sk-updated-secret-abcdef".to_string()),
                reasoning_effort: Some("high".to_string()),
                show_thoughts: Some(true),
                ..Default::default()
            },
            true,
        )
        .await
        .expect("update profile");

    assert_eq!(updated.profile.id, id);
    assert_eq!(updated.profile.name, "Updated");
    assert_eq!(updated.profile.format, "claude_messages");
    assert_eq!(updated.profile.url, "https://b/v1");
    assert_eq!(updated.profile.model, "m2");
    assert_eq!(updated.profile.reasoning_effort.as_deref(), Some("high"));
    assert_eq!(updated.profile.show_thoughts, Some(true));
    let secret_id = updated.profile.secret_id.clone().expect("new secret id");
    let secret = updated
        .overview
        .secrets
        .iter()
        .find(|item| item.id == secret_id)
        .expect("updated secret");
    assert!(secret.active);

    let error = state
        .services
        .connection_profile_service
        .upsert_profile(
            Some("missing-profile"),
            profile_request("Missing", "openai_compat", "https://c/v1", "m3"),
            true,
        )
        .await
        .expect_err("missing profile");
    assert!(matches!(error, ApplicationError::NotFound(_)));
}

#[tokio::test]
async fn activating_profile_syncs_settings_and_rotates_secret() {
    let (state, _root) = test_state("activate").await;
    let first = state
        .services
        .connection_profile_service
        .upsert_profile(
            None,
            ConnectionProfileUpsertRequest {
                name: "Claude".to_string(),
                format: "claude_messages".to_string(),
                url: "https://claude.example/v1".to_string(),
                model: "claude-sonnet".to_string(),
                reverse_proxy: Some("http://proxy:8080".to_string()),
                api_key: Some("sk-claude-secret-123456".to_string()),
                reasoning_effort: Some("high".to_string()),
                show_thoughts: Some(true),
                activate: Some(false),
                ..Default::default()
            },
            false,
        )
        .await
        .expect("create first profile");
    let second = state
        .services
        .connection_profile_service
        .upsert_profile(
            None,
            profile_request("Second", "openai_compat", "https://second/v1", "m2"),
            false,
        )
        .await
        .expect("create second profile");
    assert!(first.overview.active_profile_id.is_none());
    assert!(second.overview.active_profile_id.is_none());
    let first_secret_id = first.profile.secret_id.clone().expect("first secret id");
    let active_before = state
        .services
        .connection_profile_service
        .activate_profile(&second.profile.id)
        .await
        .expect("activate second");
    assert_eq!(
        active_before.active_profile_id.as_deref(),
        Some(second.profile.id.as_str())
    );

    seed_preset(&state, "MyPreset").await;
    let active = state
        .services
        .connection_profile_service
        .activate_profile(&first.profile.id)
        .await
        .expect("activate first");

    assert_eq!(
        active.active_profile_id.as_deref(),
        Some(first.profile.id.as_str())
    );
    assert_eq!(active.active.source, "custom");
    assert_eq!(active.active.format, "claude_messages");
    assert_eq!(active.active.url, "https://claude.example/v1");
    assert_eq!(active.active.model, "claude-sonnet");
    assert_eq!(active.active.reverse_proxy, "http://proxy:8080");
    assert_eq!(
        active.active.secret_id.as_deref(),
        Some(first_secret_id.as_str())
    );
    assert_eq!(active.active.reasoning_effort.as_deref(), Some("high"));
    assert_eq!(active.active.show_thoughts, Some(true));
    assert_eq!(active.active.preset.as_deref(), Some("MyPreset"));
    let active_secret = active
        .secrets
        .iter()
        .find(|secret| secret.id == first_secret_id)
        .expect("active secret");
    assert!(active_secret.active);

    let settings = settings_value(&state).await;
    for (key, expected) in [
        ("chat_completion_source", json!("custom")),
        ("custom_api_format", json!("claude_messages")),
        ("custom_url", json!("https://claude.example/v1")),
        ("custom_model", json!("claude-sonnet")),
        ("reverse_proxy", json!("http://proxy:8080")),
        ("secret_id", json!(first_secret_id)),
        ("reasoning_effort", json!("high")),
        ("show_thoughts", json!(true)),
    ] {
        assert_eq!(settings[key], expected, "top-level {key}");
        assert_eq!(settings["oai_settings"][key], expected, "oai_settings.{key}");
    }
    assert_eq!(settings["preset_settings_openai"], "MyPreset");
    assert_eq!(settings["oai_settings"]["keep"], true);
}

#[tokio::test]
async fn quick_switch_updates_model_preset_reasoning_and_persists_to_profile() {
    let (state, _root) = test_state("quick-switch").await;
    let created = state
        .services
        .connection_profile_service
        .upsert_profile(
            None,
            ConnectionProfileUpsertRequest {
                activate: Some(true),
                ..profile_request("Primary", "openai_compat", "https://a/v1", "old-model")
            },
            false,
        )
        .await
        .expect("create profile");
    let id = created.profile.id.clone();

    let switched = state
        .services
        .connection_profile_service
        .quick_switch(QuickSwitchRequest {
            model: Some("gpt-5-mini".to_string()),
            preset: Some("MyPreset".to_string()),
            reasoning_effort: Some("medium".to_string()),
            show_thoughts: Some(true),
            ..Default::default()
        })
        .await
        .expect("quick switch");

    assert_eq!(switched.active_profile_id.as_deref(), Some(id.as_str()));
    assert_eq!(switched.active.model, "gpt-5-mini");
    assert_eq!(switched.active.preset.as_deref(), Some("MyPreset"));
    assert_eq!(switched.active.reasoning_effort.as_deref(), Some("medium"));
    assert_eq!(switched.active.show_thoughts, Some(true));
    let profile = switched
        .profiles
        .iter()
        .find(|profile| profile.id == id)
        .expect("profile");
    assert_eq!(profile.model, "gpt-5-mini");
    assert_eq!(profile.reasoning_effort.as_deref(), Some("medium"));
    assert_eq!(profile.show_thoughts, Some(true));

    let settings = settings_value(&state).await;
    assert_eq!(settings["custom_model"], "gpt-5-mini");
    assert_eq!(settings["oai_settings"]["custom_model"], "gpt-5-mini");
    assert_eq!(settings["preset_settings_openai"], "MyPreset");
    assert_eq!(
        settings["oai_settings"]["preset_settings_openai"],
        "MyPreset"
    );
    assert_eq!(settings["reasoning_effort"], "medium");
    assert_eq!(settings["oai_settings"]["reasoning_effort"], "medium");
    assert_eq!(settings["show_thoughts"], true);
    assert_eq!(settings["oai_settings"]["show_thoughts"], true);

    let second = state
        .services
        .connection_profile_service
        .upsert_profile(
            None,
            profile_request(
                "Second",
                "gemini_interactions",
                "https://gemini/v1beta",
                "gemini-2.5-pro",
            ),
            false,
        )
        .await
        .expect("create second profile");
    let switched_second = state
        .services
        .connection_profile_service
        .quick_switch(QuickSwitchRequest {
            profile_id: Some(second.profile.id.clone()),
            model: Some("gemini-2.5-flash".to_string()),
            ..Default::default()
        })
        .await
        .expect("switch to second");
    assert_eq!(
        switched_second.active_profile_id.as_deref(),
        Some(second.profile.id.as_str())
    );
    assert_eq!(switched_second.active.format, "gemini_interactions");
    assert_eq!(switched_second.active.model, "gemini-2.5-flash");
    let second_after = switched_second
        .profiles
        .iter()
        .find(|profile| profile.id == second.profile.id)
        .expect("second profile");
    assert_eq!(second_after.model, "gemini-2.5-flash");
}

#[tokio::test]
async fn deleting_profile_clears_the_active_profile() {
    let (state, _root) = test_state("delete").await;
    let created = state
        .services
        .connection_profile_service
        .upsert_profile(
            None,
            ConnectionProfileUpsertRequest {
                activate: Some(true),
                ..profile_request("Primary", "openai_compat", "https://a/v1", "m1")
            },
            false,
        )
        .await
        .expect("create profile");
    let id = created.profile.id.clone();

    let overview = state
        .services
        .connection_profile_service
        .remove_profile(&id)
        .await
        .expect("delete profile");
    assert!(overview.active_profile_id.is_none());
    assert!(overview.profiles.is_empty());

    let error = state
        .services
        .connection_profile_service
        .remove_profile(&id)
        .await
        .expect_err("missing profile");
    assert!(matches!(error, ApplicationError::NotFound(_)));
}

#[tokio::test]
async fn secrets_crud_only_exposes_masked_values() {
    let (state, _root) = test_state("secrets").await;
    let raw = "sk-secret-abcdefghij";
    let created = state
        .services
        .connection_profile_service
        .create_secret(SecretCreateRequest {
            value: raw.to_string(),
            label: Some("Primary".to_string()),
            ..Default::default()
        })
        .await
        .expect("create secret");
    assert_eq!(created.key, "api_key_custom");
    assert_eq!(created.label, "Primary");
    assert_eq!(
        created.masked_value,
        tt_application::services::connection_profile_service::mask_secret_value(raw)
    );
    assert_ne!(created.masked_value, raw);
    assert!(!created.masked_value.contains("abcdefghij"));

    let listed = state
        .services
        .connection_profile_service
        .list_secrets(None)
        .await
        .expect("list secrets");
    assert_eq!(listed.key, "api_key_custom");
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].id, created.id);
    assert_eq!(listed.items[0].masked_value, created.masked_value);
    assert!(listed.items[0].active);

    let other = state
        .services
        .connection_profile_service
        .list_secrets(Some("api_key_openai".to_string()))
        .await
        .expect("list other key");
    assert_eq!(other.key, "api_key_openai");
    assert!(other.items.is_empty());

    let second = state
        .services
        .connection_profile_service
        .create_secret(SecretCreateRequest {
            value: "sk-second-secret-xyz".to_string(),
            ..Default::default()
        })
        .await
        .expect("create second secret");
    assert_eq!(second.label, "Unlabeled");
    let listed = state
        .services
        .connection_profile_service
        .list_secrets(None)
        .await
        .expect("list secrets");
    assert_eq!(listed.items.len(), 2);
    assert!(
        listed
            .items
            .iter()
            .find(|item| item.id == second.id)
            .expect("second")
            .active
    );
    assert!(
        !listed
            .items
            .iter()
            .find(|item| item.id == created.id)
            .expect("first")
            .active
    );

    let deleted = state
        .services
        .connection_profile_service
        .delete_secret("api_key_custom", &created.id)
        .await
        .expect("delete secret");
    assert!(deleted.deleted);
    let deleted_again = state
        .services
        .connection_profile_service
        .delete_secret("api_key_custom", &created.id)
        .await
        .expect("delete secret again");
    assert!(!deleted_again.deleted);
    let listed = state
        .services
        .connection_profile_service
        .list_secrets(None)
        .await
        .expect("list secrets");
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0].id, second.id);
    assert!(listed.items[0].active);
}

#[tokio::test]
async fn invalid_format_is_rejected_with_bad_request() {
    let (state, _root) = test_state("invalid-format").await;
    let error = state
        .services
        .connection_profile_service
        .upsert_profile(
            None,
            profile_request("Bad", "not_a_format", "https://x/v1", "m"),
            false,
        )
        .await
        .expect_err("invalid format");
    assert!(matches!(error, ApplicationError::ValidationError(_)));

    let error = state
        .services
        .connection_profile_service
        .fetch_models(ConnectionModelsRequest {
            format: Some("not_a_format".to_string()),
            url: Some("https://x/v1".to_string()),
            ..Default::default()
        })
        .await
        .expect_err("invalid format for models");
    assert!(matches!(error, ApplicationError::ValidationError(_)));
}

#[tokio::test]
async fn models_request_without_endpoint_reports_diagnostic_at_http_200() {
    let (state, _root) = test_state("models-diagnostic").await;
    let response = state
        .services
        .connection_profile_service
        .fetch_models(ConnectionModelsRequest::default())
        .await
        .expect("diagnostic response");
    assert!(!response.ok);
    assert!(response.models.is_empty());
    assert!(
        response
            .error
            .as_deref()
            .expect("error message")
            .contains("Custom endpoint is missing")
    );
}

#[tokio::test]
async fn caching_models_updates_the_profile_cache() {
    let (state, _root) = test_state("models-cache").await;
    let created = state
        .services
        .connection_profile_service
        .upsert_profile(
            None,
            profile_request("Primary", "openai_compat", "https://a/v1", "m1"),
            false,
        )
        .await
        .expect("create profile");
    let models = vec!["a-model".to_string(), "b-model".to_string()];
    state
        .services
        .connection_profile_service
        .cache_models(&created.profile.id, &models)
        .await
        .expect("cache models");
    let overview = state
        .services
        .connection_profile_service
        .read_overview()
        .await
        .expect("overview");
    let profile = overview
        .profiles
        .iter()
        .find(|profile| profile.id == created.profile.id)
        .expect("profile");
    assert_eq!(profile.models_cache, models);
}
