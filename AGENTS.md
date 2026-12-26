# RustTavern Workspace Guidelines for AI Agent/Chat

> 2026-12-18 起工作迁移到电脑上的另一个 agent。接手先读 `docs/plan/HANDOFF.md`（交接总入口），再读本文件。手机时期的规则（不跑 cargo、只靠 Actions 编译）已改写。

## 道：项目哲学

完整说明见 `CONTRIBUTING.md` 的“项目哲学”。下面七条原则用于指导需求分析、设计、实现和评审。遇到取舍时，应结合用户需求、SillyTavern 生态、平台条件和能够验证的事实作出判断。

1. **通用大于特判。** 先判断若干需求是否共享同一语义，优先扩展一处共同机制。真实差异应当清楚保留；缺少共同需求时，不要提前建立万能抽象。
2. **从第一性原理出发。** 先确认用户希望得到什么、哪些行为已经成为外部契约、现有判断有多少证据，以及哪些条件必须长期成立。完成这些确认后，再选择具体技术和改动位置。
3. **Fail fast，避免静默降级。** 约束失效或结果无法确认时，停止相关操作并传播带有上下文的错误。预期内的恢复路径需要语义明确且对调用者可见；面对未知状态时，不要猜测默认结果。
4. **可维护性优先。** 软件工程没有魔法。代码和文档应让后来的维护者能够理解、验证和修改系统，无需依赖未写下来的历史。额外复杂度需要现实问题和测量结果支撑。
5. **KISS 与 60/95 原则。** 选择能够完整解决当前问题的最简单方案。60/95 表示用约 60% 的复杂度覆盖约 95% 的现实边界；缺少现实依据的罕见场景可以留待真正出现时处理。
6. **简洁与优雅。** 概念应当清楚，责任应当放在拥有相关事实的地方，数据流和错误路径应当容易追踪。实现应尊重用户选择和既有生态，并让 Rust、Tauri 与现代软件工程实践服务于问题本身。
7. **遵循，但不拘泥。** 原则之间可能产生张力。遇到冲突时，回到原始目标和已有证据，说明取舍，运用第一性原理和实践判断选择当前合适的方案；新事实推翻旧判断时，应当修改设计。

## 术：工程实践

- **核心架构:** 严格遵循 `docs/architecture/BackendStructure.md` 中定义的 workspace crate 边界。`rusttavern` host 只承载 axum HTTP 服务器、composition、commands、host-bound infrastructure/resource glue；HTTP-free concrete IO 应放入对应 `tt-adapter-*` crate。
- **Rust 哲学:** 编写符合 Rust 习惯的惯用代码（idiomatic code）。优先使用 `Result` 和 `thiserror`/`anyhow` 进行错误处理。注意所有权和借用规则。
- **模块化与抽象:** repository trait / outbound port 放在 `tt-ports`；具体实现放在 adapter crate。不要为单个实现新增无意义 trait、factory 或 facade。
- **代码复用 (DRY):** 先复用项目已有 helper；不要为了“看起来通用”抽出跨 bounded context 的清洗器、格式库或抽象层。
- **推送纪律:** 按步骤推送。一个步骤本地写完、**本地 `cargo clippy` 与 `cargo test` 全绿**（电脑上做得到，必须做）再推 `dev`，让 Actions 复核（三平台 build、Termux 包）。CI 失败的邮件对用户是"还在干活"的信号，用户接受；但不要为细枝末节单独推送。本地提交可以勤做。
- **会话开始:** 先读 `docs/plan/HANDOFF.md`，再读本文件，再读 `docs/plan/rewrite.md` 的 §0（协作规则）、§1（锁定的决定）、§10、§11，和 `docs/plan/phase2-worklog.md`。每个阶段开工前给用户 ≤ 2 页设计，得到"确认"才动手（Phase 3 的 React 设计还没确认）。
- **已被用户否决、不要再提的方案:** 状态栏"只渲染不执行脚本"（已定：完整运行并兼容酒馆助手 API，规范在 `docs/frontend/statusbar-runtime/`）；给 BS BioTracker 做原生等价物；MVU（`Mvu` / `MvuData`）相关适配；内嵌 OpenAI / Gemma 词表；服务端代码高亮；后端调试页。
- **不要写出用户的正则规则内容:** 用户现有规则里的词会触发内容审查，整条回复会被拦掉。提到时只说"你的 N 条规则"。
- **本地校验:** 电脑上的主门与 CI 相同——`cargo clippy --workspace --all-targets --keep-going -- -D warnings`、`cargo test --workspace --no-fail-fast`（`pnpm run check` 一次跑完含前端与契约测试）。`scripts/local-rust-check.mjs` 只是快速预检。删"看似无人用"的项之前先确认没有被保留代码间接调用。
- **改源码的工具（12-18 踩过）:** 用 JavaScript 改 Rust 文件时，`String.prototype.replace(a, b)` 的 `b` 里若含 `$$`、`$&`、`$1`、`$<…>` 会被当作替换模式，把源码搅乱——用 `edit` 工具，或 `s.replace(a, () => b)`。改文件的脚本失败后，不要让它后面的 `git push` 照样执行：链式命令用 `&&`，并确认 "edited" 输出真的出现。
- **没有 cargo 时查逻辑 bug 的办法:** 把可疑的 Rust 函数逐行翻成 JavaScript 跑一遍（12-18 用这个办法两次直接定位了 bug）。测试期望是照旧代码写的，测试失败时先问"是代码错还是期望错"——去读旧前端的那几行，不要猜。
- **文档优先:** 在开始编码前，务必查阅 `docs/` 目录下的相关文档（特别是 `plan/rewrite.md`（已锁定的决定与分阶段计划）、`architecture/BackendStructure.md`；写前端还要读 `frontend/handbook/CONVENTIONS.md`），理解需求、架构和计划。
- **代码一致性:** 在实现新功能前，检查项目中是否已有类似功能的代码或定义，尽可能复用或保持一致。
- **错误处理:** 必须实现清晰的错误传播。遵循 fail-fast，避免静默降级；command 边界使用 `CommandError`，领域/仓储侧使用 `DomainError`。
- **异步处理:** 对于 I/O 密集型或需要并发的操作（如文件读写、网络请求），必须使用 `async`/`await` 和 `tokio` 运行时。
- **数据传输对象 (DTO):** 在应用层和表示层（command）之间传递数据时，必须使用 DTO。DTO 的定义需参考文档并保持前后端一致。
- **命令注册:** command 定义在 `presentation` 层，经 `register!`/`register_sync!` 宏注册到 `registry.rs`（HTTP 分发入口 `POST /__tt/invoke/{command}`），并应调用 `application` 层的服务来执行业务逻辑，避免在命令中直接处理复杂逻辑或操作基础设施。
- **注释:** 为复杂、非显而易见的逻辑或算法添加清晰、简洁的注释。
- **测试:** 核心仓储迁移或格式语义变更必须保留最小可运行测试；每个服务都要有确定性测试（纯逻辑写成不依赖运行时的函数，用字符计数器 / 假网关 / 内存仓储做替身，见 `crates/tt-application/src/services/prompt_assembly/build.rs`）。推送前本地全绿。
- **编译节奏:** 开发在电脑上，cargo 可用：本地 clippy/test 到绿再推。`ci.yml`（前端检查 + clippy + test + release build；PR 和 `main` 另有三平台 debug build）、`termux-dev.yml`（Termux 包：commit message 带 `[termux]` 或 `gh workflow run termux-dev.yml --ref dev`）、`release.yml`（打 `v*` tag）、`debug-build.yml`（手动）。**不要改 cargo profile / linker 配置**（会让所有 crate 缓存失效）。手机（Termux）只用来安装测试包，不在上面编译。
- **快速预检:** `node scripts/local-rust-check.mjs`（语法、模块树、`use` 路径、registry、工作区清单、行扫描能看出的 clippy 风格问题；hard 必须为 0，启发式基线 73 条是误报）。批量删除用 `scripts/local-rust-tools/`（见其 README）。
- **工作节奏:** 一步一推；每步完成时更新 `docs/plan/rewrite.md` §11.2 和 `docs/plan/phase2-worklog.md`。CI 读错用 `node scripts/local-rust-tools/ci-errors.mjs <run-id> "rust"`。
- **在线安装不可触碰:** `~/tauritavern-termux-arm64` 是用户正在使用的运行环境。任何情况下不得替换它的二进制、`src/`、`config.yaml`，不得改动它的 `data/`。试运行新构建只能装到独立目录、用数据副本、用独立端口，而且只在用户要求时进行。
- **前端（React 新 UI；用户 12-18 把 Vue 3 改为 React）:** `web/` 还不存在。开工前先给用户一页 React 设计（技术栈、目录、约定）并得到确认，写成 `docs/frontend/handbook/REACT.md`；`docs/frontend/handbook/` 里 vendored 的 Vue 手册只作参考；`scripts/check-frontend-guardrails.mjs` 要改成 React 规则。不变的硬边界：依赖只能 `app → pages → features → entities → shared`，features 之间不得互相 import，单文件 ≤ 250 行，跨组件状态用细粒度 store 不用一棵全局 store，请求只经 feature 的 `api.ts`，类型由 Rust 导出（ts-rs）。正则、Markdown、Prompt 组装全在 Rust 后端，浏览器里不跑。状态栏运行时的设计（`docs/frontend/statusbar-runtime/`）与框架无关，照旧。
- **前端交互:** 注意 `docs/architecture/FrontendGuide.md` 中关于与前端交互的说明，特别是 DTO 和事件的约定。
