//! `/api/v1/extensions` — Pi-style single-file JavaScript extensions.
//!
//! Extensions live under `<data_root>/_tauritavern/pi-extensions/`:
//! `registry.json` holds the metadata list (`Vec<PiExtensionRecord>`) and each
//! extension's code is stored as `<id>.js` (UTF-8, at most 256 KiB). The first
//! read seeds two built-in starter extensions; they can be edited and toggled,
//! but not deleted.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path as AxumPath, State, rejection::JsonRejection};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::regex::body_error;
use crate::server::api::{ApiError, app_state, log_api};
use crate::server::router::ServerState;

const METADATA_DIR_NAME: &str = "_tauritavern";
const STORAGE_DIR_NAME: &str = "pi-extensions";
const REGISTRY_FILE_NAME: &str = "registry.json";

/// Maximum size of one extension's JavaScript source, in bytes.
pub const MAX_EXTENSION_CODE_BYTES: usize = 256 * 1024;

const MAX_EXTENSION_ID_LEN: usize = 64;

const BUILTIN_BLACKJACK_ID: &str = "blackjack-dealer-bridge";
const BUILTIN_DND_ID: &str = "dnd-quick-helper";
const DEFAULT_SCOPE: &str = "global";
const DEFAULT_VERSION: &str = "1.0.0";

/// Serialises every read-modify-write of the extension store.
static STORE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const STARTER_CODE_BLACKJACK: &str = r#"export default function (pi) {
  const MODES = ['queue', 'auto', 'silent'];
  const DEFAULT_STATE = {
    mode: 'auto',
    streak: 0,
    net_chips: 0,
    rounds: 0,
    last_result: null,
  };

  function chatObject(ctx) {
    const chat = ctx && ctx.chat;
    return chat && typeof chat === 'object' ? chat : null;
  }

  function readState(ctx) {
    const chat = chatObject(ctx);
    if (!chat) return { ...DEFAULT_STATE };
    if (!chat.state || typeof chat.state !== 'object') chat.state = {};
    const saved = chat.state.blackjackDealerBridge;
    return {
      ...DEFAULT_STATE,
      ...(saved && typeof saved === 'object' ? saved : {}),
    };
  }

  function writeState(ctx, state) {
    const chat = chatObject(ctx);
    if (!chat) return;
    if (!chat.state || typeof chat.state !== 'object') chat.state = {};
    chat.state.blackjackDealerBridge = state;
  }

  pi.on('widget_event', (ev, ctx) => {
    if (!ev || typeof ev !== 'object') return;
    const payload = ev.payload && typeof ev.payload === 'object' ? ev.payload : ev;
    const game = payload.game || ev.game;
    if (game && game !== 'blackjack') return;
    const result = payload.result || payload.outcome;
    if (result !== 'win' && result !== 'lose' && result !== 'push') return;

    const state = readState(ctx);
    const delta = Number(payload.delta ?? payload.chips ?? 0);
    state.rounds += 1;
    state.net_chips += Number.isFinite(delta) ? delta : 0;
    if (result === 'win') {
      state.streak = state.streak > 0 ? state.streak + 1 : 1;
    } else if (result === 'lose') {
      state.streak = state.streak < 0 ? state.streak - 1 : -1;
    }
    state.last_result = result;
    writeState(ctx, state);
    return { ok: true, mode: state.mode, state };
  });

  pi.registerCommand({
    name: 'bjmode',
    description: '切换21点荷官回应模式 (queue/auto/silent)',
    execute: async (args, ctx) => {
      const requested = String(args || '').trim().toLowerCase();
      const state = readState(ctx);
      if (!requested) {
        return {
          ok: true,
          mode: state.mode,
          message: `当前 21 点荷官模式: ${state.mode}（连胜 ${state.streak}，净筹码 ${state.net_chips}）`,
        };
      }
      if (!MODES.includes(requested)) {
        return {
          ok: false,
          error: `未知模式 ${requested}，可选: ${MODES.join('/')}`,
        };
      }
      state.mode = requested;
      writeState(ctx, state);
      return {
        ok: true,
        mode: state.mode,
        message: `21 点荷官模式已切换为 ${state.mode}`,
      };
    },
  });
}
"#;

const STARTER_CODE_DND: &str = r#"export default function (pi) {
  function rollD20() {
    return Math.floor(Math.random() * 20) + 1;
  }

  function parseModifier(raw) {
    const value = Number(raw);
    return Number.isFinite(value) ? value : 0;
  }

  function normalizeCombatant(entry, index) {
    if (entry && typeof entry === 'object') {
      const name = String(entry.name || `参战者${index + 1}`).trim();
      return { name, modifier: parseModifier(entry.modifier) };
    }
    const name = String(entry || `参战者${index + 1}`).trim();
    return { name, modifier: 0 };
  }

  function rollInitiative(combatants) {
    const list = Array.isArray(combatants) ? combatants : [];
    return list
      .map((entry, index) => {
        const combatant = normalizeCombatant(entry, index);
        const roll = rollD20();
        return {
          name: combatant.name,
          modifier: combatant.modifier,
          roll,
          total: roll + combatant.modifier,
        };
      })
      .sort(
        (a, b) =>
          b.total - a.total ||
          b.roll - a.roll ||
          a.name.localeCompare(b.name),
      );
  }

  function formatOrder(results) {
    return results
      .map((entry, index) => {
        const modifier = entry.modifier >= 0 ? `+${entry.modifier}` : `${entry.modifier}`;
        return `${index + 1}. ${entry.name} (先攻 ${entry.total} = d20 ${entry.roll} ${modifier})`;
      })
      .join('\n');
  }

  function parseCommandArgs(args) {
    return String(args || '')
      .split(/[,，]/)
      .map((part) => part.trim())
      .filter(Boolean)
      .map((part) => {
        const match = part.match(/^(.*?)([+-]\s*\d+)$/);
        if (!match) return { name: part, modifier: 0 };
        return {
          name: match[1].trim() || part,
          modifier: parseModifier(match[2].replace(/\s+/g, '')),
        };
      });
  }

  function buildResult(results) {
    return {
      ok: true,
      results,
      order: results.map((entry) => entry.name),
      text: formatOrder(results),
    };
  }

  pi.registerTool({
    name: 'dnd_initiative',
    description: '为多名参战者一次性掷先攻 (1d20+敏捷修正) 并排序',
    parameters: {
      type: 'object',
      properties: {
        combatants: {
          type: 'array',
          description: '参战者列表，每项包含 name 与 modifier（敏捷修正，可省略）',
          items: {
            type: 'object',
            properties: {
              name: { type: 'string' },
              modifier: { type: 'number' },
            },
            required: ['name'],
          },
        },
      },
      required: ['combatants'],
    },
    execute: async (input) => {
      const results = rollInitiative(input && input.combatants);
      return buildResult(results);
    },
  });

  pi.registerCommand({
    name: 'init',
    description: '快速掷先攻，如 /init 玩家+3,哥布林+1',
    execute: async (args) => {
      const combatants = parseCommandArgs(args);
      if (combatants.length === 0) {
        return { ok: false, error: '用法: /init 玩家+3,哥布林+1' };
      }
      return buildResult(rollInitiative(combatants));
    },
  });
}
"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PiExtensionSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub enabled: bool,
    pub builtin: bool,
    pub scope: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PiExtensionDetail {
    #[serde(flatten)]
    pub summary: PiExtensionSummary,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ExtensionsListResponse {
    pub extensions: Vec<PiExtensionSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct PiExtensionUpsertRequest {
    #[serde(default)]
    pub id: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub scope: Option<String>,
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct PiExtensionToggleRequest {
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct PiExtensionDeleteResponse {
    pub deleted: bool,
}

/// One entry of `registry.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct PiExtensionRecord {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    version: String,
    enabled: bool,
    builtin: bool,
    #[serde(default = "default_scope")]
    scope: String,
    updated_at: String,
}

impl From<&PiExtensionRecord> for PiExtensionSummary {
    fn from(record: &PiExtensionRecord) -> Self {
        Self {
            id: record.id.clone(),
            name: record.name.clone(),
            description: record.description.clone(),
            version: record.version.clone(),
            enabled: record.enabled,
            builtin: record.builtin,
            scope: record.scope.clone(),
            updated_at: record.updated_at.clone(),
        }
    }
}

fn default_scope() -> String {
    DEFAULT_SCOPE.to_string()
}

fn extensions_dir(data_root: &Path) -> PathBuf {
    data_root.join(METADATA_DIR_NAME).join(STORAGE_DIR_NAME)
}

fn registry_path(data_root: &Path) -> PathBuf {
    extensions_dir(data_root).join(REGISTRY_FILE_NAME)
}

fn code_path(data_root: &Path, id: &str) -> PathBuf {
    extensions_dir(data_root).join(format!("{id}.js"))
}

fn temp_sibling(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|file_name| file_name.to_os_string())
        .unwrap_or_default();
    name.push(".tmp");
    path.with_file_name(name)
}

fn now_timestamp() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn io_error(context: &str, error: std::io::Error) -> ApiError {
    ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        format!("{context}: {error}"),
    )
}

fn internal_error(message: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "internal", message)
}

fn validate_extension_id(id: &str) -> Result<(), ApiError> {
    let bytes = id.as_bytes();
    let valid_length = !bytes.is_empty() && bytes.len() <= MAX_EXTENSION_ID_LEN;
    let valid_first = bytes
        .first()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    let valid_rest = bytes.iter().skip(1).all(|byte| {
        byte.is_ascii_lowercase()
            || byte.is_ascii_digit()
            || *byte == b'_'
            || *byte == b'-'
    });
    if valid_length && valid_first && valid_rest {
        Ok(())
    } else {
        Err(ApiError::bad_request(
            "Invalid extension id; expected 1-64 characters of [a-z0-9_-] starting with [a-z0-9]",
        ))
    }
}

fn validate_scope(scope: &str) -> Result<(), ApiError> {
    match scope {
        "global" | "character" | "chat" => Ok(()),
        other => Err(ApiError::bad_request(format!(
            "Invalid extension scope {other:?}; expected global, character or chat"
        ))),
    }
}

fn validate_code(code: &str) -> Result<(), ApiError> {
    if code.len() > MAX_EXTENSION_CODE_BYTES {
        return Err(ApiError::bad_request(format!(
            "Extension code must be at most {MAX_EXTENSION_CODE_BYTES} bytes"
        )));
    }
    Ok(())
}

fn new_extension_id() -> String {
    format!("ext-{}", uuid::Uuid::new_v4().simple())
}

fn builtin_code(id: &str) -> Option<&'static str> {
    match id {
        BUILTIN_BLACKJACK_ID => Some(STARTER_CODE_BLACKJACK),
        BUILTIN_DND_ID => Some(STARTER_CODE_DND),
        _ => None,
    }
}

fn builtin_records(timestamp: &str) -> Vec<PiExtensionRecord> {
    vec![
        PiExtensionRecord {
            id: BUILTIN_BLACKJACK_ID.to_string(),
            name: "21点荷官联动".to_string(),
            description: "监听 21 点牌桌事件，维护连胜/连败与筹码状态，支持一键切换自动接话"
                .to_string(),
            version: DEFAULT_VERSION.to_string(),
            enabled: true,
            builtin: true,
            scope: DEFAULT_SCOPE.to_string(),
            updated_at: timestamp.to_string(),
        },
        PiExtensionRecord {
            id: BUILTIN_DND_ID.to_string(),
            name: "D&D 跑团快检".to_string(),
            description: "提供常用 D&D 属性检定与先攻工具，演示单文件 JS 扩展注册自定义工具与斜杠命令"
                .to_string(),
            version: DEFAULT_VERSION.to_string(),
            enabled: true,
            builtin: true,
            scope: DEFAULT_SCOPE.to_string(),
            updated_at: timestamp.to_string(),
        },
    ]
}

async fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), ApiError> {
    let temp = temp_sibling(path);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| io_error("Failed to create extension storage directory", error))?;
    }
    tokio::fs::write(&temp, bytes)
        .await
        .map_err(|error| io_error("Failed to write extension storage file", error))?;
    tokio::fs::rename(&temp, path)
        .await
        .map_err(|error| io_error("Failed to publish extension storage file", error))
}

async fn write_json_atomic<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), ApiError> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| {
        internal_error(format!("Failed to serialize extension registry: {error}"))
    })?;
    write_bytes_atomic(path, &bytes).await
}

async fn seed_builtins_locked(dir: &Path, registry: &Path) -> Result<(), ApiError> {
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|error| io_error("Failed to create extension storage directory", error))?;
    let timestamp = now_timestamp();
    let records = builtin_records(&timestamp);
    for record in &records {
        let Some(code) = builtin_code(&record.id) else {
            return Err(internal_error(format!(
                "Missing starter code for built-in extension {}",
                record.id
            )));
        };
        write_bytes_atomic(&dir.join(format!("{}.js", record.id)), code.as_bytes()).await?;
    }
    write_json_atomic(registry, &records).await
}

async fn read_registry_locked(data_root: &Path) -> Result<Vec<PiExtensionRecord>, ApiError> {
    let dir = extensions_dir(data_root);
    let registry = registry_path(data_root);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|error| io_error("Failed to create extension storage directory", error))?;
    let exists = tokio::fs::try_exists(&registry)
        .await
        .map_err(|error| io_error("Failed to inspect extension registry", error))?;
    if !exists {
        seed_builtins_locked(&dir, &registry).await?;
    }
    let bytes = tokio::fs::read(&registry)
        .await
        .map_err(|error| io_error("Failed to read extension registry", error))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| internal_error(format!("Failed to parse extension registry: {error}")))
}

async fn write_registry_locked(
    data_root: &Path,
    records: &[PiExtensionRecord],
) -> Result<(), ApiError> {
    write_json_atomic(&registry_path(data_root), records).await
}

async fn list_locked(data_root: &Path) -> Result<Vec<PiExtensionSummary>, ApiError> {
    let records = read_registry_locked(data_root).await?;
    Ok(records.iter().map(PiExtensionSummary::from).collect())
}

async fn get_locked(data_root: &Path, id: &str) -> Result<PiExtensionDetail, ApiError> {
    validate_extension_id(id)?;
    let records = read_registry_locked(data_root).await?;
    let record = records
        .into_iter()
        .find(|record| record.id == id)
        .ok_or_else(|| ApiError::not_found(format!("Extension {id}")))?;
    let bytes = tokio::fs::read(code_path(data_root, id))
        .await
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                internal_error(format!(
                    "Extension {id} is registered but its code file is missing"
                ))
            } else {
                io_error("Failed to read extension code", error)
            }
        })?;
    let code = String::from_utf8(bytes)
        .map_err(|_| internal_error(format!("Extension {id} code is not valid UTF-8")))?;
    Ok(PiExtensionDetail {
        summary: PiExtensionSummary::from(&record),
        code,
    })
}

async fn upsert_locked(
    data_root: &Path,
    request: PiExtensionUpsertRequest,
    path_id: Option<&str>,
) -> Result<(PiExtensionDetail, bool), ApiError> {
    validate_code(&request.code)?;
    let name = request.name.trim().to_string();
    if name.is_empty() {
        return Err(ApiError::bad_request("Extension name cannot be empty"));
    }
    if let Some(scope) = request.scope.as_deref() {
        validate_scope(scope)?;
    }
    if let (Some(path_id), Some(body_id)) = (path_id, request.id.as_deref())
        && path_id != body_id
    {
        return Err(ApiError::bad_request(
            "Request body id does not match the path id",
        ));
    }
    let id = match path_id {
        Some(path_id) => path_id.to_string(),
        None => match request.id.as_deref() {
            Some(id) => id.to_string(),
            None => new_extension_id(),
        },
    };
    validate_extension_id(&id)?;

    let mut records = read_registry_locked(data_root).await?;
    let existing_index = records.iter().position(|record| record.id == id);
    if path_id.is_some() && existing_index.is_none() {
        return Err(ApiError::not_found(format!("Extension {id}")));
    }

    let requested_version = request
        .version
        .map(|version| version.trim().to_string())
        .filter(|version| !version.is_empty());
    let created = existing_index.is_none();
    let record = match existing_index {
        Some(index) => {
            let existing = &records[index];
            PiExtensionRecord {
                id: id.clone(),
                name,
                description: request
                    .description
                    .unwrap_or_else(|| existing.description.clone()),
                version: requested_version.unwrap_or_else(|| existing.version.clone()),
                enabled: request.enabled.unwrap_or(existing.enabled),
                builtin: existing.builtin,
                scope: request.scope.unwrap_or_else(|| existing.scope.clone()),
                updated_at: now_timestamp(),
            }
        }
        None => PiExtensionRecord {
            id: id.clone(),
            name,
            description: request.description.unwrap_or_default(),
            version: requested_version.unwrap_or_else(|| DEFAULT_VERSION.to_string()),
            enabled: request.enabled.unwrap_or(true),
            builtin: false,
            scope: request.scope.unwrap_or_else(|| DEFAULT_SCOPE.to_string()),
            updated_at: now_timestamp(),
        },
    };

    let code = request.code;
    write_bytes_atomic(&code_path(data_root, &id), code.as_bytes()).await?;
    match existing_index {
        Some(index) => records[index] = record.clone(),
        None => records.push(record.clone()),
    }
    write_registry_locked(data_root, &records).await?;
    Ok((
        PiExtensionDetail {
            summary: PiExtensionSummary::from(&record),
            code,
        },
        created,
    ))
}

async fn toggle_locked(
    data_root: &Path,
    id: &str,
    enabled: bool,
) -> Result<PiExtensionSummary, ApiError> {
    validate_extension_id(id)?;
    let mut records = read_registry_locked(data_root).await?;
    let record = records
        .iter_mut()
        .find(|record| record.id == id)
        .ok_or_else(|| ApiError::not_found(format!("Extension {id}")))?;
    record.enabled = enabled;
    record.updated_at = now_timestamp();
    let summary = PiExtensionSummary::from(&*record);
    write_registry_locked(data_root, &records).await?;
    Ok(summary)
}

async fn delete_locked(data_root: &Path, id: &str) -> Result<(), ApiError> {
    validate_extension_id(id)?;
    let mut records = read_registry_locked(data_root).await?;
    let index = records
        .iter()
        .position(|record| record.id == id)
        .ok_or_else(|| ApiError::not_found(format!("Extension {id}")))?;
    if records[index].builtin {
        return Err(ApiError::bad_request(
            "Built-in extension can be disabled instead of deleted",
        ));
    }
    let path = code_path(data_root, id);
    match tokio::fs::remove_file(&path).await {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error("Failed to delete extension code", error)),
    }
    records.remove(index);
    write_registry_locked(data_root, &records).await
}

async fn list_extensions(data_root: &Path) -> Result<Vec<PiExtensionSummary>, ApiError> {
    let _guard = STORE_LOCK.lock().await;
    list_locked(data_root).await
}

async fn get_extension(data_root: &Path, id: &str) -> Result<PiExtensionDetail, ApiError> {
    let _guard = STORE_LOCK.lock().await;
    get_locked(data_root, id).await
}

async fn upsert_extension(
    data_root: &Path,
    request: PiExtensionUpsertRequest,
    path_id: Option<&str>,
) -> Result<(PiExtensionDetail, bool), ApiError> {
    let _guard = STORE_LOCK.lock().await;
    upsert_locked(data_root, request, path_id).await
}

async fn toggle_extension(
    data_root: &Path,
    id: &str,
    enabled: bool,
) -> Result<PiExtensionSummary, ApiError> {
    let _guard = STORE_LOCK.lock().await;
    toggle_locked(data_root, id, enabled).await
}

async fn delete_extension(data_root: &Path, id: &str) -> Result<(), ApiError> {
    let _guard = STORE_LOCK.lock().await;
    delete_locked(data_root, id).await
}

/// `GET /api/v1/extensions`
pub async fn list(
    State(server): State<Arc<ServerState>>,
) -> Result<Json<ExtensionsListResponse>, ApiError> {
    log_api("list_extensions");
    let state = app_state(&server).await?;
    let extensions = list_extensions(&state.host.data_root).await?;
    Ok(Json(ExtensionsListResponse { extensions }))
}

/// `POST /api/v1/extensions` — create an extension (`201`), or update it
/// when an existing `id` is supplied (`200`).
pub async fn create(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    payload: Result<Json<PiExtensionUpsertRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    log_api("upsert_extension");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let (detail, created) = upsert_extension(&state.host.data_root, request, None).await?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "extensions",
        if created { "created" } else { "updated" },
        Some(detail.summary.id.as_str()),
    );
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(detail)).into_response())
}

/// `GET /api/v1/extensions/{id}`
pub async fn get(
    State(server): State<Arc<ServerState>>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<PiExtensionDetail>, ApiError> {
    log_api("get_extension");
    let state = app_state(&server).await?;
    get_extension(&state.host.data_root, &id).await.map(Json)
}

/// `PUT /api/v1/extensions/{id}` — update an existing extension.
pub async fn update(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<PiExtensionUpsertRequest>, JsonRejection>,
) -> Result<Json<PiExtensionDetail>, ApiError> {
    log_api("update_extension");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let (detail, _) = upsert_extension(&state.host.data_root, request, Some(&id)).await?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "extensions",
        "updated",
        Some(detail.summary.id.as_str()),
    );
    Ok(Json(detail))
}

/// `DELETE /api/v1/extensions/{id}`
pub async fn delete(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<PiExtensionDeleteResponse>, ApiError> {
    log_api("delete_extension");
    let state = app_state(&server).await?;
    delete_extension(&state.host.data_root, &id).await?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "extensions",
        "deleted",
        Some(&id),
    );
    Ok(Json(PiExtensionDeleteResponse { deleted: true }))
}

/// `PATCH /api/v1/extensions/{id}/toggle`
pub async fn toggle(
    State(server): State<Arc<ServerState>>,
    headers: axum::http::HeaderMap,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<PiExtensionToggleRequest>, JsonRejection>,
) -> Result<Json<PiExtensionSummary>, ApiError> {
    log_api("toggle_extension");
    let Json(request) = payload.map_err(body_error)?;
    let state = app_state(&server).await?;
    let summary = toggle_extension(&state.host.data_root, &id, request.enabled).await?;
    super::sync_events::publish_resource_changed(
        &state,
        &headers,
        "extensions",
        "updated",
        Some(&id),
    );
    Ok(Json(summary))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, StatusCode};
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use super::*;
    use crate::server::api::routes;
    use crate::server::api::slash::tests::test_state;

    fn temp_root(label: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "rusttavern-extensions-api-test-{label}-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&root).expect("create test root");
        root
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

    fn assert_bad_request<T: std::fmt::Debug>(result: Result<T, ApiError>, label: &str) {
        let error = result.expect_err(label);
        assert_eq!(error.status, StatusCode::BAD_REQUEST, "{label}: {error:?}");
        assert_eq!(error.code, "bad_request", "{label}: {error:?}");
    }

    fn assert_not_found<T: std::fmt::Debug>(result: Result<T, ApiError>, label: &str) {
        let error = result.expect_err(label);
        assert_eq!(error.status, StatusCode::NOT_FOUND, "{label}: {error:?}");
        assert_eq!(error.code, "not_found", "{label}: {error:?}");
    }

    #[tokio::test]
    async fn first_read_seeds_two_builtin_starter_extensions() {
        let root = temp_root("seed");
        let data_root = root.join("data");

        let extensions = list_extensions(&data_root).await.expect("seed list");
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

        let dir = extensions_dir(&data_root);
        assert!(dir.join("registry.json").is_file());
        assert!(dir.join(format!("{BUILTIN_BLACKJACK_ID}.js")).is_file());
        assert!(dir.join(format!("{BUILTIN_DND_ID}.js")).is_file());

        let registry: Vec<PiExtensionRecord> = serde_json::from_slice(
            &tokio::fs::read(dir.join("registry.json"))
                .await
                .expect("read registry"),
        )
        .expect("parse registry");
        assert_eq!(registry.len(), 2);

        // A second read does not reseed or duplicate entries.
        let again = list_extensions(&data_root).await.expect("second list");
        assert_eq!(again.len(), 2);
        assert_eq!(again, extensions);

        let blackjack = get_extension(&data_root, BUILTIN_BLACKJACK_ID)
            .await
            .expect("blackjack detail");
        assert!(blackjack.summary.builtin);
        assert!(blackjack.code.contains("export default function"));
        assert!(blackjack.code.contains("pi.on('widget_event'"));
        assert!(blackjack.code.contains("net_chips"));
        assert!(blackjack.code.contains("streak"));
        assert!(blackjack.code.contains("name: 'bjmode'"));
        assert!(blackjack.code.contains("pi.registerCommand"));

        let dnd = get_extension(&data_root, BUILTIN_DND_ID)
            .await
            .expect("dnd detail");
        assert!(dnd.summary.builtin);
        assert!(dnd.code.contains("export default function"));
        assert!(dnd.code.contains("pi.registerTool"));
        assert!(dnd.code.contains("name: 'dnd_initiative'"));
        assert!(dnd.code.contains("name: 'init'"));
        assert!(dnd.code.len() < MAX_EXTENSION_CODE_BYTES);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn get_missing_or_invalid_id_reports_not_found_or_bad_request() {
        let root = temp_root("get");
        let data_root = root.join("data");

        let missing = get_extension(&data_root, "does-not-exist").await;
        assert_not_found(missing, "missing extension");

        // Reading a missing id still seeds the built-ins.
        let extensions = list_extensions(&data_root).await.expect("seeded list");
        assert_eq!(extensions.len(), 2);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn create_get_and_update_custom_extension() {
        let root = temp_root("crud");
        let data_root = root.join("data");
        let initial_code = "export default function (pi) { pi.log('v1'); }";

        let (detail, created) = upsert_extension(
            &data_root,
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
        assert_eq!(
            tokio::fs::read_to_string(code_path(&data_root, "my-extension"))
                .await
                .expect("code file"),
            initial_code
        );

        let list = list_extensions(&data_root).await.expect("list");
        assert_eq!(list.len(), 3);
        assert!(list.iter().any(|item| item.id == "my-extension"));

        let fetched = get_extension(&data_root, "my-extension")
            .await
            .expect("get");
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
        let (updated, created) =
            upsert_extension(&data_root, update.clone(), Some("my-extension"))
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

        let fetched = get_extension(&data_root, "my-extension")
            .await
            .expect("get updated");
        assert_eq!(fetched, updated);

        // PUT semantics: updating a missing id is a 404.
        let missing = upsert_extension(
            &data_root,
            upsert_request(Some("missing-ext"), "Missing", "export default function (pi) {}"),
            Some("missing-ext"),
        )
        .await;
        assert_not_found(missing, "update missing");

        // Body id must match the path id.
        let mismatch = upsert_extension(
            &data_root,
            upsert_request(Some("other-id"), "Mismatch", "export default function (pi) {}"),
            Some("my-extension"),
        )
        .await;
        assert_bad_request(mismatch, "mismatched id");

        // POST with an existing id is an upsert (created=false, 200 in HTTP).
        let (upserted, created) = upsert_extension(
            &data_root,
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

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn create_without_id_generates_a_valid_id() {
        let root = temp_root("generated-id");
        let data_root = root.join("data");

        let (first, created) = upsert_extension(
            &data_root,
            upsert_request(None, "Auto Id", "export default function (pi) {}"),
            None,
        )
        .await
        .expect("create without id");
        assert!(created);
        validate_extension_id(&first.summary.id).expect("generated id is valid");
        assert!(first.summary.id.starts_with("ext-"));
        assert!(code_path(&data_root, &first.summary.id).is_file());

        let (second, created) = upsert_extension(
            &data_root,
            upsert_request(None, "Auto Id 2", "export default function (pi) {}"),
            None,
        )
        .await
        .expect("second create without id");
        assert!(created);
        assert_ne!(first.summary.id, second.summary.id);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn update_can_edit_builtin_but_keeps_builtin_flag() {
        let root = temp_root("edit-builtin");
        let data_root = root.join("data");
        let code = "export default function (pi) { pi.log('customized'); }";

        let (updated, created) = upsert_extension(
            &data_root,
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

        let fetched = get_extension(&data_root, BUILTIN_BLACKJACK_ID)
            .await
            .expect("get builtin");
        assert!(fetched.summary.builtin);
        assert_eq!(fetched.code, code);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn toggle_extension_updates_enabled_and_timestamp() {
        let root = temp_root("toggle");
        let data_root = root.join("data");

        let initial = list_extensions(&data_root).await.expect("seeded");
        assert_eq!(initial.len(), 2);

        let disabled = toggle_extension(&data_root, BUILTIN_DND_ID, false)
            .await
            .expect("disable builtin");
        assert_eq!(disabled.id, BUILTIN_DND_ID);
        assert!(!disabled.enabled);
        assert!(disabled.builtin);

        let detail = get_extension(&data_root, BUILTIN_DND_ID)
            .await
            .expect("get disabled");
        assert!(!detail.summary.enabled);

        let enabled = toggle_extension(&data_root, BUILTIN_DND_ID, true)
            .await
            .expect("enable builtin");
        assert!(enabled.enabled);

        // Toggle state persists for custom extensions too.
        let _ = upsert_extension(
            &data_root,
            upsert_request(Some("toggle-me"), "Toggle Me", "export default function (pi) {}"),
            None,
        )
        .await
        .expect("create");
        let summary = toggle_extension(&data_root, "toggle-me", false)
            .await
            .expect("toggle custom");
        assert!(!summary.enabled);
        assert!(!summary.builtin);

        let missing = toggle_extension(&data_root, "no-such-ext", false).await;
        assert_not_found(missing, "toggle missing");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn delete_removes_custom_extension_and_rejects_builtin() {
        let root = temp_root("delete");
        let data_root = root.join("data");

        let _ = upsert_extension(
            &data_root,
            upsert_request(Some("temp-ext"), "Temp", "export default function (pi) {}"),
            None,
        )
        .await
        .expect("create");
        assert!(code_path(&data_root, "temp-ext").is_file());

        delete_extension(&data_root, "temp-ext")
            .await
            .expect("delete custom");
        assert!(!code_path(&data_root, "temp-ext").exists());
        assert_not_found(
            get_extension(&data_root, "temp-ext").await,
            "get deleted custom",
        );
        assert_not_found(
            delete_extension(&data_root, "temp-ext").await,
            "delete missing custom",
        );

        let list = list_extensions(&data_root).await.expect("list");
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|item| item.builtin));

        let error = delete_extension(&data_root, BUILTIN_BLACKJACK_ID)
            .await
            .expect_err("builtin delete is rejected");
        assert_eq!(error.status, StatusCode::BAD_REQUEST);
        assert_eq!(error.code, "bad_request");
        assert_eq!(
            error.message,
            "Built-in extension can be disabled instead of deleted"
        );
        // The built-in remains listed with its code intact.
        let still_there = get_extension(&data_root, BUILTIN_BLACKJACK_ID)
            .await
            .expect("builtin survives");
        assert!(still_there.summary.builtin);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn rejects_path_traversal_and_invalid_ids() {
        let root = temp_root("ids");
        let data_root = root.join("data");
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
            let error = validate_extension_id(id).expect_err(id);
            assert_eq!(error.status, StatusCode::BAD_REQUEST, "id={id:?}");
            assert_bad_request(get_extension(&data_root, id).await, id);
            assert_bad_request(delete_extension(&data_root, id).await, id);
            assert_bad_request(toggle_extension(&data_root, id, false).await, id);
            assert_bad_request(
                upsert_extension(
                    &data_root,
                    upsert_request(Some(id), "Evil", "export default function (pi) {}"),
                    None,
                )
                .await,
                id,
            );
        }

        // Nothing escaped the extension directory.
        assert!(!root.join("evil.js").exists());
        assert!(!root.join("a").exists());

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

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn rejects_code_over_the_size_limit_and_accepts_the_limit() {
        let root = temp_root("size");
        let data_root = root.join("data");

        let oversized = "x".repeat(MAX_EXTENSION_CODE_BYTES + 1);
        let error = upsert_extension(
            &data_root,
            upsert_request(Some("too-big"), "Too Big", &oversized),
            None,
        )
        .await
        .expect_err("oversized code is rejected");
        assert_eq!(error.status, StatusCode::BAD_REQUEST);
        assert_eq!(error.code, "bad_request");
        assert!(!code_path(&data_root, "too-big").exists());
        assert_eq!(list_extensions(&data_root).await.expect("list").len(), 2);

        let at_limit = "x".repeat(MAX_EXTENSION_CODE_BYTES);
        let (detail, created) = upsert_extension(
            &data_root,
            upsert_request(Some("at-limit"), "At Limit", &at_limit),
            None,
        )
        .await
        .expect("code at the limit is accepted");
        assert!(created);
        assert_eq!(detail.code.len(), MAX_EXTENSION_CODE_BYTES);

        let oversized_update = upsert_extension(
            &data_root,
            upsert_request(Some("at-limit"), "At Limit", &oversized),
            Some("at-limit"),
        )
        .await;
        assert_bad_request(oversized_update, "oversized update");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn rejects_invalid_scope_and_empty_name() {
        let root = temp_root("fields");
        let data_root = root.join("data");

        let mut bad_scope = upsert_request(Some("scoped"), "Scoped", "export default function (pi) {}");
        bad_scope.scope = Some("world".to_string());
        assert_bad_request(
            upsert_extension(&data_root, bad_scope, None).await,
            "invalid scope",
        );

        let empty_name = upsert_request(Some("nameless"), "   ", "export default function (pi) {}");
        assert_bad_request(
            upsert_extension(&data_root, empty_name, None).await,
            "empty name",
        );

        for scope in ["global", "character", "chat"] {
            let mut request = upsert_request(
                Some("scoped"),
                "Scoped",
                "export default function (pi) {}",
            );
            request.scope = Some(scope.to_string());
            // The first iteration creates; the rest update the same record.
            let (detail, _) = upsert_extension(&data_root, request, None)
                .await
                .unwrap_or_else(|error| panic!("scope {scope}: {error:?}"));
            assert_eq!(detail.summary.scope, scope);
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn http_routes_expose_crud_and_status_codes() {
        let (server, _state, root) = test_state("extensions-http").await;
        let router = routes().with_state(server);

        let (status, list) = send(&router, Method::GET, "/api/v1/extensions", Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list["extensions"].as_array().map(Vec::len), Some(2));
        assert_eq!(list["extensions"][0]["id"], json!(BUILTIN_BLACKJACK_ID));
        assert_eq!(
            list["extensions"][0]["name"],
            json!("21点荷官联动")
        );
        assert_eq!(list["extensions"][1]["id"], json!(BUILTIN_DND_ID));

        let (status, detail) = send(
            &router,
            Method::GET,
            "/api/v1/extensions/blackjack-dealer-bridge",
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["id"], json!(BUILTIN_BLACKJACK_ID));
        assert_eq!(detail["builtin"], json!(true));
        assert!(
            detail["code"]
                .as_str()
                .is_some_and(|code| code.contains("registerCommand"))
        );

        let (status, missing) = send(
            &router,
            Method::GET,
            "/api/v1/extensions/does-not-exist",
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");
        assert_eq!(missing["error"]["code"], json!("not_found"));

        let (status, created) = send(
            &router,
            Method::POST,
            "/api/v1/extensions",
            json!({
                "id": "http-ext",
                "name": "HTTP Extension",
                "description": "created through routes",
                "code": "export default function (pi) { pi.log('http'); }"
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        assert_eq!(created["id"], json!("http-ext"));
        assert_eq!(created["builtin"], json!(false));

        let (status, upserted) = send(
            &router,
            Method::POST,
            "/api/v1/extensions",
            json!({
                "id": "http-ext",
                "name": "HTTP Extension Updated",
                "code": "export default function (pi) { pi.log('http-v2'); }"
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{upserted}");
        assert_eq!(upserted["name"], json!("HTTP Extension Updated"));
        assert_eq!(
            upserted["description"],
            json!("created through routes"),
            "omitted optional fields keep stored values"
        );

        let (status, updated) = send(
            &router,
            Method::PUT,
            "/api/v1/extensions/http-ext",
            json!({
                "id": "http-ext",
                "name": "HTTP Extension v3",
                "code": "export default function (pi) { pi.log('http-v3'); }",
                "scope": "chat"
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{updated}");
        assert_eq!(updated["name"], json!("HTTP Extension v3"));
        assert_eq!(updated["scope"], json!("chat"));

        let (status, toggled) = send(
            &router,
            Method::PATCH,
            "/api/v1/extensions/http-ext/toggle",
            json!({ "enabled": false }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{toggled}");
        assert_eq!(toggled["enabled"], json!(false));
        assert_eq!(toggled["builtin"], json!(false));

        let (status, rejected) = send(
            &router,
            Method::DELETE,
            "/api/v1/extensions/blackjack-dealer-bridge",
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{rejected}");
        assert_eq!(
            rejected["error"]["message"],
            json!("Built-in extension can be disabled instead of deleted")
        );

        let (status, deleted) = send(
            &router,
            Method::DELETE,
            "/api/v1/extensions/http-ext",
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{deleted}");
        assert_eq!(deleted["deleted"], json!(true));

        let (status, traversal) = send(
            &router,
            Method::GET,
            "/api/v1/extensions/..%2Fevil",
            Value::Null,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{traversal}");
        assert_eq!(traversal["error"]["code"], json!("bad_request"));

        let (status, oversized) = send(
            &router,
            Method::POST,
            "/api/v1/extensions",
            json!({
                "id": "big",
                "name": "Big",
                "code": "x".repeat(MAX_EXTENSION_CODE_BYTES + 1)
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{oversized}");
        assert_eq!(oversized["error"]["code"], json!("bad_request"));

        let _ = std::fs::remove_dir_all(&root);
    }

    async fn send(router: &Router, method: Method, uri: &str, body: Value) -> (StatusCode, Value) {
        let body = if body.is_null() {
            Body::empty()
        } else {
            Body::from(body.to_string())
        };
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header("content-type", "application/json")
                    .body(body)
                    .expect("request"),
            )
            .await
            .expect("response");
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, json)
    }
}
