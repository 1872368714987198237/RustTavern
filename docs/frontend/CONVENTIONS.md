# 前端硬约定（Vue 3）

本文件是**写代码前必读**的项目约定。每条规则后面注明出处（手册页）。
与官方文档冲突时以官方文档为准并修改本文件；与本文件冲突的代码在 CI 里直接失败。
"为什么是 Vue 3.5+ 的写法"：`useTemplateRef`（3.5）、响应式 props 解构（3.5）、`defineModel`（3.4）都是当前推荐。

---

## 1. 形态：只用一种 Vue

| 规则 | 出处 |
| --- | --- |
| 组件一律是 SFC + `<script setup lang="ts">`。**禁止** Options API、`mixins`、Class API、JSX/渲染函数（设计系统底层经批准的除外） | [composition-api-faq](vue/guide/extras/composition-api-faq.md)、[sfc-script-setup](vue/api/sfc-script-setup.md) |
| TypeScript `strict`；类型检查用 `vue-tsc`，CI 里跑 | [typescript/overview](vue/guide/typescript/overview.md) |
| SFC 块顺序：`<script setup>` → `<template>` → `<style scoped>`（没有就不用写） | [sfc-spec](vue/api/sfc-spec.md) |
| 组件文件名 PascalCase，组件名多词。基础组件 `BaseXxx`；只服务一个父组件的子组件 `ParentChild.vue` | [rules-essential](vue/style-guide/rules-essential.md)、[rules-strongly-recommended](vue/style-guide/rules-strongly-recommended.md) |
| 其它 `.ts` 文件 camelCase；组合式函数 `useXxx.ts`；store `useXxxStore.ts` | [composables](vue/guide/reusability/composables.md) |

## 2. 响应式：`ref` 为主

| 规则 | 出处 |
| --- | --- |
| 声明响应式状态**一律用 `ref()`**。**禁止 `reactive()`**（只能装对象、不能整体替换、解构失联——官方列的三条限制） | [reactivity-fundamentals](vue/guide/essentials/reactivity-fundamentals.md) |
| 大而不可变的数据（消息列表、角色列表、服务端返回的 HTML 字符串）用 `shallowRef`，更新靠整体替换 `.value = newArr`；确实要原地改时才 `triggerRef` | [performance](vue/guide/best-practices/performance.md)、[reactivity-advanced](vue/api/reactivity-advanced.md) |
| 不把解构出来的 prop 直接传给函数或 `watch`；要传就包成 getter：`watch(() => props.id, …)`、`useFetch(() => props.id)` | [props](vue/guide/components/props.md)、[composables](vue/guide/reusability/composables.md) |
| 派生状态用 `computed`，保持简单；computed 里返回对象/数组时，值没变就返回旧对象（3.4+ 才能跳过下游更新） | [computed](vue/guide/essentials/computed.md)、[performance](vue/guide/best-practices/performance.md) |
| `watch` 的源写 getter（`() => x.value`），不写字符串路径；"用到哪些状态就追踪哪些"的副作用用 `watchEffect`；`deep: true` 必须写注释说明为什么 | [watchers](vue/guide/essentials/watchers.md) |
| 模板里只写简单表达式；三目嵌套、字符串拼接、过滤排序都进 `computed` 或 `lib/` | [rules-strongly-recommended](vue/style-guide/rules-strongly-recommended.md) |
| 组合式函数接收"值 / ref / getter"皆可的参数时用 `toValue()` 归一；返回 `ref`/`computed`，**不返回 `reactive` 对象**；副作用在 `onScopeDispose` 里清理 | [composables](vue/guide/reusability/composables.md)、[reactivity-utilities](vue/api/reactivity-utilities.md) |

## 3. 组件：单向数据流

| 规则 | 出处 |
| --- | --- |
| props 用类型声明 `defineProps<{ … }>()`；默认值用解构默认值 `const { size = 'md' } = defineProps<…>()`；可变类型的默认值用工厂函数 | [props](vue/guide/components/props.md)、[typescript/composition-api](vue/guide/typescript/composition-api.md) |
| 事件用类型声明 `defineEmits<{ (e: 'select', id: string): void }>()`；在 `<script setup>` 顶层调用 `defineEmits` | [events](vue/guide/components/events.md)、[typescript/composition-api](vue/guide/typescript/composition-api.md) |
| **不改 props**。子 → 父只靠 `emit`、`defineModel` 或 store；兄弟/深层组件之间用 store，不用事件总线 | [props](vue/guide/components/props.md)、[rules-use-with-caution](vue/style-guide/rules-use-with-caution.md)、[events](vue/guide/components/events.md) |
| 双向绑定用 `defineModel()`（不要手写 `modelValue` + `update:modelValue`） | [v-model](vue/guide/components/v-model.md) |
| 模板 ref 用 `useTemplateRef('name')`；`.value` 可能是 `null`，访问前判空 | [template-refs](vue/guide/essentials/template-refs.md)、[typescript/composition-api](vue/guide/typescript/composition-api.md) |
| `v-for` 必须有稳定的 `:key`（业务 id；**不用 index**，除非列表纯静态且不增删）；`v-if` 和 `v-for` 不放同一个元素 | [rules-essential](vue/style-guide/rules-essential.md) |
| 父组件调子组件方法只能经 `defineExpose`，且只有设计系统基础组件可以 `defineExpose`；业务组件之间不互相持有实例 | [sfc-script-setup](vue/api/sfc-script-setup.md) |
| 跨层传递上下文用 `provide` / `inject`，key 必须是 `Symbol() as InjectionKey<T>` | [provide-inject](vue/guide/components/provide-inject.md)、[typescript/composition-api](vue/guide/typescript/composition-api.md) |
| 单文件 ≤ 250 行（script + template 合计）。超了就拆子组件或抽组合式函数，不要加注释硬撑 | 项目规则（手机上读、AI 上下文都吃紧） |

## 4. 模板写法

| 规则 | 出处 |
| --- | --- |
| 指令用缩写：`:`、`@`、`#`。属性值一律加引号。组件自闭合 `<BaseButton />`，模板里组件名 PascalCase | [rules-strongly-recommended](vue/style-guide/rules-strongly-recommended.md) |
| 多属性元素一行一个属性 | [rules-strongly-recommended](vue/style-guide/rules-strongly-recommended.md) |
| 属性顺序：`v-for` → `v-if`/`v-show` → `id` → `ref`/`key` → `v-model` → 其它属性 → `@事件` → `v-html`/`v-text` | [rules-recommended](vue/style-guide/rules-recommended.md) |
| props 在 `defineProps` 里 camelCase，模板里 kebab-case（`:my-prop="…"`），全项目保持一种 | [rules-strongly-recommended](vue/style-guide/rules-strongly-recommended.md) |
| 样式用 `<style scoped>`；只有 `app/` 的全局样式可以是非 scoped。scoped 里不用元素选择器（用类名） | [rules-essential](vue/style-guide/rules-essential.md)、[rules-use-with-caution](vue/style-guide/rules-use-with-caution.md) |
| 类名 kebab-case 并带组件前缀（`.msg-bubble__text`）；布局与颜色优先用 UnoCSS 原子类，主题色只经 CSS 自定义属性（`var(--c-surface)`） | [class-and-style](vue/guide/essentials/class-and-style.md)、[unocss/guide](unocss/guide.md) |

## 5. 状态：Pinia Setup Store

| 规则 | 出处 |
| --- | --- |
| 只用 Setup Store：`defineStore('chats', () => { const list = shallowRef<Chat[]>([]); …; return { list, load, $reset } })`。state 是 `ref`/`shallowRef`，getter 是 `computed`，action 是普通函数，自己提供 `$reset` | [pinia/introduction](pinia/introduction.md)、[pinia/state](pinia/core-concepts/state.md)、[vue/state-management](vue/guide/scaling-up/state-management.md) |
| 组件里取 state/getter 用 `storeToRefs(store)`；action 直接解构调用 | [pinia/getters](pinia/core-concepts/getters.md) |
| 改状态的逻辑写成有名字的 action，不在组件里零散地 `store.x = …` | [vue/state-management](vue/guide/scaling-up/state-management.md) |
| 一个 feature 一个 store。别的 feature 要改它，只能调它的 action | 项目规则 |
| 组件外（如 `shared/api` 的回调）要用 store，走 `pinia/core-concepts/outside-component-usage.md` 的方式，不在模块顶层调用 `useXxxStore()` | [pinia/outside-component-usage](pinia/core-concepts/outside-component-usage.md) |

## 6. 路由

| 规则 | 出处 |
| --- | --- |
| `createWebHistory()`；路由表显式写在 `app/router.ts`，路由组件一律 `() => import(…)` 懒加载 | [history-mode](vue-router/guide/essentials/history-mode.md)、[lazy-loading](vue-router/guide/advanced/lazy-loading.md) |
| 组合式 API 里用 `useRouter()` / `useRoute()`；模板里直接 `$router` / `$route` | [composition-api](vue-router/guide/advanced/composition-api.md) |
| 不用 data-loaders、文件路由、实验特性 | 项目规则（显式路由表对 AI 和人都更好读） |

## 7. 目录与依赖边界（CI 强制）

```
web/src/
├─ app/          createApp、路由表、Pinia、全局错误边界、布局骨架
├─ pages/        路由级页面；只拼装 features，不写业务
├─ features/     业务功能，彼此不可见：chat / characters / worldinfo / presets /
│                 personas / regex / connections / settings …
│    └─ <feature>/{ api.ts, model/, lib/, ui/, index.ts, README.md }
├─ entities/     跨 feature 共享的数据模型与 store：Character / Chat / Message / Preset
├─ shared/       内核：api client、SSE client、design system、i18n、utils
└─ generated/    Rust 导出的类型（ts-rs），禁止手改
```

| 规则 |
| --- |
| 依赖只能向下：`app → pages → features → entities → shared`；`features/*` 之间**禁止互相 import**，对外只经 `index.ts` |
| 路径别名固定：`@app/* @pages/* @features/* @entities/* @shared/* @generated/*`；不用 `../../..` 跨目录 |
| `shared/` 不知道业务；`generated/` 不手改；组件里不出现 `fetch` / `EventSource` / `localStorage`（走 `shared/api`、`shared/lib`） |
| 每个 feature 一页 `README.md`（≤ 60 行）：职责、用到的端点、暴露的 store、依赖谁。改一个 feature 只需要读：它的文件夹 + `entities` 接口 + `shared` 接口 |
| 由 `dependency-cruiser` + ESLint 在 Actions 里强制；违规即红 |

## 8. 数据与后端

| 规则 |
| --- |
| 所有后端类型来自 `@generated/*`（Rust `ts-rs` 导出）；不手写 DTO |
| 请求只经 feature 的 `api.ts` → `@shared/api/client`；SSE 只经 `@shared/api/sse` |
| 消息 HTML 由后端（Rust）完成正则、Markdown、净化；前端只 `v-html`，**不在浏览器里跑正则或 Markdown** |
| 流式更新只替换"正在生成的那一条"的消息节点；历史消息不重渲染 |

## 9. 性能清单（手机优先）

| 规则 | 出处 |
| --- | --- |
| 路由组件懒加载；重依赖（编辑器、语法高亮）按需 `import()` | [performance](vue/guide/best-practices/performance.md) |
| 长列表用 `@tanstack/vue-virtual`；虚拟列表里的子组件越少越好（组件实例比 DOM 节点贵） | [performance](vue/guide/best-practices/performance.md)、[vue-virtual](tanstack-virtual/docs/framework/vue/vue-virtual.md) |
| 传给子组件的 props 保持稳定：父级算好布尔再传 `<Item :active="item.id === activeId" />`，不把 `activeId` 传给每一项 | [performance](vue/guide/best-practices/performance.md) |
| 不会变的子树用 `v-once`；大列表项用 `v-memo="[item.id, item.revision]"` | [built-in-directives](vue/api/built-in-directives.md) |
| 触摸目标 ≥ 44×44 CSS px；安全区用 `env(safe-area-inset-*)`；不让 `v-html` 的容器触发响应式追踪（用 `shallowRef` 存字符串） | 项目规则 |

## 10. 测试

| 规则 | 出处 |
| --- | --- |
| `lib/` 的纯函数、store、组合式函数用 Vitest 测；组件用 `@vue/test-utils` 的 `mount`，**不用快照测试** | [testing](vue/guide/scaling-up/testing.md)、[vitest/writing-tests](vitest/guide/learn/writing-tests.md) |
| 测试文件就近：`foo.test.ts` 放在被测文件旁边；`lib/` 里每个导出函数至少一个用例 | 项目规则 |
| 每个页面一条 Playwright 冒烟（能打开、能点到主流程），在 Actions 里跑 | [testing](vue/guide/scaling-up/testing.md) |

## 11. 反模式速查（见到就改）

`reactive()` · 改 props · `v-if` + `v-for` 同元素 · `v-for` 无 key 或用 index 当 key · 非 scoped 的全局样式 · scoped 里的元素选择器 · 事件总线 · `$parent` / `$children` · 字符串路径的 `watch('a.b')` · 模板里写复杂表达式 · 单词组件名 · `this` · mixin · 组件里直接 `fetch` · 大数组用 `ref([])` 深响应 · 跨 feature import · `../../..` 相对路径 · 手写 DTO

## 12. 提交前自检

1. `<script setup lang="ts">`，没有 Options API 痕迹
2. 没有 `reactive(`；大数据用了 `shallowRef`
3. props 没被改；子 → 父走 `emit` / `defineModel` / store action
4. `v-for` 有稳定 key；`v-if` 和 `v-for` 不在同一元素
5. 文件 ≤ 250 行；feature 没有越过 `index.ts` 去 import 别的 feature
6. 没有手写后端类型；请求只经 `api.ts`
7. `vue-tsc --noEmit`、ESLint、`dependency-cruiser` 全绿
8. 新增的 `lib/` 函数有 `.test.ts`
9. 模板里没有复杂表达式；属性顺序符合 §4
10. 拿不准的写法已对照手册页，而不是凭记忆
