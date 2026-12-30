# RustTavern 后端结构

本文档说明 RustTavern Rust 后端的 **Clean Architecture 原则、workspace crate 边界、依赖方向和代码落点**。

它不是 API 命令清单，也不是专题实现百科。具体 API 参考 `docs/api/`，当前实现快照参考 `docs/state/`，前端宿主契约参考 `docs/architecture/FrontendHostContract.md`。

## 1. 最高约束：Clean Architecture

Clean Architecture 是 RustTavern 后端最重要的长期约束。它不是一组漂亮的目录名，而是一条依赖规则：

> 越稳定、越靠近业务语义的代码越靠内；越依赖框架、文件系统、网络、平台 API 的代码越靠外；源码依赖只能从外层指向内层。

在本项目里，这条规则有几个直接含义：

- 领域模型和纯规则不能知道 HTTP 服务器框架、文件系统、async runtime 或 repository。
- 用例可以表达“我需要某种外部能力”，但不能依赖具体实现。
- 具体 IO、文件格式、网络请求、ZIP、PNG、tokenizer、sync runtime 都是外层细节。
- host 可以知道所有实现，因为它负责启动和装配；但这种知识必须停留在 composition root 附近。
- 浏览器可观察的 SillyTavern 兼容语义是外部契约，不能被 Rust 内部分层命名替代。

因此，本项目的 Clean Architecture 不是靠约定俗成维护，而是被 Cargo workspace 和 `scripts/check-rust-crate-boundaries.mjs` 物理化、自动化地守住。

## 2. 从原则到 crate

当前 workspace crate 拆分，就是 Clean Architecture 的物理边界。理解这些 crate 时，不要先问“这个文件技术上用什么实现”，而要先问“这段代码属于哪一类变化原因”。

| Clean Architecture 概念 | 当前落点 | 稳定职责 | 不应承担 |
| --- | --- | --- | --- |
| Entities / 领域核心 | `tt-domain` | 领域模型、值对象、领域错误、纯规则、纯文本/JSON 工具 | repository trait、async runtime、文件系统、网络、HTTP 服务器框架 |
| Cross-crate contracts | `tt-contracts` | 跨 crate DTO、事件、payload、observability、通用值契约 | concrete IO、application service、HTTP 服务器框架 |
| Application ports | `tt-ports` | repository trait、gateway trait、event sink、runtime port、Host Resource opened-source port | concrete adapter、reqwest/axum/image/zip 实现 |
| Use cases | `tt-application` | service、use case、job coordinator、策略编排 | axum、adapter、reqwest、具体 tokenizer、文件格式实现 |
| Interface adapters | `tt-adapter-*` | HTTP-free 的具体 IO、运行时、持久化、文件格式、外部系统访问 | application service、host glue |
| Frameworks / Drivers | `rusttavern` | axum HTTP server、commands、composition root、host-bound infrastructure | 领域规则、用例实现、adapter repository |

这里有两个容易混淆但很关键的点：

- `tt-domain` 不定义 repository trait。repository 是用例对外部世界的需求，属于 port，不属于领域实体本身。
- `tt-adapter-*` 不是“比 application 更核心”的代码。它们可能很复杂，但复杂不等于内层。只要依赖文件系统、网络、第三方格式或运行时细节，就属于外层。

## 3. Workspace 总览

workspace 根目录是 `Cargo.toml`，默认 member 是 `crates/rusttavern`。

```text

├── Cargo.toml
├── Cargo.lock
├── resources/
└── crates/
    ├── rusttavern
    ├── tt-domain
    ├── tt-contracts
    ├── tt-ports
    ├── tt-application
    ├── tt-adapter-http
    ├── tt-adapter-provider-http
    ├── tt-adapter-tokenization
    ├── tt-adapter-storage-core
    ├── tt-adapter-storage-userdata
    └── tt-adapter-media
```

当前 host 不再承载所有后端实现；用例、端口、契约、领域和具体 adapter 已经被拆成独立 Cargo crate。后续维护重点不是继续追求更多 crate，而是避免边界回流，确保每个新增能力都落在正确变化轴上。

| crate | 当前职责 |
| --- | --- |
| `rusttavern` | HTTP server host（axum）、`/api/v1` 薄 HTTP 适配层（`server/api/`）、composition root、host-bound infrastructure |
| `tt-domain` | 领域模型、值对象、领域错误、纯规则 |
| `tt-contracts` | DTO、事件、payload、通用值契约、observability contract |
| `tt-ports` | repository / gateway / runtime trait、Host Resource opened-source port |
| `tt-application` | 用例服务、业务编排、任务协调、policy 执行 |
| `tt-adapter-http` | 共享 HTTP client pool/profile/helper |
| `tt-adapter-provider-http` | LLM、SD、Translate、TTS、provider metadata 的 HTTP repository |
| `tt-adapter-tokenization` | tokenizer concrete repository |
| `tt-adapter-storage-core` | `DataDirectory`、基础文件系统 helper、chat/settings/user/theme/secret/quick reply/prompt cache/asset/llm connection/pi-extension store |
| `tt-adapter-storage-userdata` | character、world info、agent workspace、agent profile、skill local package store、PNG card metadata |
| `tt-adapter-media` | avatar/background/user media/image metadata、browser-visible host resource file store |

## 4. 依赖方向

箭头表示 Rust crate 依赖方向。它们应当始终指向更内层、更稳定的策略或契约。

```mermaid
flowchart TB
    host["rusttavern<br/>HTTP host / commands / composition root"]
    adapters["tt-adapter-*<br/>concrete IO / runtime / file formats"]
    application["tt-application<br/>use cases / services / policies"]
    ports["tt-ports<br/>ports required by use cases"]
    contracts["tt-contracts<br/>DTO / events / payloads"]
    domain["tt-domain<br/>models / errors / pure rules"]

    host --> application
    host --> adapters
    application --> ports
    application -. may use .-> contracts
    application -. may use .-> domain
    adapters --> ports
    adapters -. may use .-> contracts
    adapters -. may use .-> domain
    ports --> contracts
    contracts --> domain
```

当前允许少量 adapter helper 关系：

```text
tt-adapter-provider-http    -> tt-adapter-http
tt-adapter-tokenization     -> tt-adapter-http
tt-adapter-storage-userdata -> tt-adapter-storage-core
tt-adapter-media            -> tt-adapter-storage-core
```

禁止方向：

- `tt-domain` 不依赖 `tt-ports`、`tt-contracts`、adapter、HTTP 服务器框架、网络或文件系统。
- `tt-contracts` 不依赖 `tt-ports`、`tt-application`、adapter 或 HTTP 服务器框架。
- `tt-ports` 不依赖 adapter、HTTP 服务器框架、网络/文件系统具体实现。
- `tt-application` 不依赖任何 `tt-adapter-*`、`rusttavern`、`reqwest`、`axum`、`zip`、`image`。
- 任何 `tt-adapter-*` 不依赖 `tt-application` 或 `rusttavern`。
- host 的 `infrastructure` 不下沉为 application 或 adapter 的隐式依赖；具体服务装配集中在 `app/composition`。

如果新增代码需要违反这些方向，通常不是边界脚本太严格，而是抽象落点还没有想清楚。

## 5. 上游兼容契约

RustTavern 不复刻 SillyTavern 1.18.0 的 Node/Express 实现细节。它复刻的是上游前端、扩展、脚本和角色卡能观察到的契约：

- 同源 URL、HTTP method、状态码、请求体解析、JSON/text/stream 响应形状。
- 上传字段名和资源路径，例如 `/characters/*`、`/User Avatars/*`、`/backgrounds/*`、`/assets/*`、`/user/images/*`、`/user/files/*`、`/scripts/extensions/third-party/*`。
- 聊天 JSONL、角色卡 PNG metadata、世界书、预设、主题、用户目录等文件布局。
- 上游 `eventSource` 事件语义，例如生成、World Info、stream token、tool call 相关事件。

Rust handler、stream/channel、repository/service 分层是内部实现，不是第三方稳定 API。

旧 SillyTavern 浏览器前端已彻底退役（旧前端目录、旧 invoke 通道与旧路由均已删除）。当前唯一前端是 `web/`（React 19），所有流量走 `/api/v1/*` 与 host resource 路由：

```text
React web frontend (web/) / native clients (clients/)
  -> same-origin fetch / SSE
  -> /api/v1/* 或 host resource 路由
  -> rusttavern server/api（薄 HTTP 适配层）
  -> tt-application service
  -> tt-ports trait
  -> tt-adapter-* concrete implementation
```

保留的上游兼容契约是**磁盘数据格式**（PNG 角色卡、JSONL 聊天、`settings.json`、预设、世界书、QuickReplies）与**状态栏运行时**（`web/` 内 JS-Slash-Runner 兼容层），不是旧前端代码路径。

## 6. Host 边界

`rusttavern` 是最外层 host crate。它可以知道所有 concrete implementation，但只应在明确边界处使用它们。

主要目录：

```text
crates/rusttavern/src/
├── lib.rs                 # host lib entry，只转入 server::run()
├── main.rs                # server entry（rusttavern_lib::run()）
├── server/                # axum HTTP 服务器：run/config/router/api/events/stream/security/host_resources/web_resources
├── app/                   # composition root、AppState、EventBus、startup profile
└── infrastructure/        # host-bound infrastructure（logging/paths/bundled resources）
```

### 6.1 HTTP server shell

`server/*` 是 axum HTTP 服务器：

- `server/mod.rs`：`run()` 入口——CLI（clap）→ config 合并 → runtime paths → logging → 初始化 → 路由装配 → `axum::serve`（graceful shutdown，Ctrl-C/SIGTERM）。
- `server/config.rs`：CLI + `config.yaml` 合并；`--host/--port/--data-root/--config/--resources/--web-root` 等。
- `server/router.rs`：路由表——`/api/v1/*`（REST & SSE）、`/api/{*path}` 统一 JSON 404、host resource 路由、静态 React 前端 + SPA fallback。
- `server/api/`：`/api/v1/*` 薄 HTTP 适配层（见 §6.4）。
- `server/events.rs`：broadcast → SSE 事件流；`server/stream.rs`：流式 Channel 替代（StreamRegistry/StreamSink）。
- `server/security.rs`：认证（basic/session cookie）、IP/CIDR 白名单、CSRF 头强制。
- `server/host_resources.rs`：浏览器可见资源的 HTTP 适配；`server/web_resources.rs`：静态前端资源服务。

这里可以触碰 `axum`、tokio、HTTP 语义、platform API。这里不写业务用例。

### 6.2 Composition root

`app/composition/*` 是唯一可以同时知道 application service 与 concrete adapter 的地方。

维护规则：

- HTTP handler 不直接构造 repository，也不直接触碰磁盘。
- service 不直接构造 concrete adapter。
- adapter 不调用 application service。
- `AppState` 只持有长期运行的 service 包、lifecycle handle 和启动期策略快照，不作为全局 service locator 下沉到 application 或 adapter。

### 6.3 Host-bound infrastructure

只有确实依赖 HTTP server、bundled resources、runtime path、平台 API 或 host lifecycle 的代码才留在 `rusttavern/src/infrastructure`。

当前合理留在 host 的例子：

- runtime path 和数据目录选择引导配置。
- bundled resource 读取（exe 相对目录解析）。
- logging / Dev observability。
- `file_content_repository` 与 `file_preset_repository`，因为它们仍依赖 packaged default content / bundled resources。
- 小型 host-bound API glue，例如更新检查和外部导入下载器。

新的 HTTP-free repository 不应再放回 host infrastructure。

### 6.4 Thin HTTP adapter（`server/api/`）

`crates/rusttavern/src/server/api/` 是严格的薄 HTTP 适配层：

- 只做提取器解析、鉴权、调用 `tt-application` 服务、映射 `ApiError` 与 JSON/SSE 响应。
- **非测试代码 0 处直接 `std::fs` / `tokio::fs` IO**（`scripts/check-rust-crate-boundaries.mjs` 守卫，`--strict-api-io` 可升级为硬失败）；所有磁盘读写经 `tt-application` service + `tt-ports` + `tt-adapter-*`。
- `AppState` 与 `ServerState` 均不向 HTTP handler 暴露 `data_root` 或 `HostHandles`。
- 从 handler 抽出的应用服务与存储端口包括：`BackupStore` / `FileBackupStore` / `BackupService`、`PiExtensionStore` / `FilePiExtensionStore` / `PiExtensionService`、`ConnectionProfileService`、`cherry_import`、`chat_api_helpers`、`interactive_cards`、`prompt_assembly/{inspect,breakdown}`。

## 7. Adapter 边界

adapter 是外层细节，但不是可以任意堆放的 common bucket。一个 adapter crate 应当对应一个清晰的 bounded context 或一组稳定变化原因。

当前实践：

- `tt-adapter-storage-core` 只承载基础 data root 能力和较底层的文件系统 helper。它不是“所有文件仓储”的新大桶。
- `tt-adapter-storage-userdata` 承载长期用户数据仓储，例如角色卡、世界书、Agent workspace/profile、Skill package。它关心 data root / user data 语义，而不是泛泛的“文件”。
- `tt-adapter-media` 承载浏览器可见的 avatar/background/user media 资源契约。
- `tt-adapter-provider-http` 和 `tt-adapter-tokenization` 可以复用 `tt-adapter-http`，但 provider 规则不能下沉到通用 HTTP helper。

如果一个新 adapter 只是为了两个调用点提前抽象，先不要建 crate。等它有明确 bounded context、独立依赖成本或稳定变化原因时再拆。

## 8. HTTP API 边界（`server/api/`）

`server/api/` 是 `/api/v1` REST & SSE 的唯一 HTTP 分发边界（旧 `presentation` command 层与旧 invoke 通道已删除）。

规则：

- 路由表集中在 `server/api/mod.rs` 的 `routes()`，由契约测试与 `docs/api/v1.md` 对齐。
- handler 只做参数/提取器解析、鉴权、policy gate、错误映射与 service 调用，不写业务流程，不做磁盘 IO。
- 生成流走 `GET /api/v1/stream/{generation_id}`，跨端事件走 `GET /api/v1/events`（SSE，支持 `Last-Event-ID` / `since_revision` 重放与 `resync`）。
- 浏览器子资源通过真实可加载的 URL/Response 语义提供（host resource 路由），不用 IPC/base64 假装资源加载。

## 9. 代码落点决策表

| 需求 | 放置位置 | 注意 |
| --- | --- | --- |
| 新领域模型、值对象、纯验证 | `tt-domain` | 不引入 async、IO、repository trait |
| 新跨 crate payload/event/DTO | `tt-contracts` | 只放契约，不放 service |
| 新 repository/gateway/runtime trait | `tt-ports` | trait 面向 application；具体实现不在这里 |
| 新用例、业务编排、job coordinator | `tt-application` | 依赖 port，不依赖 adapter |
| 新 `/api/v1` handler | `rusttavern/src/server/api` | 薄 HTTP 适配，调 service，不直接操作仓储或磁盘 |
| 新 service/adapter 装配 | `rusttavern/src/app/composition` | 显式构造，避免 DI 容器或自动注册魔法 |
| 需要 HTTP server / platform API | `rusttavern/src/server`、`app` 或 `infrastructure` | 不下沉到 adapter |
| data root/default-user 的基础文件仓储 | `tt-adapter-storage-core` | chat/settings/user/theme/secret 等基础存储 |
| 角色卡、世界书、Agent workspace/profile、Skill package | `tt-adapter-storage-userdata` | skill 是 local package store，不是普通 JSON repo |
| avatar/background/user media/host resource 文件读取 | `tt-adapter-media` | 保持浏览器资源契约 |
| LLM/SD/Translate/TTS/provider metadata HTTP | `tt-adapter-provider-http` | 复用 `tt-adapter-http` |
| 通用 HTTP pool/profile/helper | `tt-adapter-http` | 不放 provider 业务规则 |

## 10. 添加后端能力的最小流程

新增能力时，先从契约和变化原因出发，再决定文件位置：

1. 判断这是上游兼容行为，还是 RustTavern 新能力。
2. 上游兼容行为保持 `/api/*`、资源路径、stream 和事件语义。
3. 新能力优先走 `window.__RUSTTAVERN__.api.*`。
4. 如有新业务概念，先放 `tt-domain`。
5. 如有外部 IO 或持久化边界，在 `tt-ports` 定义最小 trait。
6. 在 `tt-application` 写 service/use case。
7. 在合适的 `tt-adapter-*` 写 concrete implementation。
8. 在 `rusttavern/src/app/composition` 装配。
9. 在 `rusttavern/src/server/api` 增加薄 HTTP handler，并在 `routes()` 注册。
10. 在 `web/`（或原生客户端）接入，必要时导出 ts-rs 类型。
11. 更新 `docs/api/v1.md`、契约测试与 guard。

如果一个新抽象只有一个实现，先不要加。Rust 项目里显式构造通常比通用 DI、factory、inventory/linkme 更容易维护。

## 11. 数据目录与文件布局

数据目录布局是 SillyTavern 兼容契约的一部分。目录名大小写和空格不能随意改，例如：

- `default-user`
- `characters`
- `chats`
- `group chats`
- `User Avatars`
- `QuickReplies`
- `OpenAI Settings`
- `TextGen Settings`

RustTavern 私有状态放在 `_tauritavern` 下，例如 agent workspace、agent profiles、skills、prompt cache、pi-extensions、LLM connections。

权威代码入口：

- `crates/tt-adapter-storage-core/src/file_system.rs`
- `crates/tt-domain/src/models/user_directory.rs`
- 数据目录选择现状见 `docs/state/DataDirectorySelection.md`

## 12. 专题文档导航

`BackendStructure.md` 只保留总边界。细节进入专题文档：

| 主题 | 文档 |
| --- | --- |
| 前端 Host ABI、请求拦截、资源契约 | `docs/architecture/FrontendHostContract.md` |
| 前端集成结构 | `docs/architecture/FrontendGuide.md` |
| 扩展作者 API | `docs/api/README.md` |
| Chat payload（完整历史、原子提交、只读分页） | `docs/contracts/ChatPayload.md` |
| 媒体 Range / browser resource contract | `docs/contracts/MediaAssetContract.md` |
| Logging / Dev observability | `docs/state/LoggingObservability.md` |
| Native provider API formats | `docs/state/NativeApiFormats.md` |

## 13. 验证

架构边界变更至少运行：

```bash
pnpm run check:rust-boundaries
```

按影响面追加：

```bash
pnpm run test:rust
pnpm run check:rust:dev
cargo test --manifest-path Cargo.toml -p <affected-crate> <focused-test>
```

涉及前端 route shim、Host ABI 或资源端点时，还要运行前端 contract/guard：

```bash
pnpm run check:frontend
pnpm run check:types
pnpm run test:contracts
```

## 14. 常见误区

- 不要把 Clean Architecture 理解成“多建几层目录”。真正的边界是依赖方向和变化原因。
- 不要把 repository trait 放回 `tt-domain`。
- 不要让 `tt-application` 依赖 concrete adapter。
- 不要让 adapter 依赖 `rusttavern` 或 `AppState`。
- 不要在 `server/api/` handler 里直接写 `std::fs` / `tokio::fs` 或业务流程。
- 不要把 HTTP-free 文件仓储塞回 host infrastructure。
- 不要把 `tt-adapter-storage-core` 变成新的 common 大桶。
- 不要用 IPC/base64 替代浏览器原生子资源语义。
- 不要静默降级上游契约。字段无法保真、provider metadata 无法表达、目录状态不可恢复时，应显式失败。
