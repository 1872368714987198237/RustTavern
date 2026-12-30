use super::*;
use crate::dto::settings_dto::{RequestProxySettingsDto, UserSettingsPatchOpDto};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::sync::Mutex as StdMutex;
use std::sync::atomic::AtomicUsize;
use tokio::sync::Mutex;
use tt_domain::errors::DomainError;
use tt_domain::models::settings::{SettingsSnapshot, RustTavernSettings, UserSettings};

#[test]
fn chat_backup_update_applies_partial_settings_and_validates_sentinels() {
    let mut settings = ChatBackupSettings::default();
    SettingsService::apply_chat_backup_settings_update(
        &mut settings,
        UpdateChatBackupSettingsDto {
            automatic_enabled: Some(false),
            zstd_compression_enabled: Some(true),
            max_files_per_prefix: Some(-1),
            max_total_files: Some(0),
            max_total_bytes: None,
        },
    )
    .expect("apply chat backup settings");

    assert!(!settings.automatic_enabled);
    assert!(settings.zstd_compression_enabled);
    assert_eq!(settings.max_files_per_prefix, -1);
    assert_eq!(settings.max_total_files, 0);

    let error = SettingsService::apply_chat_backup_settings_update(
        &mut settings,
        UpdateChatBackupSettingsDto {
            automatic_enabled: None,
            zstd_compression_enabled: None,
            max_files_per_prefix: None,
            max_total_files: None,
            max_total_bytes: Some(-2),
        },
    )
    .expect_err("reject invalid sentinel");
    assert!(matches!(error, ApplicationError::ValidationError(_)));
}

#[tokio::test]
async fn rusttavern_settings_update_applies_request_proxy_runtime() {
    let repository = Arc::new(TestSettingsRepository::default());
    let runtime = Arc::new(TestRequestProxyRuntime::default());
    let service = SettingsService::new(
        repository,
        runtime.clone(),
        Arc::new(TestChatBackupRuntime::default()),
    );

    let updated = service
        .update_rusttavern_settings(UpdateRustTavernSettingsDto {
            request_proxy: Some(RequestProxySettingsDto {
                enabled: true,
                url: "http://127.0.0.1:8080".to_string(),
                bypass: vec!["localhost".to_string()],
            }),
            updates: None,
            perf_profile: None,
            panel_runtime_profile: None,
            embedded_runtime_profile: None,
            chat_virtualization_enabled: None,
            chat_backups: None,
            close_to_tray_on_close: None,
            allow_keys_exposure: None,
            avatar_persona_original_images_enabled: None,
            native_regex_backend_enabled: None,
            dev: None,
            dynamic_theme: None,
            models: None,
        })
        .await
        .expect("update settings");

    assert!(updated.request_proxy.enabled);
    assert_eq!(
        runtime.applied.lock().unwrap().as_slice(),
        ["http://127.0.0.1:8080"]
    );
}

#[tokio::test]
async fn rusttavern_settings_update_persists_chat_virtualization_switch() {
    let service = SettingsService::new(
        Arc::new(TestSettingsRepository::default()),
        Arc::new(TestRequestProxyRuntime::default()),
        Arc::new(TestChatBackupRuntime::default()),
    );

    let updated = service
        .update_rusttavern_settings(UpdateRustTavernSettingsDto {
            updates: None,
            perf_profile: None,
            panel_runtime_profile: None,
            embedded_runtime_profile: None,
            chat_virtualization_enabled: Some(true),
            chat_backups: None,
            close_to_tray_on_close: None,
            request_proxy: None,
            allow_keys_exposure: None,
            avatar_persona_original_images_enabled: None,
            native_regex_backend_enabled: None,
            dev: None,
            dynamic_theme: None,
            models: None,
        })
        .await
        .expect("enable chat virtualization");

    assert!(updated.chat_virtualization_enabled);
}

#[tokio::test]
async fn unavailable_chat_backup_storage_stats_do_not_block_settings() {
    let backup_runtime = Arc::new(TestChatBackupRuntime::default());
    backup_runtime.fail_stats.store(true, Ordering::Release);
    let service = SettingsService::new(
        Arc::new(TestSettingsRepository::default()),
        Arc::new(TestRequestProxyRuntime::default()),
        backup_runtime,
    );

    assert_eq!(
        service
            .get_chat_backup_storage_stats()
            .await
            .expect("optional backup statistics should stay non-fatal"),
        None
    );
}

#[tokio::test]
async fn rusttavern_settings_update_persists_and_applies_chat_backup_policy() {
    let repository = Arc::new(TestSettingsRepository::default());
    let backup_runtime = Arc::new(TestChatBackupRuntime::default());
    let service = SettingsService::new(
        repository,
        Arc::new(TestRequestProxyRuntime::default()),
        backup_runtime.clone(),
    );

    let updated = service
        .update_rusttavern_settings(UpdateRustTavernSettingsDto {
            updates: None,
            perf_profile: None,
            panel_runtime_profile: None,
            embedded_runtime_profile: None,
            chat_virtualization_enabled: None,
            chat_backups: Some(UpdateChatBackupSettingsDto {
                automatic_enabled: Some(false),
                zstd_compression_enabled: Some(true),
                max_files_per_prefix: Some(7),
                max_total_files: Some(-1),
                max_total_bytes: Some(0),
            }),
            close_to_tray_on_close: None,
            request_proxy: None,
            allow_keys_exposure: None,
            avatar_persona_original_images_enabled: None,
            native_regex_backend_enabled: None,
            dev: None,
            dynamic_theme: None,
            models: None,
        })
        .await
        .expect("update chat backup policy");

    assert!(!updated.chat_backups.automatic_enabled);
    assert!(updated.chat_backups.zstd_compression_enabled);
    assert_eq!(updated.chat_backups.max_files_per_prefix, 7);
    assert_eq!(updated.chat_backups.max_total_files, -1);
    assert_eq!(updated.chat_backups.max_total_bytes, 0);
    assert_eq!(
        backup_runtime.applied.lock().unwrap().as_slice(),
        &[ChatBackupSettings {
            automatic_enabled: false,
            zstd_compression_enabled: true,
            max_files_per_prefix: 7,
            max_total_files: -1,
            max_total_bytes: 0,
        }]
    );
}

#[tokio::test]
async fn compression_only_update_applies_and_schedules_format_reconciliation() {
    let repository = Arc::new(TestSettingsRepository::default());
    let backup_runtime = Arc::new(TestChatBackupRuntime::default());
    let service = SettingsService::new(
        repository,
        Arc::new(TestRequestProxyRuntime::default()),
        backup_runtime.clone(),
    );

    let update = UpdateRustTavernSettingsDto {
        chat_backups: Some(UpdateChatBackupSettingsDto {
            automatic_enabled: None,
            zstd_compression_enabled: Some(true),
            max_files_per_prefix: None,
            max_total_files: None,
            max_total_bytes: None,
        }),
        updates: None,
        perf_profile: None,
        panel_runtime_profile: None,
        embedded_runtime_profile: None,
        chat_virtualization_enabled: None,
        close_to_tray_on_close: None,
        request_proxy: None,
        allow_keys_exposure: None,
        avatar_persona_original_images_enabled: None,
        native_regex_backend_enabled: None,
        dev: None,
        dynamic_theme: None,
        models: None,
    };
    service
        .update_rusttavern_settings(update.clone())
        .await
        .expect("enable backup compression");

    assert!(backup_runtime.applied.lock().unwrap()[0].zstd_compression_enabled);
    tokio::time::timeout(Duration::from_millis(100), async {
        while backup_runtime.reconciliation_calls.load(Ordering::Acquire) == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("background format reconciliation was scheduled");
    assert_eq!(
        backup_runtime.reconciliation_calls.load(Ordering::Acquire),
        1
    );

    service
        .update_rusttavern_settings(update)
        .await
        .expect("repeat unchanged backup compression setting");
    tokio::task::yield_now().await;
    assert_eq!(backup_runtime.applied.lock().unwrap().len(), 1);
    assert_eq!(
        backup_runtime.reconciliation_calls.load(Ordering::Acquire),
        1
    );
}

#[tokio::test]
async fn chat_backup_cleanup_failure_does_not_fail_settings_update() {
    let repository = Arc::new(TestSettingsRepository::default());
    let backup_runtime = Arc::new(TestChatBackupRuntime {
        fail_reconciliation: AtomicBool::new(true),
        ..Default::default()
    });
    let service = SettingsService::new(
        repository,
        Arc::new(TestRequestProxyRuntime::default()),
        backup_runtime.clone(),
    );

    service
        .update_rusttavern_settings(UpdateRustTavernSettingsDto {
            chat_backups: Some(UpdateChatBackupSettingsDto {
                automatic_enabled: Some(false),
                zstd_compression_enabled: None,
                max_files_per_prefix: Some(7),
                max_total_files: None,
                max_total_bytes: None,
            }),
            updates: None,
            perf_profile: None,
            panel_runtime_profile: None,
            embedded_runtime_profile: None,
            chat_virtualization_enabled: None,
            close_to_tray_on_close: None,
            request_proxy: None,
            allow_keys_exposure: None,
            avatar_persona_original_images_enabled: None,
            native_regex_backend_enabled: None,
            dev: None,
            dynamic_theme: None,
            models: None,
        })
        .await
        .expect("settings update must not await cleanup");

    tokio::time::timeout(Duration::from_millis(100), async {
        while backup_runtime.reconciliation_calls.load(Ordering::Acquire) == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("background cleanup was scheduled");
}

#[tokio::test]
async fn sillytavern_settings_aggregate_uses_cache_until_signature_changes() {
    let repository = Arc::new(TestSettingsRepository::default());
    repository
        .store_user_settings(json!({"username": "one"}))
        .await;
    repository.store_signature(test_signature("one")).await;
    let service = SettingsService::new(
        repository.clone(),
        Arc::new(TestRequestProxyRuntime::default()),
        Arc::new(TestChatBackupRuntime::default()),
    );

    let first = service
        .get_sillytavern_settings()
        .await
        .expect("load settings aggregate");
    let second = service
        .get_sillytavern_settings()
        .await
        .expect("load cached settings aggregate");

    assert_eq!(repository.load_user_settings_count().await, 1);
    assert_eq!(settings_value(&first), json!({"username": "one"}));
    assert_eq!(
        first.rusttavern_settings_revision.hash_algorithm,
        USER_SETTINGS_HASH_ALGORITHM
    );
    assert_eq!(
        first.rusttavern_settings_revision.settings_hash,
        SettingsService::stable_user_settings_hash(&json!({"username": "one"}))
            .expect("hash settings")
    );
    assert_eq!(settings_value(&second), json!({"username": "one"}));

    repository
        .store_user_settings(json!({"username": "two"}))
        .await;
    repository.store_signature(test_signature("two")).await;

    expire_settings_signature_window(&service).await;
    let third = service
        .get_sillytavern_settings()
        .await
        .expect("reload settings aggregate");

    assert_eq!(repository.load_user_settings_count().await, 2);
    assert_eq!(settings_value(&third), json!({"username": "two"}));
}

#[tokio::test]
async fn clear_cache_drops_settings_aggregate_cache_even_when_signature_is_stable() {
    let repository = Arc::new(TestSettingsRepository::default());
    repository
        .store_user_settings(json!({"username": "one"}))
        .await;
    repository.store_signature(test_signature("stable")).await;
    let service = SettingsService::new(
        repository.clone(),
        Arc::new(TestRequestProxyRuntime::default()),
        Arc::new(TestChatBackupRuntime::default()),
    );

    let first = service
        .get_sillytavern_settings()
        .await
        .expect("prime settings aggregate cache");
    assert_eq!(settings_value(&first), json!({"username": "one"}));

    repository
        .store_user_settings(json!({"username": "two"}))
        .await;

    service.clear_cache().await;

    let second = service
        .get_sillytavern_settings()
        .await
        .expect("reload settings aggregate after explicit clear");

    assert_eq!(repository.load_user_settings_count().await, 2);
    assert_eq!(settings_value(&second), json!({"username": "two"}));
}

#[tokio::test]
async fn save_user_settings_skips_unchanged_payload() {
    let repository = Arc::new(TestSettingsRepository::default());
    repository
        .store_user_settings(json!({"username": "same"}))
        .await;
    let service = SettingsService::new(
        repository.clone(),
        Arc::new(TestRequestProxyRuntime::default()),
        Arc::new(TestChatBackupRuntime::default()),
    );

    service
        .save_user_settings(UserSettingsDto {
            data: json!({"username": "same"}),
        })
        .await
        .expect("save unchanged settings");

    assert_eq!(repository.save_user_settings_count().await, 0);
    assert_eq!(repository.load_user_settings_count().await, 1);
}

#[test]
fn user_settings_hash_is_stable_for_object_key_order() {
    let left = json!({
        "b": 1,
        "a": {
            "y": 2,
            "x": [true, null]
        }
    });
    let right = json!({
        "a": {
            "x": [true, null],
            "y": 2
        },
        "b": 1
    });

    let left_hash =
        SettingsService::stable_user_settings_hash(&left).expect("hash left settings");
    let right_hash =
        SettingsService::stable_user_settings_hash(&right).expect("hash right settings");

    assert_eq!(left_hash, right_hash);

    let unicode_key_order = json!({
        "b": 1,
        "a": 2,
        "\u{10000}": 3,
        "\u{e000}": 4
    });
    let unicode_key_order_hash = SettingsService::stable_user_settings_hash(&unicode_key_order)
        .expect("hash unicode key settings");

    assert_eq!(
        unicode_key_order_hash,
        "b80f11d0d2b9f8a24fa66a8d485776a5def012c48b9d3da47d626f42c199569a"
    );
}

#[tokio::test]
async fn save_user_settings_skips_disk_read_when_revision_cache_matches() {
    let repository = Arc::new(TestSettingsRepository::default());
    let data = json!({"username": "same"});
    let settings_hash =
        SettingsService::stable_user_settings_hash(&data).expect("hash settings");
    repository.store_user_settings(data.clone()).await;
    repository.store_user_settings_revision(settings_hash).await;
    let service = SettingsService::new(
        repository.clone(),
        Arc::new(TestRequestProxyRuntime::default()),
        Arc::new(TestChatBackupRuntime::default()),
    );

    service
        .save_user_settings(UserSettingsDto { data })
        .await
        .expect("save unchanged settings");

    assert_eq!(repository.save_user_settings_count().await, 0);
    assert_eq!(repository.load_user_settings_count().await, 0);
}

#[tokio::test]
async fn save_user_settings_patch_applies_set_and_delete() {
    let repository = Arc::new(TestSettingsRepository::default());
    let current = json!({
        "profile": {
            "age": 1,
            "name": "old"
        },
        "obsolete": true
    });
    let next = json!({
        "profile": {
            "age": 1,
            "name": "new"
        }
    });
    let base_hash =
        SettingsService::stable_user_settings_hash(&current).expect("hash current settings");
    let next_hash =
        SettingsService::stable_user_settings_hash(&next).expect("hash next settings");
    repository.store_user_settings(current).await;
    let service = SettingsService::new(
        repository.clone(),
        Arc::new(TestRequestProxyRuntime::default()),
        Arc::new(TestChatBackupRuntime::default()),
    );

    let result = service
        .save_user_settings_patch(UserSettingsPatchDto {
            hash_algorithm: USER_SETTINGS_HASH_ALGORITHM.to_string(),
            base_hash,
            ops: vec![
                UserSettingsPatchOpDto::Set {
                    path: vec!["profile".to_string(), "name".to_string()],
                    value: json!("new"),
                },
                UserSettingsPatchOpDto::Delete {
                    path: vec!["obsolete".to_string()],
                },
            ],
        })
        .await
        .expect("save settings patch");

    assert_eq!(result.mode, "patch");
    assert_eq!(result.settings_hash, next_hash);
    assert_eq!(repository.save_user_settings_count().await, 1);
    assert_eq!(repository.user_settings_data().await, next);
    assert_eq!(repository.save_user_settings_revision_count().await, 1);
}

#[tokio::test]
async fn save_user_settings_patch_rejects_stale_base_hash() {
    let repository = Arc::new(TestSettingsRepository::default());
    let baseline = json!({"username": "old"});
    let current = json!({"username": "current"});
    let base_hash =
        SettingsService::stable_user_settings_hash(&baseline).expect("hash baseline");
    repository.store_user_settings(current).await;
    let service = SettingsService::new(
        repository.clone(),
        Arc::new(TestRequestProxyRuntime::default()),
        Arc::new(TestChatBackupRuntime::default()),
    );

    let error = service
        .save_user_settings_patch(UserSettingsPatchDto {
            hash_algorithm: USER_SETTINGS_HASH_ALGORITHM.to_string(),
            base_hash,
            ops: vec![UserSettingsPatchOpDto::Set {
                path: vec!["username".to_string()],
                value: json!("next"),
            }],
        })
        .await
        .expect_err("stale patch should conflict");

    assert!(matches!(error, ApplicationError::Conflict(_)));
    assert_eq!(repository.save_user_settings_count().await, 0);
}

#[tokio::test]
async fn save_user_settings_patch_persists_repaired_noop() {
    let repository = Arc::new(TestSettingsRepository::default());
    let current = json!({
        "oai_settings": {
            "prompts": [
                { "identifier": "main" },
                null
            ],
            "prompt_order": [
                {
                    "character_id": 100001,
                    "order": [
                        null,
                        { "identifier": "main", "enabled": true }
                    ]
                }
            ]
        }
    });
    let repaired = json!({
        "oai_settings": {
            "prompts": [
                { "identifier": "main" }
            ],
            "prompt_order": [
                {
                    "character_id": 100001,
                    "order": [
                        { "identifier": "main", "enabled": true }
                    ]
                }
            ]
        }
    });
    let base_hash =
        SettingsService::stable_user_settings_hash(&repaired).expect("hash repaired current");
    repository.store_user_settings(current).await;
    let service = SettingsService::new(
        repository.clone(),
        Arc::new(TestRequestProxyRuntime::default()),
        Arc::new(TestChatBackupRuntime::default()),
    );

    let result = service
        .save_user_settings_patch(UserSettingsPatchDto {
            hash_algorithm: USER_SETTINGS_HASH_ALGORITHM.to_string(),
            base_hash: base_hash.clone(),
            ops: Vec::new(),
        })
        .await
        .expect("save repaired noop patch");

    assert_eq!(result.mode, "patch-noop");
    assert_eq!(result.settings_hash, base_hash);
    assert_eq!(repository.save_user_settings_count().await, 1);
    assert_eq!(repository.user_settings_data().await, repaired);
    assert_eq!(repository.save_user_settings_revision_count().await, 1);
}

#[tokio::test]
async fn save_user_settings_clears_settings_aggregate_cache_when_payload_changes() {
    let repository = Arc::new(TestSettingsRepository::default());
    repository
        .store_user_settings(json!({"username": "old"}))
        .await;
    repository.store_signature(test_signature("stable")).await;
    let service = SettingsService::new(
        repository.clone(),
        Arc::new(TestRequestProxyRuntime::default()),
        Arc::new(TestChatBackupRuntime::default()),
    );

    let first = service
        .get_sillytavern_settings()
        .await
        .expect("prime settings aggregate cache");
    assert_eq!(settings_value(&first), json!({"username": "old"}));

    service
        .save_user_settings(UserSettingsDto {
            data: json!({"username": "new"}),
        })
        .await
        .expect("save changed settings");

    let second = service
        .get_sillytavern_settings()
        .await
        .expect("reload settings aggregate after save");

    assert_eq!(repository.save_user_settings_count().await, 1);
    assert_eq!(repository.load_user_settings_count().await, 3);
    assert_eq!(settings_value(&second), json!({"username": "new"}));
}

#[derive(Default)]
struct TestSettingsRepository {
    settings: Mutex<RustTavernSettings>,
    user_settings: Mutex<UserSettings>,
    user_settings_revision: Mutex<Option<UserSettingsRevision>>,
    settings_signature: Mutex<SettingsAggregateSignature>,
    save_user_settings_count: Mutex<u32>,
    load_user_settings_count: Mutex<u32>,
    save_user_settings_revision_count: Mutex<u32>,
}

impl TestSettingsRepository {
    async fn store_user_settings(&self, data: Value) {
        *self.user_settings.lock().await = UserSettings { data };
    }

    async fn store_signature(&self, signature: SettingsAggregateSignature) {
        *self.settings_signature.lock().await = signature;
    }

    async fn store_user_settings_revision(&self, settings_hash: String) {
        *self.user_settings_revision.lock().await = Some(UserSettingsRevision {
            hash_algorithm: USER_SETTINGS_HASH_ALGORITHM.to_string(),
            settings_hash,
        });
    }

    async fn user_settings_data(&self) -> Value {
        self.user_settings.lock().await.data.clone()
    }

    async fn save_user_settings_count(&self) -> u32 {
        *self.save_user_settings_count.lock().await
    }

    async fn load_user_settings_count(&self) -> u32 {
        *self.load_user_settings_count.lock().await
    }

    async fn save_user_settings_revision_count(&self) -> u32 {
        *self.save_user_settings_revision_count.lock().await
    }
}

#[async_trait]
impl SettingsRepository for TestSettingsRepository {
    async fn save_tauritavern_settings(
        &self,
        settings: &RustTavernSettings,
    ) -> Result<(), DomainError> {
        *self.settings.lock().await = settings.clone();
        Ok(())
    }

    async fn load_tauritavern_settings(&self) -> Result<RustTavernSettings, DomainError> {
        Ok(self.settings.lock().await.clone())
    }

    async fn save_user_settings(&self, settings: &UserSettings) -> Result<(), DomainError> {
        *self.user_settings.lock().await = settings.clone();
        *self.save_user_settings_count.lock().await += 1;
        Ok(())
    }

    async fn load_user_settings(&self) -> Result<UserSettings, DomainError> {
        *self.load_user_settings_count.lock().await += 1;
        Ok(self.user_settings.lock().await.clone())
    }

    async fn load_user_settings_revision(
        &self,
    ) -> Result<Option<UserSettingsRevision>, DomainError> {
        Ok(self.user_settings_revision.lock().await.clone())
    }

    async fn save_user_settings_revision(
        &self,
        revision: &UserSettingsRevision,
    ) -> Result<(), DomainError> {
        *self.user_settings_revision.lock().await = Some(revision.clone());
        *self.save_user_settings_revision_count.lock().await += 1;
        Ok(())
    }

    async fn create_snapshot(&self) -> Result<(), DomainError> {
        unimplemented!("not used by these tests")
    }

    async fn get_snapshots(&self) -> Result<Vec<SettingsSnapshot>, DomainError> {
        unimplemented!("not used by these tests")
    }

    async fn load_snapshot(&self, _name: &str) -> Result<UserSettings, DomainError> {
        unimplemented!("not used by these tests")
    }

    async fn restore_snapshot(&self, _name: &str) -> Result<(), DomainError> {
        unimplemented!("not used by these tests")
    }

    async fn get_sillytavern_settings_signature(
        &self,
    ) -> Result<SettingsAggregateSignature, DomainError> {
        Ok(self.settings_signature.lock().await.clone())
    }

    async fn get_themes(&self) -> Result<Vec<UserSettings>, DomainError> {
        Ok(Vec::new())
    }

    async fn get_moving_ui_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
        Ok(Vec::new())
    }

    async fn get_quick_reply_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
        Ok(Vec::new())
    }

    async fn get_instruct_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
        Ok(Vec::new())
    }

    async fn get_context_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
        Ok(Vec::new())
    }

    async fn get_sysprompt_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
        Ok(Vec::new())
    }

    async fn get_reasoning_presets(&self) -> Result<Vec<UserSettings>, DomainError> {
        Ok(Vec::new())
    }

    async fn get_koboldai_settings(&self) -> Result<(Vec<String>, Vec<String>), DomainError> {
        Ok((Vec::new(), Vec::new()))
    }

    async fn get_novelai_settings(&self) -> Result<(Vec<String>, Vec<String>), DomainError> {
        Ok((Vec::new(), Vec::new()))
    }

    async fn get_openai_settings(&self) -> Result<(Vec<String>, Vec<String>), DomainError> {
        Ok((Vec::new(), Vec::new()))
    }

    async fn get_textgen_settings(&self) -> Result<(Vec<String>, Vec<String>), DomainError> {
        Ok((Vec::new(), Vec::new()))
    }

    async fn get_world_names(&self) -> Result<Vec<String>, DomainError> {
        Ok(Vec::new())
    }
}

fn test_signature(label: &str) -> SettingsAggregateSignature {
    SettingsAggregateSignature::from_revision(label)
}

/// `current_sillytavern_settings_signature` reuses a signature read within
/// its reuse window, so a change made outside the service is only seen
/// afterwards. Backdate the read so the next aggregate consults the
/// repository again and compares signatures.
async fn expire_settings_signature_window(service: &SettingsService) {
    let mut cache = service.sillytavern_settings_cache.lock().await;
    let entry = cache
        .as_mut()
        .expect("settings aggregate should be cached before its window is expired");
    entry.signature_checked_at = Instant::now()
        .checked_sub(Duration::from_secs(10))
        .expect("old timestamp should be representable");
}

fn settings_value(response: &SillyTavernSettingsResponseDto) -> Value {
    serde_json::from_str(&response.settings).expect("settings should be JSON")
}

#[derive(Default)]
struct TestRequestProxyRuntime {
    applied: StdMutex<Vec<String>>,
}

impl RequestProxyRuntime for TestRequestProxyRuntime {
    fn validate_request_proxy_settings(
        &self,
        _settings: &RequestProxySettings,
    ) -> Result<(), DomainError> {
        Ok(())
    }

    fn apply_request_proxy_settings(
        &self,
        settings: &RequestProxySettings,
    ) -> Result<(), DomainError> {
        self.applied.lock().unwrap().push(settings.url.clone());
        Ok(())
    }
}

#[derive(Default)]
struct TestChatBackupRuntime {
    applied: StdMutex<Vec<ChatBackupSettings>>,
    reconciliation_calls: AtomicUsize,
    fail_reconciliation: AtomicBool,
    fail_stats: AtomicBool,
}

#[async_trait]
impl ChatBackupRuntime for TestChatBackupRuntime {
    async fn apply_chat_backup_settings(
        &self,
        settings: ChatBackupSettings,
    ) -> Result<(), DomainError> {
        self.applied.lock().unwrap().push(settings);
        Ok(())
    }

    async fn reconcile_chat_backups(&self) -> Result<(), DomainError> {
        self.reconciliation_calls.fetch_add(1, Ordering::AcqRel);
        if self.fail_reconciliation.load(Ordering::Acquire) {
            Err(DomainError::InternalError(
                "simulated cleanup failure".into(),
            ))
        } else {
            Ok(())
        }
    }

    async fn get_chat_backup_storage_stats(
        &self,
    ) -> Result<Option<ChatBackupStorageStats>, DomainError> {
        if self.fail_stats.load(Ordering::Acquire) {
            Err(DomainError::InvalidData(
                "simulated backup stats failure".into(),
            ))
        } else {
            Ok(None)
        }
    }
}
