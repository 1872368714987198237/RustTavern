# Logging / Observability 当前状态

本文记录当前已经落地的日志与可观测性链路。

## 1. 普通日志链路

Rust 普通日志统一使用 `tracing::{debug, info, warn, error}` 宏，启动期在 `crates/rusttavern/src/infrastructure/logging/tracing_runtime.rs` 安装全局 subscriber：

- 全局 `EnvFilter` 控制所有 tracing event；
- stdout 与 rolling file 记录普通日志；
- user-error layer 只观察 `ERROR + target = rusttavern::user_error`。

不要重新引入跨层 logger facade，也不要给 application service 注入 Logger trait；普通 instrumentation 直接使用 `tracing`。

## 2. 用户可见错误

- HTTP 边界错误经 `crates/rusttavern/src/server/api/error.rs` 统一映射为 `{"error": {"code", "message"}}`；
- 无法通过 HTTP `Result` 自然返回、但用户应立即感知的重要后台/宿主失败，显式使用 user-visible error target：host crate 使用 `target: crate::observability_targets::USER_VISIBLE_ERROR`，adapter crate 使用 `target: tt_contracts::observability::USER_VISIBLE_ERROR`；
- 普通诊断 `tracing::error!` 只进入 stdout/rolling file，不伪造业务事件。

## 3. LLM API 日志

LLM API logs 由 infrastructure decorator `LoggingChatCompletionRepository` 记录 raw/readable 请求响应；持久化失败仅记录诊断日志，不阻断主请求。

## 4. 持续开发守卫

运行 `pnpm run check:logging-boundaries`（`scripts/check-logging-boundaries.mjs`），防止以下边界回潮：

- 重新引入 `infrastructure::logging::logger` facade；
- `tt-application` 依赖 logging infrastructure；
- 绕过统一的 `USER_VISIBLE_ERROR` target 约定。
