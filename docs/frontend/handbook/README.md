# 前端工作手册（Vue 官方 LLM 文档 + 项目约定）

> **写任何前端代码之前，先读 [`CONVENTIONS.md`](CONVENTIONS.md)，再按下面的表读对应页。**
> 不凭记忆写 Vue。

## 这是什么

Vue 的训练语料远少于 React，AI"凭记忆写 Vue"容易写出过时或错误惯例的代码。这里收录的是
**官方为 LLM 发布的文档导出**（`llms-full.txt` / `llms.txt`），按页拆开放进仓库，目的是：

1. 每个前端任务都能读到**权威、当前版本**的推荐写法，不依赖网络；
2. 只读用得到的几页，不把整个文档塞进上下文；
3. 所有会话用同一份文档，结论一致。

来源与版本见各目录下的 `CATALOG.md`（含抓取日期）。刷新：`node scripts/frontend-handbook/fetch.mjs [source]`。

## 怎么用（三步）

1. **必读**：[`CONVENTIONS.md`](CONVENTIONS.md)（约 150 行，项目硬约定，每条都注明出处页）。
2. **按任务查表**：下表找到你要做的事，读列出的 2–4 页。
3. **需要细节再查 API 页**：`vue/api/*`。不要从头到尾通读。

## 任务 → 要读的页

| 我要做什么 | 读这些 |
| --- | --- |
| 第一次接触 Vue | `vue/guide/introduction.md`、`vue/guide/essentials/reactivity-fundamentals.md`、`vue/guide/essentials/component-basics.md`、`vue/api/sfc-script-setup.md` |
| 写一个组件 | `vue/guide/essentials/template-syntax.md`、`vue/guide/components/props.md`、`vue/guide/components/events.md`、`vue/guide/essentials/template-refs.md`、`vue/guide/essentials/class-and-style.md` |
| 双向绑定（输入框、开关、设置项） | `vue/guide/components/v-model.md`、`vue/guide/essentials/forms.md` |
| 插槽 / 布局壳 / 弹层 | `vue/guide/components/slots.md`、`vue/guide/built-ins/teleport.md`、`vue/guide/built-ins/transition.md` |
| 派生状态、副作用、监听 | `vue/guide/essentials/computed.md`、`vue/guide/essentials/watchers.md`、`vue/api/reactivity-utilities.md`（`toValue` / `toRef`） |
| 大列表、流式渲染、性能 | `vue/guide/best-practices/performance.md`、`vue/api/reactivity-advanced.md`（`shallowRef` / `triggerRef`）、`vue/api/built-in-directives.md`（`v-memo` / `v-once`）、`tanstack-virtual/docs/framework/vue/vue-virtual.md`、`tanstack-virtual/docs/api/virtualizer.md` |
| 抽一个组合式函数 | `vue/guide/reusability/composables.md`、`vue/guide/extras/reactivity-in-depth.md` |
| 跨组件共享状态（Pinia） | `vue/guide/scaling-up/state-management.md`、`pinia/introduction.md`、`pinia/core-concepts/state.md`、`pinia/core-concepts/actions.md`、`pinia/core-concepts/getters.md`、`pinia/core-concepts/outside-component-usage.md` |
| 依赖注入（主题、布局上下文） | `vue/guide/components/provide-inject.md`、`vue/api/composition-api-dependency-injection.md` |
| 路由 | `vue-router/guide/essentials/navigation.md`、`vue-router/guide/essentials/history-mode.md`、`vue-router/guide/advanced/lazy-loading.md`、`vue-router/guide/advanced/composition-api.md`、`vue-router/guide/advanced/scroll-behavior.md`、`vue-router/guide/advanced/navigation-guards.md` |
| TypeScript | `vue/guide/typescript/overview.md`、`vue/guide/typescript/composition-api.md`、`vue/api/utility-types.md` |
| 样式（UnoCSS） | `unocss/guide.md`、`unocss/guide/presets.md`、`unocss/guide/style-reset.md`、`unocss/integrations/vite.md`、`unocss/config/shortcuts.md`、`unocss/config/theme.md`、`vue/api/sfc-css-features.md` |
| 动画 | `vue/guide/built-ins/transition.md`、`vue/guide/built-ins/transition-group.md`、`vue/guide/extras/animation.md` |
| 写测试 | `vue/guide/scaling-up/testing.md`、`vitest/guide/learn/writing-tests.md`、`vitest/guide/learn/matchers.md`、`vitest/api/test.md`、`vitest/api/expect.md`（按需查）、`vitest/guide/mocking.md`（按需查）、`pinia/cookbook/testing.md` |
| 构建配置（Vite） | `vite/guide.md`、`vite/guide/features.md`、`vite/guide/build.md`、`vite/guide/env-and-mode.md`、`vite/config/shared-options.md`、`vite/guide/using-plugins.md` |
| 可访问性、安全 | `vue/guide/best-practices/accessibility.md`、`vue/guide/best-practices/security.md` |
| 拿不准"官方推荐怎么写" | `vue/style-guide/rules-essential.md`、`vue/style-guide/rules-strongly-recommended.md`、`vue/style-guide/rules-recommended.md`、`vue/style-guide/rules-use-with-caution.md`、`vue/guide/extras/composition-api-faq.md` |

## 不要读（与本项目无关，省上下文）

- Options API 全家：`vue/api/options-*.md`、`vue/api/component-instance.md`、`vue/guide/typescript/options-api.md`、`vue/style-guide/rules-recommended.md` 的"选项顺序"部分
- SSR / Nuxt：`vue/guide/scaling-up/ssr.md`、`vue/api/ssr.md`、`pinia/ssr*`
- 自定义渲染器 / Web Components / 渲染函数：`vue/api/custom-renderer.md`、`vue/api/custom-elements.md`、`vue/guide/extras/web-components.md`、`vue/guide/extras/render-function.md`
- 已废弃：`vue/guide/extras/reactivity-transform.md`（`$ref` 语法糖）
- 杂项：`vue/about/*`、`vue/translations.md`、`vue/error-reference.md`、`vue/ecosystem/*`、`vue/glossary.md`
- Vue Router 的实验/可选体系：`vue-router/data-loaders*`、`vue-router/file-based-routing*`、`vue-router/experimental/*`（本项目用显式路由表 + 懒加载）
- Vitest：配置参考（未收录）、`vitest/config/*`、`vitest/guide/migration*`、`vitest/guide/benchmarking.md`、`vitest/releases.md`、`vitest/todo.md`
- Vite：`vite/changes/*`、`vite/releases.md`、`vite/guide/ssr.md`、`vite/guide/api-environment*`、`vite/guide/migration.md`
- Pinia 迁移页：`pinia/cookbook/migration-*`、`pinia/cookbook/migration-vuex.md`

## 目录

| 目录 | 内容 | 入口 |
| --- | --- | --- |
| [`vue/`](vue/CATALOG.md) | Vue 官方文档全文（94 页） | [`vue/CATALOG.md`](vue/CATALOG.md) |
| [`pinia/`](pinia/CATALOG.md) | Pinia（22 页） | [`pinia/introduction.md`](pinia/introduction.md) |
| [`vue-router/`](vue-router/CATALOG.md) | Vue Router（53 页） | [`vue-router/guide.md`](vue-router/guide.md) |
| [`vite/`](vite/CATALOG.md) | Vite（40 页） | [`vite/guide.md`](vite/guide.md) |
| [`tanstack-virtual/`](tanstack-virtual/CATALOG.md) | 虚拟列表：核心 API + Vue 适配 | [`tanstack-virtual/docs/framework/vue/vue-virtual.md`](tanstack-virtual/docs/framework/vue/vue-virtual.md) |
| [`unocss/`](unocss/CATALOG.md) | 原子 CSS：指南、Vite 插件、配置 | [`unocss/guide.md`](unocss/guide.md) |
| [`vitest/`](vitest/CATALOG.md) | 测试框架：指南与 API | [`vitest/guide.md`](vitest/guide.md) |
