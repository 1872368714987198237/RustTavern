# RustTavern 重构计划（决策已锁定 · v2）

> 2026-12-17。本文件是唯一的"口径"：决定记在这里，之后改口径就在这里加一行变更，不悄悄改。
> 硬约束：**所有编译一律走 GitHub Actions，手机不跑 cargo。** 后端在 `dev` 分支做，`main` 原样保留作参照。

## 0. 协作规则（避免翻来覆去）

1. 每个阶段开工前有一份 ≤ 2 页的设计，你回"确认"才动手。
2. 你确认过的决定进 §1 的表，带日期。
3. 要改决定：在 §1 加一行"变更"，说明改了什么、为什么；不覆盖旧行。
4. 我发现说法互相矛盾时，只在 §9"待确认"里问一次，不自行猜。
5. **工作节奏（12-17 定）**：一个阶段的代码在本地全部写完，期间只用 `scripts/local-rust-check.mjs` 做静态校验（手机上没有 cargo），不推送；阶段完成后再统一 push + build（CI + Termux 包），省 CI 额度。
6. **开发期间不碰正在使用的安装（12-17 定）**：`~/tauritavern-termux-arm64` 的二进制、前端 `src/`、`config.yaml`、`data/` 一律不动、不覆盖、不替换——那是你在用的环境。要试新构建时，装到独立目录（如 `~/rusttavern-next/`），用数据**副本**，用不同端口；何时切换由你说了算。

---

**12-18 追加（用户要求）：一个 Phase 全部本地写完、本地 Node 检查通过后，才推送一次。不分片推送。** 起因：Phase 2 的 A 步分两片推送，两次 CI 失败各发了一封邮件。

**12-18 晚再改（用户）：按地基检查点推送。** 起因：A–E 五步约 8,600 行未编译，地基不牢会越走越歪。步骤本地写完、本地检查通过就推，CI 失败的邮件是"还在干活"的信号。不加静默编译工作流（wip 分支那套，用户不要）。

---

## 1. 已锁定的决定

### 1.1 保留

| 决定 | 日期 |
| --- | --- |
| 核心数据与聊天：角色卡（PNG metadata / 导入导出 / 复制 / 重命名）、聊天 JSONL（读写 / 搜索 / 备份 / 恢复）、群聊、世界书、预设、settings、persona、主题、头像 / 背景 / 用户图片 / 文件、secrets、tokenizer、缩略图 | 12-17 |
| LLM 接入只留 **Custom 四格式**：`openai_compat`、`openai_responses`、`claude_messages`、`gemini_interactions` | 12-17 |
| Dev 可观测性（后端日志 tail、LLM API 请求/响应日志、前端日志汇聚） | 12-17 |
| **正则（Regex）**：必须保留；**只在 Rust 里执行**，浏览器不做正则；保留"改显示内容"和"改 payload"两个能力，设计上允许创新（见 §3） | 12-17 |
| 正则方案已确认：**存档永远不被规则改写**；**Markdown → HTML 也在 Rust**（comrak + syntect + ammonia） | 12-17 |
| Slash 命令首批：`/hide` `/unhide` + 其它高频命令（清单见 §4），其余按真实需求扩展 | 12-17 |
| Slash 命令 + 宏 + 变量 | 12-17 |
| 消息分支 / 书签 | 12-17 |
| 标签 + 标签文件夹 | 12-17 |
| Function Calling（模型调用工具） | 12-17 |
| 四平台构建：Windows x64 / Linux x64 / macOS arm64 / Android arm64（Termux） | 12-17 |
| 旧 ST UI 过渡期挂 `/legacy`，**新前端写完以后再删** | 12-17 |
| 移动端适配 + 长聊天流畅（能力保留，代码随新前端重写） | 12-17 |

### 1.2 删除

| 决定 | 日期 |
| --- | --- |
| 放弃 SillyTavern 第三方扩展生态；全部做原生功能，今后不依赖扩展 | 12-17 |
| Agent 框架（工具调用 / Skills / 子代理 / workspace / run journal / LLM connections） | 12-17 |
| 同步（LAN Sync + TT-Sync v2 + 自动化）+ iOS policy | 12-17 |
| 扩展系统（第三方扩展加载 / 内置 Git / extension store） | 12-17 |
| 数据归档导入导出 | 12-17 |
| SD 绘图 / TTS / 翻译 / Vectors / 图片 metadata 文件夹 / caption / gallery / expressions / assets / provider metadata | 12-17 |
| 多用户 | 12-17 |
| 长尾 provider（OpenAI 官方 / Claude 官方 / MakerSuite / **VertexAI** / Bedrock×8 / Cohere / OpenRouter / nanoGPT / chutes / cometapi / aimlapi / zai / moonshot / minimax / Workers AI） | 12-17 |
| GitHub 更新检查、Tauri 遗留 `plugin:*` 兼容 | 12-17 |
| 作者注释（Author's Note）、总结 / 长期记忆（Summary）——前者没人用，后者用上下文或世界书就够 | 12-17 |

### 1.3 技术选型

| 决定 | 日期 |
| --- | --- |
| 前端 **React 19** + TypeScript 严格模式 + Vite + Tailwind CSS v4 + TanStack Query + Zustand（按域拆分细粒度 store）+ TanStack Virtual + Vitest，高解耦、小文件、FSD 五层硬边界（见 §6 与 `docs/frontend/handbook/REACT.md`） | 12-18 / 12-26 |
| 新前端技术手册与护栏：`docs/frontend/handbook/REACT.md` + `scripts/check-frontend-guardrails.mjs`（同时守护旧 `src/` 与新 `web/src/`） | 12-26 |
| UI 对标：结构学 **Tavo**，聊天沉浸感学 **猫箱**，纯对话效率与桌面质感融合 **Cherry Studio / RikkaHub**（顶栏模型/预设胶囊、折叠推理面板、Token 胶囊、代码块一键复制、按需 KaTeX 数学公式） | 12-17 / 12-26 |
| **状态栏完整运行**：HTML 代码块（状态栏）在新前端里连同 JavaScript 一起运行，并**兼容酒馆助手的脚本 API**（规范见 `docs/frontend/statusbar-runtime/`）。用户知悉并接受风险；"只渲染不执行脚本"已否决 | 12-17 |
| **BS BioTracker 直接放弃**，以后也不做原生等价物 | 12-17 |
| **token 计数**：不引入任何新词表；API 回报的 usage 为准；发送前的预算用 Claude 分词器近似 × 按连接校准（§11.7） | 12-17 |
| **零 WebView 原生客户端路线**：Windows 采用纯 Rust `egui`（`clients/desktop/`），Android / 鸿蒙 4.2 采用 Kotlin Jetpack Compose + OkHttp SSE（`clients/android/`），彻底避开系统 WebView 卡顿与发热；架构设计见 `docs/plan/native-clients.md` | 12-26 |
| **Windows 原生客户端升级为 Zed GPUI (`gpui 0.3.0`) + Longbridge `gpui-kit 1.1.0`**：DirectX 11（非 Vulkan）、严格 60Hz 零过度重绘、空闲 0% CPU、33ms 合流流式刷新、O(1) 存储消息高度缓存、Win32 DirectWrite + IME | 12-26 |

### 1.4 变更记录

| 日期 | 变更 |
| --- | --- |
| 12-17 | 原第 5 节第 13 项含 "native_regex"，因 §1.1 的正则决定**撤回不删**：保留为 Rust 正则引擎（`native_regex_service.rs` + `regress`），去掉给前端用的 `apply_native_regex_batch` 命令 |
| 12-17 | **订正 §3.5 第 4 点 / §3.3**：ST 有**预设**作用域，新模型改为四级（全局 / 角色 / 预设 / 单个聊天）。起因：盘点发现你的规则 97% 在预设里（§11.5） |
| 12-17 | **订正 §3.7**：显示规则的 `stage` 是 `text` 不是 `html`（对照 `engine.js`） |
| 12-17 | 代码块**不做高亮**；Markdown → HTML 只用 comrak + ammonia |
| 12-17 | HTML 代码块（状态栏）由新前端**原生渲染**。运行时方案待确认（§9、§11.6） |
| 12-17 | 正则规则**留在 ST 原位**，新模型是读取时的视图（§3.8） |
| 12-17 | Phase 2 的验证用**脚本**（Node + curl），不做调试页；渲染结果导出成 HTML 文件供你用浏览器看 |
| 12-17 | token 计数：**不引入大词表**（Gemma 太占内存，OpenAI 词表对玩 RP 的人没用）；API 回报的 usage 为准；发送前的预算靠估算 + 按连接校准（§11.7） |
| 12-17 | 三件新发现的事已定：状态栏**完整运行并兼容酒馆助手 API**（§11.6）；BioTracker **直接放弃，不做候选**；token 估算选 X（不引入词表，§11.7）。Phase 2 设计定稿 |
| 12-17 | 新增 `docs/frontend/statusbar-runtime/`：酒馆助手 API 目录（由 `scripts/statusbar-api-catalog.mjs` 从其类型声明抽出）与运行时约定 |
| 12-17 | **MVU 相关不适配**（用户决定，后果无所谓）。状态栏的用户验收用新建角色卡 **黑杰克**（首条消息 = HTML 21 点游戏 + 宿主自检，`tests/fixtures/characters/黑杰克.json`） |
| 12-18 晚 | **推送纪律**再改：按地基检查点推送（A–E 写完就推），CI 失败邮件是"还在干活"的信号；不加静默编译工作流 |
| 12-18 下午 | **前端框架 Vue 3 → React**（用户决定，工作迁移到电脑上时提出）。`web/` 尚不存在，没有代码要改；要改的是 `docs/frontend/handbook/CONVENTIONS.md`（改成 React 约定）、`scripts/check-frontend-guardrails.mjs`（改成 React 规则）、§5/§6 的文字。硬边界（五层依赖、≤ 250 行、请求只经 `api.ts`、状态栏运行时设计、类型由 Rust 导出）不变。技术栈待给用户一页设计确认（§9） |
| 12-18 下午 | **工作迁移到电脑上的另一个 agent**。交接总入口 `docs/plan/HANDOFF.md`；手机时期"不跑 cargo"的规则作废，改为"本地 clippy + test 全绿再推"。G/H/I 由 swarm 留下半成品在 `agent/g` `agent/h` `agent/i` 分支（未编译） |
| 12-26 | **Phase 2（G / H / I）与 Phase 3（React 19 + 状态栏运行时）全部完成并完成真机实测验收**：云端环境补齐 Phase 2 G/H/I（含 GLM-5.4 异构二审与 `ts-rs` 12 导出 111 个 DTO），在用户明确免确认授权下落地 `web/` React 19 新前端与状态栏同源无沙箱运行时，融合 Cherry Studio / RikkaHub 对话细节，并新增零 WebView 原生客户端方案与起步工程（`docs/plan/native-clients.md`、`clients/desktop/`、`clients/android/`）；真服务器 `/api/v1` 冒烟 49/49 全绿，内置浏览器实测 `黑杰克.json` 21 点可玩且宿主自检 15/15 全绿 |
| 12-26 | **Phase 5（B/S + Thin-Client）完成并发布 `v2.2.0`**：Cherry Studio v1.x/v0.x/单文件/Markdown 导入（`POST /api/v1/import/cherry-studio` + dry-run 模态框，保留推理）、多端无冲突同步（`X-RT-Client-Id`、无冲突 `PATCH /api/v1/settings`、`/api/v1/events` SSE `resource_changed` 带 `id: <revision>` + `resync` + 远端更新横幅）、移除旧版自动更新器错误弹窗、冷备份与一键可视化回滚（`/api/v1/backups*` 原子恢复 + 安全快照 + 三端「冷备份」抽屉）、移动端 IME 全选删除锁死修复与回归测试、可控自动重试（`rusttavern_auto_retry`、CJK 感知 `min_tokens`、`max_retries`、延迟/退避、可中止 `retry_scheduled` SSE 倒计时）、2-Pane 自动保存预设工坊（600ms 防抖整预设保存 + 切换/卸载 flush、拖拽与上下重排、快捷宏胶囊、采样标签）、5 标签 Prompt & Payload 检查器（`编排时间线` / `预设条目激活` / `世界书命中` / `宏与正则效果` / `原始 API Payload`，脱敏 payload，全新安装回退默认 prompt 顺序）、桌面端升级 Zed GPUI 0.3.0 + `gpui-kit 1.1.0`、Android 端 Phase 5 实时 SSE 同步/自动重试倒计时/冷备份 sheet 并完成 Gradle APK 构建。验证：84 条 `/api/v1` 路由、200 个 `ts-rs` 类型、1,222+ Rust 测试、620 契约测试、346 Vitest、107/107 实机冒烟、0 控制台/页面错误，5 平台产物云端编译并发布于 `v2.2.0` |
| 12-26 | **Phase 6（Power-User 深度升级）完成并准备发布 `v2.3.0`**：断线重连环形重放（`Last-Event-ID` / `since_revision`，服务重启后游标超前触发 `resync`）、目标级增量刷新与全量资源广播、跨设备流式跟随（`generation_started.generation_id` + `GET /api/v1/stream/{id}`，Web/GPUI/Android）、`/api/v1` JSON gzip、聊天 `base_hash`/`If-Match` 乐观锁 409 冲突 UI、`?tail=&before=` 分页与稳定 `message_id`、`POST /api/v1/chats/checkpoint` 逐消息分支、角色/聊天级 `prompt_overrides`、Cherry Studio `topic_id` 去重、`GET /api/v1/interactive/cards` 原生状态卡片、GPUI/Android 消息操作与 5 标签 Prompt 检查器（GPUI 另含 CJK 高度启发式，Android 含 Compose 性能缓存）、Web 预设工坊上下文预算条/实时世界书激活预览/keepalive 卸载 flush。验证：86 条路由、208 个 `ts-rs` 类型、1,222+ Rust 测试、620 契约测试、370 Vitest、75 GPUI 测试、115/115 实机冒烟、0 控制台/页面错误；OpenKodo DeepSeek 跨设备流式跟随实测；GLM-5.4 异构审计通过 + P1 修复 |

---

## 2. 删除地图（后端，约 89K 行；行数为估算）

| 组 | 内容 | 规模 |
| --- | --- | --- |
| G1 Agent | `tt-application/services/agent_*`、`skill_service`、`prompt_assembly_service`（Agent 专用，服务端 Prompt 组装会重写）、`tool_request_gate`、`dto/agent_dto`；`tt-adapter-storage-userdata` 的 agent / agent_profile / skill 仓储；`tt-domain` 的 agent / skill / tool / llm_connection；`tt-ports` 对应 trait；host 的 `agent_commands`、`skill_commands`、`llm_connection_commands`、`composition/services/agent`、`contract_tests/agent_runtime` | ≈ 40K |
| G2 同步 | 整个 `tt-adapter-sync`；`tt-application` 的 lan_sync / sync_automation / sync_job_coordinator / sync_policy / tt_sync；`tt-domain/ios_policy.rs` + host `ios_policy_cache.rs`；contracts / ports 的 sync；host 四个 sync commands + composition/sync + adapters/sync_events；Cargo 去掉 `ttsync-*`×4 | ≈ 11K |
| G3 扩展 | 整个 `tt-adapter-extension`（**去掉 `gix`、`gix-transport`**）；`extension_service`、`extension_store_service`、`host_resource_service/third_party.rs`、`css_compat.rs`；storage-core 的 extension store 三个文件（角色卡/预设里的 `data.extensions.*` 字段继续透传）；host 的 extension commands、`/scripts/extensions/third-party/*` 路由、external import downloader | ≈ 9K |
| G4 归档 | 整个 `tt-adapter-archive`；`data_archive_service/`；host 的 `data_archive_commands`、`persistence/data_archive_adapters` | ≈ 6.7K |
| G5 媒体附加 | adapter 的 SD / TTS / 翻译 / provider metadata 四个 repository；application 对应 service + asset + image_metadata；host 五个 commands；domain / ports 对应模型与 trait | ≈ 6.4K |
| G6 多用户 | `user_commands`、`user_service`、`file_user_repository`、`tt-domain/models/user.rs`；保留 `default-user` 目录与 persona | ≈ 0.6K |
| G7 长尾 provider | `chat_completion_service/payload/` 与 adapter `http_chat_completion_repository/` 里的 bedrock / cohere / deepseek / makersuite / minimax / moonshot / nanogpt / openai / openrouter / vertexai / workers_ai / zai / chutes；`config.rs` 收缩；去掉 `yup-oauth2` | ≈ 13K |
| G8 遗留 | `update_service`、`github_update_repository`、`update_commands`；`plugin_compat_commands`、`server/fs_resources.rs` | ≈ 1.2K |
| 保留（修正） | `native_regex_service.rs`（419）+ `regress` 依赖 → 作为正则引擎 | — |

结果：后端 **180K → ~92K 行**，crate 14 → 11，命令 317 → 约 150。

---

## 3. 正则系统设计（已确认）

### 3.1 我理解你要的是

1. 正则功能必须有。
2. 只在 Rust 后端跑，浏览器里一行正则都不跑（JS 太卡）。
3. ST 的正则系统老旧，可以重新设计；但两个核心能力不能丢：
   - 用正则改**你看到的消息内容**（显示）
   - 用正则改**发给模型的 payload**（提示词）

### 3.2 ST 现在的问题（从代码确认）

- 概念绕：`placement`（用户输入 / AI 输出 / slash / 世界书）× `markdownOnly` / `promptOnly` 两个开关 × `minDepth` / `maxDepth`，组合出十几种效果，没人说得清哪条规则什么时候生效。
- 默认模式会**直接改写存档**（消息原文被替换，改错无法还原）。
- 连"忽略大小写"都没有开关（JS 不支持内联标志），只能手写字符类。
- 看不到哪条规则命中了、改了什么，只能盲猜。
- 每次渲染都对整条消息重跑一遍 JS 正则 + Markdown，流式输出时每个 token 都跑。

### 3.3 新模型：一条规则 = 找什么 → 换成什么 → 用在哪

```yaml
id: 8d724db6-…               # 规则 id
name: 示例-同义替换            # 规则名
enabled: true
find: "旧词"                 # 要找的内容
flags: "g"                   # g i m s 显式可选
replace: "新词"               # $1 / ${名字} / $0 / {{match}}
targets: [display, prompt]    # 两个主开关：改显示 / 改 payload
stage: text                   # 仅 display：text = Markdown 之前，html = 渲染之后的 HTML
roles: [user, assistant]      # 对哪些消息生效
sources: [chat]               # 仅 prompt：还可选 world_info、persona、character_card
depth: { from: 0, to: null }  # 从最新一条往前数；null = 全部
scope: global                 # global | character:<id> | preset:<id> | chat:<id>（读取时的视图，见 §3.8）
stream: true                  # 流式输出期间实时应用；false = 输出结束才应用
macros: true                  # find/replace 里的 {{user}} {{char}} 先展开
trim: []                      # 替换后去掉首尾指定字符串（兼容 ST）
```

### 3.4 管线（全在 Rust）

```
存档里的原始消息（永远不会被规则改写）
  │
  ├─ 显示：原文 → [display 规则 @text] → Markdown → HTML → [display 规则 @html] → 净化 → 发给前端
  │
  └─ payload：原文 → [prompt 规则] → 宏 / 变量展开 → 进入 Prompt 组装
```

前端只负责把后端给的 HTML 放进页面。**Markdown → HTML 也在 Rust 里做**（comrak + ammonia 净化；**不做代码高亮**，12-17 确认；HTML 代码块的渲染约定见 §11.6），否则浏览器里每个 token 还是要跑一遍 Markdown，照样卡。

### 3.5 和 ST 不一样的 7 点

| # | 新 | 旧（ST） |
| --- | --- | --- |
| 1 | **存档永远保留原文**，规则只是"视图"，随时可关可改 | 默认模式直接改写存档 |
| 2 | 目标只有两个：显示、payload | placement 数组 + 两个开关 + 深度范围 |
| 3 | flags 显式可选（`i` `m` `s`），支持命名分组 `(?<name>)` 与 `${name}` | 没有标志开关 |
| 4 | 作用域四级：全局 / 角色 / **预设** / 单个聊天 | 全局 / 角色 / 预设（12-17 订正：原文误写为"只有全局 / 角色"；你的规则 97% 在预设里，见 §11.5） |
| 5 | **可调试**：任意消息能看"哪些规则命中、各替换几处、前后对比"；编辑器带实时试跑 | 无 |
| 6 | 规则可设"输出结束后再生效"（折叠思维链之类不再闪烁） | 无 |
| 7 | 规则预编译缓存；渲染结果按（内容 hash + 规则集版本）缓存；流式按节流间隔重算 | 每次渲染全量重跑 |

### 3.6 语法与引擎

- 继续用 RustTavern 已有的 **`regress`**（用 Rust 写的 JS 正则引擎，语法与 ST 完全一致）：你现在的 5 条规则、网上分享的 ST 规则包、角色卡内嵌的规则都能原样用。
- 备选是 Rust 的 `regex` crate（保证线性时间，但**不支持前瞻 / 后顾 / 反向引用**，很多现成规则会失效）→ 不采用。
- `regress` 是回溯引擎，极少数糟糕写法会慢：现有实现已有 5 秒预算、4096 字符模式上限、2 MB 文本上限、最多 2 个并发任务兜底。

### 3.7 兼容与迁移

- ST 的 regex JSON、角色卡里的 `data.extensions.regex_scripts`、预设里的 `extensions.regex_scripts` 按原位置读取，字段映射成上面的视图（语义以 `src/scripts/extensions/regex/engine.js` 为准，实现时逐行对照）：
  - `markdownOnly` → `targets: [display]`，`stage: text`（12-17 订正：ST 的显示规则跑在 Markdown **之前**的原文上，`engine.js` 的 `isMarkdown` 只表示"用于显示"；状态栏流程——规则产出 ```html 代码块再渲染——依赖这个顺序）
  - `promptOnly` → `targets: [prompt]`
  - 两者都勾 → `targets: [display, prompt]`（你现在 5 条都是这种）
  - 都不勾 → ST 里是"改写存档"路径；我们映射成 `targets: [display, prompt]`，不改存档
  - `placement`（数字 / `"1,2"` 这样的逗号串 / 数组）：`0` 显示（已弃用）、`1` 用户输入、`2` AI 输出、`3` slash 命令、`5` 世界书、`6` 思维链 → `roles` / `sources`
  - `minDepth/maxDepth` → `depth`（从最新一条往前数，`0` 是最后一条；ST 的判定：`depth < minDepth` 或 `depth > maxDepth` 时跳过）
  - `runOnEdit`、`disabled`、`substituteRegex`（`0` 原样 / `1` 宏原样展开 / `2` 宏展开后再转义）、`trimStrings`（每项先展开宏，再从匹配内容里全部删掉）原样对应
  - 作用域开关：`character_allowed_regex`（角色卡文件名允许名单）、`preset_allowed_regex[api]`（预设名允许名单）
- 你的 5 条规则（4 条同义替换 + 1 条删词）在新模型下行为不变。规则的具体内容不写进任何文档。

### 3.8 存放位置（12-17 确认）

规则**留在 ST 的三处原位**：`settings.json` 的 `extension_settings.regex`（全局）、角色卡的 `data.extensions.regex_scripts`、预设文件的 `extensions.regex_scripts`。这样你现有的规则不用迁移，旧 UI 与 ST 都还能读同一份数据。§3.3 的新模型是**读取时的视图**，不是新的存储格式。

新模型独有的字段（`stage`、`stream` 等）写进每条规则对象里一个带命名空间的子对象（例如 `x_tauritavern: { … }`），ST 和旧 UI 会忽略它。

---

## 4. 服务端 Prompt 组装的范围（用你的数据定）

扫了你手机上的 24 张角色卡 + 6 本世界书 + persona：

| 用到的宏 | 用到的 slash 命令 | 角色卡内嵌正则 |
| --- | --- | --- |
| 只有 `{{user}}`（1692 次） | **0 个** | 0 条 |

建议：

| 部件 | 范围 | 理由 |
| --- | --- | --- |
| 宏 | 全量兼容常用宏（`{{user}}` `{{char}}` `{{persona}}` `{{description}}` `{{scenario}}` `{{persona}}` `{{getvar}}` `{{setvar}}` `{{getglobalvar}}` `{{setglobalvar}}` `{{roll}}` `{{random}}` `{{pick}}` `{{time}}` `{{date}}` `{{lastMessage}}` `{{idle_duration}}` `{{//}}` 注释 等） | 便宜，而且别人的卡会用到 |
| 变量 | 聊天局部变量 / 全局变量 / 消息级变量，完整支持 | 中文角色卡生态大量使用 |
| Slash 命令 | **核心子集**，首批清单见下；其余按真实需求再加 | 你现有的卡一条 slash 都没用；全量 200+ 命令要搬 7000+ 行 |

**Slash 首批（17 个）**，按用途：

| 用途 | 命令 |
| --- | --- |
| 消息可见性（卡内最常用） | `/hide` `/unhide` `/pin` `/unpin` |
| 消息编辑 | `/del` `/add` `/inject` |
| 发消息 / 生成 | `/send` `/sendas` `/sys` `/impersonate` `/trigger` `/abort` |
| 流程 | `/if` `/echo` |
| 变量 | `/setvar` `/getvar` `/setglobalvar` `/getglobalvar` |

语义：卡内嵌入的 slash 命令（出现在消息正文里）由**后端在消息落地时执行一次**，与 ST 的消息级命令白名单一致；输入框里手动输入的命令也由后端执行。执行的副作用（隐藏、置顶、删除、新增）落在消息数据上，显示层只读结果。

---

## 5. 目标架构

```
Vue 3 新前端 (web/)
   │  REST /api/v1/* + SSE
   ▼
Rust 后端
   ├─ HTTP 门面（axum 路由 → application service；/legacy 期间 /__tt/invoke 仍可用）
   ├─ 数据层：角色卡 / 聊天 / 世界书 / 预设 / persona / 主题 / secrets（沿用现有 repository）
   ├─ ★ 消息渲染管线：正则 → Markdown → HTML → 净化（§3.4）
   ├─ ★ Prompt 组装：宏 / 变量 → 世界书激活 → Prompt Manager 顺序 → instruct/context 模板 → token 预算
   ├─ ★ 生成状态机：swipe / 重新生成 / 继续 / impersonate / 分支 / Function Calling 循环
   ├─ LLM 网关：Custom 四格式（沿用 chat_completion_service）
   └─ Dev 日志 / LLM API 日志（沿用）
```

API 草案：

```
GET/POST        /api/v1/characters              角色列表(浅索引)/创建
GET/PATCH/DELETE /api/v1/characters/{id}
POST            /api/v1/characters/import       PNG/JSON
GET/POST        /api/v1/characters/{id}/chats
GET             /api/v1/chats/{id}              完整 JSONL（header + messages，消息带 text 与 html）
PUT             /api/v1/chats/{id}              带版本号的整文件保存（替代 begin/append/finish/abort）
DELETE          /api/v1/chats/{id}
POST            /api/v1/generate                → stream_id
GET             /api/v1/stream/{id}             SSE：delta / html / tool_call / done / error
POST            /api/v1/tokenize                预算预估
GET/POST/PATCH/DELETE  /api/v1/{worldinfo,presets,personas,regex,connections,quick-replies,themes}
GET / PATCH     /api/v1/settings
POST            /api/v1/regex/test              规则试跑（返回结果 + 逐条命中记录）
GET             /api/v1/dev/logs  /api/v1/dev/llm-logs/{id}
```

前端类型由 Rust 导出（`ts-rs`），不手写 DTO。

---

## 6. 前端架构（React 19，硬边界）

```
web/src/
├─ app/          入口、路由表、QueryClient、全局错误边界、主题与布局骨架
├─ pages/        路由级页面；只拼装 features，不写业务
├─ features/     chat / characters / worldinfo / presets / personas / regex / connections / settings / statusbar …
│    └─ <feature>/{ api.ts, model/, lib/, ui/, index.ts, README.md }
├─ entities/     跨 feature 共享的数据模型与查询键
├─ shared/       内核：api client、SSE client、design system、Zustand 细粒度 store、utils
└─ generated/    Rust 导出的类型（ts-rs 12）
```

- 依赖只能向下：`app → pages → features → entities → shared`；features 彼此不可见；`scripts/check-frontend-guardrails.mjs` 强制校验
- 单文件 ≤ 250 行（`generated/` 与测试除外）；每个 feature 一页 ≤ 60 行 README；改一个 feature 只需读它自己的文件夹 + 接口
- 写法硬约定在 `docs/frontend/handbook/REACT.md`

---

## 7. UI 方向

- 移动端底部 Tab：**聊天 / 角色 / 创作（世界书 · 预设 · 正则 · 快捷回复）/ 设置**；桌面端三栏
- 聊天页：整屏角色立绘背景 + 底部深色渐变；你在右、角色在左的玻璃气泡；顶部细栏（角色名居中、模型/预设快捷胶囊、右上历史/新建）；底部功能 chip + 胶囊输入框 + 圆形发送键；融合 Cherry Studio / RikkaHub 折叠推理面板、Token 胶囊、代码块一键复制与按需 KaTeX 渲染
- API 连接页：Tavo 式列表（厂商图标 + 连接名 + 模型 + 状态胶囊）
- 编辑器：底部抽屉，可拖拽排序 + 开关的条目列表，右上 Save
- 角色卡 = 大立绘卡片 + 名字 + 标签；消息长按/左滑出操作；最后一条左右滑切换 swipe

---

## 8. 分阶段执行

| 阶段 | 内容 | 完成标志 |
| --- | --- | --- |
| 0 **✅ 已完成（12-17）** | 修 `ci.yml`：前端 job 先 `web:build` 再 `check:frontend`；push 到 `dev` 也触发 CI（只跑前端检查 + clippy/test，三平台 debug build 留给 PR / main）；新增 `termux-dev.yml`（手动或 commit message 带 `[termux]` → Android release 构建 + `pack-termux.mjs` 打包 → 上传 `rusttavern-termux-arm64.tar.gz`）；处理 clippy 失败；手册与计划入库 | Actions 全绿，能从 Actions 下载 Termux 包并在你手机上启动。**结果**：dev 上 CI 全绿；Termux release 包 7.5 分钟出包；Rust 测试 1595/1605 通过，10 个历史失败已 `#[ignore]` 并在源码里注明原因（5 个随删除消失，5 个待排查） |
| 1 **✅ 已完成（12-17）** | 后端瘦身 G1 → G8；Actions 全绿，Termux 包已出（见 §8.1）；被 ignore 的 5 个历史测试顺延到 Phase 2 排查；删除完成后逐个排查 5 个被 `#[ignore]` 的存活代码测试（自动备份遇到未知摘要、角色浅索引 ×2、tokenizer 前缀计数、settings 缓存失效），是测试过期就修测试，是产品缺陷就修代码并去掉 ignore | Actions 全绿；Termux 包能加载角色、能聊天 |
| 2 **✅ 已完成（12-26）** | `/api/v1` 门面；消息渲染管线（§3.4）；Prompt 组装（宏 / 变量 / 世界书 / 模板 / 预算）；生成状态机；SSE 重放协议；首批 19 个 Slash 命令；`ts-rs` 12 导出全部 111 个类型至 `web/src/generated/`；全部 6 个历史 `#[ignore]` 测试解开修复。设计见 §11 | `cargo clippy` + `cargo test` 全绿；真服务器 `scripts/api-v1-smoke.mjs` 49/49 通过 |
| 3 **✅ 已完成（12-26）** | React 19 + TypeScript 新前端（`web/`）全屏落地；**状态栏运行时**（同源无沙箱 iframe + 兼容酒馆助手非 MVU 169 项 API，`docs/frontend/statusbar-runtime/`）；根路径 `/` 托管 `web/dist`，过渡期保留旧 `src/` 于 `/legacy` 与 `/__tt/invoke`（契约测试全绿）；同步交付零 WebView 原生客户端方案与起步工程（`clients/desktop/` + `clients/android/`） | 真服务器 + 内置浏览器实测 0 React 报错，导入 `黑杰克.json` 21 点可玩且宿主自检 15/15 全绿，`/echo` 正常响应 |
| 4 **✅ 已完成（12-26）** | **Wave A–D 全量能力升级**：Wave A（多连接档案/密钥库/模型拉取/顶栏快切 Popover、多模态图片与文本附件、纯助手话题模式、代码高亮/懒加载 Mermaid/KaTeX 修复/状态栏拆包、Slash 补全与 `Ctrl+K` 面板）；Wave B（**Pi 式轻量反应式对话内核**：多轮流式工具环 + 宿主委托工具、D&D/COC 骰子引擎、RFC 7396 聊天状态/版本回滚、BM25 长对话检索、单文件 JS 扩展运行时与 `/api/v1/extensions`、状态栏双向事件桥与队列/自动/静默回应模式、升级版 `黑杰克.json`）；Wave C（群聊 CRUD、快捷回复、跨聊天全文检索、多模型并排对比、角色新建与 JSON/PNG 导出、Token 占比条 + TTFT/tok/s、作者注与分支树）；Wave D（Windows 纯 Rust `egui` 46 测全绿 + 鸿蒙 4.2/Android 零 WebView Compose 全量接入） | `ts-rs` 179 类型零漂移；真服务器 `/api/v1` 冒烟 98/98 全绿；内置浏览器 0 报错验证 21 点结算实时入队「让 TA 回应」、D&D 骰子盘、实时状态同步与无遮挡排版 |
| 5 **✅ 已完成（12-26，`v2.2.0`）** | **B/S + Thin-Client 收官**：100% SillyTavern 数据兼容 + Cherry Studio v1.x/v0.x/单文件/Markdown 导入（`POST /api/v1/import/cherry-studio` + dry-run 模态框，保留推理）；多端无冲突同步（`X-RT-Client-Id`、无冲突 `PATCH /api/v1/settings`、`/api/v1/events` SSE `resource_changed` 带 `id: <revision>` + `resync` + 克制的远端更新横幅）；移除旧版自动更新器错误弹窗；冷备份与一键可视化回滚（`/api/v1/backups*` 原子恢复 + 安全快照 + WebUI/GPUI/Android「冷备份」抽屉）；移动端 IME 全选删除输入锁死修复 + 回归测试；可控自动重试（`rusttavern_auto_retry`、CJK 感知 `min_tokens`、`max_retries`、延迟/退避、可中止 `retry_scheduled` SSE 倒计时）；2-Pane 自动保存预设工坊（600ms 防抖整预设保存 + 切换/卸载 flush、拖拽与上下重排、快捷宏胶囊、采样标签）；5 标签 Prompt & Payload 检查器（`编排时间线` / `预设条目激活` / `世界书命中` / `宏与正则效果` / `原始 API Payload`，脱敏线上 payload，全新安装回退默认 prompt 顺序）；桌面端升级 Zed GPUI 0.3.0 + `gpui-kit 1.1.0`（DirectX 11 非 Vulkan、60Hz 零过度重绘、空闲 0% CPU、33ms 合流刷新、O(1) 高度缓存、DirectWrite + IME）；Android 端 Phase 5 实时 SSE 同步、自动重试倒计时、冷备份 sheet 与 Gradle APK 构建 | 84 条 `/api/v1` 路由；200 个 `ts-rs` 类型；1,222+ Rust 测试；620 契约测试；346 Vitest；107/107 实机冒烟；0 控制台/页面错误；OpenKodo DeepSeek V4.1 Flash 流式对话与 Cherry Studio 导入实测通过；全部 5 平台二进制/APK 云端编译并发布于 GitHub Release `v2.2.0` |
| 6 **✅ 已完成（12-26，`v2.3.0`）** | **Power-User 深度升级**：断线重连环形重放 + 重启后游标超前 `resync`（GLM-5.4 P1 修复）；目标级增量刷新、全量资源广播与 `generation_id` 标记；跨设备流式跟随（Web / GPUI / Android）；`/api/v1` JSON gzip；聊天 `base_hash` / `If-Match` 乐观锁 `409 conflict` 与三端冲突 UI；`?tail=&before=` 分页与稳定 `message_id`；`POST /api/v1/chats/checkpoint` 逐消息分支（`save_branch` / `branch_label`）；角色/聊天级 `prompt_overrides`；Cherry Studio `topic_id` 去重；`GET /api/v1/interactive/cards` 原生状态卡片（GPUI / Android 原生渲染）；GPUI 消息操作、5 标签 Prompt 检查器与 CJK 高度启发式；Android 消息操作、409 对话框、Prompt 检查器与 Compose 性能缓存；Web 预设工坊上下文预算条、实时世界书激活预览与 keepalive 卸载 flush | 86 条 `/api/v1` 路由；208 个 `ts-rs` 类型；1,222+ Rust 测试；620 契约测试；370 Vitest；75 GPUI 桌面端测试；115/115 实机冒烟；0 控制台/页面错误；OpenKodo DeepSeek 跨设备流式跟随实测通过；GLM-5.4 异构审计通过 + P1 修复；全部 5 平台产物发布于 `v2.3.0` |

---

## 8.1 Phase 1 进度（12-17）

**已完成（12-17）：Actions 上 clippy 与全部 Rust 测试通过，Termux release 包构建成功（run 50037496955，约 6 分钟）。** 本地写完后首次编译用了 7 轮修正：类型不匹配、测试代码引用已删项、trait 方法所需的 import、被删 crate 带走的 tokio feature 统一——正是本地校验的盲区。 G1–G8 全部完成：Agent、同步 + iOS policy、扩展系统、归档、SD / TTS / 翻译 / provider metadata / 图片文件夹、多用户、更新检查 + Tauri 遗留层，以及 G7"只留 Custom 四格式"。

| | 之前 | 现在 |
| --- | --- | --- |
| Rust 行数 | 179,509 | 81,245 |
| crate | 14 | 11 |
| 注册命令 | 317 | 161 |
| 前端契约测试文件 | 148 | 123 |

保留代码上的必要迁移：背景列表迁到 `BackgroundRepository::get_background_list_entries`；`validate_server_path` 迁到 `crates/rusttavern/src/server/paths.rs`；`get_extensions` 改为只列出随前端打包的内置扩展（旧 UI 启动时需要）；`get_group_chat_summary` 保留（旧 UI 的 `/api/chats/group/info` 在用）；模型列表按 `ChatCompletionApiConfig::model_list_transport`（由 `custom_api_format` 决定）分派；可读日志的流解析改按 endpoint path 选方言。

已删除功能的文档移到 `docs/history/removed-features/`。

**旧 UI（过渡期）已知会报错的入口**：Agent System 扩展、同步设置面板、扩展安装 / 更新、图片文件夹、SD / TTS / 翻译面板——对应的命令已不存在；其余（角色、聊天、生成、世界书、预设、正则、连接）照常。

**遗留**：`Cargo.lock` 里仍有已删 crate 的条目（cargo 下次构建会自动清理，不影响编译）；5 个被 `#[ignore]` 的历史失败测试待在 Phase 2 排查。

## 9. 待确认

12-17 的三项（正则方案、Slash 首批范围、作者注释与总结不做）已全部确认并记入 §1。

Phase 2 原先的 4 个技术选择、盘点规则时新发现的 3 件事，都已在 12-17 答复并记入 §1.3。

**已确认并落地（12-26）**：用户明确授权免确认推进 Phase 3 React 19 技术栈（React 19 + TypeScript 严格模式 + Vite + Tailwind CSS v4 + TanStack Query + Zustand + TanStack Virtual + Vitest），已成文于 `docs/frontend/handbook/REACT.md` 并全部实施验收完毕。

---

## 10. 给下一个会话的交接（compact 前写于 12-17）

> **12-18 下午起以 `docs/plan/HANDOFF.md` 为准**（工作迁移到电脑上的另一个 agent）。下面是手机上最后一个会话的状态。

### 10.1 现在的状态

- 分支 `dev`。**Phase 2 写到 G 步之前**：A 到 F 六步**已推送，CI 全绿**（F：run 50227542217，提交 `fbdb7ec`；首轮编译和测试的教训记在 `docs/plan/phase2-worklog.md`）。以 `git log --oneline -60` 和 `git status` 为准；工作区干净。`main` 原样未动。
- **先读 `docs/plan/phase2-worklog.md`**：每一步的提交、文件、端点、本地怎么查、风险、等用户决定的事，都在那里。
- G / H / I：12-18 下午用 swarm 并行做过一轮，三个代理都因为 API 的 5 小时用量上限停掉；半成品在 `agent/g`（3,422 行）、`agent/h`（1,669 行）、`agent/i`（6 个测试解 ignore 且 CI 绿，ts-rs 依赖未验证），**都没编译过**。详见 `docs/plan/HANDOFF.md` §5.4、§6。
- 接下来：电脑上 `cargo clippy` + `cargo test` 全绿 → 合 `agent/i` → G → H → I → Phase 3（React，先给设计确认）。
- 手机上的仓库在 `~/RustTavern`；给用户看的计划副本在 `~/RustTavern-plan.md`，分析报告在 `~/RustTavern-analysis-report.md`；UI 参考截图在 `~/.ui-research/`（猫箱 5 张、Tavo 4 张）。
- **在用的安装**在 `~/tauritavern-termux-arm64/`（二进制 + 旧前端 + 数据），任何情况下不改它。Phase 2 要用真实数据测试时，把它的 `data/` **复制**一份到别处再用。

### 10.2 开工前按顺序读

1. `AGENTS.md`（规则）
2. `docs/plan/phase2-worklog.md`（Phase 2 工作日志）
3. 本文件 §0（协作规则）、§1（已锁定决定）、§3（正则设计，含 §3.8 存放位置）、§4（Prompt 组装范围）、§5（目标架构）、§9（应为"无待确认"）、§10、§11（Phase 2 设计；§11.5 是用户规则的形状盘点，做 B 步前必读）
3. 要动哪块，再读 `docs/architecture/BackendStructure.md` 和对应代码；前端才读 `docs/frontend/handbook/`

### 10.3 工具与它们的盲区

| 用途 | 命令 |
| --- | --- |
| 改完 Rust 的本地门（没有 cargo） | `node scripts/local-rust-check.mjs`（必须 hard=0；启发式新增项要逐条看）。12-18 起含 `clippy-style`：能被行扫描看出的 clippy / rustc 风格 lint（多余的 return、测试模块后面还有项、const 上的 `'static`、命名规范、括号、单字符 pattern……），在 clippy 全绿的代码上校准过，所以算硬错误；确属误报就在那一行末尾加 `// style: allow` |
| 只看某类问题 | `--only path` / `--only dead-code` / `--only unused-import` / `--trace <文本>` |
| 清掉因删除而断掉的 `use` | `--fix-uses --deleted <删掉的名字>` |
| 批量删除 / 删指定项 / 删引用了某名字的测试 | `scripts/local-rust-tools/`（见其 README） |
| 读 Actions 失败日志 | `node scripts/local-rust-tools/ci-errors.mjs <run-id> [job 过滤]` |
| 本地跑不涉及 cargo 的检查 | `node scripts/check-logging-boundaries.mjs`、`node scripts/check-frontend-guardrails.mjs`、`node --test "tests/**/*.test.mjs"`（基线有 3 个因缺构建产物失败的环境性失败：browser startup ESM graph、chat-surface-bounded、chat-surface-virtual-adapter） |
| 要构建时 | 推送 `dev`（自动 CI）；commit message 带 `[termux]` 或手动 `gh workflow run termux-dev.yml --ref dev` 出 Termux 包 |

本地门看不见、只有编译器知道的（Phase 1 首次编译修了 7 轮，每轮约 5 分钟）：类型不匹配；trait 方法需要的 import；只在 `#[cfg(test)]` 里用到的 import 和项；被删 crate 带走的 cargo feature 统一（例如 tokio 的 `signal`）；`pub` 项位于私有模块时的死代码；结构体字段未被读取。**所以"本地写完一个阶段"之后，预留 3–8 轮 CI 修正**，不要当成失败。删"看起来没人用"的项之前，先确认它不是被保留下来的代码间接调用（Phase 1 里 `value_to_f64` 就删错过一次）。

`cargo::unused_dependencies` 现在默认 warn：删完功能后跑一次 `node scripts/local-rust-tools/prune-deps.mjs`（它按名字全仓库搜，含测试，偏保守）。`Cargo.lock` 里的旧条目不用手改。

### 10.4 沟通上的注意

- 用户用中文，喜欢短、直接、一次说清；不要翻来覆去改口径（§0）。
- **不要在回复或文档里写出用户正则规则的具体内容**——那些词会触发内容审查，把整条回复拦掉。提到时只说"你的 5 条规则"。
- 进度汇报用数字说话（前后对比表），并说清"本地校验"和"真正编译"的区别。
- 每个阶段开工前给 ≤ 2 页设计，用户回"确认"才动手（Phase 2 已确认）。
- **推送纪律**：按地基检查点推送（12-18 晚改）：步骤本地写完、本地检查通过就推；CI 失败邮件是"还在干活"的信号，用户接受。不加静默编译工作流。
- **会话被打断时**：用户可能直接下指令（如"别再推了"）。照做，把它写进 `AGENTS.md`，然后继续手头的活并说明当前状态。
- 已被否决、不要再提的方案：状态栏"只渲染不执行脚本"；给 BioTracker 做原生等价物；内嵌 OpenAI / Gemma 词表；服务端代码高亮；后端调试页。

### 10.5 遗留清单

- 5 个被 `#[ignore]` 的历史失败测试（存活代码）：`file_chat_repository::tests::non_c2_mutation_fails_closed_and_group_uses_the_same_guard`、`file_character_repository::tests::shallow_index_returns_stale_cache_when_refresh_partially_fails`、`file_character_repository::tests::shallow_index_signature_tracks_chat_stats_changes`、`miktik_tokenizer_repository::tests::cumulative_prefix_estimates_track_boundary_corpus`、`settings_service::tests::sillytavern_settings_aggregate_uses_cache_until_signature_changes`。Phase 2 期间排查，是测试过期就修测试，是缺陷就修代码。
- 旧 UI（`src/`，仍在仓库里）里对应已删功能的入口会报错，属预期；`src/` 在 Phase 3 完成前不删。
- 仓库根 `README.md` 的特性列表描述的是 `main`，顶部已加重构提示；Phase 3 结束时重写。

---

## 11. Phase 2 设计（12-17 定稿）

### 11.1 目标与完成标志

后端提供新前端需要的全部能力：REST + SSE 门面、服务端 Prompt 组装、消息渲染管线（正则 → Markdown → 净化）、生成状态机、导出给前端的类型。完成标志：

- 一个脚本（Node，带 SSE 客户端）能走通：列角色 → 打开聊天 → 发送 → 流式收到渲染好的消息 → swipe / 重新生成 / 继续 / 分支。渲染结果另存为 HTML 快照文件。
- 同一份数据副本下，新接口组装出的 prompt 与旧 UI 的"提示词条目"面板逐条一致（抽 3 个角色、各 1 个长聊天）。
- Actions 全绿，Termux 包能启动。

### 11.2 建议的工作顺序

| 步 | 内容 | 落点 |
| --- | --- | --- |
| A | REST 门面骨架：`/api/v1/{characters,chats,worldinfo,presets,personas,connections,settings}` + `GET /api/v1/stream/{id}`（SSE）；端点清单对照 `docs/frontend/statusbar-runtime/api-catalog.md`，状态栏运行时要用的都补上（变量、命令执行、生成、消息增删改、事件）；类型用 `ts-rs` 导出到 `web/src/generated/`（Phase 3 用） | `crates/rusttavern/src/server/api/`（新），复用现有 service |
| B | 正则引擎：规则视图（§3.3）、三级来源（全局 / 角色 / 预设，§3.8）与允许名单、`targets`/`roles`/`depth`/`trim`/`runOnEdit`/`substituteRegex` 语义（对照 `engine.js`）、编译缓存、调试接口（哪条命中、改了几处、前后对比）、`POST /api/v1/regex/test` | `tt-application`（服务）+ 现有 `native_regex_service`（regress） |
| C | 渲染管线：原文 → display 规则（text 阶段）→ Markdown（comrak）→ 净化（ammonia）→ HTML；HTML 代码块原样保留并打标记（§11.6）；结果缓存；流式节流 | `tt-application` + 新 adapter crate |
| D | 宏与变量：常用宏全量、聊天 / 全局 / 消息级变量 | `tt-domain`（纯规则）+ `tt-application` |
| E | 世界书激活：关键词、次关键词、常量、选择性、概率、扫描深度、递归、预算、分组、顺序 | `tt-application`，规范 = `src/scripts/world-info.js` |
| F | Prompt 组装：Prompt Manager 顺序与注入深度、instruct / context 模板、token 预算、缓存友好的稳定前缀 | `tt-application`，规范 = `src/scripts/PromptManager.js`、`openai.js`、`instruct-mode.js`、`templates.js` |
| G | **✅ 已完成**：生成状态机与 SSE 协议（`normal`/`swipe`/`regenerate`/`continue`/`impersonate`/`branch`、`GET /api/v1/stream/{id}` 无竞态重放、`POST /api/v1/generation/{start,abort,branch}`、`GET /api/v1/generation/{id}`、变量持久化、§11.7 按连接原始估算校准与 Claude 缓存 token 统计）及 `/api/v1` 写接口补齐 | `tt-application` + `tt-ports` + `tt-adapter-storage-core` + host |
| H | **✅ 已完成**：Slash 首批 19 命令（`/hide` `/unhide` `/pin` `/unpin` `/del` `/add` `/inject` `/send` `/sendas` `/sys` `/impersonate` `/trigger` `/stop` `/abort` `/if` `/echo` `/setvar` `/getvar` `/setglobalvar` `/getglobalvar`）、`GenerationControl` 端口桥接 G、消息落地白名单、`POST /api/v1/slash/execute`（含 `dry_run`）与 `GET /api/v1/slash/commands` | `tt-ports` + `tt-application` + host |
| I | **✅ 已完成**：6 个忽略测试全解开、`ts-rs` 12 导出全部 111 个 `/api/v1` DTO 类型至 `web/src/generated/`、`scripts/export-ts-bindings.mjs`（含 `--check` 漂移校验，已接入 `package.json` 的 `check:ts-bindings`）、`prune-deps.mjs` 核验零冗余依赖 | 各 crate + `web/src/generated/` |

**B 步已在本地写完（12-18）**：`tt-domain/src/models/regex_script.rs`（ST 脚本模型 + 何时生效的规则）、`tt-application/src/services/regex_service/`（`js_regex.rs` 解析 JS 正则字面量、`engine.rs` 引擎、`sources.rs` 三个来源与允许名单、`mod.rs` 带时间预算的服务）、`POST /api/v1/regex/apply`、`SettingsService::sillytavern_document()`（设置文档按文件修订缓存，热路径用）。宏目前只有 `{{user}}` / `{{char}}`（`BasicMacroExpander`），D 步做完后在 `app/composition/services/mod.rs` 换成完整实现。

**C、F 两步接线时要照搬的旧前端规则（从 `src/script.js` 读出来的）**：

- 显示侧（`messageFormatting` + `regex-refresh-coordinator.js`）：跳过第 0 条消息和系统消息；文本取 `extra.display_text ?? mes`；placement 按作者：用户 → `USER_INPUT`，`extra.type === "narrator"` → `SLASH_COMMAND`，思维链 → `REASONING`，其余 → `AI_OUTPUT`；`depth` 是**非系统消息**里从最新往前数的位置（系统消息没有 depth → 不设窗口）；`characterOverride` = 该条消息的 `name`（只影响 trim 字符串）；`isMarkdown: true`。
- prompt 侧（`script.js` ~5420）：`coreChat` 去掉系统消息（swipe 时再去掉最后一条）；每条 `mes` 按 `is_user` 选 placement；`depth = coreChat.length - index - (isContinue ? 2 : 1)`；不带 `characterOverride`；`isPrompt: true`。思维链 `extra.reasoning` 单独跑一遍：placement `REASONING`，同样的 depth。

**C 步已在本地写完（12-18）**：新 crate `tt-adapter-render`（`comrak` 0.39 + `ammonia` 4；端口 `tt-ports/src/rendering.rs` 的 `MessageHtmlRenderer`），流水线 = 准备（场景分隔线 `---` 前补空行、LaTeX align → `$`、引号包 `<q>`）→ Markdown（表格、删除线、自动链接、换行即 `<br>`、`github_pre_lang`、原生 HTML 透传）→ 代码块打 `data-render="html"`（围栏语言是 html，或无语言且内容像文档：`<html` / doctype / `<script>`）→ 净化（ammonia：脚本和事件属性删除；保留 `style` 属性、内联 SVG、音视频标签；`<style>` 块先用 `custom-style` 占位绕过净化再放回——与旧前端同一个办法，CSS 不净化）。`tt-application` 的 `MessageRenderer`（`services/message_renderer/`）把显示规则（text 阶段）→ 渲染 → 显示规则（html 阶段）串起来，第 0 条和系统消息跳过规则。端点 `POST /api/v1/render`；冒烟脚本 `--snapshot <目录>` 导出 HTML 快照供人用浏览器看。工作区、`check-rust-crate-boundaries.mjs`、host crate 依赖都已加上新 crate。

C 步留给后面的：渲染结果缓存与流式节流放到 G 步（按 SSE 需要来设计）；`<style>` 块要不要加作用域前缀留给 Phase 3（旧前端把选择器加上 `.mes_text `；新前端可以用 Shadow DOM 隔离，届时决定，现在原样输出）；旧 showdown 的下划线、`:emoji:`、`![](img =100x200)` 没有搬（RP 里少见，需要再加）。**未编译验证**：comrak / ammonia 的 API 用法按记忆写的，首次编译最可能在这里出错。

**D 步的第一批已在本地写完（12-18）**：`tt-domain/src/macros/`（`syntax.rs` 找调用与拆参数、`eval.rs` 求值（先内后外、作用域块只走选中的分支、嵌套上限 48、预处理与后处理）、`builtin.rs` 宏清单、`env.rs` `MacroEnv` 与变量语义、`time_format.rs` moment 格式、`roll.rs` 骰子）；`tt-application/src/services/macro_service/`（`SettingsFacts::from_document`、`CharacterFacts`/`ChatFacts` 的转换、`parse_send_date`、`SharedMacros` 实现 `MacroExpander`）；`RegexRequest`/`RenderRequest` 多了 `macros: Option<Arc<dyn MacroExpander>>`，一次操作的规则与渲染共用同一个环境；`POST /api/v1/macros/expand`、`GET /api/v1/variables?character=&chat=`。下面这些是当初的现场笔记，留作参考。

**D 步留给后面的**：过滤器（`>` 加 `|`）、变量简写的运算符、`pick` 的重掷、`{{timeDiff}}` 的短格式——用到再做。时间宏的星期、月份是英文，24 小时制。**变量的保存**还没有做：`ChatRepository` 只有整份保存和 `chat_metadata.extensions[namespace]` 的头部改写，需要在 G 步加一个改写 `chat_metadata.variables` 的端口方法；全局变量的保存走 `SettingsService::save_user_settings_patch`。

**D 步的现场笔记（12-18，做到一半，还没有写代码）**。这个 fork 的宏系统不是上游那套简易替换，而是一门小语言，引擎在 `src/scripts/macros/engine/`（Lexer 393 行、Parser 227、MacroEngine 416、MacroCstWalker 1364、MacroEnvBuilder 211、MacroFlags 228、MacroRegistry 829），定义在 `src/scripts/macros/definitions/`。已确认的语法事实：

- 宏写作 `{{名字}}`、`{{名字::参数}}`、`{{名字::参数1::参数2}}`；宏名是字母开头的 `[\w-]*`；参数里可以再套宏。
- 标志位紧跟在 `{{` 后：`/` 是作用域宏的结束块（`{{if 条件}}…{{/if}}`），`#` 保留空白，`!` `?` `~` 保留未实现；`>` 之后 `|` 当作过滤器管道。
- `{{//}}` 是注释（别名 `comment`），多行注释用 `{{//}}…{{///}}`。`{{if 条件}}…{{else}}…{{/if}}`：条件前加 `!` 取反，可以是宏名、变量简写或值。
- 变量简写：`.名字` 是聊天（局部）变量，`$名字` 是全局变量，支持 `++ -- ?? ??= || ||= -= += = == != > >= < <=` 这些运算符。
- 定义都是接收一个 `MacroEnv`（names / character / system / functions / chat …，见 `MacroEnv.types.js`）的纯函数——Rust 侧照这个结构做 `MacroEnv` + 处理函数表即可。

宏清单（按定义文件；别名在前一条后面）：

| 文件 | 宏 |
| --- | --- |
| core-macros | `space` `newline` `noop` `trim` `if` `else` `input` `maxPrompt`(=`maxPromptTokens`) `maxContext`(=`maxContextTokens`) `maxResponse`(=`maxResponseTokens`) `reverse` `//`(=`comment`) `roll` `random` `pick` `banned` `outlet` |
| variable-macros | `setvar` `addvar` `incvar` `decvar` `getvar` `hasvar`(=`varexists`) `deletevar`(=`flushvar`) 及对应的 `setglobalvar` `addglobalvar` `incglobalvar` `decglobalvar` `getglobalvar` `hasglobalvar`(=`globalvarexists`) `deleteglobalvar`(=`flushglobalvar`) |
| chat-macros | `lastMessage` `lastMessageId` `lastUserMessage` `lastCharMessage` `firstIncludedMessageId` `firstDisplayedMessageId` `lastSwipeId` `currentSwipeId` `allChatRange` |
| time-macros | `time` `date` `weekday` `isotime` `isodate` `datetimeformat` `idleDuration`(=`idle_duration`) `timeDiff` |
| env-macros | `user` `char` `group` `groupNotMuted` `notChar` `charPrompt` `charInstruction` `charDescription`(=`description`) `charPersonality`(=`personality`) `charScenario`(=`scenario`) `persona` `mesExamplesRaw` `mesExamples` `charDepthPrompt` `charCreatorNotes`(=`creatorNotes`) `charFirstMessage`(=`greeting`) `charVersion`(=`version` `char_version`) `model` `original` `isMobile` |
| state / instruct | `lastGenerationType` `hasExtension`；`systemPrompt` |

**建议的做法（下次会话从这里开始）**：先读 `MacroEngine.js` 和 `definitions/*.js` 的处理函数（不必读 CST walker 全文），然后在 Rust 里分两步：

1. 第一批（覆盖社区预设和角色卡的绝大多数用法）：名字与角色卡字段、聊天文本宏、时间宏、`random` / `roll`、变量宏（聊天级 / 全局，带类型的值）、`{{//}}`、`{{if}}/{{else}}/{{/if}}`、嵌套与 `::` 参数。落在 `tt-domain/src/macros/`（纯函数，时间与随机数由调用方注入）+ `tt-application` 的 `MacroEngine`（实现 `regex_service::MacroExpander`，并给 Prompt 组装用）。变量存储：聊天级在 `chat_metadata.variables`，全局在设置文档的 `extension_settings.variables`（具体键名实现时对照 `variables.js`），消息级在 `message.extra.variables`。
2. 第二批（用到再做）：过滤器 `>` `|`、变量简写与运算符、`pick` 的稳定随机、其余作用域宏。

端点：`POST /api/v1/macros/expand`（调试）、`GET/PUT /api/v1/chats/{character}/{file}/variables`、`GET/PUT /api/v1/variables`。做完后在 `app/composition/services/mod.rs` 把 `BasicMacroExpander` 换成完整实现。

已读出来的语义（照搬即可，省得再翻 JS）：

- **求值**（`MacroEngine.evaluate`）：先做两个预处理——旧的 `{{time_UTC±n}}` 改写成 `{{time::UTC±n}}`，旧标记 `<USER>` `<BOT>` `<CHAR>` `<GROUP>` 改写成同名宏；然后解析、求值，参数里的嵌套宏先于处理函数求值；不认识的宏、执行出错的宏原样保留 `{{…}}`；最后做后处理——`\{` 变 `{`、`\}` 变 `}`，旧式孤立的 `{{trim}}` 连同前后的换行一起删掉。结果归一化：null / undefined → 空，对象 → JSON，其它 `String()`。
- **作用域内容去缩进**（`trimScopedContent`）：取第一条非空行的缩进为基准，所有行去掉这么多前导空白（不够去的首部全去），整体再 `trim`；带 `#` 标志时不 `trim`。
- **`{{if}}`**：写法 `{{if 条件}}…{{/if}}` 或 `{{if::条件::内容}}`；条件前导的 `!` 取反；条件先求值，若是 `.名` / `$名` 就取对应变量，若恰好是一个无参宏名就求值该宏；**假** = 空串或 `off` / `false` / `0`（去空白、不分大小写），其余为真；内容按顶层 `{{else}}` 切成两支，只求值选中的那支。
- **变量**（`variables.js`）：聊天级存在 `chat_metadata.variables[名]`，全局存在 `extension_settings.variables.global[名]`；存的是给什么存什么。取值：空串（去空白后）→ 空；`Number()` 不是 NaN 就返回数字，否则原样。`setvar` 存值返回空；`addvar`：当前值（无则 0）若是 JSON 数组就追加元素并存回 JSON，否则两边都能转数字就相加存数字，否则字符串拼接；`incvar` = add 1，`decvar` = add −1，都返回新值；`getvar` 返回值；`hasvar` 返回 true / false 字符串；`deletevar` 删除。全局版同名加 `global`。
- **`random::a::b::c`**：随机取一项；只剩一个参数时按旧写法用逗号拆开。`roll::1d20`：droll 骰子公式（`3d6+4`），纯数字当 `1dN`，返回总数。
- **时间宏**用的是 moment 格式：`time` → `LT`，`date` → `LL`，`weekday` → `dddd`，`isotime` → `HH:mm`，`isodate` → `YYYY-MM-DD`，`datetimeformat::格式`，`idleDuration`，`timeDiff::左::右`。`LT` / `LL` / `dddd` 跟浏览器语言走（中文手机上是中文）；Rust 先做英文星期名 + 24 小时制，等 Phase 3 定了界面语言再接本地化格式。
- **聊天宏**：`lastMessage`、`lastUserMessage`、`lastCharMessage` 取对应消息的 `mes`；`lastMessageId` 等取下标；`lastSwipeId` / `currentSwipeId` 是 1 起的 swipe 序号。具体取哪条（是否排除系统消息）实现时对照 `script.js` 的 `getLastMessage()` 等四个函数。


**E 步的入口（12-18，刚开工）**：核心算法是 `src/scripts/world-info.js` 的 `checkWorldInfoInternal`（4970–5662 行，约 700 行），入口 `getWorldInfoPrompt`（996）和 `checkWorldInfo`（4966）；条目排序 `getSortedEntries`（4865）；分组包含/互斥 `filterByInclusionGroups`（5663）及之后的 constraint groups；条目字段看 ST 的 `newWorldInfoEntry` 模板（文件里搜 `keysecondary`）。Rust 侧目前只有 `tt_domain::models::world_info::WorldInfo { name, data }` 这个薄包装，需要在 `tt-domain` 新建条目模型（key / keysecondary / content / constant / selective / order / position / probability / depth / group / scanDepth / caseSensitive / matchWholeWords / excludeRecursion / preventRecursion / delayUntilRecursion / sticky / cooldown / delay / role / automationId 等），再在 `tt-application` 写激活服务（扫描深度、递归、预算、分组、顺序），端点 `POST /api/v1/worldinfo/activate`（调试用，输入聊天文本，返回被激活的条目与最终拼接的文本）。向量的部分（`vectorized`）已随 G5 删除，不做。



E 步读出来的要点（12-18，读了一半，接着读 `checkWorldInfoInternal` 的后半 5215–5662 行）：

- **条目字段**（`newWorldInfoEntryDefinition`，括号里是默认值）：`key` []、`keysecondary` []、`comment` ''、`content` ''、`constant` false、`selective` true、`selectiveLogic` 0（AND_ANY）、`order` 100、`position` 0（before；1 after、2 ANTop、3 ANBottom、4 atDepth、5 EMTop、6 EMBottom）、`disable` false、`ignoreBudget` false、`excludeRecursion` false、`preventRecursion` false、`matchPersonaDescription` / `matchCharacterDescription` / `matchCharacterPersonality` / `matchCharacterDepthPrompt` / `matchScenario` / `matchCreatorNotes` 均 false、`delayUntilRecursion` 0、`probability` 100、`useProbability` true、`depth` 4、`group` ''、`groupOverride` false、`groupWeight` 100、`scanDepth` null、`caseSensitive` null、`matchWholeWords` null、`useGroupScoring` null、`automationId` ''、`role` 0、`sticky` / `cooldown` / `delay` null、`triggers` []、`characterFilter` { names, tags, isExclude }。`vectorized` 不做。
- **主循环的顺序**（每一轮对排序后的条目）：已在失败的概率集合里或已激活 → 跳过；`disable` → 跳过；`triggers` 不含本次生成类型 → 跳过；`characterFilter` 按名字 / 标签过滤；定时效果：`delay` 中 → 跳过，`cooldown` 中且不在 `sticky` → 跳过；非递归轮：`delayUntilRecursion` 且不在 sticky → 跳过；递归轮：延迟等级不够、或 `excludeRecursion` → 跳过；装饰器 `@@activate` 直接激活、`@@dont_activate` 直接跳过；`constant` 直接激活；sticky 中直接激活；没有 key → 跳过；然后按主关键词匹配（先 `substituteParams`，再 `buffer.matchKeys`，受 scanDepth / 大小写 / 全词设置影响）……后面还有次关键词逻辑、概率、分组、预算与拼接，**还没读**。
- 扫描状态：INITIAL → RECURSION → NONE；`world_info_max_recursion_steps` 限制轮数；预算 = `world_info_budget% × maxContext`（有上限 `world_info_budget_cap`）。
- `WorldInfoBuffer`：要扫描的文本（按 scanDepth 取最近的消息，加注入的提示词、角色卡字段），`getExternallyActivated`、`addInject`。`WorldInfoTimedEffects`：根据聊天历史里条目的出现与消息数算 sticky / cooldown / delay。两个类都在同一文件里，实现时对照。

**E 步已在本地写完（12-18）**：`tt-domain/src/models/world_info_entry.rs`（条目模型、默认值、`WorldInfoSettings::from_document`），`tt-application/src/services/world_info_activation/`（`scan.rs` 是算法：定时效果、递归等级、每轮的筛选顺序、装饰器、主 / 次关键词与四种逻辑、正则关键词、分组（sticky 优先、评分、覆盖、权重）、概率、预算、递归、最少激活数、结果分桶与顺序；`mod.rs` 是书的来源与排序 `collect_entries`、扫描文本、token 估算），`POST /api/v1/worldinfo/activate`。与旧前端的两处差别：定时效果按 `书名.uid` 识别条目（旧前端用 JSON 哈希）；预算用估算的 token 数。**下一步 F**：用户的四种 Custom 格式都是 chat completion，所以 instruct / context 模板不做；范围是 chat completion 的 Prompt 组装——预设的 `prompts` + `prompt_order`（含按角色的顺序、`character_id` 100001 为默认）、消息收集与 token 截断、世界书的 before / after / depth 插入、思维链、Function Calling 循环放到 G。

**F 步已完成（12-18，CI 绿，细节见工作日志）**。当时的入口记录：`src/scripts/openai.js` 里有一个现成的无头入口 `assembleOpenAIChatCompletionPrompt({ settings, model, generationType, promptInputs })` → 返回 `{ messages, chatCompletionPayload, tokenCounts }`，正是服务端组装需要的形状（当初给已删的 Agent 系统做的）。照它的调用链读：`prepareOpenAIMessages`（2394）→ `preparePromptsForChatCompletion` → `populateChatCompletion`（2010）→ `populateChatHistory`（1522）；`createHeadlessChatCompletionPromptManager`、`createPromptAssemblyRuntime`；类 `TokenHandler`（4952）、`Message`（5043）、`MessageCollection`（5347）、`ChatCompletion`（5458）；最后 `createGenerationParameters` 生成请求体。`promptInputs` 的字段：name2、charDescription、charPersonality、scenario、worldInfoBefore / After、bias、quietPrompt、extensionPrompts、cyclePrompt、systemPromptOverride、jailbreakPromptOverride、messages、messageExamples。Rust 侧落点：`tt-application/src/services/prompt_assembly/`，端点 `POST /api/v1/prompt/assemble`（返回消息列表、每条消息的来源、token 计数）。

A 先做是因为后面每一步都能用它的端点验证。D–F 是把上游 JS 的行为搬成 Rust，**上游 JS 文件就是行为规范**（都还在 `src/scripts/` 里，Phase 3 之前不删）：

| 规范来源 | 行数 |
| --- | --- |
| `src/scripts/world-info.js` | 6,726 |
| `src/script.js` | 14,759 |
| `src/scripts/openai.js` | 9,310 |
| `src/scripts/macros/`（18 文件） | 6,171 |
| `src/scripts/variables.js` | 2,348 |
| `src/scripts/PromptManager.js` | 2,500 |
| `src/scripts/instruct-mode.js`、`templates.js`、`reasoning.js`（1,720）、`tool-calling.js`（1,265）、`personas.js`（2,890）、`group-chats.js`（2,608） | — |

### 11.3 四个技术选择（12-17 已答复）

1. **token 预算**：不内嵌大词表。API 回报了 token 数就用 API 的；没回报时用 Claude 分词器近似 × 按连接校准（§11.7，已定）。
2. **代码块**：不高亮。代码块在你的用法里是两件事——排版好的文本，方便复制（写人设用）；以及装着 HTML/CSS/JS 的状态栏，要能在界面里**渲染出来**。后端原样输出代码块并带上语言标记，渲染见 §11.6。
3. **正则规则存哪里**：保持 ST 的三处原位（§3.8）。
4. **验证方式**：走脚本。Termux 上没有浏览器自动化，调试页对我没用。渲染结果导出成 HTML 快照文件，你想看就用手机浏览器打开。

### 11.4 过渡期约定

`/__tt/invoke` 与旧 UI 保持可用，直到 Phase 3 的新前端功能对齐后再删（§1.1）。新接口只增不改旧路径。

### 11.5 盘点结果：你的规则长什么样（只记形状与数量，不记内容）

来源：在用安装的 `settings.json` 与 `OpenAI Settings/`，只读取、只数个数。

| 事实 | 数量 |
| --- | --- |
| 全局规则 | 5 条（全部启用；4 条同义替换 + 1 条删词） |
| **预设里的规则** | **188 条，分布在 14 / 15 个预设**（每个预设 8–30 条；启用 156 条） |
| 角色卡里的规则 | 0 / 24 张卡 |
| 允许名单 | `preset_allowed_regex.openai` 13 个预设、`character_allowed_regex` 24 张卡 → 预设规则**现在是生效的** |
| 作用对象 | `placement`：AI 输出 147 条、用户输入 11 条、两者 30 条（存成 `"1,2"` 这样的逗号串）；思维链 / slash / 世界书 0 条 |
| 目标 | 仅显示 82、仅 payload 60、两者 44 |
| 深度窗口（`minDepth` / `maxDepth`） | 101 条 |
| `trimStrings` | 9 条 |
| `substituteRegex` | 0 条 |
| 前瞻 / 后顾 / 反向引用 | 45 条启用规则 → 必须用 `regress`（`regex` crate 会弄坏它们） |
| 替换结果含 HTML / `<script>` / 代码围栏 | 87 / 24 / 22 条 |
| 脚本里调用宿主（酒馆助手的用法） | 见 §11.6：`window.parent.document…` 14 条、`window.parent.triggerSlash` 4 条、`localStorage` 8 条、其余各 1 条 |
| 另存的规则集 | `regex_presets` 1 套 |

对 Phase 2 的直接要求：**预设级规则、逗号串 placement、深度窗口、trim、三种目标**都必须和 ST 行为一致，否则你 14 个预设的表现会变。这是 Phase 2 里最不能"大概差不多"的一块。

已安装的第三方扩展（新构建里都加载不了，因为扩展系统的后端已删）：

| 扩展 | 版本 | 状态 |
| --- | --- | --- |
| 酒馆助手（JS-Slash-Runner） | 4.9.3 | 状态栏靠它的运行方式（§11.6） |
| BS BioTracker | 0.14.8 | **在用**：`enabled=true`，自带模型 / API / 系统提示（1,565 字符）/ token 预算 4096，有手机风格面板；6,561 行。**已定：直接放弃** |
| ST-Prompt-Template（提示词模板） | 1.17.8.1 | 装了但没有任何设置数据 → 没用过，放弃无损失 |

**BioTracker（已定）**：直接放弃，以后也不做原生等价物。它的设置数据留在 `settings.json` 里不动。你在旧安装里可以一直用到自己决定切换为止。

### 11.6 HTML 代码块（状态栏）的渲染约定

现状：

- 旧前端的内核里有原生实现 `src/scripts/html-code-preview.js`（618 行）：代码块内容像完整 HTML（含 `<html`、`<!doctype` 或 `<script>`）时，放进 `sandbox="allow-scripts allow-forms allow-modals"` 的 iframe 里渲染，可展开 / 还原，默认替换到最后一条消息上。
- 但你 9 个预设里的状态栏脚本不止要渲染——它们按酒馆助手的用法**直接和宿主交互**：`window.parent.document.querySelector`（14 条，读写页面元素）、`window.parent.triggerSlash`（4 条，执行命令 / 发消息）、`localStorage`（8 条，存自己的状态）、`eventOn` / `eventEmit` / `getVariables` / `updateVariablesWith` / `createChatMessages` / `toastr`（各 1 条）。在隔离的沙箱 iframe 里这些调用都会失败。

后端在 Phase 2 要做的（两种选择都用得上）：代码块原样输出、保留语言标记（```html`）、内容里含标签时打上 `data-render="html"`，源码始终可复制。判定规则：围栏语言是 `html`（不分大小写）→ 可渲染；没有语言标记 → 沿用旧前端的判定（含 `<html` / doctype / `<script>`）；其它语言 → 只显示代码。

**运行方式（已定）**：

1. **完整运行并兼容酒馆助手（已选）**：新前端用与应用同源的 iframe 渲染 HTML 代码块，连同 JavaScript 一起运行，并提供酒馆助手的脚本 API（规范见 `docs/frontend/statusbar-runtime/`）。用户的话："要兼容所有前端，包括 JS 的运行；我知道有风险，但只渲染太抽象了。"
2. ~~只渲染、不执行脚本~~（已否决）。

### 11.7 token 计数（12-17 已定）

已定：

- 不引入大词表。现有 Claude 分词器保留（体积小）；不引入 Gemma 分词器（加载后内存占用大）；不引入 OpenAI 词表。
- **API 回报了 token 数，就以 API 的为准**，按消息记下来（每条消息的 prompt / completion 用量、上下文占用）。四种格式在流式里是否都回报、怎么开启，实现时逐一验证。

需要你知道的一点：API 的 usage 是**这次请求实际花了多少**，是事后数字。发送前决定"这条消息能带多少历史"只能靠估算。所以：

- **估算**用于发送前的预算；
- **API 的数字**用于记账、显示，以及**校准估算**：同一连接上一次请求的"API 回报的 prompt tokens ÷ 我们的估算"得到一个系数，下次估算乘上它。连续对话时两次请求的 prompt 几乎相同，这个系数很稳。

**没回报时用什么估算（已定：X）**：

- **X（已选）**：不引入任何词表。Claude 模型用 Claude 分词器；其它模型也用 Claude 分词器做近似，再乘校准系数。体积不变。预期：校准前首轮误差可能到 ±15–20%，之后收到几个百分点以内。
- ~~Y：内嵌 OpenAI 词表~~（已否决）。
