# 状态栏运行时（Phase 3 实现，Phase 2 供接口）

决定（12-17，用户已知悉风险）：HTML 代码块——主要是状态栏——在新前端里**完整运行**，包括
JavaScript，并且**兼容酒馆助手（Tavern-Helper / JS-Slash-Runner）的脚本 API**。目标是给酒馆助手
写的状态栏不改就能用。"只渲染、不执行脚本"的方案用户已否决，不要再提。

## 规范在哪

- `api-catalog.md`：酒馆助手 4.9.3 暴露给脚本的全部名字和签名（166 个函数、事件名表、命名空间），
  由 `node scripts/statusbar-api-catalog.mjs` 从它的类型声明里抽出。
- 语义以类型声明原文为准：在用安装里的
  `~/tauritavern-termux-arm64/data/default-user/extensions/JS-Slash-Runner/@types/`（只读）。
  该扩展是 Aladdin Free Public License 9：当规范读，不拷贝它的代码。
- 做不到的 API 在运行时明确报错，不要静默返回 `undefined`。

## 酒馆助手是怎么做的（从它的源码确认的事实）

- 渲染 HTML 代码块的 iframe **不设 `sandbox`**，与应用同源。所以脚本能用
  `window.parent.document…`、`localStorage`，嵌在状态栏里的子 iframe 也能通过 `window.parent.<函数名>`
  调到 API。你的规则里 `window.parent.document…`（14 条）、`window.parent.triggerSlash`（4 条）、
  `localStorage`（8 条）都有。
- iframe 加载前先注入一段 48 行的前置脚本，它做四件事：
  1. 把宿主 window 上的 `EjsTemplate`、`TavernHelper`、`YAML`、`showdown`、`toastr`、`z`、`_`
     原样搬进 iframe window；
  2. 把 `window.parent.TavernHelper` 的全部成员定义成 iframe 自己的全局名，所以脚本可以直接写
     `triggerSlash(…)`、`getVariables(…)`；
  3. 事件类函数（`eventOn` 等）绑定到当前 iframe，iframe 卸载时自动清理监听；
  4. 定义 `window.SillyTavern`（转发宿主的 `getContext()`）和 `window.Mvu`（仅当宿主有 `Mvu`）。
- 所以宿主 window 上要有：`TavernHelper`（函数全集）、`EjsTemplate`、`YAML`、`z`、`_`、`showdown`、
  `toastr`、`SillyTavern.getContext()`。`Mvu` 只在装了 MVU 扩展时才有。**MVU 相关一律不适配**（用户 12-17 决定，后果无所谓）：目录里的 `Mvu` /
  `MvuData` 相关项跳过，`window.Mvu` 不提供。

## 我们要做的

- 同源 iframe + 我们自己的前置脚本，行为对齐上面四件事：从 `window.parent.TavernHelper` 取出函数，
  按原名定义成 iframe 全局；事件函数按 iframe 绑定并在卸载时清理；转发 `SillyTavern.getContext()`；
  提供同样的库全局（`_`、`YAML`、`z`、`showdown`、`toastr`、`EjsTemplate`）。
- 按目录实现 API。需要后端的（变量、命令执行、生成、消息增删改、世界书、预设、角色、正则、
  事件、注入提示词）走 Phase 2 的 `/api/v1` 和 SSE——所以 Phase 2 的 A 步排端点时要对照
  `api-catalog.md`，缺的补上。纯浏览器的（音频、弹窗、提示条、页面元素）在前端实现。
- 事件名照 `iframe_events` / `tavern_events` 两张表；对应的应用事件由 SSE 推给前端再分发。
- 代码块的判定与标记见 `docs/plan/rewrite.md` §11.6（围栏语言 `html`，或沿用旧前端的判定）。
  源码始终可查看、可复制；提供"预览 / 源码"切换。
- 设置里有"允许状态栏脚本"开关，默认开。
- 安全边界不靠沙箱，靠架构：API 密钥只存在后端，浏览器里拿不到；脚本能以用户身份操作应用，
  这一点与现在使用酒馆助手相同。

## 怎么验证

- 自动化：用自己写的无敏感内容的夹具状态栏（覆盖上面三种调用写法、变量、事件、生成、建消息）。
- 用户验收：角色卡 **黑杰克**（`tests/fixtures/characters/黑杰克.json`，ST V2 卡）。它的首条消息是一个
  HTML 写的 21 点游戏，放在 ```html 代码块里，带一块"宿主自检"面板显示哪些 API 可用。导入后
  打开聊天：游戏能玩、自检全绿，状态栏运行时就算过。用户现有的预设里没有这类状态栏，所以
  验收全靠这张卡。
