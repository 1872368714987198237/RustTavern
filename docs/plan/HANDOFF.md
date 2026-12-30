# RustTavern 交接与活文档（Living HANDOFF）

> 更新日期：2026-12-31 · 分支：`main` · 状态：**v2.4.0 全仓深度瘦身、UI/UX 重塑与原生双端模块化全部落地**

## 1. 一句话目标与现状

RustTavern 是面向多端客户端的高性能 Rust Clean Architecture 服务端 + React 19 WebUI（另含 Desktop GPUI 与 Android Compose 原生客户端，共享 `/api/v1` 86 条路由）。旧 SillyTavern jQuery 前端（`src/`）、`rspack`、`crates/rusttavern/src/presentation/`（123 个 `/__tt/invoke` 命令）、`/legacy` 路由及第三方文档镜像均已彻底退役；ST 磁盘数据格式（PNG 角色卡、JSONL 聊天、`settings.json`、世界书、预设、快捷回复）与 `web/` 状态栏 JS-Slash-Runner 同源 iframe 运行时保持 100% 兼容。

## 2. 关键架构与环境事实

- **无本机 `cargo`**：本机 Windows PC 不安装本地 `rustc`/`cargo`，所有 Rust 编译、`clippy -D warnings`、`cargo test`、Desktop GPUI 与 Android Compose 单元测试均通过 **`scripts/colab-verify.mjs`**（基于官方 `google-colab-cli` Git-Pull 模式，绕过本机 TUN 上传断流）在 Google Colab Pro VM 增量执行（阶段结束后执行 `pnpm run colab:down` 释放算力）。
- **生产安全性与契约**：非测试路径 **0 处 `.unwrap()`**、**0 处 `unsafe`**；`/api/v1` 86 条路由与 208 个 `ts-rs` 类型零漂移；实时 API 冒烟（`scripts/run-live-smoke.mjs`）115/115 通过。
- **硬护栏（阻断）与软预警（非阻断）**：
  - `scripts/check-rust-crate-boundaries.mjs`：单向依赖 `rusttavern → tt-application → tt-ports → tt-contracts → tt-domain` + `server/api/` 零直连 `std::fs`/`tokio::fs` IO（硬护栏）；超长文件分层提醒（软预警）。
  - `scripts/check-frontend-guardrails.mjs`：`web/src/` FSD 五层边界 `app → pages → features → entities → shared → generated`、`features` 间零互导、请求只经 `api.ts`、禁止浏览器端 Markdown/正则引擎（硬护栏）；单文件超 250 行提醒（软预警）。
  - `scripts/check-logging-boundaries.mjs`：统一 `tracing` 与 `USER_VISIBLE_ERROR` target（硬护栏）。
- **隐私与生产红线**：绝不触碰手机端生产目录 `phone:~/tauritavern-termux-arm64`；绝不写出用户正则规则、角色卡或聊天记录内容；不修改根 `Cargo.toml` 的 `[profile.*]` / linker 配置。

## 3. 已锁定关键决策（D1–D6）

- **D1**：彻底剥离旧 ST 前端与 `presentation/` 123 个 `/__tt/invoke` 命令；保留 ST 磁盘格式原位兼容与 `web/` 状态栏运行时。
- **D2**：清理所有第三方文档镜像与历史会话日志（均留存于 Git 历史），仅维护活文档。
- **D3**：全仓结构化治理覆盖 `crates/`（清理 20 个零引用文件、0 生产 `.unwrap()`、按领域拆分超长模块与 `tests.rs`）、`web/`（猫箱×Tavo 深浅双主题重塑、聊天减噪与移动端深度触控适配，FSD 软预警清零）、`clients/desktop`（`model/`、`api/`、`ui/` 模块化）与 `clients/android`（`model/`、`data/`、`sync/`、`vm/`、`ui/` 子包化），`/api/v1` 契约与既有功能 100% 兼容。
- **D4**：胶水脚本统一为纯 Node.js ESM（`.mjs`）；`scripts/api-v1-smoke.mjs` 拆分为 `scripts/smoke/*.mjs`；`scripts/check-rust-crate-boundaries.mjs` 支持本机无 `cargo` 静态校验；云端构建采用 `scripts/colab-verify.mjs`（`pnpm run colab:*`）。
- **D5**：依赖方向与 `server/api/` 零直连 FS IO 为硬护栏，单文件行数为软预警，避免为凑行数制造无意义碎片文件。
- **D6**：精简 [AGENTS.md](../../AGENTS.md) 并协同使用 `context7`、`rust-security-audit`、`colab-builder`、`modern-web-guidance`、`frontend-craft`、`omp-orchestrator` 等工具链。

## 4. 模块与文档入口

| 关注领域 | 入口文档 / 路径 |
| :--- | :--- |
| 后端 Clean Architecture | [docs/architecture/BackendStructure.md](../architecture/BackendStructure.md) |
| 项目顶层布局与请求链路 | [docs/architecture/ProjectStructure.md](../architecture/ProjectStructure.md) |
| 技术栈与验证命令 | [docs/architecture/TechStack.md](../architecture/TechStack.md) |
| `/api/v1` 86 条路由契约 | [docs/api/v1.md](../api/v1.md) |
| React 19 前端与 FSD 约定 | [docs/frontend/REACT.md](../frontend/REACT.md) |
| 状态栏 JS-Slash-Runner 运行时 | [docs/frontend/statusbar-runtime/README.md](../frontend/statusbar-runtime/README.md)、[api-catalog.md](../frontend/statusbar-runtime/api-catalog.md) |
| 里程碑与结构化台账 | [docs/plan/ledger.json](ledger.json) |

## 5. 标准验证命令

```powershell
# Rust / Desktop / Android（经 colab-verify 在 Colab Pro 云端增量执行）
pnpm run colab:verify
node scripts/colab-verify.mjs --cmd "node scripts/check-rust-crate-boundaries.mjs --require-cargo && node scripts/export-ts-bindings.mjs --check && cargo build -p rusttavern && node scripts/run-live-smoke.mjs"
node scripts/colab-verify.mjs --cmd "cargo test --manifest-path clients/desktop/Cargo.toml --no-fail-fast"
pnpm run colab:down

# 全量本机校验（FSD + tsc + 372 Vitest + Vite build + 日志/边界 + 14 契约测试）
pnpm run check
node scripts/ci/verify-release-version.mjs v2.4.0
```

## 6. 关键 Gotchas

- `server/api/extensions.rs`（Pi 单文件 JS 微扩展）与 `tt-application/src/services/pi_tools.rs`（Pi 内置微工具）属于 v2 原生能力，不是旧 ST 扩展。
- `default/` 与 `resources/tokenizers/claude.json.gz` 为 `build.rs` 与运行期必需资产，不可删除；运行 `rusttavern` 开发二进制冒烟时需传入 `--resources .`。
- `ConnectionProfileService::fetch_models` 在使用已存储 `secret_id`（无内联 `api_key`）时强制校验 HTTP(S) 同源绑定，禁止跨源探测外泄密钥。
- `ts-rs` 契约由 `crates/rusttavern/src/server/api/bindings.rs` 导出至 `web/src/generated/`，修改任何 `/api/v1` 请求/响应结构体后必须同步重导并核验零漂移。
