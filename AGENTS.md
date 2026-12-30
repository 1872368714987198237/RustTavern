# RustTavern Workspace Guidelines

> 架构总纲见 `docs/architecture/BackendStructure.md`；状态与决策台账见 `docs/plan/HANDOFF.md` 与 `docs/plan/ledger.json`。

## 1. 项目哲学（道）

1. **通用大于特判**：先确认是否共享同一语义再扩展共同机制；缺少共同需求时不提前造万能抽象。
2. **第一性原理与 KISS（60/95）**：确认外部契约与证据后再动代码；用约 60% 复杂度覆盖 95% 真实场景，不堆过度设计。
3. **Fail fast，拒绝静默降级**：约束失效立即传播带上下文的错误；预期恢复路径（如分词器回退估算）必须显式标记对调用者可见。
4. **可维护性优先**：代码和活文档应自解释，禁止靠仓库里囤积历史垃圾或第三方文档镜像维持上下文。

## 2. 架构边界与防膨胀纪律（硬护栏 + 软预警）

- **Rust Clean Architecture（硬护栏，`pnpm run check:rust-boundaries`）**：
  - 依赖方向严格单向：`rusttavern`（host）→ `tt-application` → `tt-ports` → `tt-contracts` → `tt-domain`；`tt-adapter-*` 实现 `tt-ports`。
  - **`server/api/*.rs` 必须保持薄 HTTP 适配层**：仅做参数/提取器解析、鉴权、调用 `tt-application` 服务、映射 `ApiError` 与 JSON/SSE 响应。**严禁**在 `server/api/` 中直接编写复杂解析器、状态机或 `std::fs` / `tokio::fs` 磁盘 IO（全部下沉至 `tt-application` + `tt-ports` / `tt-adapter-*`）。
  - 错误边界：领域与仓储用 `DomainError`，用例用 `ApplicationError`，HTTP 层统一转换为 `ApiError`（线协议 `{"error":{"code","message"}}`）。
  - **不再兼容旧 SillyTavern 前端**：`/__tt/invoke`、`/legacy` 与旧 `src/` 已彻底退役；所有新能力统一走 `/api/v1/*` + `ts-rs` 导出类型。
  - **ST 磁盘数据兼容保留**：角色卡 PNG metadata、聊天 JSONL、`settings.json`（扩展字段放 `xTauritavern`）、世界书、预设的原位存储兼容必须保持。
- **React 19 前端 FSD（硬护栏，`pnpm run check:frontend`）**：
  - 依赖只能单向 `app → pages → features → entities → shared → generated`；`features` 之间不得互相 import；HTTP 请求只经 feature 的 `api.ts`；类型由 Rust `ts-rs` 导出至 `web/src/generated/`，不手写漂移类型。
  - 正则、Markdown 渲染与 Prompt 组装全在 Rust 后端执行；状态栏保留完整 JS 运行时并兼容酒馆助手 API（`docs/frontend/statusbar-runtime/`）。
- **体积与拆分采用软约束（不机械一刀切）**：
  - 校验脚本对过长文件输出分级警告（如 `server/api/*.rs` >500L、Rust 业务文件 >700L、前端业务文件 >250L），**不因单纯行数硬阻断构建**；优先按领域职责自然内聚拆分（并将大段 `#[cfg(test)]` 拆入 `tests.rs` 子模块），防止为了凑行数制造无意义碎片文件。
- **零第三方文档镜像**：严禁在 `docs/` 中 vendor Vue/React/Vite/Vitest/Rust crate 等外部文档镜像；历史废弃设计交给 Git 留档，不留在工作树。

## 3. 插件、MCP 与 Skill 协同开发规范

开发与审查前，主动按任务类型调用已安装的专业工具链（不要只依赖单一工具或过时训练记忆）：

| 任务类型 | 必用 / 优先工具与 Skill |
| :--- | :--- |
| **查 Rust / TS / React / Vite / Tailwind / Axum / ts-rs API 文档** | **`context7` MCP**（`resolve-library-id` → `query-docs`）；冷门 crate 辅以 `firecrawl` MCP |
| **Rust 编写、安全与并发审查** | **`rust-security-audit` 插件**（`avoiding-unsafe-rust`、`unsafe-rust-review`、`rust-review`）+ OMP `skillProfile: "rust"` / `"rust-audit"` |
| **Rust 编译、Clippy、测试与 `ts-rs` 导出** | **`colab-builder` 插件（`colab-build`）**——本机无本地 `cargo`，全程优先使用 Colab Pro VM 增量编译；**不要拿慢速 GitHub Actions CI 当开发内循环**，阶段结束后执行 `colab-build down` |
| **Web HTML/CSS/DOM/交互与现代化改造** | **`modern-web-guidance` 插件**（先 `search`/`retrieve` 再动手，尤其弹窗、表单、CJK IME、滚动与无障碍）+ **`frontend-craft` 插件**（`frontend-design`、`ui-ux-pro-max`） |
| **前端真实页面验收与性能/无障碍排错** | **`chrome-devtools-plugin`**（`chrome-devtools`、`a11y-debugging`、`memory-leak-debugging`、`debug-optimize-lcp`） |
| **中大型跨模块并行开发 / 重构** | **`omp-orchestrator` v4.1**（`swarm-orchestration`：Management 评分 + Architect-Skeleton + 严格按域隔离 `skillProfile` + Refinery 串行合并 + 增量 `colab-build`） |

## 4. 胶水脚本、验证与安全红线

- **胶水语言**：`scripts/` 统一使用简洁的 Node.js ESM（`.mjs`）；构建/打包/校验/冒烟脚本随架构同步演进，不保留废弃过渡脚本。
- **验证节奏**：
  - Rust：`colab-build run C:\code\RustTavern -- cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test --workspace`。
  - 前端：`pnpm --dir web run check`（`tsc --noEmit` + Vitest + Vite build）。
  - 边界与契约：`pnpm run check:rust-boundaries && pnpm run check:logging-boundaries && pnpm run check:frontend && pnpm run test:contracts`。
  - 不要随意修改根 `Cargo.toml` 的 `[profile.*]` / linker 配置，避免破坏编译缓存。
- **不可触碰与隐私红线**：
  - **绝不触碰**手机端生产目录 `phone:~/tauritavern-termux-arm64`（二进制、`config.yaml`、`data/`）。
  - **绝不写出**用户现有正则规则、角色卡或聊天记录的具体内容（提及正则只说“用户的 N 条规则”）。
- **已否决方案（不再重提）**：状态栏“只渲染不执行脚本”、BS BioTracker 原生等价物、MVU 适配、内嵌 OpenAI/Gemma 词表、服务端代码高亮、后端调试页。
