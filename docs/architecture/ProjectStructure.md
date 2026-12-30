# RustTavern 项目结构

本文按目录说明仓库布局、职责边界与请求链路，便于快速定位代码。架构硬边界详见 [BackendStructure.md](BackendStructure.md) 与 [../frontend/REACT.md](../frontend/REACT.md)。

## 1. 顶层布局

| 路径 | 作用 |
| --- | --- |
| `Cargo.toml` / `Cargo.lock` | Rust workspace 根，统一管理 12 个后端 crate 与工作区依赖 |
| `crates/` | 全部 Rust 后端源码（Clean Architecture 单向依赖） |
| `web/` | React 19 + TypeScript + Vite 8 + Tailwind v4 WebUI（FSD 五层架构） |
| `clients/` | 原生客户端：`desktop/`（GPUI）与 `android/`（Kotlin Compose），共享 `/api/v1` 契约 |
| `default/` | 首次运行默认内容脚手架（`config.yaml` 模板、预设、默认角色卡，`build.rs` 依赖） |
| `resources/tokenizers/` | 随二进制内嵌的分词器资产（`claude.json.gz`） |
| `scripts/` | 纯 Node.js ESM（`.mjs`）构建、打包、契约导出与边界守护脚本 |
| `tests/` | 核心契约测试（`/api/v1` 路由一致性、正则 DTO、发布版本、黑杰克状态栏 15/15 自检） |
| `docs/` | 精简后的活文档（架构、`/api/v1` 契约、状态栏运行时、交接台账） |
| `packaging/`、`nix/`、`flake.nix` | Windows / Termux / Linux / Nix 打包与启动脚手架 |
| `.github/workflows/` | `ci.yml`、`release.yml`、`debug-build.yml`、`termux-dev.yml` |

## 2. Rust 后端 Workspace（12 个 Crate）

依赖方向严格由外向内，经 `scripts/check-rust-crate-boundaries.mjs` 强制检查：

| Crate | 职责 |
| --- | --- |
| `rusttavern` | HTTP 宿主层：Axum 0.8 路由（`server/router/`）、`/api/v1/*` 薄适配层（`server/api/`）、安全中间件（`server/security.rs`）、组合根（`app/`）与日志基础设施 |
| `tt-application` | 用例与业务编排：`generation`、`prompt_assembly`、`slash_command`、`world_info_activation`、`regex_service`、`message_renderer`、`backup_service`、`pi_extension_service`、`connection_profile_service`、`cherry_import`、`character_service`、`chat_service`、`settings_service` 等 |
| `tt-ports` | 仓储、存储、HTTP 网关与分词端口 Trait（含 `BackupStore`、`PiExtensionStore`） |
| `tt-contracts` | 跨 crate DTO、事件与可观测性契约 |
| `tt-domain` | 零 IO 纯领域模型、文件名安全规则、骰子引擎与 `DomainError` |
| `tt-adapter-storage-core` | 聊天 JSONL、设置、密钥、快捷回复、冷备份与 Pi 扩展磁盘实现 |
| `tt-adapter-storage-userdata` | 角色卡 PNG metadata、世界书、预设磁盘实现 |
| `tt-adapter-media` | 头像、背景、缩略图缓存与 Host Resource 媒体服务 |
| `tt-adapter-provider-http` | OpenAI / OpenAI Responses / Claude Messages / Gemini Interactions HTTP Provider 实现 |
| `tt-adapter-http` | 共享 HTTP client pool 与代理配置 |
| `tt-adapter-render` | 服务端安全 Markdown / HTML 渲染适配器 |
| `tt-adapter-tokenization` | `miktik` 分词器实现与显式回退估算 |

## 3. 请求与数据链路

```text
web/ (React 19) / clients/desktop (GPUI) / clients/android (Compose)
  -> HTTP JSON / SSE (/api/v1/*, 带 x-tt-invoke: 1 CSRF 头)
  -> crates/rusttavern/src/server/router/  (安全中间件 + gzip + 路由分发 + web/dist 静态托管)
  -> crates/rusttavern/src/server/api/*    (薄 HTTP 适配层，零直接 FS IO)
  -> crates/tt-application/src/services/*  (业务编排、Prompt 组装、正则、渲染、生成状态机)
  -> crates/tt-ports/src/*                 (端口 Trait)
  -> crates/tt-adapter-*                   (磁盘 IO、Provider HTTP、渲染、分词)
```

- 健康检查端点：`GET /api/v1/health`
- 媒体资源端点：`/thumbnail`、`/characters/{*path}`、`/User Avatars/{*path}`、`/backgrounds/{*path}` 等
- 跨端类型同步：`crates/rusttavern/src/server/api/bindings.rs` 经 `ts-rs` 导出至 `web/src/generated/`（只读，禁止手改）

## 4. React 19 前端（`web/`）

采用 Feature-Sliced Design（FSD）五层硬边界（`app -> pages -> features -> entities -> shared -> generated`），详见 [../frontend/REACT.md](../frontend/REACT.md)。

- 状态栏运行时位于 `web/src/features/statusbar/`，以同源无沙箱 `<iframe>` 完整执行角色卡脚本并兼容酒馆助手 JS-Slash-Runner API。
- 正则、Markdown 渲染与 Prompt 组装均由 Rust 后端执行。

## 5. 数据根布局（ST 原位兼容）

默认位于可执行文件旁 `data/`（可用 `--data-root` 或 `config.yaml` 覆盖）：

```text
data/
├── default-user/
│   ├── characters/          # PNG 角色卡（V1/V2 metadata）
│   ├── chats/               # JSONL 聊天记录
│   ├── worlds/              # 世界书 JSON
│   ├── backups/             # 聊天 / 角色卡 / 设置冷备份
│   ├── settings.json        # ST 兼容设置（扩展字段位于 xTauritavern）
│   └── tauritavern-settings.json
└── _tauritavern/
    └── pi-extensions/       # 原生 Pi 单文件 JS 微扩展与注册表
```

## 6. 测试与工程守护

- **Rust（经 `colab-build` 在云端增量执行）**：`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、`export_bindings_v1`。
- **Web 前端**：`pnpm --dir web run check`（`tsc --noEmit` + Vitest + Vite build）。
- **边界与契约**：`pnpm run check:rust-boundaries`、`pnpm run check:logging-boundaries`、`pnpm run check:frontend`、`pnpm run test:contracts`。
- **实时冒烟**：`node scripts/api-v1-smoke.mjs --base http://127.0.0.1:<port>`。
