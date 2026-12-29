<div align="center">

# RustTavern

[![CI](https://github.com/1872368714987198237/RustTavern/actions/workflows/ci.yml/badge.svg)](https://github.com/1872368714987198237/RustTavern/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/1872368714987198237/RustTavern)](https://github.com/1872368714987198237/RustTavern/releases)
[![License](https://img.shields.io/github/license/1872368714987198237/RustTavern)](LICENSE)

**简体中文** · [English](README.en.md)

</div>

> [!NOTE]
> `main` 与 `dev` 分支已同步至 **`v2.3.0`（Phase 1–6）**：**Phase 1（后端瘦身）+ Phase 2（全量 Rust `/api/v1` 核心引擎）+ Phase 3（React 19 TypeScript 新前端与状态栏运行时）+ Phase 4（Wave A–D：日常可用性闭环、Pi 式轻量反应式对话内核、SillyTavern/Cherry Studio 深度功能与零 WebView 原生双端升级）+ Phase 5（B/S + Thin-Client 收官，`v2.2.0`：Cherry Studio 导入、多端无冲突同步、冷备份与一键回滚、可控自动重试、自动保存预设工坊、5 标签 Prompt/Payload 检查器与 GPUI / Compose 原生客户端）+ Phase 6（Power-User 深度升级，`v2.3.0`：断线重连环形重放与重启后游标超前 `resync`、跨设备流式跟随、目标级增量刷新、API gzip、聊天乐观锁 409 冲突 UI、`tail`/`before` 分页与稳定 `message_id`、逐消息检查点分支、角色/聊天级 Prompt 覆盖、Cherry Studio `topic_id` 去重、原生状态卡片 API、GPUI / Android 消息操作与 5 标签 Prompt 检查器、预设工坊上下文预算条与实时世界书预览）**。新 WebUI 默认挂载在 `/`，旧 SillyTavern 前端在过渡期内保留于 `/legacy` 与 `/__tt/invoke`。设计与演进记录见 [`docs/plan/rewrite.md`](docs/plan/rewrite.md)、[`docs/plan/phase2-worklog.md`](docs/plan/phase2-worklog.md) 与 [`docs/plan/ledger.json`](docs/plan/ledger.json)。

**RustTavern** 是一个面向纯对话与互动叙事体验（替代 SillyTavern / Cherry Studio / RikkaHub）的高性能本地 AI 对话平台：
**全部重计算（正则、Markdown 渲染与净化、宏求值、世界书激活、Prompt 组装与 Token 预算校准、多轮流式工具环、D&D/COC 骰子与 BM25 长对话检索、生成状态机、SSE 流式重放、Slash 命令）全部下沉至单个 Rust 二进制后端**，**前端仅负责交互、可视化与 H5 小游戏/单文件 JS 扩展宿主**（React 19 + TypeScript 严格模式），并附带零 WebView 原生客户端（Windows 纯 Rust **Zed GPUI (`gpui 0.3.0`) + Longbridge `gpui-kit 1.1.0`** + Android / 鸿蒙 4.2 Jetpack Compose）。

## 核心特性

- **纯二进制 Rust 后端（All-in Backend）** —— 基于 axum + tokio + mimalloc 的单二进制 HTTP 服务，部署期不需要 Node.js 运行时。12 个 Clean Architecture crate 严格单向依赖，支持 4 种 Custom API 格式（OpenAI / Claude / Google / Custom）与多连接档案 / 安全密钥库 / 远端模型拉取测活。
- **完整服务端对话引擎（`/api/v1` REST + SSE，86 条 `/api/v1` 路由、208 个 `ts-rs` 导出类型）**：
  - 四级作用域正则引擎（全局 / 角色 / 预设 / 聊天，`regress` 兼容 JS 正则）
  - `comrak` + `ammonia` 服务端 Markdown 渲染与 HTML 净化（保留状态栏 HTML 代码块标记）
  - 完整宏求值器、世界书激活、服务端 Prompt 组装、Token 占比拆分与按连接校准
  - 多模态图片/文本附件透传（兼容 OpenAI / Claude / Gemini）与「纯助手 / 话题」模式
  - 无竞态 SSE 流式重放生成状态机（`normal` / `swipe` / `regenerate` / `continue` / `impersonate` / `branch` / 并发 `compare` 多模型并排对比）
  - 群聊 CRUD、快捷回复、跨聊天全文检索、角色卡新建与 JSON/PNG 导出、聊天级作者注
  - **100% SillyTavern 数据兼容 + Cherry Studio 导入**：`POST /api/v1/import/cherry-studio` 支持 v1.x / v0.x / 单文件 / Markdown，保留推理内容，WebUI 提供 dry-run 预览模态框
  - **多端无冲突同步与断线续传**：`X-RT-Client-Id` 客户端标识、无冲突 `PATCH /api/v1/settings`、`/api/v1/events` SSE 以 `id: <revision>` 推送 `resource_changed`，支持 `Last-Event-ID` / `since_revision` 环形重放与 `resync`（服务重启后游标超前同样触发 `resync`）；`generation_started` 携带 `generation_id`，Web / GPUI / Android 可跨设备跟随同一流式生成；全量资源广播 + 目标级增量刷新；`/api/v1` JSON 响应支持 gzip
  - **乐观锁与长聊天分页**：`PUT /api/v1/chats/{character}/{file}` 支持 `base_hash` / `If-Match`（冲突返回 `409 conflict`，Web / GPUI / Android 均提供冲突提示与重载）；`GET` 支持 `?tail=&before=` 分页窗口与 `total_messages` / `offset` / `has_more`，每条消息带稳定 `message_id`
  - **逐消息检查点分支与 Prompt 覆盖**：`POST /api/v1/chats/checkpoint` 回滚到任意消息并自动另存兄弟分支文件；角色卡 / 聊天级 `prompt_overrides` 逐条开关预设 Prompt 条目（不改写预设文件）；Cherry Studio 导入按 `topic_id` 去重
  - **原生状态卡片**：`GET /api/v1/interactive/cards` 把聊天互动状态映射为原生卡片（`WidgetStateCard` / 行 / 徽章 / 操作），GPUI 与 Android Compose 原生渲染
  - **SillyTavern 级冷备份与一键可视化回滚**：`/api/v1/backups*` 原子恢复 + 恢复前安全快照，WebUI / GPUI / Android 均提供「冷备份」抽屉
  - **可控自动重试**：`rusttavern_auto_retry` 设置支持 CJK 感知 `min_tokens`、`max_retries`、延迟/退避与可中止的 `retry_scheduled` SSE 倒计时
  - **5 标签 Prompt 与 Payload 检查器**：`编排时间线` / `预设条目激活` / `世界书命中` / `宏与正则效果` / `原始 API Payload`（脱敏线上 payload，全新安装回退默认 prompt 顺序）
  - 旧版自动更新器错误弹窗已移除；移动端输入法全选删除输入锁死已修复并补齐回归测试
- **Pi 式轻量反应式对话内核（Chat-First，非重型写代码 Agent）**：
  - **多轮流式微工具闭环**（支持内置 Rust 工具 + 宿主委托扩展工具）：内置 `roll_dice`（完整 D&D / COC 骰池、`kh/kl/dl/dh`、优势/劣势、爆炸骰、DC 与 COC 检定）、`get_state` / `update_state`（RFC 7396 合并与版本回滚）、`recall_chat`（纯 Rust 中英文 BM25 长对话检索）与 `calc`。
  - **状态栏 ↔ 对话双向事件桥**：H5 互动小游戏（21 点、扑克、麻将、回合制战斗等）通过 `RustTavern.reportEvent` 上报结果，自动同步结构化状态进 Prompt 的 `[实时状态与互动事件]`，默认以 `queue` 队列栏挂在输入框上方一键 **「让 TA 回应」**，也支持按单卡/小游戏切换防抖 `auto` 自动接话或 `silent` 静默同步。
  - **单文件 JS 扩展运行时（`/api/v1/extensions` + 浏览器热加载）**：支持 `export default function(pi)` 注册自定义工具、斜杠命令与事件钩子，随包内置 `21点荷官联动` 与 `D&D 跑团快检` 两个可编辑种子扩展。
- **React 19 + TypeScript 新前端（`web/`）** —— 融合 **猫箱** 沉浸式全屏立绘聊天、**Tavo** 结构与 **Cherry Studio / RikkaHub** 高效率纯对话体验（顶栏模型/预设/思考强度快切 Popover、`Ctrl+K` 全局命令面板、`/` Slash 自动补全、上下文 Token 占比条 + TTFT/tok/s 速率、多模型同题并排对比、跨聊天搜索、分支树抽屉、代码语法高亮、懒加载 Mermaid 图表与 KaTeX 数学公式、虚拟长列表与状态栏首屏拆包）。**2-Pane 自动保存预设工坊**（600ms 防抖整预设自动保存 + 切换/卸载 keepalive flush、拖拽与上下重排、快捷宏胶囊、采样标签页、上下文预算条与实时世界书激活预览）。Phase 6 新增聊天 409 冲突横幅、分页与逐消息检查点分支、角色/聊天级 Prompt 覆盖面板、Cherry 导入去重预览与目标级增量刷新。严格 FSD 五层架构，单文件 ≤ 250 行。
- **完整状态栏运行时（同源无沙箱 iframe）** —— 原生运行角色卡内 HTML/JS 状态栏与互动小游戏，兼容酒馆助手非 MVU 169 项 API，升级版 `黑杰克.json` 通过 **15 / 15 宿主自检** + 牌局结算实时联动「让 TA 回应」实机验收。
- **零 WebView 原生客户端（`clients/`）** —— 彻底绕开 Windows Electron 与鸿蒙 4.2 / Android 系统 WebView 卡顿发热：Windows 纯 Rust **Zed GPUI (`gpui 0.3.0`) + Longbridge `gpui-kit 1.1.0`** 客户端（[`clients/desktop/`](clients/desktop/)，Windows 走 **DirectX 11（非 Vulkan）**，严格 60Hz 零过度重绘、空闲 0% CPU、33ms 合流流式刷新、O(1) 存储消息高度缓存、Win32 DirectWrite 与 IME，支持快切模型、原生骰子/状态回滚、工具卡、冷备份抽屉，以及 Phase 6 消息操作、409 冲突栏、跨设备流跟随、原生状态卡片、5 标签 Prompt 检查器与 CJK 高度启发式）及 Android / 鸿蒙 4.2 零 WebView Kotlin Jetpack Compose 客户端（[`clients/android/`](clients/android/)，Phase 5 实时 SSE 同步、自动重试倒计时、冷备份 sheet，Phase 6 消息操作、409 冲突对话框、跨设备流跟随、原生状态卡片、Prompt 检查器与 Compose 性能缓存，已通过 Gradle 构建出 APK）。
- **SillyTavern 数据格式兼容 & 默认安全** —— 保持 `default-user`、`characters`、`chats`、`worlds`、`presets`、`QuickReplies` 等目录布局与 V2 角色卡兼容；默认仅监听 `127.0.0.1`，非回环地址强制要求 `basic` 认证或 `whitelist`。

## 快速开始

### 运行已编译服务

```bash
# 构建新 React 前端 + 启动 Rust 服务端（默认 http://127.0.0.1:8000）
cd web && pnpm install && pnpm run build && cd ..
cargo run --bin rusttavern -- --web-root ./web/dist
```

浏览器访问：
- `http://127.0.0.1:8000/` —— 新版 React 19 WebUI
- `http://127.0.0.1:8000/legacy` —— 过渡期旧版 SillyTavern WebUI

从 [Releases](https://github.com/1872368714987198237/RustTavern/releases) 下载的预编译包同样提供服务管理脚本：

| 脚本 | 平台 | 常用命令 |
| --- | --- | --- |
| `packaging/termux/start.sh` | Termux / Linux / macOS | `./start.sh start \| stop \| restart \| status \| health \| url \| logs [N]` |
| `packaging/windows/start.ps1` | Windows (PowerShell) | `.\start.ps1 start \| stop \| restart \| status \| health \| url \| logs [N]` |
| `packaging/windows/start.cmd` | Windows (cmd) | 与 `start.ps1` 一致 |

环境变量覆盖（单次生效）：`TT_HOST=0.0.0.0`、`TT_PORT=9000`、`TT_DATA_ROOT=/srv/tt`。

## 命令行参数

```bash
rusttavern [--host 127.0.0.1] [--port 8000] [--data-root <dir>] [--config <file>] [--resources <dir>] [--web-root <dir>] [--no-open-browser]
```

| 参数 | 说明 |
| --- | --- |
| `--host` | 监听地址，默认 `127.0.0.1` |
| `--port` | 监听端口，默认 `8000` |
| `--data-root` | 数据目录，优先级高于 `config.yaml` 的 `dataRoot` |
| `--config` | 配置文件路径，默认 `<可执行文件目录>/config.yaml` |
| `--resources` | 资源根目录（包含 `default/` 与旧前端模板） |
| `--web-root` | 新前端静态构建目录（默认自动探测 `web/dist`，缺失时回退旧前端 `src/`） |
| `--no-open-browser` | 启动时不自动打开浏览器（服务化部署/移动端用） |

## 配置

首次启动自动生成 `config.yaml`：

| 字段 | 含义 |
| --- | --- |
| `listen.host` / `listen.port` | 监听地址与端口（默认 `127.0.0.1:8000`） |
| `dataRoot` | 数据目录（默认 `<可执行文件目录>/data`；被 `--data-root` 覆盖） |
| `autoOpenBrowser` | 启动时是否自动打开浏览器 |
| `security.authMode` | `basic` 启用用户名/密码认证，或 `none` |
| `security.username` / `security.password` | `authMode: basic` 的凭据 |
| `security.whitelist` | 允许连接的地址列表，支持单 IP、CIDR 与 `192.168.1.*` 通配写法 |

> [!IMPORTANT]
> 绑定非回环地址时至少要配置 `authMode: basic` 或 `whitelist`，否则服务器拒绝启动（fail-fast）。公网部署请在前面加 HTTPS 反向代理。

## 构建与验证

**前置要求**：Rust stable（edition 2024，含 clippy）· Node.js 22+ · pnpm

```bash
# 安装根目录与新前端依赖
pnpm install
pnpm --dir web install

# 后端编译、静态检查与全量测试
cargo clippy --workspace --all-targets --keep-going -- -D warnings
cargo test --workspace --no-fail-fast

# 新 React 前端类型检查、单测与生产构建
pnpm --dir web exec tsc --noEmit
pnpm --dir web exec vitest run
pnpm --dir web run build

# 全量工程门禁（前端 FSD 护栏 + 类型 + 日志边界 + Rust crate 边界 + 契约测试 + clippy）
pnpm run check
pnpm run check:ts-bindings
node --test tests/statusbar-blackjack-fixture.test.mjs

# 对运行中的真实服务跑 /api/v1 端到端冒烟测试
node scripts/api-v1-smoke.mjs --base http://127.0.0.1:8000
```

桌面纯 Rust 原生客户端（独立 Cargo 工程，不进入根 workspace）：

```bash
cargo test --manifest-path clients/desktop/Cargo.toml
cargo run --manifest-path clients/desktop/Cargo.toml
```

`v2.3.0` 验证指标：**86 条 `/api/v1` 路由 · 208 个 `ts-rs` 生成类型 · 1,222+ Rust 测试 · 620 契约测试 · 370 Vitest 前端测试 · 75 项 GPUI 桌面端测试 · 115/115 真实 `/api/v1` 冒烟检查 · 0 浏览器控制台/页面错误**；实测 OpenKodo DeepSeek 跨设备流式跟随与 Cherry Studio 导入；GLM-5.4 异构审计通过并修复 P1（服务重启后游标超前触发 `resync`）；全部 5 个平台二进制/APK（Windows x64 / Linux x64 / macOS arm64 / Termux Android arm64 / Android APK）云端编译并发布于 GitHub Release `v2.3.0`。

## 数据与兼容性

数据兼容的目标是**用户数据与外部接口可观察的 SillyTavern 语义**。RustTavern 私有状态存放在数据根目录下的 `_tauritavern/`。

> [!NOTE]
> **关于仓库里刻意保留的 `tauritavern` 命名**：RustTavern 继承自上游 SillyTavern 与早期 TauriTavern。为保证既有用户的磁盘格式向后兼容，以下契约名称刻意保留：
> `_tauritavern/`、`tauritavern-settings.json`、`data.extensions.tauritavern`、`extra.tauritavern`、`SILLYTAVERN_*`。

## 项目结构

```text
RustTavern/
├── Cargo.toml                    # Rust workspace 根（12 个成员 crate）
├── package.json                  # 根工具链、ts-rs 绑定导出/校验与工程门禁脚本
├── crates/                       # Clean Architecture Rust 后端
├── web/                          # React 19 + TypeScript + Vite + Tailwind v4 新前端（FSD 五层）
│   └── src/
│       ├── app/                  # 入口、路由、QueryClient、主题与错误边界
│       ├── pages/                # 路由级页面（Chat / Characters / Studio / Connections / Settings）
│       ├── features/             # 互斥业务切片（含 statusbar 状态栏运行时）
│       ├── entities/             # 跨特性领域视图与查询键
│       ├── shared/               # API/SSE 客户端、设计系统、Zustand 细粒度 store
│       └── generated/            # ts-rs 从 Rust 自动导出的 208 个 /api/v1 类型
├── clients/
│   ├── desktop/                  # Windows/Linux 零 WebView 纯 Rust (Zed GPUI + gpui-kit) 客户端
│   └── android/                  # Android / 鸿蒙 4.2 零 WebView Kotlin Jetpack Compose 客户端
├── src/                          # 过渡期旧版 SillyTavern 前端（挂载于 /legacy）
├── default/                      # 首次运行脚手架（默认角色、预设、主题、配置模板）
├── resources/                    # 随二进制分发资源（Claude tokenizer）
├── scripts/                      # 工程守护、ts-rs 导出/漂移校验、/api/v1 冒烟与打包脚本
├── tests/                        # 契约测试与黑杰克状态栏夹具测试
└── docs/                         # 架构、API v1 规范、React 手册、状态栏运行时与重构计划
```

后端 12 个 crate 依赖严格由外向内（`scripts/check-rust-crate-boundaries.mjs` 强制校验）：

| crate | 职责 |
| --- | --- |
| `rusttavern` | axum HTTP server host、`/api/v1` REST/SSE 门面、`ts-rs` 绑定导出、静态前端托管与组合根 |
| `tt-application` | 用例服务编排（正则、渲染、宏、世界书、Prompt 组装、生成状态机、Slash 命令、聊天/角色/设置） |
| `tt-domain` | 领域模型、纯宏引擎、正则/世界书规则、值对象与领域错误 |
| `tt-contracts` | 跨 crate DTO、事件与 host resource 契约 |
| `tt-ports` | repository / provider / rendering / generation_control 等抽象端口 |
| `tt-adapter-http` | 共享 HTTP client pool 与超时策略 |
| `tt-adapter-provider-http` | Custom 四格式（OpenAI / Claude / Google / Custom）LLM 流式与模型列表适配器 |
| `tt-adapter-render` | `comrak` + `ammonia` Markdown 渲染与 HTML 净化适配器 |
| `tt-adapter-tokenization` | Claude tokenizer 近似计数适配器 |
| `tt-adapter-storage-core` | `DataDirectory`、基础文件系统与原子聊天头部存储 |
| `tt-adapter-storage-userdata` | 角色卡、世界书、预设、人设与设置存储 |
| `tt-adapter-media` | 头像、背景、用户媒体与 host resource |

## 文档

- [`docs/api/v1.md`](docs/api/v1.md) —— `/api/v1` REST & SSE 完整接口契约
- [`docs/frontend/handbook/REACT.md`](docs/frontend/handbook/REACT.md) —— React 19 新前端技术栈与 FSD 硬边界手册
- [`docs/frontend/statusbar-runtime/README.md`](docs/frontend/statusbar-runtime/README.md) —— 状态栏同源无沙箱 iframe 运行时规范
- [`docs/plan/native-clients.md`](docs/plan/native-clients.md) —— Windows 纯 Rust (Zed GPUI) + Android / 鸿蒙 4.2 零 WebView 客户端架构方案
- [`docs/plan/rewrite.md`](docs/plan/rewrite.md) —— 架构重构总计划与各阶段决策记录
- [`CHANGELOG.md`](CHANGELOG.md) —— 版本演进与 Git 提交变更日志
- [`docs/README.md`](docs/README.md) —— 完整文档目录索引

## 许可与致谢

基于 [SillyTavern](https://github.com/SillyTavern/SillyTavern) 构建。以 [AGPL-3.0](LICENSE) 许可发布（与 SillyTavern 同系列许可协议）。
