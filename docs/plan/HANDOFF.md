# RustTavern 交接文档（2026-12-30 更新）

> **2026-12-30 最新状态：Codebase Slimming & Clean Architecture 重构（`main`）已完成。**
> - 仓库从约 648K 行 / 2,854 文件缩减至约 220K 行 / ~1,350 文件（-65%+）。
> - 旧 SillyTavern 前端（`src/`）、`presentation/` 命令层与 vendored 文档全部移除；旧前端契约测试一并删除，SillyTavern 磁盘数据格式（PNG 角色卡、JSONL 聊天、`settings.json`、预设、世界书、QuickReplies）与 `web/` 内 JS-Slash-Runner 状态栏运行时 100% 保留。
> - `crates/rusttavern/src/server/api/` 薄 handler 提取与零直接 FS IO 完成，`AppState` / `ServerState` 不再向 handler 暴露 `data_root` 或 `HostHandles`。
> - `tt-application` 与 storage 测试按模块拆分（`tests.rs` 子模块）；`web/` 按 `modern-web-guidance` 现代化（CJK IME、`field-sizing`、原生 `switch`、ES2023）。
> - 软约束文件体积护栏与 `colab-build` 优先的编译工作流已写入 `AGENTS.md`。
>
> **2026-12-26 前序状态：Phase 6（`v2.3.0`）已完成。** Phase 1–6 全部收口：86 条 `/api/v1` 路由、208 个 `ts-rs` 类型、1,222+ Rust 测试、370 Vitest、75 项 GPUI 桌面端测试、115/115 实机 `/api/v1` 冒烟、0 浏览器控制台/页面错误；OpenKodo DeepSeek 跨设备流式跟随实测通过；GLM-5.4 异构审计通过并修复 P1（`replay_since` 在服务重启后游标超前于 `current_revision` 时返回 `Err(current_revision)` 触发 `resync`）。里程碑台账见 [`docs/plan/ledger.json`](ledger.json)，Phase 6 详情见 `docs/plan/phase2-worklog.md` 与 `docs/plan/rewrite.md` §8；目标发布 `v2.3.0` 含 5 个平台产物（Windows x64 / Linux x64 / macOS arm64 / Termux Android arm64 / Android APK）。以下为 12-18 迁移时的历史交接内容（其中提及的旧前端目录、旧前端契约测试与历史交接目录等已在 2026-12-30 瘦身中删除）。

> 读者：接手这项工作的另一个 agent（在电脑上跑）和用户本人。
> 原则：**内容不丢**。这份文档是总入口；它指向的每一份文件都在仓库里。凡是仓库外的东西，要么已经搬进仓库（§2.2），要么明确写了为什么不用带（§2.3）。
> 写法：git 日志 + 文档。历史提交与决策记录以 `git log` 与 `docs/plan/rewrite.md` 为准；本文档解释"为什么"和"接下来"。

---

## 0. 怎么用这份文档

按顺序读，大约一小时：

1. 本文档（§1 现状、§2 迁移、§4 规则是必读；§3、§5–§9 按需）
2. `AGENTS.md`（仓库规则；已按电脑环境改写）
3. `docs/plan/rewrite.md`（决定与计划：§0 规则、§1 锁定的决定、§3 正则设计、§4 Prompt 组装范围、§5 目标架构、§6 前端架构、§8 阶段、§10 交接、§11 Phase 2 设计与现场笔记）
4. `docs/plan/phase2-worklog.md`（Phase 2 的工作日志：每步的文件、端点、首轮编译抓到的 bug、教训）
5. `docs/api/v1.md`（REST 门面的参考）
6. 要动哪块，再读对应的代码与 `docs/architecture/BackendStructure.md`

读完后第一件事：跑一遍 §2.4 的环境检查，再跑一遍 §8 的本地门，确认电脑上 `cargo clippy` 和 `cargo test` 全绿——这是手机上永远做不到的事，也是接手后最大的红利。

---

## 1. 现状一句话

RustTavern 是 SillyTavern 一个 fork 的 **Rust 后端重写**（旧前端已于 2026-12-30 瘦身中彻底退役）。重构分三阶段：**Phase 0**（CI + Termux 包流水线）和 **Phase 1**（后端瘦身，删约 89K 行）**完成**；**Phase 2**（REST `/api/v1` 门面 + 服务端 Prompt 组装：正则、渲染、宏、世界书、Prompt 组装 = A–F 六步）**完成且 CI 全绿**；Phase 2 剩下 **G（生成状态机 + SSE）、H（首批 slash 命令）、I（忽略测试 + ts-rs 导出）**，三者都有 swarm 留下的半成品（§5.4），**没编译过**。**Phase 3（React 前端）未开始**——用户 12-18 决定把原定的 Vue 3 改为 React（§4.4、§6.4）。

所有代码都在 GitHub 私有仓库 `https://github.com/1872368714987198237/RustTavern.git`，分支 `dev`（领先 `main` 86 个提交，`main` 原样未动）。

---

## 2. 迁移清单：要带走什么

### 2.1 克隆 `dev` 就有的

| 内容 | 位置 | 说明 |
| --- | --- | --- |
| 规则 | `AGENTS.md` | 已改写成电脑环境版本 |
| 计划与决定 | `docs/plan/rewrite.md` | 554+ 行；§1 是锁定的决定的表（带日期），§10 交接，§11 Phase 2 设计与现场笔记 |
| 工作日志 | `docs/plan/phase2-worklog.md` | Phase 2 每一步做了什么、首轮编译的记录与教训、swarm 的经过 |
| 原始分析报告 | `docs/plan/analysis-report-2026-12-17.md` | 重构开始前对仓库的分析（§5 功能清单按"删减候选"分组、§7 架构诊断） |
| REST 参考 | `docs/api/v1.md` | 20 个路由 + 请求/响应形状 + 组装规则 |
| 后端架构 | `docs/architecture/BackendStructure.md`、`ProjectStructure.md`、`FrontendGuide.md` | crate 边界、目录约定、与前端交互的约定 |
| 前端资料 | `docs/frontend/REACT.md`、`docs/frontend/CONVENTIONS.md` | React 19 前端技术栈与 FSD 硬边界 |
| 状态栏运行时设计 | `docs/frontend/statusbar-runtime/README.md`、`api-catalog.md` | 同源 iframe 跑完整 JS，兼容酒馆助手 166 个函数的 API（目录即规范）；框架无关 |
| 状态栏验收样例 | `tests/fixtures/characters/黑杰克.json`、`blackjack-table.html`、`build.mjs`、`tests/statusbar-blackjack-fixture.test.mjs` | 首条消息是 ```html 围栏里的 21 点游戏，15 项宿主自检 |
| 工具 | `scripts/api-v1-smoke.mjs`、`scripts/check-*.mjs`、`scripts/export-ts-bindings.mjs` | 工程守卫、ts-rs 导出校验与 `/api/v1` 冒烟 |
| CI | `.github/workflows/ci.yml`、`termux-dev.yml`、`release.yml`、`debug-build.yml` | 见 §3.6 |

### 2.2 这次专门搬进仓库的（以前只在手机上）

| 内容 | 位置 | 说明 |
| --- | --- | --- |
| UI 参考截图 | `docs/frontend/ui-research/maoxiang_1..5.jpg`、`tavo_1..4.jpg` | 猫箱 5 张（聊天沉浸感的参考）、Tavo 4 张（结构参考）。原在 `~/.ui-research/` |
| 分析报告 | `docs/plan/analysis-report-2026-12-17.md` | 原在 `~/RustTavern-analysis-report.md` |

### 2.3 仓库之外的（不用带，或用户自己带）

| 内容 | 在哪 | 怎么办 |
| --- | --- | --- |
| 用户正在用的安装 | 手机 `~/tauritavern-termux-arm64/`（二进制 + 旧前端 `src/` + `config.yaml` + `data/`） | **任何情况下不改它**。要在电脑上用真实数据测试，用户自己把 `data/` 目录复制过去；里面是 SillyTavern 兼容的数据（`data/default-user/…`：角色卡、聊天 jsonl、`settings.json`、预设、世界书）。里面有用户的内容，别写进任何文档 |
| `~/RustTavern-plan.md` | 手机 | 是 `docs/plan/rewrite.md` 的副本，不需要 |
| `~/.tmp-esl/` 里的其余东西 | 手机 | 一次性脚本、CI 日志、worktree。效果都在仓库里了，不用带 |
| GitHub 上的构建产物 | Actions artifacts / Termux 包 | 需要时 `gh run download <run-id>`；Termux 包 run 50228040067 |
| API 密钥、连接配置 | 用户手里 | 电脑上测试时用户自己配到 `data/…/settings.json` 或 secrets；**不要**把手机上的复制进仓库 |

### 2.4 电脑上的环境准备

```sh
git clone https://github.com/1872368714987198237/RustTavern.git && cd RustTavern && git checkout dev
git fetch origin '+refs/heads/*:refs/remotes/origin/*'   # 拿到 agent/g agent/h agent/i
# 工具：Rust stable（CI 用的是 1.100）、Node ≥ 22（本机用的是 26）、pnpm（根 package.json 用 pnpm）、gh（已登录，用于读 CI）
cargo --version && node --version && pnpm --version && gh auth status
# 电脑上的主门（与 CI 完全相同）：
cargo clippy --workspace --all-targets --keep-going -- -D warnings
cargo test --workspace --no-fail-fast
pnpm run check:frontend && pnpm run check:types && pnpm run check:logging-boundaries && pnpm run check:rust-boundaries && pnpm run test:contracts
# 或者一次跑完：
pnpm run check
# 起服务器（旧前端）：
pnpm run server:dev      # = cargo run -p rusttavern
```

接手后的第一周建议先做：`cargo test` 跑全绿 → `git merge origin/agent/i`（§6.3）→ 再碰 G/H。

---

## 3. 项目说明

### 3.1 历史

- 原项目：SillyTavern 的 fork，界面用 jQuery + 旧式模块（`src/`），后端原本也是 Node；这个 fork 把后端换成了 Rust（Tauri 时期），后来又要做成 **Android/Termux 上跑的服务器 + 网页前端**。
- 12-17 分析后发现后端里堆着大量用不到的功能（200+ slash 命令、十几种 API 源、向量、Agent 等），决定重构：先瘦身，再把正则、Markdown、Prompt 组装这些**从浏览器搬进 Rust 后端**，最后用新前端替换旧前端。

### 3.2 重构目标（三阶段）

| 阶段 | 内容 | 状态 |
| --- | --- | --- |
| Phase 0 | CI 跑通（clippy + test + 三平台 debug build）、Termux 包流水线、计划落定 | ✅ 12-17 |
| Phase 1 | 后端瘦身 G1–G8：删 ~89K 行，只经 Custom 连接（四种格式）说话 | ✅ 12-17，首次编译 7 轮 |
| Phase 2 | REST `/api/v1` 门面 + 服务端 Prompt 组装：A 门面、B 正则、C 渲染、D 宏与变量、E 世界书、F Prompt 组装、G 生成状态机与 SSE、H 首批 slash 命令、I 收尾 | A–F ✅；G/H/I 半成品 |
| Phase 3 | 新前端（原定 Vue 3，**改为 React**）：Tavo 的结构 + 猫箱的聊天沉浸感；状态栏运行时兼容酒馆助手 | 未开始 |

### 3.3 后端架构

12 个 crate，严格分层（`docs/architecture/BackendStructure.md`；`pnpm run check:rust-boundaries` 检查）：

```
rusttavern（宿主：axum 服务器、composition、commands、server/api）
  └─ tt-application（服务：用例编排、DTO；不碰具体 IO）
       ├─ tt-domain（模型、纯规则：宏引擎、世界书条目、正则脚本模型…）
       ├─ tt-ports（端口 trait：仓储、渲染、Tokenizer；实现放 adapter）
       │    └─ tt-contracts（跨端契约常量）
       └─ tt-adapter-*（具体 IO）
            ├─ tt-adapter-http          出站 HTTP
            ├─ tt-adapter-provider-http  LLM 网关（Custom 四格式）
            ├─ tt-adapter-render         comrak + ammonia（Phase 2 C 新增）
            ├─ tt-adapter-storage-core   聊天、设置的文件仓储
            ├─ tt-adapter-storage-userdata 角色卡、头像等的文件仓储
            ├─ tt-adapter-tokenization   Claude 分词器（miktik；resources/tokenizers/claude.json.gz）
            └─ tt-adapter-media          媒体
```

- 依赖方向只能向下：domain ← application ← ports ← adapters ← host。`tt-domain` 里没有 IO、没有 tokio。
- 单一 API 面：`/api/v1/*`（snake_case，统一错误 `{"error":{"code","message"}}`）；旧 invoke 通道已随旧前端退役删除。
- 组合根：`crates/rusttavern/src/app/composition/`（`services/mod.rs` 建 `Services` 结构体，`repositories.rs` 建仓储）；`app/state.rs` 是 `AppState`。
- Rust 行数：179,509（重构前）→ 81,245（Phase 1 后）→ 91,273（现在，Phase 2 加了约 1 万行）。

### 3.4 运行形态与数据

- 服务器是一个二进制（`cargo build -p rusttavern`），读 `config.yaml`（数据根目录、端口等；`crates/tt-ports/src/runtime_paths.rs`），数据目录与 SillyTavern 兼容：`data/default-user/characters/*.png|json`、`chats/<character>/*.jsonl`、`settings.json`（ST 的设置文档，新模型字段放在 `xTauritavern` 命名空间下）、`worlds/*.json`、`presets/openai/*.json`、`presets/<kind>/…`。
- 手机上的安装（`~/tauritavern-termux-arm64/`）就是这个二进制 + 旧前端 `src/` + 数据；Termux 包由 `termux-dev.yml` 出（`scripts/pack-termux.mjs`）。
- 预设种类：`chat_completion`（= 旧名 openai）/ `instruct` / `context` / `sysprompt` / `reasoning`。

### 3.5 `/api/v1` 现有端点（20 个，详见 `docs/api/v1.md`）

| 资源 | 端点 |
| --- | --- |
| 角色 | `GET /characters`、`GET /characters/{name}`、`GET /characters/{name}/chats` |
| 聊天 | `GET /chats`、`GET /chats/{character}/{file}` |
| 群聊 / 人设 | `GET /groups`、`GET /groups/{id}`、`GET /personas` |
| 预设 / 设置 | `GET /presets/chat_completion`、`GET /presets/chat_completion/{name}`、`GET /settings` |
| 世界书 | `GET /worldinfo`、`GET /worldinfo/lore`、`POST /worldinfo/activate` |
| 引擎 | `POST /regex/apply`、`POST /render`、`POST /macros/expand`、`GET /variables`、`POST /prompt/assemble` |
| SSE | `GET /events`、`GET /stream/{id}`（step A 的骨架，G 要扩展） |
| 健康 | `GET /health` |

### 3.6 CI / 发布

- `ci.yml`：push 到 `main` / `dev` / `agent/*`（只改文档的不触发）和 PR 时跑：`pnpm run web:build`（旧前端）→ `check:frontend` / `check:types` / `check:logging-boundaries` / `check:rust-boundaries` / `test:contracts` → `cargo clippy --workspace --all-targets --keep-going -- -D warnings` → `cargo test --workspace --no-fail-fast` → `cargo build --release -p rusttavern`；三平台 debug build 只在 PR 和 `main`。有 `workflow_dispatch`。
- `termux-dev.yml`：commit message 带 `[termux]` 或手动 `gh workflow run termux-dev.yml --ref dev`，约 6 分钟出 Termux 包。
- `release.yml`：打 `v*` tag 触发。`debug-build.yml`：手动。
- 读 CI 错误：`node scripts/local-rust-tools/ci-errors.mjs <run-id> "rust"`；完整日志 `gh run view <run-id> --log --job <job-id>`。
- **电脑上 cargo 可用之后**，"预留 3–8 轮 CI 修正"这条不再适用：本地跑 clippy/test 到绿再推，CI 应该一次过。

---

## 4. 用户与协作规则

### 4.1 用户

- 中文沟通；喜欢短、直接、一次说清、用数字说话（前后对比表）；不要翻来覆去改口径。
- 每个阶段开工前给 ≤ 2 页设计，用户回"确认"才动手。Phase 2 整体已确认；**Phase 3（React）需要重新给一页设计并确认**（技术栈变了）。
- 用户白天上班，主要靠邮件通知知道"还在干活"：CI 失败邮件对他不是坏事，但别为了细枝末节单独推送。
- **绝不要在回复、代码、文档、测试里写出用户正则规则的具体内容**（那些词会触发内容审查，整条回复会被拦掉）。提到时只说"用户的 N 条规则"。用户的角色卡、聊天内容同理。

### 4.2 硬规则（`AGENTS.md` 是权威，这里是要点）

1. **架构边界**：host 只放 axum + composition + commands + glue；HTTP-free 的 IO 放 adapter；repository trait / outbound port 放 tt-ports；不为单个实现造 trait。
2. **错误处理**：fail fast，不静默降级；预期内的恢复路径要对调用者可见（例如分词器加载失败 → 退回估算，但在响应里标 `counting: "estimate"`）。
3. **DTO**：应用层与表现层之间用 DTO；前端类型由 Rust 导出（ts-rs，I 步在做），不手写。
4. **测试**：核心仓储迁移或格式语义变更必须保留最小可运行测试；测试是手机上唯一的验证手段，接手后也请保持每个服务都有确定性测试（参考 `prompt_assembly/build.rs` 的测试写法：字符计数器代替分词器）。
5. **编译纪律**：手机上不跑 cargo 的规则在电脑上作废；取代它的是：**推送前本地 clippy + test 全绿**。
6. **在线安装不可触碰**（§2.3）。
7. **改源码的工具**：用精确文本替换；JavaScript 的 `String.replace(a, b)` 里 `b` 含 `$$`、`$&`、`$1`、`$<…>` 会被当替换模式，搅乱过源码——用函数替换 `s.replace(a, () => b)` 或编辑工具。链式命令用 `&&`，别让失败的脚本后面的 `git push` 照样执行。
8. **文档优先**：改之前读 `docs/` 对应文档；文档与代码同步（每个步骤完成时更新 `rewrite.md` §11.2 与工作日志）。
9. **已删除的东西**：删"看起来没人用"的项之前先确认没被保留代码间接调用（Phase 1 删错过 `value_to_f64`）。

### 4.3 被用户否决、不要再提的方案

状态栏"只渲染不执行脚本"；给 BS BioTracker 做原生等价物；MVU（`Mvu` / `MvuData`）适配；内嵌 OpenAI / Gemma 词表；服务端代码高亮；后端调试页；静默编译工作流（wip 分支那套）。

### 4.4 决定记录

权威在 `rewrite.md` §1（保留 / 删除 / 技术选型 / 变更记录，带日期）。要点：

- 正则：全在 Rust 跑；存储位置不变（ST 的三处：`settings.json` 的 `extension_settings.regex`、角色卡 `data.extensions.regex_scripts`、预设 `extensions.regex_scripts`）；新模型字段放 `xTauritavern` 子对象；显示规则在 `text` 阶段（Markdown 之前）跑，HTML 阶段是本项目的扩展。
- 状态栏：完整运行 JS，同源 iframe，兼容酒馆助手（JS-Slash-Runner 4.9.3）的 API；安全靠架构（API key 只在后端），不靠沙箱。
- token 计数：不引入新词表；API 回报的 usage 为准，用于记账与校准（§11.7）；发送前的预算用 Claude 分词器 × 校准系数。
- Prompt 组装只做 chat completion（用户的四种 Custom 格式：openai_compat、openai_responses、claude_messages、gemini_interactions）；instruct / context 模板不做。
- **本次变更（12-18）：前端框架 Vue 3 → React**。影响见 §6.4；需要在 §1.4 变更记录里补一行（已补）。

---

## 5. 进度与提交（详细版见 `handoff/git-log-annotated.md`）

### 5.1 阶段总表

| 步 | 状态 | 提交范围 | CI |
| --- | --- | --- | --- |
| Phase 0 | ✅ | ac22270 … 679a4ec | 绿 |
| Phase 1（G1–G8） | ✅ | 6504222 … b0b556e | 绿；Termux 包 run 50037496955 |
| Phase 2 设计 | ✅ | 3ce0217 … b65bcf6 | — |
| A 门面 | ✅ | cac941f … 352b463 | 绿 |
| B 正则 | ✅ | 9a3b7cf | 绿 |
| C 渲染 | ✅ | e5aef33 | 绿 |
| D 宏与变量（第一批） | ✅ | 1de518e、cc1f4f8 | 绿 |
| E 世界书 | ✅ | 3d987ac | 绿 |
| A–E 首次编译 | ✅ | f865427 … 0cc05d6（13 轮） | 绿 run 50219290314 |
| F Prompt 组装 | ✅ | 7d85994 … fbdb7ec（8 轮） | 绿 run 50227542217；Termux run 50228040067 |
| G 生成状态机 + SSE | 🔶 半成品 | `agent/g` 61dcfb9（3,422 行，未编译） | — |
| H 首批 slash 命令 | 🔶 半成品 | `agent/h` a4a8628（1,669 行，未编译） | — |
| I 忽略测试 + ts-rs | 🔶 大半 | `agent/i` 2ecb70d（6 个测试解 ignore 已绿 run 50253103595；ts-rs 依赖未验证） | — |
| Phase 3 React 前端 | ⬜ 未开始 | — | — |

### 5.2 数字

- 历史快照（12-18）：Rust 179,509 → 81,245（Phase 1）→ 91,273 行；14 → 11 → 12 crates；旧前端契约测试已随 2026-12-30 瘦身删除；当前仓库约 220K 行 / ~1,350 文件（-65%+）。
- `/api/v1`：20 个路由；契约测试 `tests/api-v1-routes-contract.test.mjs` 保证路由表 = `docs/api/v1.md` = 冒烟脚本。
- 测试：最后一次全绿 run 50227542217（`fbdb7ec`）；此后 dev 只有文档提交。Node 测试基线 603 过，3 个因缺构建产物失败（browser startup ESM graph、chat-surface-bounded、chat-surface-virtual-adapter）——电脑上 `pnpm run web:build` 后应该就过了。

### 5.3 Phase 2 每一步做了什么（摘要；细节在工作日志和 rewrite.md §11.2）

**A 门面**：`crates/rusttavern/src/server/api/`——`error.rs` 统一错误；每个资源一个文件；`mod.rs` 的 `routes()` 与测试里的 `DATA_ROUTES`（数组长度写在类型里，加路由要改）；`security.rs` 的 CSRF 规则扩到 `/api/v1` 的写请求和流订阅；`docs/api/v1.md`；契约测试；冒烟脚本（`--snapshot <目录>` 导出渲染快照）。连接管理端点留给 G。

**B 正则**：`tt-domain/src/models/regex_script.rs`（ST 脚本模型：`placement` 逗号串、`markdownOnly`/`promptOnly`、`minDepth`/`maxDepth`（-1 = 不限）、`runOnEdit`、`substituteRegex`、何时生效的规则）；`tt-application/src/services/regex_service/`：`js_regex.rs`（解析 JS 正则字面量，`/pattern/flags`，非法 flag 回退整串）、`engine.rs`（regress 编译、LRU 缓存、`{{match}}`→`$0`、`$1`、`$<name>`、trimStrings 对捕获和整匹配都生效、模式/替换/trim 里的宏、`MacroExpander` trait、`BasicMacroExpander` 只认两个名字、每条脚本的 `RunState` 报告、`MAX_MATCHES_PER_SCRIPT` 等上限）、`sources.rs`（全局 → 预设 → 角色三级来源与允许名单 `allowList`/`allowCharacters`，`ScriptSet`）、`mod.rs`（`RegexService` 5 秒预算）。`POST /api/v1/regex/apply`。`SettingsService::sillytavern_document()` 按文件修订缓存设置文档。

**C 渲染**：新 crate `tt-adapter-render`（comrak 0.39 + ammonia 4）：`prepare.rs`（`---` 前补空行、LaTeX align → `$`、引号包 `<q>`）、`markdown.rs`（表格、删除线、自动链接、换行即 `<br>`、`github_pre_lang`、原生 HTML 透传、**写的是字节流** `io::Write`）、`code_blocks.rs`（围栏语言是 html 或无语言且像文档 → `<pre lang data-render="html">`）、`sanitize.rs`（ammonia：脚本与事件属性删除；保留 `style`、内联 SVG、音视频；`data-*`/`aria-*` 要用 `add_generic_attribute_prefixes`；`<style>` 块用 `custom-style` 占位绕过净化再放回）；端口 `tt-ports/src/rendering.rs`；`tt-application/src/services/message_renderer/`（显示规则 text 阶段 → Markdown → html 阶段规则；跳过第 0 条和系统消息）。`POST /api/v1/render`。没做：渲染缓存与流式节流（G）、`<style>` 作用域（Phase 3）、旧 showdown 的下划线/emoji/图片尺寸。

**D 宏与变量（第一批）**：`tt-domain/src/macros/`：`syntax.rs`（找调用、拆参数；`!?~#` 旗标；`{{//}}`…`{{///}}` 注释；`{{/name}}` 闭合；legacy 的空格参数 `{{roll 1d20}}`；`}}}` 时贪婪）、`eval.rs`（先内后外、作用域块只走选中分支、`{{if::cond::a{{else}}b}}`、`.var`/`$var` 简写、MAX_DEPTH 48、预处理 `<USER>`→`{{user}}` 等、后处理 `\{`）、`builtin.rs`（宏清单；宏名**大小写不敏感**；`mesExamples`/`mesExamplesRaw`、`{{roll}}` `{{random}}` `{{pick}}`、`{{time}}` `{{date}}` `{{idleDuration}}` `{{timeDiff}}`…）、`env.rs`（`MacroEnv`：names/card/chat/persona/system/now/variables；`Variables` 的 `set/get/add/delete`，`addvar` 的数字相加 / 数组追加 / 字符串拼接，JS 的 `Number()` 语义 `js_number`）、`time_format.rs`（moment 格式，英文月份星期、24h）、`roll.rs`（droll 骰子）。`tt-application/src/services/macro_service/`：`SettingsFacts::from_document`、`CharacterFacts`/`ChatFacts` 从 DTO、`parse_send_date`、`SharedMacros` 实现 `MacroExpander`。`RegexRequest`/`RenderRequest` 的 `macros: Option<Arc<dyn MacroExpander>>` 让一次操作的规则与渲染共用一个环境。`POST /api/v1/macros/expand`、`GET /api/v1/variables`。没做：变量保存（G：`ChatRepository` 加改写 `chat_metadata.variables` 的方法；全局走 `SettingsService::save_user_settings_patch`）、过滤器 `>|`、变量简写运算符、本地化的星期月份。

**E 世界书激活**：`tt-domain/src/models/world_info_entry.rs`（条目模型、位置 0–7、四种次关键词逻辑、角色过滤、`WorldInfoSettings` 默认值：depth 2、budget 25%、include_names、character_strategy 1）；`tt-application/src/services/world_info_activation/`：`scan.rs`（定时效果 sticky→受保护 cooldown，按 `书名.uid` 识别；主/次关键词、`/regex/i` 形式的关键词、全词/大小写；递归等级、每轮筛选、`@@activate`/`@@dont_activate` 装饰器、分组（sticky 优先→评分→覆盖→权重）、概率、预算（含 ignoreBudget）、最少激活数；结果分桶 before/after/examples/author_note/depth_entries/outlets）、`mod.rs`（`collect_entries` 书的来源与插入策略、`scan_messages`、`estimate_tokens`）。`POST /api/v1/worldinfo/activate`（`server/api/worldinfo_activation.rs`，`activation()` 可复用）。差别：定时效果按 `书名.uid`；预算用估算（F 之后改用分词器）。

**F Prompt 组装**：`tt-application/src/services/prompt_assembly/`：`settings.rs`（`ChatCompletionSettings::from_documents(preset, settings)`：`prompts`/`prompt_order`（character_id 100001 的那份）、oai 字段，默认值照 ST；`GenerationType`、`NamesBehavior`、`PromptDefinition`）、`collection.rs`（按 order 排好、`main` 关闭时留空位、`injection_trigger`）、`budget.rs`（`ChatCompletion`：每个 prompt 一个槽位 + 尾部；`Message`/`MessageCollection`；必需要件放不下 → `BudgetExceeded`；历史用 `can_afford` 截断；`TokenCounts` 按部分；`squash_system_messages`；`TokenCounter` trait）、`build.rs`（`PromptAssembler::assemble`：`prepare_prompts`（世界信息前后、角色卡、人设、模仿、安静提示、群提示、bias、扩展提示进 main）→ 必需要件入槽 → 控制 prompt（impersonate / quiet / continue 的 prefill）→ nsfw/jailbreak/用户 prompt/enhanceDefinitions/bias → 扩展提示注入 main（start/end）→ 附着到消息 → 深度注入（绝对位置 prompt + IN_CHAT 扩展提示，按 `injection_order` 降序、按角色分消息，深度 0 在最后一条消息之后）→ 历史最新在前直到预算用完 → 示例对话整个放 → 控制 prompt 入尾 → squash；`parse_examples`；9 个测试）。`server/api/prompt.rs`：`POST /api/v1/prompt/assemble` 与 `assemble_for(state, &AssembleBody)`（聊天 → prompt 正则规则 → 世界书激活 → 作者注按 `note_interval` → 人设按位置 → 示例 → `ModelTokenCounter` 用 `TokenizationService` 的 Claude 分词器，失败退回估算并标 `counting: "estimate"`）。角色卡的 `system_prompt`/`post_history_instructions` 非空时替换 `main`/`jailbreak`。没做：instruct/context、向量、Summary、群聊（`is_group: false` 占位）、`bias`（None）。

### 5.4 G/H/I 的半成品（分支 `agent/g`、`agent/h`、`agent/i`）

三个 builder 代理在各自的 worktree 上工作到 API 用量上限停掉，半成品已提交并推送（都带 `[skip ci]`）。**都没编译过**（agent/i 的前 6 个提交除外，它们 CI 绿）。

**`agent/g`（61dcfb9）**：`crates/tt-application/src/services/generation/` 七个文件，模块头注释写得清楚：
- `mod.rs`（907 行）`GenerationService`：注册生成、跑网关、喂状态机、发 `GET /api/v1/stream/{id}` 的帧、结束后保存回复 + 变量 + 校准；
- `machine.rs`（914 行）纯同步状态机（`StreamItem` → `GenerationEvent`，照旧 `StreamingProcessor`）；
- `stream.rs`（277 行）把四种 Custom 格式的上游 SSE 读成统一词汇；
- `persist.rs`（441 行）旧 `saveReply` / swipe 记账 / `bookmarks.js` 的分支快照，存储格式照旧前端；
- `cleanup.rs`（265 行）旧 `cleanUpMessage` 里影响存储文本的部分（停止串、名字修剪、`<|endoftext|>`、`collapse_newlines`、`trim_sentences`、`trim_spaces`）；
- `request.rs`（371 行）旧 `createGenerationParameters`：从设置文档建网关请求；
- `calibration.rs`（247 行）§11.7 的校准系数（按连接记均值）。
缺：`services/mod.rs` 注册、host 端点（`server/api/generation.rs`）、`stream.rs`（SSE）接线、composition、变量保存的端口方法、文档、测试（可能有一部分）。**先读 `scratch/swarm/swarm-g.workflow.js` 的 `STEP_G`**，那是它的任务书。

**`agent/h`（a4a8628）**：`crates/tt-application/src/services/slash_command/`：`parser.rs`（599 行，移植 `SlashCommandParser.js`：命令、命名参数、引号、列表、闭包、管道、注释、`/break`）、`catalog.rs`（464 行，首批命令的名字/别名/参数/帮助）、`executor.rs`（509 行，移植 `SlashCommandClosure.execute`：管道、宏、闭包、分发）；`tt-ports/src/generation_control.rs`（88 行：`GenerationControl` trait = `start` / `abort` / `wait`，让 `/trigger` `/impersonate` `/stop` 在状态机存在前就能编译）；`macro_service/mod.rs` +8、`tt-ports/src/lib.rs` +1。缺：`services/mod.rs` 注册、端点 `POST /api/v1/slash/execute`、`GET /api/v1/slash/commands`、落地时执行一次的白名单、composition、文档、测试。任务书：`swarm-h.workflow.js` 的 `STEP_H`。

**`agent/i`**（6 个提交 + wip）：6 个 `#[ignore]` 测试全部解开——每个都查了是测试过期还是代码错（提交信息写了原因：`test(chat-backup)…held the payload lock across the automatic backup`、`test(character-index)…ran inside the revalidation window`、`test(tokenizer)…never loaded the tokenizer`、`test(settings)…ran inside the signature reuse window`、`test(card-contract)…`、`fix(card-export)…`、`chore(deps): drop uuid from tt-adapter-provider-http`），CI 绿 run 50253103595。wip 2ecb70d 加了 ts-rs 12（`Cargo.toml` ×4：`serde-compat` + `serde-json-impl` feature），但 derive 还没加、CI 步骤还没写。任务书：`swarm-i.workflow.js` 的 `STEP_I`。

---

## 6. 接下来做什么

### 6.0 顺序建议

1. 电脑上全绿（§2.4）。
2. **先合 `agent/i` 的前 6 个提交**（已绿、独立、减少后面的噪音）；ts-rs 等到 G/H 的 DTO 定型后再做。
3. **G**（最大，H 依赖它的端口）：在 `agent/g` 的基础上补齐，或者读一遍它的设计后自己写——它的任务书 `STEP_G` 列了要读的旧代码（`openai.js` `sendOpenAIRequest` ~4610、`script.js` `Generate` ~5300–5900、`saveReply`/`StreamingProcessor`、`bookmarks.js`、`variables.js`）、优先级（状态机 + 正常生成 + swipe → continue/impersonate → 变量保存 + 校准 → branch → Function Calling 循环可延后）、要求的测试。把 H 的 `GenerationControl` 端口接上。
4. **H**：在 `agent/h` 的基础上补端点、白名单、composition、测试；接上 G。
5. **I**：ts-rs 导出 + CI 导出步骤；`prune-deps`。
6. Phase 3：React 前端已完成（见 `web/` 与 `docs/frontend/REACT.md`）。

每一步：本地 clippy + test 绿 → 推 `dev` → CI → 更新 `rewrite.md` §11.2 与工作日志。

### 6.1 G 的要点（任务书全文在 `scratch/swarm/swarm-g.workflow.js`）

- 状态机纯同步、无运行时；异步壳只做 I/O 顺序。
- 操作：generate / swipe / regenerate / continue（prefill 与 nudge 由设置决定，F 已处理）/ impersonate / abort / branch。
- SSE（`GET /api/v1/stream/{id}`）：`started` `delta` `html`（用 `message_renderer`，按前缀缓存、节流）`tool_call` `usage` `done` `error`；`/api/v1/events` 加 `generation_started` `message_updated` `generation_done`。
- 控制端点 `/api/v1/generation/{start,abort,status}`。
- 持久化：回复（新消息 / swipe / 续写）走现有 chat 服务；变量 → `chat_metadata.variables`（新端口方法）、全局 → `SettingsService::save_user_settings_patch`。
- 校准：API 回报的 prompt tokens ÷ 我们的估算，按连接记，乘进 `prompt.rs` 的 `ModelTokenCounter`。
- LLM 网关：复用 `chat_completion_service`（四种 Custom 格式的 payload makers 与流式客户端都在），不要写新的 HTTP 客户端。

### 6.2 H 的要点（任务书 `swarm-h.workflow.js`）

- 首批：`/hide /unhide /pin /unpin /del /add /inject /send /sendas /sys /impersonate /trigger /abort /if /echo /setvar /getvar /setglobalvar /getglobalvar`。
- 卡内嵌入的命令在消息落地时执行一次（旧前端的消息级白名单，读 `slash-commands.js` 确认）；输入框命令也由后端执行。
- `/if` 的比较不用 eval。
- 变量命令必须和宏引擎读写同一个存储（通过请求的共享宏环境）。
- 端点：`POST /api/v1/slash/execute`（含 `dry_run` 解析预览）、`GET /api/v1/slash/commands`。

### 6.3 I 的要点

- `agent/i` 已解开 6 个 ignore；合并后确认它们在电脑上也过。
- ts-rs：derive `TS` 到 `/api/v1` 的请求/响应类型（`tt-application/src/dto/*`、`server/api/*.rs` 里被序列化的结构体），`cargo test export_bindings` 输出到 `web/src/generated/`，CI 加导出并提交/校验的步骤；注意 `#[serde(flatten)]`、`Option` + `skip_serializing_if`、枚举标签、`serde_json::Value` 字段、`HashMap` 键。
- `node scripts/local-rust-tools/prune-deps.mjs` 只报告；确认后再删。

### 6.4 Phase 3：React 前端（12-18 用户决定：Vue → React）

**不变的**：
- 硬边界（`rewrite.md` §6、`docs/frontend/CONVENTIONS.md` 的精神）：依赖只能 `app → pages → features → entities → shared`，features 之间不得互相 import；单文件 ≤ 250 行（软约束）；状态用细粒度响应式（React 里对应：组件内 `useState`/`useReducer`，跨组件用轻量 store，不要一棵全局大 store）；请求只经 feature 的 `api.ts`；**正则、Markdown、Prompt 组装全在 Rust 后端，浏览器里不跑**。
- 状态栏运行时设计（`docs/frontend/statusbar-runtime/`）：同源 iframe、不沙箱、自己的 prelude 定义宿主函数、兼容酒馆助手 166 个函数（`api-catalog.md`，由 `scripts/statusbar-api-catalog.mjs` 从酒馆助手的 `@types/` 生成）；`data-render="html"` 标记约定；"允许状态栏脚本"开关默认开；验收样例 `tests/statusbar-blackjack-fixture.test.mjs`。
- UI 方向：Tavo 的结构 + 猫箱的聊天沉浸感（截图在 `docs/frontend/ui-research/`）。
- 前端类型由 Rust 导出（ts-rs）。

**要变的**：
- React 版手册见 `docs/frontend/REACT.md` 与 `docs/frontend/CONVENTIONS.md`（组件 = 函数组件 + hooks；路由；数据获取；虚拟列表 `tanstack-virtual`；`vitest`；Vite 构建）。
- `scripts/check-frontend-guardrails.mjs` 检查 React 对应规则（层级边界、跨 feature 引用、文件大小软警告、HTML 注入方式等）。
- `rewrite.md` §1.4 变更记录已补。

**已落地技术栈**：React 19 + TypeScript + Vite；路由 TanStack Router；服务端状态 TanStack Query；客户端状态 Zustand（细粒度 store）；样式 Tailwind v4 + CSS 变量；聊天列表 TanStack Virtual；测试 Vitest；严格 TypeScript + ESLint；目录按 FSD 五层。详见 `docs/frontend/REACT.md`。

---

## 7. 规范与实现索引

旧前端（`src/`）已删除；当前规格以 Rust 实现、契约测试与以下文档为准：

| 要做什么 | 读哪里 |
| --- | --- |
| 后端架构与落点 | `docs/architecture/BackendStructure.md` |
| REST / SSE 契约 | `docs/api/v1.md` |
| 状态栏运行时 | `docs/frontend/statusbar-runtime/`；酒馆助手 JS-Slash-Runner 的 API 目录 |
| 前端技术栈与硬边界 | `docs/frontend/REACT.md`、`docs/frontend/CONVENTIONS.md` |
| token 计数与校准 | `resources/tokenizers/claude.json.gz`；`rewrite.md` §11.7 |

---

## 8. 工具与流程

### 8.1 本地门（电脑上 cargo 是主门；这些是快速预检）

- `cargo clippy --workspace --all-targets --keep-going -- -D warnings`
- `cargo test --workspace --no-fail-fast`
- `node scripts/check-logging-boundaries.mjs`、`node scripts/check-frontend-guardrails.mjs`、`node scripts/check-rust-crate-boundaries.mjs`（需要 cargo metadata；`--source-only` 可跳过 metadata）
- `node --test tests/api-v1-routes-contract.test.mjs`（路由表 = 文档 = 冒烟）
- `node --test --test-concurrency=1 "tests/**/*.test.mjs"`

### 8.2 加一个 `/api/v1` 端点的清单

`server/api/mod.rs` 的 `routes()` 一行 + 测试里 `DATA_ROUTES` 一行（数组长度在类型里）；`docs/api/v1.md` 表格一行 + 形状一节；`scripts/api-v1-smoke.mjs` 一个 `report(...)`；处理函数用 `app_state(&server).await?`、`body_error`、`ApiError::from(...).with_context(...)`；请求体带 `#[serde(flatten)] scope: ChatScope`，用 `resolve(&state, &scope)` 拿到 card / chat / scripts / 共享宏环境。

### 8.3 CI 循环（电脑上仍然需要：手机/CI 的工具链版本、三平台 build、Termux 包）

本机无本地 `cargo` 时优先使用 `colab-build` 增量编译；推送后可用 `gh run view <run-id> --log --job <job-id>` 查看 CI 错误。注意：一次推送如果最后一个提交只改文档，GitHub 不启动 CI（`paths-ignore`），要手动 `gh workflow run ci.yml --ref dev`。

### 8.4 测试写法（手机上形成的习惯，值得保留）

- 服务逻辑写成纯函数 + 薄异步壳，测试不需要运行时（`#[test]`）；必须异步的用 `#[tokio::test]`（不要和 `#[test]` 叠）。
- 用确定性的替身：字符计数器代替分词器（`prompt_assembly/build.rs` 的 `Chars`）、假网关、内存仓储。
- 测试期望要照旧代码写；失败时先问"代码错还是期望错"，去读旧前端那一几行，不猜。

### 8.5 Swarm 的经验（如果在电脑上再用多代理）

- 协议本身是对的（各自 worktree + 分支、只推自己的分支、`agent/*` 分支跑 CI、本地门后才推、整合代理最后合并）。
- 工作流内部的代理无法被协调者 `steer`，也没有工具停掉工作流；所以每个工作流只放一个代理，整合单独跑。
- 三个代理的用量很大（G 读了 40 多分钟才写第一行代码就花了 ~30 万 token）；API 的 5 小时上限把三个一起打断了。电脑上用别的 agent 时注意用量上限。
- 代理写的模块头注释很好，接手时先读 `agent/g`、`agent/h` 的模块头。

---

## 9. 已知问题与风险

1. **G/H 半成品没编译过**：`agent/g`、`agent/h` 的 5,000 行大概率要几轮 clippy 才过；先在电脑上 `cargo check`。
2. **从没在真实数据上跑过**：A–F 只有单元测试和 CI；冒烟脚本 `scripts/api-v1-smoke.mjs` 从未对跑起来的服务器执行过。接手后用用户数据的**副本**跑一次。
3. `server/api/prompt.rs` 里 `is_group: false`、`bias: None` 是占位；群聊和 bias 在 G 或之后补。
4. 作者注只做了 `note_position` 0/1/2 和人设位置 0/2/3/4 的组合；Summary（`1_memory`）、向量没有（用户没装 Summary 扩展）。
5. Node 测试基线有 3 个因缺构建产物失败；电脑上 `pnpm run web:build` 后应消失，若仍失败再查。
6. `Cargo.lock` 里有已删 crate 的旧条目；电脑上 `cargo build` 会自动更新，提交即可。
7. 旧前端与旧前端契约测试已随 2026-12-30 瘦身删除，历史记录只在 git 与 `rewrite.md`。
8. 分词器只有 Claude 的；校准系数是补救，不是解决。

---

## 10. 术语与路径

- **ST**：SillyTavern。**Custom 四格式**：openai_compat / openai_responses / claude_messages / gemini_interactions。**酒馆助手**：JS-Slash-Runner。**猫箱 / Tavo**：UI 参考。
- **ChatScope**：`character`、`chat`、`user_name`、`preset` 四个通用字段；`resolve()` 把它们变成 card / chat / 正则脚本集 / 一个共享的宏环境。
- **`xTauritavern`**：新模型在 ST 存储里的命名空间（camelCase，默认值省略）。
- **手机路径**（已废弃，仅会话记录里出现）：仓库 `~/RustTavern`，临时 `~/.tmp-esl`，安装 `~/tauritavern-termux-arm64`，计划副本 `~/RustTavern-plan.md`。

## 附录：已删除的历史材料

历史交接日志、swarm 脚本与会话记录已在 2026-12-30 仓库瘦身中删除；需要追溯时使用 git 历史与 `docs/plan/rewrite.md`。
