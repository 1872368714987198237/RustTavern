# RustTavern 远端仓库分析汇报

> 分析对象：`https://github.com/1872368714987198237/RustTavern.git`（已克隆到 `~/RustTavern`，main @ ab666af）
> 分析日期：2026-12-17 · 分析方式：纯静态阅读 + 轻量 node 脚本（未在本机执行任何 cargo 命令）

---

## 0. 一句话结论

**RustTavern 不是"用 Rust 重写了 SillyTavern"，而是"把 SillyTavern 前端原封不动搬进浏览器，用 Rust 替换掉 Node 后端，再用一层 ~28K 行的 JS 拦截层（Host Kernel）把 ST 前端发出的 `/api/*` 请求翻译成 317 个 Rust RPC 命令"。**
后端本身架构很好（Clean Architecture、14 crate、18 万行、1601 个测试），但它目前扮演的是"文件系统 + HTTP 代理"角色；真正让 ST 变得"重前端"的东西——Prompt 组装、世界书激活、宏展开、变量替换、instruct/context 模板、工具调用循环、聊天状态管理——**一行都没搬到 Rust**，全部仍在 6.4 万行上游 JS 里。

---

## 1. 环境与拉取

| 项 | 结果 |
| --- | --- |
| gh 登录 | ✓ 账号 `1872368714987198237`，token scopes 含 `repo` / `workflow` |
| 克隆 | ✓ `~/RustTavern`（24.5 MB） |
| 提交历史 | 仅 4 个 commit，全部 2026-09-13（squash 快照 + 3 次文档/重构提交） |
| 本机工具链 | node v26 有；**无 cargo / rustc / pnpm**（符合"不在手机编译"的要求） |
| 本机资源 | 7.4 GB RAM / 可用 2 GB / swap 4 GB 已用 3.6 GB → 任何 cargo 任务都不可行 |

⚠️ 旁注：README 里的徽章/链接指向 `559889a/RustTavern`。该仓库同样私有、`pushedAt` 与你的仓库精确到秒一致（2026-09-13T10:27:25Z）→ 应是你的另一个账号或镜像，不是外部上游。

---

## 2. 手机本地版本 vs 远端版本

本地目录 `~/tauritavern-termux-arm64` 是**运行时产物**，不是源码：

```
rusttavern (28.6 MB, 10-01 构建)   src/ (前端)   default/   data/ (501 MB)   start.sh
```

### 2.1 前端差异（本地 vs 远端 `src/`）

几乎一致，只有 5 个文件不同，且**本地比远端多了几处手写性能补丁**（远端没有）：

| 文件 | 差异行 | 内容 |
| --- | --- | --- |
| `script.js` | 549 | 新增 `chat-scroll-anchor.js`（仅本地存在）：阅读位置锚定、离开尾部时不强制拉回底部 |
| `style.css` | 16 | 本地**移除**了 `content-visibility: auto`（远端有），理由是它导致滚动范围抖动 |
| `scripts/utils.js` | 14 | `countSubstring` 从逐字符 substring 改为 indexOf |
| `scripts/reasoning.js` | 25 | 缓存按钮 DOM 引用，避免每帧 querySelector |
| `scripts/RossAscends-mods.js` | 23 | `#chat` resize 补偿只在输入框高度变化时触发，修复"从 50 楼回到 20 楼" |

→ 前端重写后这些补丁自然作废；但如果新前端仍基于滚动容器，"阅读锚定"这个需求要记得带过去。

### 2.2 后端差异

本地只有二进制，无源码，无法 diff。本地二进制 10-01 构建、远端源码 09-13 提交，推测本地二进制就是从这份源码（或极接近的版本）构建的。

### 2.3 你的真实数据（决定兼容性底线）

| 项 | 数量 / 状态 |
| --- | --- |
| 角色 | 25 |
| 聊天目录 | 30（94 MB），另有 backups 366 MB |
| 世界书 | 6 |
| 群组 | 0 |
| 第三方扩展（全局） | `ST-Prompt-Template`、`st_bs_biotracker` |
| 第三方扩展（用户级） | `JS-Slash-Runner`（酒馆助手） |
| API 密钥 | custom、deepseek、makersuite(Gemini)、vertexai |
| `_tauritavern/skills` | 索引为空 `[]` → **Agent 系统从未真正使用** |
| `_tauritavern/agent-workspaces`、`agent-profiles`、`llm-connections`、`prompt-cache` | **目录不存在** |
| 设置 | `chat_virtualization_enabled: false`、`native_regex_backend_enabled: false`、`request_proxy` 关闭 |

→ 数据兼容底线：角色卡 PNG、聊天 JSONL、世界书、预设（OpenAI Settings 5.6 MB）、settings.json（500 KB，ST 把所有预设内联存在里面）、secrets.json、User Avatars、背景。目录名大小写/空格是上游契约，不能改。

---

## 3. 后端架构（Rust）

### 3.1 总览

- Cargo workspace，edition 2024，`resolver = "3"`，release profile：`opt-level=s` + thin LTO + `panic=abort` + strip，mimalloc 全局分配器
- **179,509 行**（含内联测试），**1601 个 `#[test]`**
- 依赖方向由 `scripts/check-rust-crate-boundaries.mjs` 强制：host → application → ports → contracts → domain；adapter → ports

| crate | 行数 | 职责 |
| --- | --- | --- |
| `rusttavern` (host) | 23,045 | axum 服务器、317 个命令注册表、组合根、日志、GitHub 更新检查 |
| `tt-application` | 72,995 | 用例/服务/策略（**最大**） |
| `tt-adapter-storage-core` | 20,232 | DataDirectory、聊天 JSONL 仓储（含备份/搜索/窗口读取）、settings、secrets、主题、extension store |
| `tt-adapter-storage-userdata` | 17,836 | 角色卡 PNG metadata、世界书、Agent workspace/profile、Skill 包 |
| `tt-adapter-provider-http` | 13,161 | LLM（OpenAI/Claude/Gemini/Bedrock×8/VertexAI/Responses…）、SD、翻译、TTS |
| `tt-domain` | 7,935 | 领域模型 |
| `tt-adapter-extension` | 5,583 | 第三方扩展发现/安装/更新/分支切换（**内置 gix Git**） |
| `tt-adapter-sync` | 5,067 | LAN Sync、TT-Sync v2 |
| `tt-adapter-archive` | 3,725 | 数据归档导入导出 |
| `tt-adapter-media` | 3,715 | 头像/背景/用户媒体/host resource |
| `tt-ports` | 3,027 | trait |
| `tt-contracts` | 1,442 | DTO |
| `tt-adapter-tokenization` | 851 | Claude tokenizer（`miktik`，`include_bytes!` 进二进制） |
| `tt-adapter-http` | 741 | 共享 reqwest 池 |

### 3.2 `tt-application` 功能分区（72,995 行）

| 功能域 | 行数 | 占比 | 备注 |
| --- | --- | --- | --- |
| **Agent 框架**（runtime/tools/profile/skill/gateway/retention） | 24,791 | 34% | 工具调用、子代理、handoff、workspace checkpoint/commit、run journal |
| **Chat Completion 服务**（payload 构建/转换） | 21,425 | 29% | 23 种 provider 的请求/响应/流式格式转换 |
| 其他（asset/avatar/background/content/extension/native_regex/preset/provider_metadata/quick_reply/runtime_paths/secret/SD/theme/tokenization/tool_gate/translate/tts/update/user/world_info…） | 5,019 | 7% | |
| 角色 | 2,989 | 4% | 含 lorebook codec、card contract |
| 聊天 + 群聊 | 2,604 | 4% | |
| Host resource（缩略图/CSS @layer 展平/第三方静态资源） | 2,313 | 3% | |
| 设置 | 2,188 | 3% | |
| 数据归档 | 2,045 | 3% | |
| Prompt 组装（**仅 Agent 用**） | 1,242 | 2% | |
| LLM connection | 956 | 1% | |
| 同步 | 3,423 | 5% | |

### 3.3 HTTP 面：只有一个 RPC 入口

```
POST /__tt/invoke/{command}     ← 唯一的命令入口（317 个命令，Tauri IPC 的 HTTP 化）
GET  /__tt/stream/{stream_id}   ← SSE 流式（LLM 输出）
GET  /__tt/events               ← SSE 全局事件
GET  /__tt/health
GET  /__tt/file?path=           ← convertFileSrc 语义的文件读取
GET  /characters/* /User Avatars/* /backgrounds/* /assets/* /user/images/* /user/files/*
     /scripts/extensions/third-party/* /thumbnail /css/user.css   ← 浏览器可直接加载的资源
/api/{*path}                    ← 兜底 404（真正的 /api 由前端 shim 实现）
fallback                        ← 静态文件 + SPA 回退
```

安全链：IP 白名单 → CSRF 头 `x-tt-invoke` → Basic/会话 cookie；绑定非回环地址时无访问控制则拒绝启动。

**命令按域分布（317 个）**：agent 25 · chat_api/group_chat_api 21 · chat 25 · extension_store 13 · data_archive 11 · character 20 · skill 11 · lan_sync 14 · preset 8 · secret 8 · tokenizer 6 · settings 10 · image_metadata 7 · provider_metadata 7 · plugin_compat 9（`plugin:fs|open` 等 Tauri 遗留名）· 其余散布。

### 3.4 关键事实：正常聊天的 Prompt 组装 100% 在前端

`generate_chat_completion` 的 DTO 是 `#[serde(flatten)] payload: Map<String, Value>`——**前端把最终 payload 整个扔过来**，后端只做 provider 格式转换 + 转发 + 流式归一化。后端的 `prompt_assembly_service.rs` 只被 `agent_*` 命令调用。

---

## 4. 前端架构

### 4.1 组成

| 层 | 规模 | 技术 |
| --- | --- | --- |
| **ST 1.18.0 上游原版** | `script.js` 14,759 行 / `index.html` 8,452 行(759 KB) / `style.css` 6,662 行；`scripts/` 顶层 90 文件 86K 行 + 子目录 94K 行 | jQuery、无组件框架、Handlebars、showdown、lodash、moment… |
| **Host Kernel**（自建拦截层）`src/host/main/` | 169 文件 28,074 行 | 原生 ESM + JSDoc `@ts-check`，strict tsc |
| **一方扩展** `scripts/extensions/agent-system/` | 47 文件 16,863 行 | Vue 3 |
| **RustTavern 设置面板** `scripts/app/setting/` | 37 文件 6,107 行 | Vue 3 |
| 其他一方模块 `scripts/app/*`、`scripts/rusttavern/*` | ~4.3K 行 | |
| 契约测试 `tests/*.test.mjs` | 148 个文件 | `node --test`，大多读源码文本断言 |
| 构建 | rspack，4 个 bundle（lib.core / lib.optional / agent-system / settings×3） | |

### 4.2 Host Kernel 内部

| 子目录 | 行数 | 作用 |
| --- | --- | --- |
| `services/` | 8,019 | chat-surface 2.6K、dev-logging 1K、embedded-runtime 1K、characters 1.3K… |
| `routes/` | 4,157 | **138 条 `/api/*` shim**，把 ST 的 fetch 翻译成 invoke 命令 |
| `api/` | 4,430 | `window.__RUSTTAVERN__.api.*`（agent 占 2.3K） |
| `adapters/` | 3,880 | |
| `compat/`（移动端） | 2,051 | IME、overlay safe-area、geometry firewall、旧浏览器 polyfill |
| `perf/` | 1,651 | Perf HUD |
| `kernel/` | 1,116 | invoke 策略（dedupe / write-behind / TTL cache） |

移动端兼容 + Embedded Runtime（JSR/LWB iframe park）+ Panel runtime + ChatSurface 虚拟化（TanStack）合计 **11,388 行**，全部是为了让 ST 的老式 DOM 在手机上能用。

### 4.3 "重前端"的根源（ST 上游部分）

Prompt 组装与聊天核心 ≈ **64,400 行 JS**：`openai.js` 9.3K、`slash-commands.js` 7.3K、`world-info.js` 6.7K、`power-user.js` 4.8K、`utils.js` 3.2K、`personas.js` 2.9K、`tags.js` 2.8K、`group-chats.js` 2.6K、`PromptManager.js` 2.5K、`chats.js` 2.4K、`variables.js` 2.3K、`macros/` 6.2K、`slash-commands/` 4.1K……

---

## 5. 功能清单（按"删减候选"分组）

### A. 核心数据与聊天（建议必保）
角色卡 CRUD/导入导出(PNG metadata)/复制/重命名 · 聊天 JSONL 读写/重命名/删除/搜索/备份/恢复 · 群聊 · 世界书 · 预设（OpenAI / TextGen / NovelAI / KoboldAI）· settings + snapshot · 用户/persona · 主题 · 头像/背景/用户图片/文件 · secrets · tokenizer · Chat Completion 代理 + SSE 流式 · 缩略图

### B. 可删减的"附加功能"（后端行数 / 前端行数）

| # | 功能 | 后端 | 前端 | 备注 |
| --- | --- | --- | --- | --- |
| 1 | **Agent 框架**（工具调用、Skills、子代理、handoff、workspace checkpoint、run journal、retention） | ~30K（application 24.8K + storage-userdata ~4.5K + host ~1K） | ~21K（agent-system 16.9K + api/agent 2.3K + app/agent 1.2K） | 你的数据里从未用过 |
| 2 | **同步**（LAN Sync + TT-Sync v2 + 自动化） | ~9K（adapter-sync 5K + application 3.4K + host） | setting/sync bundle | 依赖 4 个 crates.io `ttsync-*` |
| 3 | **数据归档导入导出**（data-migration） | ~6.5K（archive 3.7K + application 2K + host 0.8K） | 540 | 迁移工具，新架构下可用脚本替代 |
| 4 | **扩展 Git 管理**（内置 gix） | 5.6K | extensions-routes | 删掉就回到"手动放文件夹" |
| 5 | **SD 绘图** | ~1.9K | 6.8K | |
| 6 | **TTS** | ~1.1K | 12.8K | |
| 7 | **翻译** | ~0.7K | 866 | |
| 8 | **Vectors / embedding** | provider_metadata 一部分 | 3.0K | |
| 9 | 图片 metadata 文件夹 / gallery / caption / expressions | media 一部分 | ~5K | |
| 10 | **Dev 可观测性**（dev logging、LLM API log readable formatter、DevTools、Perf HUD） | host infrastructure/logging ~2.4K | ~2.8K | 开发期有用，发布版可裁 |
| 11 | **移动端兼容层**（IME、overlay、geometry firewall、iframe bridge） | ios_policy_cache 168 | 2.1K | 新前端自己处理 safe-area |
| 12 | **Embedded Runtime**（JSR/LWB iframe park） | — | ~3K | 重写后不需要 |
| 13 | **ChatSurface 虚拟化** | — | ~4K | 新前端用自己的虚拟列表 |
| 14 | **多用户**（user CRUD、用户目录切换） | storage-core file_user_repository 166 + user_commands | user-routes 129 | 单人使用可删 |
| 15 | **长尾 provider**：Bedrock×8 子 provider、VertexAI、Workers AI、Cohere、OpenRouter、nanoGPT、chutes、cometapi、aimlapi、zai、moonshot、minimax | application payload ~8K + adapter ~4K | openai.js 里对应分支 | 你只用 custom/deepseek/gemini/vertexai |
| 16 | **plugin compat**（`plugin:fs|*`、`plugin:dialog|open`、`plugin:opener|*`） | 160 + fs_resources 435 | — | Tauri 遗留，重写前端后可删 |
| 17 | GitHub 更新检查 | 262 + 192 | rusttavern-version 1K | |
| 18 | 内置 native_regex（regress） | 419 + 22 | 102 | 默认关闭 |

---

## 6. 构建 / CI 现状

### 6.1 已有的 GitHub Actions（可直接复用）

| workflow | 触发 | 内容 |
| --- | --- | --- |
| `ci.yml` | push main / PR | 前端 guard + 类型 + 契约测试；clippy + test + release build；Win/Linux/**Termux android-arm64** debug 产物 |
| `debug-build.yml` | 手动 `workflow_dispatch` | 三平台 debug 产物 |
| `release.yml` | 推 `v*` tag | 校验版本一致 → 四平台打包 → sha256 → 自动 Release |

Termux 构建：`nttld/setup-ndk@v1` (r27c) + `cargo-ndk 4.1.2` + `aarch64-linux-android` target，API 24。**最近一次 CI 三个 build job 全部成功**（含 Termux）。

### 6.2 CI 当前是红的（两个 lint job）

| job | 失败步骤 | 原因 |
| --- | --- | --- |
| frontend | `Frontend guardrails` | 实际失败的是 `check-preload-hints.mjs`：它检查 `src/dist/lib.core.bundle.js`（gitignore 的构建产物），但该 job 没先跑 `web:build` → **顺序 bug**，与代码质量无关 |
| rust | `cargo clippy` | 日志已过期（HTTP 410）；build job 成功说明能编译，大概率是 clippy 新 lint 或 `-D warnings` 下的警告 |

本机验证（node，不涉及 cargo）：guardrails ✓、logging-boundaries ✓、契约测试 814 通过 / 15 失败（全部是需要 `dist/` bundle 或 `node_modules` 的环境性失败）。

### 6.3 编译策略结论

- 手机绝不编译（无 cargo、swap 近满）
- 现有 workflow 已满足"GitHub Actions 出 Termux 包"；建议新增一个 **termux-only 的 `workflow_dispatch` 快速构建**（跳过 Win/macOS、跳过 clippy/test，只 `web:build` + `cargo ndk build`），迭代周期会短很多
- 顺手修 `ci.yml`：在 `check:frontend` 前加 `pnpm run web:build`

---

## 7. 架构诊断与"重心后移"的方向（供讨论，未拍板）

### 7.1 为什么现在前端重、后端轻

1. **后端是 Tauri IPC 的 HTTP 化**，不是 REST。317 个细粒度命令 + 138 条前端 shim 做映射；一个"保存聊天"要前端自己管 commit session（begin/append/finish/abort 四个命令）。
2. **Prompt 组装完全在前端**（≈4 万行上游 JS），后端只收最终 payload。这意味着：换前端 = 重写 Prompt 组装；不换 = 永远背着 ST 的 jQuery。
3. 前端替后端做了很多事：invoke 去重/写合并/TTL 缓存、extension store 路由、settings snapshot、chat payload 原子提交、native regex 分发。
4. 后端 Clean Architecture 是**优势**：application 层 service 齐全，只缺一个面向新前端的 HTTP 门面。

### 7.2 建议的目标架构

```
React/Vue 新前端  ──REST + SSE──►  Rust 后端
  只做：UI 渲染、交互、本地缓存         做：数据持久化 + Prompt 组装 + WI 激活 + 宏/变量
                                          + instruct/context 模板 + token 预算 + LLM 网关
                                          + 聊天状态机 + 工具调用循环
```

后端改造要点：
- 在 `rusttavern` host 加一层 **REST 路由门面**（`/api/v1/...`，或直接沿用上游 `/api/*` 语义），内部仍调 `tt-application` service；`/__tt/invoke` 逐步废弃
- 把 Prompt 组装搬进 `tt-application`：现有 `prompt_assembly_service.rs`（1.2K，Agent 用）可作为雏形；WPP/macros/variables 的语义以上游 `world-info.js`、`macros/`、`variables.js` 为规范
- 聊天保存改为单次 `PUT /api/chats/{id}` 带版本号（etag），去掉前端 commit session
- 前端类型从 Rust DTO 自动生成（`ts-rs` 或 utoipa/OpenAPI），消灭 148 个"读源码文本断言"的契约测试

### 7.3 最大的取舍点：第三方扩展生态

你的数据里有 **JS-Slash-Runner（酒馆助手）**、**ST-Prompt-Template**、**biotracker**，settings 里还有 `LittleWhiteBox` 键。这些都是 ST 生态扩展，依赖：
- ST 的全局函数/`eventSource`/`getContext()`（`window.SillyTavern`）
- 上游 `/api/*` 路由语义
- jQuery + ST 的 DOM 结构（`#chat .mes`）

**如果新前端是 React/Vue，这些扩展一个都跑不了。** 两条路：
- (a) 放弃 ST 扩展生态，用 Rust 后端 + 新前端的插件 API 重建（JSR 的"脚本"功能用 Agent/工具调用替代）
- (b) 新前端内嵌一个 ST 兼容运行时（保留 jQuery 子集 + `#chat` DOM 契约 + `/api/*` shim）——这意味着 Host Kernel 的相当一部分要保留，"重前端"问题只解决一半

这个决定会影响后端要保留多少兼容层，**建议先定这个再定其他删减**。

---

## 8. 需要你决定的问题

1. **第三方扩展**：放弃 (a) 还是兼容 (b)？—— 架构最大分叉点
2. **Agent 框架**（后端 30K + 前端 21K）：删 / 留 / 留但降级为"工具调用循环"？
3. **同步**（LAN + TT-Sync，~9K + 4 个外部 crate）：删？
4. **数据归档导入导出**：删（改用外部脚本）？
5. **扩展 Git 管理**：删（手动放文件夹）？
6. **多平台**：仍要 Win/Linux/macOS/Termux 四平台，还是只保 Termux + Linux？
7. **多用户**：删？
8. **SD / TTS / 翻译 / vectors / 图片文件夹**：各删/留？
9. **Provider 范围**：只保 custom(OpenAI 兼容) + Claude + Gemini + DeepSeek + VertexAI？其余长尾删？
10. **Dev 可观测性 + 移动端兼容层 + Embedded Runtime + ChatSurface**：全删？
11. **前端框架**：React 还是 Vue？UI 风格参考（有没有想对标的 product）？
12. 本地 `script.js` 的滚动锚定补丁：新前端是否需要同等行为？

---

## 附录：分析命令与可复现项

- 克隆：`gh repo clone 1872368714987198237/RustTavern ~/RustTavern -- --depth=200`
- 行数统计：`find crates -name '*.rs' -exec cat {} + | wc -l`
- 命令清单：`crates/rusttavern/src/presentation/commands/registry.rs`
- `/api` shim 清单：`grep -rhoE "(get|post|all)\(\s*['\"]/api/[^'\"]+" src/host/main/routes`
- CI 状态：`gh run list --repo 1872368714987198237/RustTavern`
- 本机临时安装了 `es-module-lexer` 到 `~/.tmp-esl` 并软链到 `~/RustTavern/node_modules/`（仅为跑 guard 脚本，gitignore 范围内，可删）
