# React 前端架构约定（Phase 3）

> 状态：已锁定（2026-12-18 用户决定前端框架由 Vue 3 改为 React）。`web/src/` 的所有代码按本文执行。
> 旧的 Vue 手册（`vue/`、`pinia/`、`vue-router/`）和 `CONVENTIONS.md` 只作参考；硬边界不变。
> 本文与 `scripts/check-frontend-guardrails.mjs` 同步；CI 执行 `pnpm run check:frontend`，违规即失败。

---

## 1. 锁定的技术栈

| 关注点 | 选型 |
| --- | --- |
| 视图 | React 19 函数组件 + Hooks（不用 class 组件） |
| 语言 | TypeScript `strict`，零 `any` |
| 构建 | Vite |
| 样式 | Tailwind CSS（主题色经 CSS 自定义属性） |
| 服务端状态 | TanStack Query（缓存、失效、重试） |
| 客户端状态 | Zustand，按领域拆多个细粒度 store；禁止一棵全局大 store |
| 长列表 | TanStack Virtual（聊天消息列表） |
| 测试 | Vitest + Testing Library |

## 2. 目录结构（FSD 五层）

```
web/src/
├─ app/         入口、providers、路由表、布局骨架、全局错误边界
├─ pages/       路由级页面；只拼装 features，不写业务逻辑
├─ features/    业务功能，彼此不可见
│  ├─ chat/          characters/    worldinfo/     presets/     personas/
│  ├─ regex/         connections/   settings/      statusbar/   slash/
│  └─ <feature>/{ api.ts, model/, lib/, ui/, index.ts, README.md }
├─ entities/    跨 feature 共享的领域视图模型与细粒度只读模型
├─ shared/
│  ├─ api/      HTTP 客户端 client.ts 与 SSE 客户端（唯一网络出口）
│  ├─ ui/       设计原语（按钮、弹层、抽屉、虚拟列表容器…）
│  └─ lib/      纯函数工具（无 React、无 IO）
└─ generated/   Rust ts-rs 导出的 DTO（只读，禁止手改）
```

- 路径别名固定 `@/` → `web/src/`（如 `@/shared/api/client`）；不用跨层的 `../../..` 相对路径。
- 每个 feature 固定子结构：`api.ts`（该 feature 的端点封装）、`model/`（store、状态、派生模型）、`lib/`（纯函数）、`ui/`（组件）、`index.ts`（对外唯一入口）、`README.md`（≤ 60 行：职责、用到的端点、暴露的 store、依赖谁）。

## 3. 硬边界（脚本强制）

1. **依赖严格向下**：`app (5) → pages (4) → features (3) → entities (2) → shared (1) → generated (0)`。低层不得 import 高层（`importerRank < importeeRank` 即违规）。
2. **feature 之间禁止互相 import**；跨 feature 协作经 `pages/` 拼装、`entities/` 共享模型或 `shared/` 事件/API。静态 `import`、`export ... from` 与动态 `import()`（相对路径和 `@/` 别名）都检查。
3. **page 之间禁止互相 import**。
4. **单文件 ≤ 250 行**：`web/src/` 下全部 `.ts` / `.tsx` / `.mts`，排除 `web/src/generated/` 与 `*.test.ts` / `*.test.tsx`。
5. **请求只经 API 层**：组件和 model 不写 `fetch(`；HTTP 统一走 `shared/api/client.ts`，SSE 走 `shared/api/`。`fetch(` 只允许出现在 `web/src/shared/api/**` 与 `web/src/features/*/api.ts`。
6. **类型来自 Rust**：跨端类型只从 `@/generated/*`（ts-rs）导入，不手写 DTO，不改 `web/src/generated/`。
7. **正则、Markdown 渲染、Prompt 组装只在 Rust 后端**（`/api/v1/regex/apply`、`/api/v1/render`、`/api/v1/prompt/assemble` 等）；浏览器不在聊天文本上跑正则或 Markdown 引擎。
   - 禁止在 `web/src/` import `marked`、`markdown-it`、`comrak`、`dompurify`。
   - `showdown` 只允许出现在 `web/src/features/statusbar/`（酒馆助手宿主 shim 必须暴露 `window.showdown`）。

## 4. 状态与数据流

- 服务端数据（角色、聊天、世界书、预设、设置…）用 TanStack Query；query key 按领域命名，写操作后按 key 失效。
- 客户端 UI 状态用 Zustand 细粒度 store：一个领域一个 store，组件用选择器订阅最小切片；禁止一棵全局大 store。
- 聊天流式更新只替换正在生成的那一条消息节点，历史消息不重渲染。
- 聊天长列表用 TanStack Virtual；流式 `delta` 不触发整表重渲染。
- 组件局部状态用 `useState` / `useReducer`；可计算的派生值用纯函数，不用 `useEffect` 同步。

## 5. 状态栏运行时（`features/statusbar`）

- 按 `docs/frontend/statusbar-runtime/README.md` 实现；"只渲染不执行脚本"已否决，不再提。
- HTML 代码块用**同源、非沙箱** `<iframe>` 完整运行 JavaScript；源码始终可查看、可复制，提供"预览 / 源码"切换。
- iframe 加载前注入 prelude，向 iframe 暴露：`TavernHelper`（函数全集，事件绑定到当前 iframe 并在卸载时清理）、`SillyTavern.getContext()`、`_`、`YAML`、`z`、`showdown`、`toastr`、`EjsTemplate`。
- **跳过 `Mvu` / `MvuData`** 及 MVU 相关适配（用户 12-17 决定）；不提供 `window.Mvu`。
- 设置中的"允许状态栏脚本"开关默认开启（ON）。
- 安全边界靠架构：API 密钥只存在后端，浏览器拿不到；iframe 与应用同源。

## 6. UI 方向

- **结构参考 Tavo**：
  - 手机底部标签：聊天 / 角色 / 创作 / 设置；
  - 桌面三栏布局；
  - API 连接用 Tavo 风格列表，编辑走滑出抽屉（slide-over drawer）；
  - 列表与表单优先抽屉，不层层弹窗。
- **聊天沉浸感参考猫箱**：
  - 全幅角色立绘背景 + 深色渐变遮罩；
  - 半透明毛玻璃气泡；
  - 顶部栏极简，弱化边框与工具按钮；
  - 底部胶囊形输入框（capsule composer）。
- 参考截图在 `docs/frontend/ui-research/`（`tavo_*.jpg`、`maoxiang_*.jpg`）。
- 触摸目标 ≥ 44×44 px；使用 `env(safe-area-inset-*)` 适配手机安全区。

## 7. 组件与工程约定

- 组件 = 函数组件 + Hooks，组件文件 PascalCase；其它 `.ts` 文件 camelCase；store 文件 `useXxxStore.ts`。
- 不使用 `any`（用 `unknown` + 收窄）；不用 `@ts-ignore`，确需抑制用带原因的 `@ts-expect-error`。
- 显式路由表（`app/router.tsx`），路由组件用 `lazy()` 懒加载。
- 可访问性：语义元素、可键盘操作、弹层焦点管理。
- 测试：Vitest + Testing Library；测试文件就近 `foo.test.ts(x)`；不写快照测试。

## 8. 提交前检查

1. `node scripts/check-frontend-guardrails.mjs`（React Web 规则 + 旧前端宿主规则）
2. `pnpm run check:frontend`
3. `pnpm run test:contracts`（改动影响契约时）
4. 自查：无跨层 import、无跨 feature import、文件 ≤ 250 行、无手写 DTO、无浏览器端 Markdown/正则。
