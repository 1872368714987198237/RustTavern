# features/extensions

Browser-side runtime and manager for single-file Pi JavaScript extensions.

## 职责

- 把 `export default function(pi) { ... }` 源码编译成 `AsyncFunction` 模块包装并执行（无打包器）。
- `pi` API：`registerTool`（OpenAI JSON Schema，可经 `getDelegatedTools()` 作为 `delegated_tools` 发送）、`registerCommand`（`/command`）、`on`（`widget_event` / `after_message` / `before_prompt` / `state_changed` / `tool_result`）、`getState` / `patchState`、`reportEvent`、`toast`、`rollDice`。
- 错误隔离：单个扩展抛错只写入它的 `lastError`，不中断宿主或其他扩展；重载/停用自动清理工具、命令、钩子和状态订阅。
- `ExtensionsPanel` + `ExtensionEditorModal`：列表、内置标记、启停开关、工具/命令计数、错误徽标、新建/编辑（实时语法检查）/删除。

## 用到的端点

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| GET | `/api/v1/extensions` | 扩展摘要列表 |
| GET | `/api/v1/extensions/{id}` | 扩展详情（含 `source`） |
| POST | `/api/v1/extensions` | 新建单文件扩展 |
| PUT | `/api/v1/extensions/{id}` | 保存源码并触发热重载 |
| PATCH | `/api/v1/extensions/{id}/toggle` | 启停（`{ enabled }`） |
| DELETE | `/api/v1/extensions/{id}` | 删除自定义扩展 |

## 暴露的 store / 单例

- `useExtensionsStore`：`items`、`loading`、`loadError`、`busyId`；动作 `refresh` / `toggle` / `remove` / `create` / `update` / `openDetail`。
- `piRuntime`：`subscribe` / `getSnapshot`（React 经 `usePiRuntimeSnapshot`）、`syncFromServer`、`loadExtension`、`executeTool`、`executeCommand`、`dispatchHook`、`reportEvent`、`attachDomBridge`、`getTools`、`getCommands`、`getDelegatedTools`。

## 依赖

仅依赖 `@/shared/api`、`@/shared/ui`、`@/shared/model/uiStore` 与 `zod` 生态之外的本地模块；不导入其他 feature。`PiExtensionSummary` / `PiExtensionDetail` 暂为本地 TS 接口，待 Rust ts-rs 绑定合并后可改为从 `@/generated` 重导出。
