use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use tt_domain::errors::DomainError;
use tt_ports::pi_extension_store::{PiExtensionRecord, PiExtensionStore};

use super::starters::{BUILTIN_BLACKJACK_ID, BUILTIN_DND_ID};
use super::*;

#[derive(Default)]
struct MemoryState {
    registry: Option<Vec<PiExtensionRecord>>,
    code: HashMap<String, String>,
}

#[derive(Default)]
struct MemoryStore {
    inner: Mutex<MemoryState>,
}

impl MemoryStore {
    fn registry(&self) -> Vec<PiExtensionRecord> {
        self.inner
            .lock()
            .expect("memory store lock")
            .registry
            .clone()
            .expect("registry seeded")
    }

    fn code(&self, id: &str) -> Option<String> {
        self.inner
            .lock()
            .expect("memory store lock")
            .code
            .get(id)
            .cloned()
    }
}

#[async_trait]
impl PiExtensionStore for MemoryStore {
    async fn read_registry(&self) -> Result<Option<Vec<PiExtensionRecord>>, DomainError> {
        Ok(self.inner.lock().expect("memory store lock").registry.clone())
    }

    async fn write_registry(&self, records: &[PiExtensionRecord]) -> Result<(), DomainError> {
        self.inner.lock().expect("memory store lock").registry = Some(records.to_vec());
        Ok(())
    }

    async fn read_code(&self, id: &str) -> Result<Option<String>, DomainError> {
        Ok(self
            .inner
            .lock()
            .expect("memory store lock")
            .code
            .get(id)
            .cloned())
    }

    async fn write_code(&self, id: &str, code: &str) -> Result<(), DomainError> {
        self.inner
            .lock()
            .expect("memory store lock")
            .code
            .insert(id.to_string(), code.to_string());
        Ok(())
    }

    async fn delete_code(&self, id: &str) -> Result<(), DomainError> {
        self.inner.lock().expect("memory store lock").code.remove(id);
        Ok(())
    }
}

fn test_service() -> (PiExtensionService, Arc<MemoryStore>) {
    let store = Arc::new(MemoryStore::default());
    (PiExtensionService::new(store.clone()), store)
}

fn upsert_request(id: Option<&str>, name: &str, code: &str) -> PiExtensionUpsertRequest {
    PiExtensionUpsertRequest {
        id: id.map(str::to_string),
        name: name.to_string(),
        description: None,
        version: None,
        enabled: None,
        scope: None,
        code: code.to_string(),
    }
}

fn assert_validation_error<T: std::fmt::Debug>(
    result: Result<T, ApplicationError>,
    label: &str,
) {
    match result.expect_err(label) {
        ApplicationError::ValidationError(_) => {}
        other => panic!("{label}: expected validation error, got {other:?}"),
    }
}

fn assert_not_found<T: std::fmt::Debug>(result: Result<T, ApplicationError>, label: &str) {
    match result.expect_err(label) {
        ApplicationError::NotFound(message) => {
            assert!(message.starts_with("Extension "), "{label}: {message}");
        }
        other => panic!("{label}: expected not found, got {other:?}"),
    }
}

#[tokio::test]
async fn first_read_seeds_two_builtin_starter_extensions() {
    let (service, store) = test_service();

    let extensions = service.list().await.expect("seed list").extensions;
    assert_eq!(extensions.len(), 2, "{extensions:?}");
    assert_eq!(extensions[0].id, BUILTIN_BLACKJACK_ID);
    assert_eq!(extensions[0].name, "21点荷官联动");
    assert_eq!(
        extensions[0].description,
        "监听 21 点牌桌事件，维护连胜/连败与筹码状态，支持一键切换自动接话"
    );
    assert!(extensions[0].enabled);
    assert!(extensions[0].builtin);
    assert_eq!(extensions[0].scope, "global");
    assert_eq!(extensions[0].version, "1.0.0");
    assert!(!extensions[0].updated_at.is_empty());

    assert_eq!(extensions[1].id, BUILTIN_DND_ID);
    assert_eq!(extensions[1].name, "D&D 跑团快检");
    assert_eq!(
        extensions[1].description,
        "提供常用 D&D 属性检定与先攻工具，演示单文件 JS 扩展注册自定义工具与斜杠命令"
    );
    assert!(extensions[1].enabled);
    assert!(extensions[1].builtin);

    let registry = store.registry();
    assert_eq!(registry.len(), 2);
    assert!(store.code(BUILTIN_BLACKJACK_ID).is_some());
    assert!(store.code(BUILTIN_DND_ID).is_some());

    // A second read does not reseed or duplicate entries.
    let again = service.list().await.expect("second list").extensions;
    assert_eq!(again.len(), 2);
    assert_eq!(again, extensions);

    let blackjack = service
        .get(BUILTIN_BLACKJACK_ID)
        .await
        .expect("blackjack detail");
    assert!(blackjack.summary.builtin);
    assert!(blackjack.code.contains("export default function"));
    assert!(blackjack.code.contains("pi.on('widget_event'"));
    assert!(blackjack.code.contains("net_chips"));
    assert!(blackjack.code.contains("streak"));
    assert!(blackjack.code.contains("name: 'bjmode'"));
    assert!(blackjack.code.contains("pi.registerCommand"));

    let dnd = service.get(BUILTIN_DND_ID).await.expect("dnd detail");
    assert!(dnd.summary.builtin);
    assert!(dnd.code.contains("export default function"));
    assert!(dnd.code.contains("pi.registerTool"));
    assert!(dnd.code.contains("name: 'dnd_initiative'"));
    assert!(dnd.code.contains("name: 'init'"));
    assert!(dnd.code.len() < MAX_EXTENSION_CODE_BYTES);
}

#[tokio::test]
async fn get_missing_or_invalid_id_reports_not_found_or_bad_request() {
    let (service, _store) = test_service();

    let missing = service.get("does-not-exist").await;
    assert_not_found(missing, "missing extension");

    // Reading a missing id still seeds the built-ins.
    let extensions = service.list().await.expect("seeded list").extensions;
    assert_eq!(extensions.len(), 2);
}

#[tokio::test]
async fn create_get_and_update_custom_extension() {
    let (service, store) = test_service();
    let initial_code = "export default function (pi) { pi.log('v1'); }";

    let (detail, created) = service
        .upsert(
            upsert_request(Some("my-extension"), "My Extension", initial_code),
            None,
        )
        .await
        .expect("create");
    assert!(created);
    assert_eq!(detail.summary.id, "my-extension");
    assert_eq!(detail.summary.name, "My Extension");
    assert_eq!(detail.summary.description, "");
    assert_eq!(detail.summary.version, "1.0.0");
    assert!(detail.summary.enabled);
    assert!(!detail.summary.builtin);
    assert_eq!(detail.summary.scope, "global");
    assert_eq!(detail.code, initial_code);
    assert_eq!(store.code("my-extension").as_deref(), Some(initial_code));

    let list = service.list().await.expect("list").extensions;
    assert_eq!(list.len(), 3);
    assert!(list.iter().any(|item| item.id == "my-extension"));

    let fetched = service.get("my-extension").await.expect("get");
    assert_eq!(fetched, detail);

    let updated_code = "export default function (pi) { pi.log('v2'); }";
    let update = PiExtensionUpsertRequest {
        id: Some("my-extension".to_string()),
        name: "My Extension v2".to_string(),
        description: Some("updated description".to_string()),
        version: Some("2.0.0".to_string()),
        enabled: Some(false),
        scope: Some("character".to_string()),
        code: updated_code.to_string(),
    };
    let (updated, created) = service
        .upsert(update.clone(), Some("my-extension"))
        .await
        .expect("update");
    assert!(!created);
    assert_eq!(updated.summary.name, "My Extension v2");
    assert_eq!(updated.summary.description, "updated description");
    assert_eq!(updated.summary.version, "2.0.0");
    assert!(!updated.summary.enabled);
    assert_eq!(updated.summary.scope, "character");
    assert!(!updated.summary.builtin);
    assert_eq!(updated.code, updated_code);

    let fetched = service.get("my-extension").await.expect("get updated");
    assert_eq!(fetched, updated);

    // PUT semantics: updating a missing id is a 404.
    let missing = service
        .upsert(
            upsert_request(Some("missing-ext"), "Missing", "export default function (pi) {}"),
            Some("missing-ext"),
        )
        .await;
    assert_not_found(missing, "update missing");

    // Body id must match the path id.
    let mismatch = service
        .upsert(
            upsert_request(Some("other-id"), "Mismatch", "export default function (pi) {}"),
            Some("my-extension"),
        )
        .await;
    assert_validation_error(mismatch, "mismatched id");

    // POST with an existing id is an upsert (created=false, 200 in HTTP).
    let (upserted, created) = service
        .upsert(
            upsert_request(Some("my-extension"), "My Extension", updated_code),
            None,
        )
        .await
        .expect("upsert existing");
    assert!(!created);
    assert_eq!(upserted.summary.id, "my-extension");
    assert_eq!(upserted.summary.name, "My Extension");
    // Omitted optional fields keep the stored values.
    assert_eq!(upserted.summary.description, "updated description");
    assert_eq!(upserted.summary.version, "2.0.0");
    assert!(!upserted.summary.enabled);
    assert_eq!(upserted.summary.scope, "character");
}

#[tokio::test]
async fn create_without_id_generates_a_valid_id() {
    let (service, store) = test_service();

    let (first, created) = service
        .upsert(
            upsert_request(None, "Auto Id", "export default function (pi) {}"),
            None,
        )
        .await
        .expect("create without id");
    assert!(created);
    validate_extension_id(&first.summary.id).expect("generated id is valid");
    assert!(first.summary.id.starts_with("ext-"));
    assert!(store.code(&first.summary.id).is_some());

    let (second, created) = service
        .upsert(
            upsert_request(None, "Auto Id 2", "export default function (pi) {}"),
            None,
        )
        .await
        .expect("second create without id");
    assert!(created);
    assert_ne!(first.summary.id, second.summary.id);
}

#[tokio::test]
async fn update_can_edit_builtin_but_keeps_builtin_flag() {
    let (service, _store) = test_service();
    let code = "export default function (pi) { pi.log('customized'); }";

    let (updated, created) = service
        .upsert(
            PiExtensionUpsertRequest {
                id: None,
                name: "21点荷官联动（自定义）".to_string(),
                description: Some("edited".to_string()),
                version: Some("1.2.0".to_string()),
                enabled: Some(false),
                scope: Some("chat".to_string()),
                code: code.to_string(),
            },
            Some(BUILTIN_BLACKJACK_ID),
        )
        .await
        .expect("update builtin");
    assert!(!created);
    assert!(updated.summary.builtin);
    assert_eq!(updated.summary.name, "21点荷官联动（自定义）");
    assert_eq!(updated.summary.description, "edited");
    assert_eq!(updated.summary.version, "1.2.0");
    assert!(!updated.summary.enabled);
    assert_eq!(updated.summary.scope, "chat");
    assert_eq!(updated.code, code);

    let fetched = service
        .get(BUILTIN_BLACKJACK_ID)
        .await
        .expect("get builtin");
    assert!(fetched.summary.builtin);
    assert_eq!(fetched.code, code);
}

#[tokio::test]
async fn toggle_extension_updates_enabled_and_timestamp() {
    let (service, _store) = test_service();

    let initial = service.list().await.expect("seeded").extensions;
    assert_eq!(initial.len(), 2);

    let disabled = service
        .toggle(BUILTIN_DND_ID, false)
        .await
        .expect("disable builtin");
    assert_eq!(disabled.id, BUILTIN_DND_ID);
    assert!(!disabled.enabled);
    assert!(disabled.builtin);

    let detail = service.get(BUILTIN_DND_ID).await.expect("get disabled");
    assert!(!detail.summary.enabled);

    let enabled = service
        .toggle(BUILTIN_DND_ID, true)
        .await
        .expect("enable builtin");
    assert!(enabled.enabled);

    // Toggle state persists for custom extensions too.
    let _ = service
        .upsert(
            upsert_request(Some("toggle-me"), "Toggle Me", "export default function (pi) {}"),
            None,
        )
        .await
        .expect("create");
    let summary = service
        .toggle("toggle-me", false)
        .await
        .expect("toggle custom");
    assert!(!summary.enabled);
    assert!(!summary.builtin);

    let missing = service.toggle("no-such-ext", false).await;
    assert_not_found(missing, "toggle missing");
}

#[tokio::test]
async fn delete_removes_custom_extension_and_rejects_builtin() {
    let (service, store) = test_service();

    let _ = service
        .upsert(
            upsert_request(Some("temp-ext"), "Temp", "export default function (pi) {}"),
            None,
        )
        .await
        .expect("create");
    assert!(store.code("temp-ext").is_some());

    service.delete("temp-ext").await.expect("delete custom");
    assert!(store.code("temp-ext").is_none());
    assert_not_found(
        service.get("temp-ext").await,
        "get deleted custom",
    );
    assert_not_found(
        service.delete("temp-ext").await,
        "delete missing custom",
    );

    let list = service.list().await.expect("list").extensions;
    assert_eq!(list.len(), 2);
    assert!(list.iter().all(|item| item.builtin));

    let error = service
        .delete(BUILTIN_BLACKJACK_ID)
        .await
        .expect_err("builtin delete is rejected");
    match error {
        ApplicationError::ValidationError(message) => {
            assert_eq!(
                message,
                "Built-in extension can be disabled instead of deleted"
            );
        }
        other => panic!("expected validation error, got {other:?}"),
    }
    // The built-in remains listed with its code intact.
    let still_there = service
        .get(BUILTIN_BLACKJACK_ID)
        .await
        .expect("builtin survives");
    assert!(still_there.summary.builtin);
}

#[tokio::test]
async fn rejects_path_traversal_and_invalid_ids() {
    let (service, store) = test_service();
    let too_long = "a".repeat(MAX_EXTENSION_ID_LEN + 1);
    let invalid_ids = [
        "../evil",
        "a/b",
        "a\\b",
        "..",
        ".",
        "",
        "Upper",
        ".hidden",
        "a b",
        "a.b",
        "a\0b",
        "中文",
        too_long.as_str(),
    ];
    for id in invalid_ids {
        assert_validation_error(validate_extension_id(id), id);
        assert_validation_error(service.get(id).await, id);
        assert_validation_error(service.delete(id).await, id);
        assert_validation_error(service.toggle(id, false).await, id);
        assert_validation_error(
            service
                .upsert(
                    upsert_request(Some(id), "Evil", "export default function (pi) {}"),
                    None,
                )
                .await,
            id,
        );
    }

    // Nothing escaped or was persisted under an invalid id.
    assert!(store.code("../evil").is_none());
    assert!(store.code("a").is_none());

    let max_length = "a".repeat(MAX_EXTENSION_ID_LEN);
    for id in [
        "a",
        "a-b_c9",
        "0",
        "blackjack-dealer-bridge",
        max_length.as_str(),
    ] {
        validate_extension_id(id).unwrap_or_else(|error| panic!("{id:?}: {error:?}"));
    }
}

#[tokio::test]
async fn rejects_code_over_the_size_limit_and_accepts_the_limit() {
    let (service, store) = test_service();

    let oversized = "x".repeat(MAX_EXTENSION_CODE_BYTES + 1);
    assert_validation_error(
        service
            .upsert(
                upsert_request(Some("too-big"), "Too Big", &oversized),
                None,
            )
            .await,
        "oversized code is rejected",
    );
    assert!(store.code("too-big").is_none());
    assert_eq!(service.list().await.expect("list").extensions.len(), 2);

    let at_limit = "x".repeat(MAX_EXTENSION_CODE_BYTES);
    let (detail, created) = service
        .upsert(
            upsert_request(Some("at-limit"), "At Limit", &at_limit),
            None,
        )
        .await
        .expect("code at the limit is accepted");
    assert!(created);
    assert_eq!(detail.code.len(), MAX_EXTENSION_CODE_BYTES);

    let oversized_update = service
        .upsert(
            upsert_request(Some("at-limit"), "At Limit", &oversized),
            Some("at-limit"),
        )
        .await;
    assert_validation_error(oversized_update, "oversized update");
}

#[tokio::test]
async fn rejects_invalid_scope_and_empty_name() {
    let (service, _store) = test_service();

    let mut bad_scope =
        upsert_request(Some("scoped"), "Scoped", "export default function (pi) {}");
    bad_scope.scope = Some("world".to_string());
    assert_validation_error(
        service.upsert(bad_scope, None).await,
        "invalid scope",
    );

    let empty_name =
        upsert_request(Some("nameless"), "   ", "export default function (pi) {}");
    assert_validation_error(
        service.upsert(empty_name, None).await,
        "empty name",
    );

    for scope in ["global", "character", "chat"] {
        let mut request =
            upsert_request(Some("scoped"), "Scoped", "export default function (pi) {}");
        request.scope = Some(scope.to_string());
        // The first iteration creates; the rest update the same record.
        let (detail, _) = service
            .upsert(request, None)
            .await
            .unwrap_or_else(|error| panic!("scope {scope}: {error:?}"));
        assert_eq!(detail.summary.scope, scope);
    }
}
