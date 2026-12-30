# RustTavern 技术栈

本文档说明 RustTavern 当前采用的核心技术栈、架构约束与工程守护入口（精确版本以 `Cargo.toml` 与 `web/package.json` 为准）。

## 1. 项目定位

RustTavern 是面向多端客户端的高性能 Rust HTTP 服务端 + 现代 React 19 WebUI：

- **零旧前端包袱**：已彻底退役旧 SillyTavern jQuery 前端与 `/__tt/invoke` RPC 适配层，全部能力统一通过 `/api/v1/*` REST & SSE 门面提供。
- **原位数据兼容**：完整保留 SillyTavern 磁盘数据格式（PNG 角色卡、JSONL 聊天、世界书、预设、快捷回复、`settings.json`），可直接沿用现有数据目录。
- **后端重计算、前端轻量渲染**：Prompt 组装、世界书激活、正则管线、宏展开、Markdown 安全渲染与分词计数均在 Rust 后端完成；前端状态栏保留同源无沙箱 `<iframe>` 完整 JS 运行时以兼容酒馆助手生态。

## 2. 基础运行栈

| 层级 | 核心技术 |
| --- | --- |
| **Rust 后端** | Rust stable / edition 2024、Cargo workspace（12 crate）、`axum 0.8`、`tower` / `tower-http`、`tokio`、`clap`、`serde` / `serde_json` / `serde_yaml`、`reqwest`、`miktik`、`tracing`、`thiserror`、`ts-rs` |
| **React WebUI (`web/`)** | React 19、TypeScript `strict`、Vite 8、Tailwind CSS v4、TanStack Query v5、TanStack Virtual、Zustand、Zod、KaTeX、Mermaid、Vitest + Testing Library |
| **原生客户端 (`clients/`)** | Desktop（Rust GPUI）、Android（Kotlin Jetpack Compose），与 WebUI 共享 `/api/v1` 契约 |
| **胶水脚本与工具链** | Node.js `>=22.12.0`（纯 `.mjs` ESM）、`pnpm`、`colab-build`（云端增量 Rust 编译/测试） |

## 3. 后端架构（Clean Architecture）

依赖方向严格单向：`rusttavern`（HTTP 宿主）→ `tt-application`（用例编排）→ `tt-ports`（端口 Trait）→ `tt-contracts` → `tt-domain`（零 IO 纯模型）；各 `tt-adapter-*` 实现 `tt-ports`。

- `server/api/*.rs` 保持薄 HTTP 适配层，严禁出现 `std::fs::` / `tokio::fs::` 直接磁盘 IO（由硬护栏阻断）。
- 错误统一经 `DomainError` → `ApplicationError` → `ApiError`（线协议 `{"error":{"code","message"}}`）。
- 详细边界与模块清单见 [BackendStructure.md](BackendStructure.md)。

## 4. 前后端通信与类型安全

- **统一门面**：86 条 `/api/v1/*` JSON 与 SSE 路由（含 gzip 压缩、IP 白名单、CSRF `x-tt-invoke: 1` 头与可选 Basic Auth），详见 [../api/v1.md](../api/v1.md)。
- **自动类型同步**：Rust `ts-rs` 导出 207+ 类型至 `web/src/generated/`，前端严禁手写漂移 DTO。
- **跨层隔离**：Web 端严格遵守 FSD 五层依赖（`app → pages → features → entities → shared → generated`），`features` 间零直接 import，HTTP 请求仅经 `shared/api/` 与各 feature 的 `api.ts`。

## 5. 工程守护与验证入口

```bash
# Rust（经 colab-build 在云端执行，本机无本地 cargo）
colab-build run C:\code\RustTavern -- cargo clippy --workspace --all-targets -- -D warnings
colab-build run C:\code\RustTavern --no-sync -- cargo test --workspace

# Web 前端
pnpm --dir web run check

# 边界护栏与契约测试
pnpm run check:rust-boundaries
pnpm run check:logging-boundaries
pnpm run check:frontend
pnpm run test:contracts
```

- `scripts/check-rust-crate-boundaries.mjs`：硬护栏校验 crate 依赖方向与 `server/api/` 零直连 FS IO；软预警输出超长文件治理提示（非阻断）。
- `scripts/check-frontend-guardrails.mjs`：硬护栏校验 `web/src/` FSD 边界、请求出口与禁浏览器 Markdown/正则规则；软预警提示单文件超 250 行。
- `scripts/check-logging-boundaries.mjs`：守卫 `tracing` 统一日志边界。
- `scripts/api-v1-smoke.mjs`：对运行中服务端执行 115 项端到端 HTTP/SSE 冒烟校验。

## 6. 平台与分发

- 启动：`rusttavern(.exe) [--host 0.0.0.0] [--port 8000] [--data-root <dir>] [--resources <dir>] [--config <file>]`
- 打包：`scripts/build-server.mjs` 与 `scripts/pack-termux.mjs` 统一打包 `rusttavern` 二进制 + `web/dist` + `default/`。
- Linux 分发（APT / RPM / Nix）详见 [../state/LinuxRepository.md](../state/LinuxRepository.md)。
