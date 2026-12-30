# RustTavern 项目文档

本目录按用途分层，仅保留当前有效活文档（历史迁移归档与旧前端文档均留存在 Git 历史中）。

## 快速导航

| 你想做什么 | 去这里 |
| --- | --- |
| 运行与日常开发 | [../README.md](../README.md) |
| 工作区约束、插件协同与验证规范 | [../AGENTS.md](../AGENTS.md) |
| 了解整体架构与目录布局 | [`architecture/`](architecture/) |
| `/api/v1` REST & SSE 契约（86 条路由） | [`api/v1.md`](api/v1.md) |
| React 19 前端技术栈与 FSD 边界 | [`frontend/REACT.md`](frontend/REACT.md) |
| 状态栏 JS-Slash-Runner 运行时设计 | [`frontend/statusbar-runtime/README.md`](frontend/statusbar-runtime/README.md) |
| 跨模块数据/缓存契约 | [`contracts/`](contracts/) |
| 模块现状与分发说明 | [`state/`](state/) |
| 项目交接台账与当前状态 | [`plan/HANDOFF.md`](plan/HANDOFF.md)、[`plan/ledger.json`](plan/ledger.json) |

## architecture/ —— 架构与边界

| 文档 | 内容 |
| --- | --- |
| [BackendStructure.md](architecture/BackendStructure.md) | Rust Clean Architecture、crate 依赖方向、`server/api/` 薄适配层边界 |
| [ProjectStructure.md](architecture/ProjectStructure.md) | 顶层目录、Rust workspace、React `web/`、三端客户端与脚本导航 |
| [TechStack.md](architecture/TechStack.md) | 前后端技术栈、数据兼容承诺与工程守护入口 |

## api/ —— HTTP / SSE 契约

| 文档 | 内容 |
| --- | --- |
| [api/v1.md](api/v1.md) | `/api/v1/*` 全部 86 条路由、请求/响应与错误码规范（由 `tests/api-v1-routes-contract.test.mjs` 守护） |

## frontend/ —— React 19 WebUI 与状态栏运行时

| 文档 | 内容 |
| --- | --- |
| [frontend/REACT.md](frontend/REACT.md) | React 19 + TS + Vite 8 + Tailwind v4 技术栈与 FSD 五层硬边界 |
| [frontend/statusbar-runtime/README.md](frontend/statusbar-runtime/README.md) | 同源无沙箱 iframe 状态栏运行时架构 |
| [frontend/statusbar-runtime/api-catalog.md](frontend/statusbar-runtime/api-catalog.md) | 酒馆助手 JS-Slash-Runner API 兼容清单 |

## contracts/ —— 跨模块契约

| 文档 | 内容 |
| --- | --- |
| [CharacterIdentityContract.md](contracts/CharacterIdentityContract.md) | 角色身份：`avatar_url` exact filename、Rust stem key 与目录别名语义 |
| [ChatPayload.md](contracts/ChatPayload.md) | 聊天 JSONL canonical 完整历史、原子提交与只读分页契约 |
| [HostResourceCaching.md](contracts/HostResourceCaching.md) | Host Resource 的 weak ETag / Last-Modified / Range / If-Range 缓存契约 |
| [MediaAssetContract.md](contracts/MediaAssetContract.md) | `<video>/<audio>` 媒体资源 Range 契约 |

## state/ —— 运行现状快照

| 文档 | 内容 |
| --- | --- |
| [DataDirectorySelection.md](state/DataDirectorySelection.md) | 数据根决议优先级与启动期迁移语义 |
| [NativeApiFormats.md](state/NativeApiFormats.md) | Custom 原生 API 格式兼容（OpenAI Responses / Claude Messages / Gemini Interactions） |
| [LoggingObservability.md](state/LoggingObservability.md) | tracing 日志、用户可见错误与 LLM API 日志边界 |
| [LinuxRepository.md](state/LinuxRepository.md) | Linux 分发：APT / RPM / Nix 的支持范围与安装入口 |

## plan/ —— 活台账与路线图

| 文档 | 内容 |
| --- | --- |
| [plan/HANDOFF.md](plan/HANDOFF.md) | 项目现状、架构决策、验证节奏与交接说明 |
| [plan/ledger.json](plan/ledger.json) | 结构化里程碑与决策台账 |
| [plan/native-clients.md](plan/native-clients.md) | Desktop GPUI 与 Android Compose 原生客户端路线 |
| [plan/rewrite.md](plan/rewrite.md) | 重写决策与 Phase 0–3 演进记录 |
