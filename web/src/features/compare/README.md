# features/compare

Cherry Studio 风格的多模型并排对比。

## 职责

- `MultiModelCompareModal`：从已保存的连接配置中选择 2–4 个，输入提示词（可由当前输入框预填），并排发起对比生成。
- `CompareColumn`：单个模型的流式卡片——配置名 / 模型徽章、状态（生成中… / 完成 / 失败 / 已停止）、实时 TTFT(ms)、速度(tok/s)、token 数、可折叠思考过程、回复内容预览、「采纳此回复」与「复制」。
- `useCompareSession`：并发消费 2–4 条 `GET /api/v1/stream/{id}`，隔离单个流错误；「全部停止」中止本地流并调用 `/generation/abort`。
- 采纳回复时调用 `onAdopt(text, model, reasoning)` 并关闭弹窗，由页面把内容写回输入框。

## 用到的端点

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| POST | `/api/v1/generation/compare` | 启动 2–4 个配置的对比生成，返回 `{ items: [{ profile_id, profile_name, model, generation_id, stream_id }] }` |
| GET | `/api/v1/stream/{id}` | 每条生成的事件流（经 `@/shared/api` 的 `sseMessages`） |
| POST | `/api/v1/generation/abort` | 停止全部对比生成 |

## 对接约定

- 组件只接收 props（`character`、`chat`、`profiles`、`initialText`、`onAdopt`、`onClose`），不导入其他 feature。
- `api.ts` 的 `openEventStream(streamId, signal)` 在 `@/shared/api` 的 `sseMessages` 上按 stream id 包装；`startCompare` 的 wire 类型直接使用 `@/generated` 的 `CompareStartRequest` / `CompareStartResponse`。
- 浏览器不做 Markdown / 正则；预览只展示流式纯文本。

## 依赖

仅依赖 `@/shared/api`、`@/shared/ui`、`@/shared/lib/cn`、`@/shared/model/uiStore` 与 `@/generated`。
