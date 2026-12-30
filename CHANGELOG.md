# 更新日志 (CHANGELOG)

本文件记录 RustTavern 的重大版本与里程碑变更，格式参考 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)。

> **分支状态说明**：`main` 分支已推进至 `v2.4.0`。完整逐条提交历史可用 `git log --oneline main` 查看。

## [v2.4.0] - 2026-12-31 — 全仓深度瘦身、猫箱×Tavo UI/UX 重塑与原生双端模块化

### 后端深度瘦身与可靠性加固

- 移除 20 个零引用历史残留文件（`BundledTemplate` / `RuntimePaths` / `UserMedia` / `Background` / `Theme` / `UserDirectory` 及其遗留 DTO，净减约 2,000 行死代码），全面消除生产路径非测试 `.unwrap()`（0 处生产 `.unwrap()`，0 处 `unsafe`）。
- 将超长后端文件按领域自然拆分为高内聚子模块，并将大段内联 `#[cfg(test)]` 抽离至独立 `tests.rs`（覆盖 `server/api/`、`tt-application`、`tt-adapter-storage-*`、`tt-adapter-provider-http`、`tt-domain/dice`），软预警由 37 降至 10，零生产文件超 1,000 行，`/api/v1` 86 条路由与 208 个 `ts-rs` 契约及 ST 磁盘格式 100% 兼容。

### React 19 WebUI 视觉重塑与人性化交互升级

- 确立精致的「猫箱 × Tavo 曜石玻璃（深色）+ 暖白纸感（浅色）」双主题设计系统，全面修复浅色模式可读性（69 个前端组件迁移至语义化双主题令牌），去除刺眼紫粉渐变与失真暗角；桌面导航栏与移动端页头提供一键外观切换。
- 聊天工作台减噪：侧边栏/抽屉内嵌角色快切条（无需离开 `/chat`）、精简顶栏与底部 3+1 分层快捷区（`重新生成` / `继续` / `新建对话` + 展开式 `更多工具`）、消息操作悬停/聚焦渐显与 `Ctrl/⌘+Enter` / `Esc` 快捷编辑。
- 去除设置/连接/创作页内部技术字段（如 `name1`、`oai_settings.*`、`power_user.*`），设置页按 5 个自然分类分组，修复连接页重复 `+` 符号；创作页世界书在桌面端支持 Master-Detail 双栏编辑、移动端平滑折叠为抽屉；角色/群聊标签同步 URL Hash；深度适配移动端触控目标（`>=44px`）、安全区与零横向溢出。

### 原生客户端结构化模块化（功能 100% 等价）

- **Desktop GPUI (`clients/desktop`)**：拆分 `model.rs`（6 模块）、`api.rs`（7 模块）、`ui/viewport.rs`（3 模块）与 `ui/interactive.rs`（3 模块），75 项单元测试与 0-warning Clippy 全通。
- **Android / 鸿蒙 4.2 Compose (`clients/android`)**：将扁平 `tt.client` 整理为 `model/`、`data/`、`sync/`、`vm/`、`ui/` 子包（保留 `tt.client.MainActivity` Manifest 入口），拆分 `ChatViewModel`、`RustTavernApiClient`、`InteractiveSheet` 与 `PromptInspectSheet`，全部单元测试通过。

### 工程脚本、Colab 云端验证与 Release CI

- `scripts/check-rust-crate-boundaries.mjs` 新增无本机 `cargo` 时的静态 `Cargo.toml` 降级解析；`scripts/api-v1-smoke.mjs` 模块化拆分为 `scripts/smoke/*.mjs`；新增防代理断流的 `scripts/colab-verify.mjs` 与确定性 `scripts/run-live-smoke.mjs`。
- 修复 `.github/workflows/release.yml` 标签版本校验并同步 `package.json`、`Cargo.toml`/`Cargo.lock`、`nix/package.nix`、`clients/desktop` 与 `clients/android` 至 `v2.4.0`。

## [v2.3.0] - 2026-12-26 — Phase 6 All-In-One（12 项跨端升级）

### 新增与改进

- `5d7255b` 断线重连 256 条环形缓冲重放、目标级增量刷新、跨设备流式跟随（`generation_started`）、全资源广播、`/api/v1` gzip。
- `c90da5d` Cherry Studio `topic_id` 幂等去重、角色/聊天级 `prompt_overrides`、原生状态卡片 `GET /api/v1/interactive/cards`。
- `40c5269` 聊天乐观并发锁（`fnv1a_128` `chat_hash` / `ETag` / `409 Conflict`）、`?tail=&before=` 分页、逐消息检查点分支 `POST /api/v1/chats/checkpoint`、稳定 `message_id`。
- `4f94491` 挂载新路由、导出 208 个 `ts-rs` 类型、更新 API 文档与 115 项冒烟脚本。
- `4fba243` Android / 鸿蒙 4.2 Compose 客户端：消息操作、409 冲突对话框、跨设备流跟随、原生状态卡片、5 标签 Prompt 检查器与 Markdown 缓存。
- `d1d2e7e` Windows GPUI 桌面客户端：消息操作、409 冲突栏、跨设备流跟随、原生状态卡片、5 标签 Prompt 检查器与 CJK 行高估算。
- `75fc76c` Web 端：409 冲突横幅、定向 resync、跨设备流跟随、检查点分支、Prompt 覆盖面板、Cherry 去重选择器。
- `53c9e6c` Preset Studio 底部上下文预算条、实时世界书激活预览、`keepalive: true` 卸载刷盘与 `useAutoSave` 竞态修复。

### 修复与发布

- `9233797` 修复服务端重启后游标超前触发 `resync`（GLM-5.4 审计捕获）并同步 `v2.3.0` 版本/台账/文档。
- `c437c5e` 同步 `nix/package.nix` 版本至 `2.3.0`（全量 620 契约测试绿灯）。

## [v2.2.0] - 2026-12-26 — Phase 5 B/S + 瘦客户端收官

### 新增与改进

- `550a10c` 自动保存 Preset Studio 与 5 标签 Prompt & Payload 检查器。
- `c54f43c` Cherry Studio 导入 API、冷备份原子回滚 API、移除旧版自动更新器报错。
- `fc73c53` 多端无冲突 SSE 同步、可控自动重试（`rusttavern_auto_retry`）。
- `1f5e7ee` 移动端 IME 全选删除输入锁死修复、实时同步与冷备份/导入 UI。
- `554be9a` / `534a4cc` Windows 原生桌面端升级至 Zed GPUI + `gpui-kit 1.1.0`（DirectX 11，60Hz 零过度重绘）。
- `7a6b692` Android / 鸿蒙 4.2 Compose 实时同步、自动重试倒计时、冷备份与 R8 APK 构建。
- `e69d716` / `ffae061` / `e229661` 绑定对齐、默认 prompt order 回退、CJK 重试估算与 `v2.2.0` 文档。

## Phase 4 - 2026-12-26 — Wave A–D 日常可用性 + Pi 式反应内核 + 深度功能 + 原生双端起步

### Wave A — 日常可用性

- `eab5f33` / `bc5988f` / `43875c8` / `71cff37` / `f37c2fe` / `b61c158`：多连接档案与测活、多模态附件与助手话题、`Ctrl+K` 命令面板与 `/` 补全、高亮/KaTeX/懒加载 Mermaid 与状态栏拆包。

### Wave B — Pi 式反应内核

- `cb51674` / `5aa4314` / `013fc79` / `5463f4a` / `c435f2a` / `388d6f8` / `be2b9b5`：单文件 JS 扩展运行时、D&D/COC 骰子/BM25 长对话检索/RFC 7396 状态微工具、多轮流式工具环、21 点事件桥与 GLM 审查修复。

### Wave C — 深度功能

- `010b95e` / `230dca1` / `1555fb0` / `ad8a774` / `2d70fe9` / `06bba6c`：群聊 CRUD、快捷回复、跨聊天检索、多模型同题并排对比、角色卡创建与 JSON/PNG 导出。

### Wave D — 原生双端起步

- `d4ff4f8` / `3d72bab` / `a019130`：零 WebView 桌面与 Android Compose 原生客户端（Wave D 起步，桌面端后于 Phase 5 迁移至 GPUI）及布局打磨。

## Phase 3 - 2026-12-26 — React 19 新前端与状态栏运行时

- `fd36e1e`–`c5c1d89`、`dcbd9d6`、`8fd4095`、`d92c21e`：React 19 + TS + FSD 五层架构、同源无沙箱 iframe 状态栏运行时（15/15 黑杰克夹具）、旧版 `/legacy` 过渡保留。

## Phase 2 - 2026-12-26 — Rust `/api/v1` 核心引擎收官 (G / H / I)

- `ab85d5e`：Phase 2 I 解封测试与清理。
- `8116ee2`–`18a8a8f`：Phase 2 G 生成状态机、SSE 回放、写入接口、Token 校准与 GLM 审查修复。
- `680d22b`–`90e1a3b`：Phase 2 H `GenerationControl` 端口与 19 个 Slash 命令。

## Baseline - 2026-09-13

- `ab666af`：原 `main` 分支起点（RustTavern 初始 4 个提交）。
