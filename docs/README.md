# RustTavern 项目文档

本目录**按文档用途分层**，不按写作时间。目的是让第一次进来的人（或 AI）一眼看出
「哪份是现在还算数的、哪份是历史记录、我该读哪个」。

## 按目的找

| 你想做什么 | 去这里 |
| --- | --- |
| 了解整体架构、加一个新模块 | [`architecture/`](architecture/) |
| 写扩展、调用宿主能力（过渡期旧前端） | [`api/`](api/) |
| 新前端调后端：`/api/v1` 的路由、错误、流格式 | [`api/v1.md`](api/v1.md) |
| 确认某个跨模块契约的细节 | [`contracts/`](contracts/) |
| 看某模块**当前**实现到什么程度 | [`state/`](state/) |
| 查历史决策、已完成的迁移与实施记录 | [`history/`](history/) |
| 查已删除功能（Agent、同步、扩展系统…）当初的设计 | [`history/removed-features/`](history/removed-features/README.md) |
| 只是想把它跑起来 | [../README.md](../README.md) |
| 本机编译节奏 / 改代码的约定 | [../AGENTS.md](../AGENTS.md)、[../CONTRIBUTING.md](../CONTRIBUTING.md) |
| 写新前端（Vue 3）代码、查官方推荐写法 | [`frontend/handbook/`](frontend/handbook/README.md) |
|看重构方向、删了什么、现在做到哪一步 | [`plan/rewrite.md`](plan/rewrite.md) |

## architecture/ —— 长期有效

架构与边界定义，不随某个功能上线而失效。改动前先读。

| 文档 | 内容 |
| --- | --- |
| [ProjectStructure.md](architecture/ProjectStructure.md) | 逐目录导航：crate 职责、请求链路、数据根布局、测试分组 |
| [BackendStructure.md](architecture/BackendStructure.md) | 后端 Clean Architecture、crate 边界与依赖方向 |
| [FrontendGuide.md](architecture/FrontendGuide.md) | 前端结构、宿主注入启动链与模块化路由 |
| [FrontendHostContract.md](architecture/FrontendHostContract.md) | Host Kernel 对上游/插件/脚本可观察行为的契约（重构必读） |
| [TechStack.md](architecture/TechStack.md) | 技术栈与工程守护入口 |

## api/ —— 面向扩展作者

[api/v1.md](api/v1.md) 是新前端使用的 REST 门面 `/api/v1` 的参考（路由表由契约测试保证一致）。

其余是 `window.__RUSTTAVERN__.api.*` 平台 ABI 的参考。这些是**对扩展的承诺**，改动即破坏兼容。

[api/README.md](api/README.md) 是入口，以下是各分区：`chat`、`chatSurface`、`layout`、`dev`、`worldInfo`（均为过渡期旧前端的宿主 ABI；新前端改用 REST，见 `plan/rewrite.md`）。

## contracts/ —— 跨模块契约

描述「多方共同依赖、不能单方面改」的东西。既不是纯架构，也不是进度快照。

| 文档 | 契约内容 |
| --- | --- |
| [CharacterIdentityContract.md](contracts/CharacterIdentityContract.md) | 角色身份：`avatar_url` exact filename、Rust stem key、聊天目录别名与 rename/delete 语义 |
| [ChatPayload.md](contracts/ChatPayload.md) | 聊天 payload：canonical 完整历史、受限 DOM、原子提交与只读分页 |
| [HostResourceCaching.md](contracts/HostResourceCaching.md) | Host Resource 的 representation revision、weak ETag / Last-Modified / Range / If-Range |
| [MediaAssetContract.md](contracts/MediaAssetContract.md) | `<video>/<audio>` 依赖的全平台媒体资源契约（`Range` / `Content-Range`） |

## state/ —— 现状快照

「这个模块**现在**实际怎么工作、边界在哪、哪些能力明确不支持」。会随实现推进而更新；
如果和代码冲突，以代码为准，并顺手更新这里。

| 文档 | 覆盖 |
| --- | --- |
| [StartupOptimization.md](state/StartupOptimization.md) | 分阶段启动（Shell/Core/Full）、bootstrap 快照、按需加载 |
| [BootstrapOptimization.md](state/BootstrapOptimization.md) | 冷启动内存基线相关优化（如 tokenCache 避免整表加载） |
| [DataDirectorySelection.md](state/DataDirectorySelection.md) | 数据根决议优先级与启动期迁移语义 |
| [NativeApiFormats.md](state/NativeApiFormats.md) | Custom 原生 API 格式兼容（Responses / Claude Messages / Gemini Interactions） |
| [MobileStyleAdaptation.md](state/MobileStyleAdaptation.md) | 移动端适配：safe-area、`--tt-inset-*` 变量契约、surface classifier |
| [LoggingObservability.md](state/LoggingObservability.md) | tracing 日志、用户可见 backend error、DevObservabilityHub、LLM API log |
| [LinuxRepository.md](state/LinuxRepository.md) | Linux 分发：APT / RPM / Nix 的支持范围与安装入口 |

## frontend/ —— 新前端工作手册

Vue 官方为 LLM 发布的文档导出，按页拆开入库，外加项目硬约定。**写 `web/` 下任何代码前必读。**

| 文档 | 内容 |
| --- | --- |
| [frontend/handbook/README.md](frontend/handbook/README.md) | 「任务 → 要读哪几页」索引；哪些页与本项目无关不要读 |
| [frontend/handbook/CONVENTIONS.md](frontend/handbook/CONVENTIONS.md) | 项目硬约定：只用 `<script setup>`、`ref` 为主、Pinia Setup Store、目录边界、性能清单、反模式速查 |
| `frontend/handbook/{vue,pinia,vue-router,vite,tanstack-virtual,unocss,vitest}/` | 官方文档原文；各目录 `CATALOG.md` 是页清单 |

刷新：`node scripts/frontend-handbook/fetch.mjs [source]`。

## plan/ —— 进行中的计划

与 `history/` 相反：这里放**正在执行**的计划与已锁定的决定。

| 文档 | 内容 |
| --- | --- |
| [plan/rewrite.md](plan/rewrite.md) | 后端瘦身、服务端 Prompt 组装 / 正则渲染管线、Vue 3 新前端：已锁定的决定、删除地图、分阶段执行与当前进度 |

## history/ —— 历史归档

**已完成的计划与工作记录。保留是为了查「当初为什么这么决定」，不再维护、不要照着做。**

| 文档 | 性质 |
| --- | --- |
| [HttpServerMigrationPlan.md](history/HttpServerMigrationPlan.md) | 去 Tauri 化 → HTTP 服务器的迁移方案（已实施完成） |
| [PostMigrationOptimizationPlan.md](history/PostMigrationOptimizationPlan.md) | Wave 0-6 收尾任务书（已执行完毕） |

`history/handoff/` 下另有若干**本机内部交接文档**（编译/部署速查、工作记录），
它们含本机绝对路径与部署拓扑，已被 `.gitignore` 排除、不进公开仓库，本地开发时才会看到。
