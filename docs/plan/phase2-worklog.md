# Phase 2 工作日志

接手的人（或压缩后的我）先读这份，再读 `rewrite.md` 的 §10、§11。写于 12-18，A–E 五步本地完成、F 刚开工时。

## 一句话现状

Phase 2 的 A 到 E 五步已在本地写完并提交，**一行都没有编译过**，**没有推送**。GitHub 上的 `dev` 停在 `cac941f`，那一次 CI 是红的（两个小错，本地早已修好）。用户要求：整个 Phase 2 本地写完、本地检查通过后，才推送一次——每推一次失败 CI 就会给用户发一封邮件。

## 怎么确认现状

```sh
cd ~/RustTavern && git status --short && git log --oneline -16
```

工作区应当干净；`cac941f` 之后应当有 15 个提交。

## 本地检查（每次提交前都跑，目前全绿）

```sh
node scripts/local-rust-check.mjs --quiet-heuristics   # 必须 hard=0；含 clippy-style
node scripts/local-rust-check.mjs                       # 启发式条目只看新增的（基线 73 条，都是 trait 导入的误报）
node scripts/check-logging-boundaries.mjs
node scripts/check-frontend-guardrails.mjs
node --test tests/api-v1-routes-contract.test.mjs       # 路由表 = docs/api/v1.md = 冒烟脚本
node --test --test-concurrency=1 "tests/**/*.test.mjs"  # 603 过；3 个失败是已知的环境性失败（缺构建产物）
```

这些检查**看不到类型错误**。真正的编译只在 GitHub Actions 上发生。

## 每一步做了什么

提交按时间顺序；带 `[skip ci]` 的是文档或检查脚本。

### A 步：REST 门面 — `cac941f` `fdd79b5` `a0fe829` `352b463`

- 代码：`crates/rusttavern/src/server/api/`。`mod.rs` 是路由表和一条"后端未就绪时全部返回 503"的测试；`error.rs` 是统一错误格式 `{"error":{"code","message"}}`；每个资源一个文件：角色、聊天、世界书、预设、设置、人设、群聊、健康检查、两个 SSE 端点（`events`、`stream/{id}`）。
- 安全：`security.rs` 的 CSRF 规则扩到 `/api/v1`（写请求和流订阅要 `x-tt-invoke` 头）。
- 文档：`docs/api/v1.md`；契约测试 `tests/api-v1-routes-contract.test.mjs`；冒烟脚本 `scripts/api-v1-smoke.mjs`（对跑起来的服务器用，`--snapshot <目录>` 能导出渲染快照）。
- 首次推送时 CI 报过两个错：`Ok(...)` 没包、常量类型上多余的 `'static`。都已本地修好，第二个促成了 `local-rust-check` 的 `clippy-style` 检查。
- 还没做：连接管理端点（和生成一起设计）、ts-rs 导出（放到所有 DTO 定型之后）。

### B 步：正则引擎 — `9a3b7cf`

- 代码：`tt-domain/src/models/regex_script.rs`（ST 脚本的存储格式、何时生效的规则）；`tt-application/src/services/regex_service/`（`js_regex.rs` 解析 JS 正则字面量，`engine.rs` 引擎与每条脚本的报告，`sources.rs` 三个来源与允许名单，`mod.rs` 带时间预算的服务）。
- 端点：`POST /api/v1/regex/apply`。
- 另加：`SettingsService::sillytavern_document()` 把设置文档按文件修订缓存起来，热路径用。
- 接线规则（显示侧跳过第 0 条和系统消息、prompt 侧的 depth 算法等）写在 `rewrite.md` §11.2。

### C 步：渲染管线 — `e5aef33`

- 代码：新 crate `tt-adapter-render`（comrak + ammonia；`Cargo.toml`、工作区成员、边界脚本都已登记）；端口 `tt-ports/src/rendering.rs`；`tt-application/src/services/message_renderer/`。
- 端点：`POST /api/v1/render`。
- 没做：渲染缓存与流式节流（G 步）、`<style>` 的作用域（Phase 3）、旧 showdown 的下划线 / emoji / 图片尺寸。

### D 步：宏与变量 — `1de518e` `cc1f4f8`

- 代码：`tt-domain/src/macros/`（`syntax.rs` `eval.rs` `builtin.rs` `env.rs` `time_format.rs` `roll.rs`）；`tt-application/src/services/macro_service/`。
- 接入：`RegexRequest` 和 `RenderRequest` 多了 `macros` 字段，一次操作里的规则与渲染共用一个宏环境。
- 端点：`POST /api/v1/macros/expand`、`GET /api/v1/variables`。
- 没做：变量保存（需要 G 步加一个改写聊天头的端口方法）、过滤器、变量简写运算符；时间宏的星期月份是英文、24 小时制。

### E 步：世界书激活 — `3d987ac`

- 代码：`tt-domain/src/models/world_info_entry.rs`；`tt-application/src/services/world_info_activation/`（`scan.rs` 算法，`mod.rs` 书的来源与排序）。
- 端点：`POST /api/v1/worldinfo/activate`。
- 与旧前端的差别：定时效果按 `书名.uid` 识别条目；预算用估算 token。
- 写这一步时我覆盖了 A 步的 `server/api/worldinfo.rs`，本地检查当场报出，已从 git 恢复。

### F 步：Prompt 组装 — 未写代码

范围、入口、调用链都在 `rewrite.md` §11.2 末尾。下一步从那里开始。

## 风险，按可能性排

1. **全部未编译。** 最可能出错的地方：新 crate `tt-adapter-render` 里 comrak / ammonia 的 API 用法（按记忆写的）；serde 的几个自定义反序列化；闭包和生命周期的细节。每处我都读了两遍，但没有编译器兜底。预计第一轮编译会有一批错误。
2. 代码越多，叠在上面的修正越贵。A–E 是 F–I 的地基；如果地基有系统性问题（比如某个 trait 的形状不对），越晚发现越贵。
3. 没有真实数据跑过。冒烟脚本和 HTML 快照要等服务器能在手机上跑起来（独立目录、数据副本、另一个端口——用户明确要求之前先问）。

## 等用户决定的事

- **"静默编译检查"工作流**：推到 `wip` 分支编译，任务永远显示成功，错误只写日志里我自己读，`dev` 只在全绿后推。这样用户一封失败邮件都收不到。代价是每轮 6–8 分钟 CI 额度。问过两次，用户还没回。**F 步开工前最好有答案**：不加的话，最后推送时每修一轮都是一封邮件。

## 下一步

1. 读 `rewrite.md` §11.2 末尾 F 步的入口，顺着 `assembleOpenAIChatCompletionPrompt` 的调用链读 `openai.js`。
2. 写 `tt-application/src/services/prompt_assembly/`，端点 `POST /api/v1/prompt/assemble`。
3. 然后 G（生成状态机与 SSE，含变量保存、usage 校准、真实 token 计数）、H（Slash 首批）、I（收尾：5 个忽略测试、ts-rs、推送、按 Actions 修）。
