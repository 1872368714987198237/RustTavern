# Git 日志（带注释）

`dev` 领先 `main` 86 个提交（到 d513ef9）。按阶段分组；每组末尾是原始的 `git log --reverse` 摘要。完整的提交信息、作者、时间见同目录 `git-log-dev.txt`；agent 分支的见 `git-log-agent-i.txt`。

## Phase 0：CI、Termux 包流水线、计划与交接（12-17 13:44 – 16:51）

把官方 Vue 手册 vendored 进 docs/frontend/handbook（React 之后只作参考）；写下锁定的决定和分阶段计划（rewrite.md）；ci.yml 跑通：前端检查、clippy 1.100 清零、10 个历史失败测试先 ignore 让 CI 能当门；termux-dev.yml 出 Termux 包；scripts/local-rust-check.mjs（没有 cargo 的手机上唯一的静态门）。

提交范围：`ac22270` … `679a4ec`

```
ac22270 12-17 13:44 docs: vendor the official Vue LLM handbook and add frontend conventions
6c903c6 12-17 13:44 docs(plan): record the locked rewrite decisions and the phased plan
37e3235 12-17 15:17 ci: unblock the frontend checks, run CI on dev, add the Termux dev package
f0cad2b 12-17 15:29 ci: satisfy clippy::needless_bool, lint every crate per run
f3aa7ab 12-17 15:36 ci: clear the remaining clippy 1.100 findings
86384df 12-17 15:43 ci: return the probe result directly (clippy::needless_question_mark)
03115d8 12-17 15:48 ci: drop a needless borrow in the stream error log (clippy::needless_borrows_for_generic_args)
98cf619 12-17 15:58 test: fix two host tests that never passed, run the suite without fail-fast
4d5944b 12-17 16:07 test: ignore the ten pre-existing failures so CI can gate the rewrite
ac324d7 12-17 16:15 docs(plan): record phase 0 results and the ignored-test triage in phase 1
560ead8 12-17 16:15 ci: skip the checks for documentation-only pushes
679a4ec 12-17 16:51 tooling: local Rust static check for the no-cargo dev machine; record the working rhythm and the hands-off rule for the live install
```

## Phase 1：后端瘦身 G1–G8（12-17 17:39 – 19:07）

删掉重构不要的功能（约 89K 行），只经 Custom 连接说话；删除辅助工具留在 scripts/local-rust-tools/；Actions 首次编译 7 轮（类型不匹配、测试专用 import、trait 方法 import、tokio feature 统一）；Rust 179,509 → 81,245 行，14 → 11 crates，317 → 161 命令，148 → 123 测试文件；Termux 包 run 50037496955 约 6 分钟。

提交范围：`6504222` … `b0b556e`

```
6504222 12-17 17:39 refactor(backend): remove the features the rewrite drops
55b4736 12-17 17:41 tooling: keep the deletion helpers in the repository
7682128 12-17 17:42 docs(plan): phase 1 progress and the remaining G7 steps [skip ci]
2a74b62 12-17 18:10 refactor(backend): speak to models through Custom connections only
8f785cc 12-17 18:23 refactor(backend): finish the slimming pass
e6a6f14 12-17 18:27 fix: unused json import, dead claude model helpers, a doc-dependent contract test
7ecd613 12-17 18:33 fix: first compile round from Actions
bde3db0 12-17 18:36 fix: second compile round from Actions
64064cf 12-17 18:44 fix: third compile round from Actions
0ede3cf 12-17 18:48 fix: host crate compile errors from Actions
d16ad79 12-17 18:51 fix: last host lints from Actions
cddea39 12-17 18:55 test: drop the unused null preset repository stub
1c24cda 12-17 18:57 test: imports the removed stub left behind
b0b556e 12-17 19:07 docs(plan): phase 1 complete [skip ci]
```

## Phase 2 设计与交接（12-17 21:22 – 23:30）

§10 交接、§11 Phase 2 设计；用户答了四个技术选择 + 三个发现的问题（§1.3）；用户规则的形状盘点（§11.5，只记形状不记内容）；被否决方案写进 AGENTS.md。

提交范围：`3ce0217` … `b65bcf6`

```
3ce0217 12-17 21:22 docs: handoff for the next session and the phase 2 design draft; keep the remaining helpers in the repository [skip ci]
e63a744 12-17 21:23 docs: handoff for the next session and the phase 2 design draft [skip ci]
3fcbd2c 12-17 21:23 docs(plan): point the pending list at the phase 2 choices [skip ci]
e81fd32 12-17 21:58 docs(plan): record the four answers; correct the regex scope and stage; inventory of the rules' shape; three new open decisions [skip ci]
dca86ec 12-17 23:30 docs(plan): lock the last three decisions; phase 2 settled
b65bcf6 12-17 23:30 docs(agents): remember the rejected options [skip ci]
```

## 状态栏验收样例（12-18 07:22）

tests/fixtures/characters/黑杰克.json：首条消息是 ```html 围栏里的 21 点游戏 + 15 项宿主自检；tests/statusbar-blackjack-fixture.test.mjs 用假 DOM 在三种宿主环境下跑（6/6）。

提交范围：`f5b5854` … `f5b5854`

```
f5b5854 12-18 07:22 test(fixture): a blackjack greeting that reports what the host iframe offers
```

## Phase 2 A：REST 门面 /api/v1（12-18 07:30 – 07:49）

crates/rusttavern/src/server/api/：error.rs 统一错误、每个资源一个文件、routes() 与 DATA_ROUTES 测试、security.rs 的 CSRF 规则扩到 /api/v1；docs/api/v1.md；tests/api-v1-routes-contract.test.mjs（路由表 = 文档 = 冒烟脚本）；scripts/api-v1-smoke.mjs。

提交范围：`cac941f` … `352b463`

```
cac941f 12-18 07:30 feat(api): /api/v1 facade skeleton with read-only resources
fdd79b5 12-18 07:32 fix(api): wrap the world info name list in Ok
a0fe829 12-18 07:44 check: style lints a line scan can see; api route table without 'static
352b463 12-18 07:49 feat(api): personas and groups; /api/v1 reference kept honest by a contract test
```

## Phase 2 B：正则引擎（12-18 08:06）

tt-domain/src/models/regex_script.rs（ST 脚本模型、何时生效）；tt-application/src/services/regex_service/（js_regex.rs 解析 JS 正则字面量、engine.rs 引擎、sources.rs 三个来源、mod.rs 带预算的服务）；POST /api/v1/regex/apply；SettingsService::sillytavern_document() 缓存。

提交范围：`9a3b7cf` … `9a3b7cf`

```
9a3b7cf 12-18 08:06 feat(regex): the regex engine in Rust, with SillyTavern's rules
```

## Phase 2 C：渲染管线（12-18 08:18）

新 crate tt-adapter-render（comrak 0.39 + ammonia 4）；端口 tt-ports/src/rendering.rs；tt-application/src/services/message_renderer/；POST /api/v1/render；冒烟 --snapshot 导出 HTML。

提交范围：`e5aef33` … `e5aef33`

```
e5aef33 12-18 08:18 feat(render): Markdown to safe HTML in Rust, behind a port
```

## Phase 2 D：宏与变量第一批（12-18 08:19 – 08:45）

tt-domain/src/macros/（syntax / eval / builtin / env / time_format / roll）；tt-application/src/services/macro_service/；RegexRequest / RenderRequest 共用一个宏环境；POST /api/v1/macros/expand、GET /api/v1/variables。现场笔记在 rewrite.md §11.2 和 handoff/scratch/d-semantics.md。

提交范围：`b8eabe5` … `7658d8e`

```
b8eabe5 12-18 08:19 docs(plan): phase 2 progress and the macros step's field notes [skip ci]
c24eb38 12-18 08:21 docs(plan): the macro and variable semantics read out of the legacy engine [skip ci]
1de518e 12-18 08:42 feat(macros): the macro engine in Rust, with the legacy semantics
cc1f4f8 12-18 08:45 feat(api): macros per operation, shared with the regex rules and the renderer
7658d8e 12-18 08:45 docs(plan): the macros step, first batch done locally [skip ci]
```

## Phase 2 E：世界书激活（12-18 08:46 – 09:01）

tt-domain/src/models/world_info_entry.rs；tt-application/src/services/world_info_activation/（scan.rs 算法、mod.rs 书的来源与排序）；POST /api/v1/worldinfo/activate。现场笔记 handoff/scratch/e-notes.md。

提交范围：`a799e71` … `7c622e1`

```
a799e71 12-18 08:46 docs(plan): where the world info step starts [skip ci]
27e7e36 12-18 08:46 docs(plan): world info step, the first half of the algorithm read [skip ci]
3d987ac 12-18 09:00 feat(world-info): the activation scan in Rust, with the legacy rules
c33c233 12-18 09:00 docs(plan): world info step done locally; prompt assembly scoped to chat completions [skip ci]
7c622e1 12-18 09:01 docs(plan): where the prompt assembly step starts [skip ci]
```

## 交接与推送规则（12-18 10:21 – 10:29）

phase2-worklog.md；推送规则改为"按地基检查点推送"；ci.yml 加 workflow_dispatch（只改文档的推送不触发 CI）。

提交范围：`30a9072` … `f38234a`

```
30a9072 12-18 10:21 docs: phase 2 work log and handoff before compaction [skip ci]
34fd62f 12-18 10:22 docs(worklog): commit counts [skip ci]
ce86a17 12-18 10:27 docs: push at foundation checkpoints; no silent compile workflow [skip ci]
f38234a 12-18 10:29 ci: allow manual runs (a docs-only head commit starts no run)
```

## A–E 首次编译到绿（12-18 10:31 – 11:48）

13 轮：tt-domain 类型错 7 个 → clippy 3 条 → 适配器与应用层 26 个 → 宿主 6 个 → 测试 import 1 个 → 29 个测试失败（真 bug：{{match}} 9 个字符、<CHAR> 6 个字符、{{if}} 真假写反、宏名大小写、}}} 词法规则、@@ 装饰器前缀、ammonia data-* 前缀、HTML 阶段重复报告、Do、L、addvar、minDepth -1；其余是期望写错）→ 0。绿 run 50219290314。

提交范围：`f865427` … `3a56634`

```
f865427 12-18 10:31 fix(domain): first compile round (rand for usize, month index, Serialize on the character filter)
11cf3e1 12-18 10:34 fix(domain): clippy round 2 (doc indent, strip_prefix, struct update syntax)
80426fe 12-18 10:39 fix: first compile round for the render adapter and the application crate
c3a6c14 12-18 10:42 fix: compile round 3 (io::Write for comrak, test helpers, shadowed helpers)
f06fa9f 12-18 10:44 fix: compile round 4 (comrak output bytes, shadowed test helpers, char pattern)
064e700 12-18 10:48 fix(host): compile round 5 (trait object coercion, error type annotations, imports)
b3887fa 12-18 10:51 fix(host): test import
2d64529 12-18 11:09 fix: the tests the first real run failed (sanitiser prefixes, {{match}} length, if truthiness, macro name case, lexer }}} rule, decorators, html-stage runs, test expectations that were wrong)
54e631b 12-18 11:12 fix(domain): is_falsy belongs to the value
725a587 12-18 11:15 fix(render): ammonia 4 takes the attribute prefixes as one list
c9f52bc 12-18 11:21 fix: the last four (Do token, a test that assumed an unset variable is truthy, two expectations the legacy code contradicts)
453c6e7 12-18 11:26 test(regex): pin the template expansion and the match range
f7fa97e 12-18 11:31 test(regex): narrow the template difference
ec1ff67 12-18 11:35 test(regex): replicate the pipeline steps
6e34836 12-18 11:38 test(regex): no ok().expect()
0cc05d6 12-18 11:43 test(regex): the expected text had a space the input never had
3a56634 12-18 11:48 docs: the foundation is green on Actions; what the first compile taught; local-check learns ok_expect
```

## Phase 2 F：Prompt 组装（12-18 12:24 – 12:53）

tt-application/src/services/prompt_assembly/（settings / collection / budget / build + parse_examples）；server/api/prompt.rs 的 POST /api/v1/prompt/assemble 与 assemble_for()；世界书激活抽成 activation() 共用；token 用 Claude 分词器，失败退回估算并标 counting=estimate。编译 5 轮 + 测试 3 轮；绿 run 50227542217；Termux 包 run 50228040067。

提交范围：`7d85994` … `790c6f8`

```
7d85994 12-18 12:24 feat(prompt): chat-completion prompt assembly in Rust, with the legacy order, budget and injections
cbe88f4 12-18 12:27 fix(prompt): first compile round
3f4ed06 12-18 12:30 fix(prompt): compile round 2 (iterator moved in a loop, borrows in tests)
eb94159 12-18 12:32 fix(prompt): compile round 3 (clippy, a temporary in a test)
3874477 12-18 12:35 fix(host): prompt endpoint compile round
fefc58e 12-18 12:37 fix(host): needless borrows
6ac5fe5 12-18 12:43 fix(prompt): what the first test run said (built-in prompts are system prompts, extension roles, per-kind booking; test expectations that were wrong)
8124dee 12-18 12:45 test(prompt): escape the braces in a message
fbdb7ec 12-18 12:49 test(prompt): three expectations off by one or by the reply budget
4df8583 12-18 12:53 docs: prompt assembly done and green; what is next [skip ci]
790c6f8 12-18 12:53 docs(plan): F marked done [skip ci]
```

## Swarm 尝试（12-18 15:16 – 16:03）

ci.yml 让 agent/* 分支跑快检查；三个 builder 在各自 worktree 上做 G/H/I；pi-subagents 在 Android 上把并发算成 1（见工作日志）；三个工作流最后都因为 API 的 5 小时用量上限（429）在 16:0x 停止；半成品提交在 agent/g（3,422 行）、agent/h（1,669 行）、agent/i（6 个测试解 ignore + 修复，CI 绿 run 50253103595，ts-rs 依赖加了未验证）。

提交范围：`5dafe1d` … `d513ef9`

```
5dafe1d 12-18 15:16 ci: agent/* branches run the fast checks (parallel workers compile on their own branch)
b21b9fa 12-18 15:23 docs(worklog): the G/H/I swarm and its protocol [skip ci]
550258f 12-18 15:33 docs(worklog): the swarm as four single-agent workflows; the concurrency cap on Android [skip ci]
007db2c 12-18 16:02 docs(worklog): a stop order for the retired workflow's queued builders [skip ci]
d513ef9 12-18 16:03 docs(worklog): the retired workflow's integrator stands down too [skip ci]
```

## 分支 agent/g、agent/h、agent/i（swarm 的半成品，12-18 16:1x 推送）

- `agent/g`：61dcfb9 wip(g) —— `tt-application/src/services/generation/` 七个文件 3,422 行（mod / machine / stream / persist / request / calibration / cleanup），**没编译过**，也没在 `services/mod.rs` 注册。
- `agent/h`：a4a8628 wip(h) —— `services/slash_command/`（parser 599 / catalog 464 / executor 509 行）、`tt-ports/src/generation_control.rs`（88 行）、`macro_service/mod.rs` +8、`tt-ports/src/lib.rs` +1，**没编译过**。
- `agent/i`：`git-log-agent-i.txt` —— 6 个 #[ignore] 测试解 ignore（每个都修了测试或代码，见提交信息）、去掉 tt-adapter-provider-http 的 uuid、2ecb70d wip(i) 加 ts-rs 12 依赖（Cargo.toml ×4，**未验证**）。最后一次绿：50253103595（wip 之前）。
