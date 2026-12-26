# presets

服务端预设（`chat_completion` / `sysprompt` / `reasoning` / `instruct` / `context`）的浏览与编辑。

- `PresetsPanel`：分类标签 + 列表。聊天补全预设打开 `PresetStudio`，其余类型用 `PresetEditorDrawer` 直接编辑 JSON。
- `PresetStudio`：三个标签页的创作台。**所有修改 600ms 防抖后自动整份保存**；切换预设、返回列表、卸载前立即 flush（`useAutoSave`）。页面被隐藏（`visibilitychange` → `hidden`）或关闭（`pagehide`）时还有未保存的修改，改用 `keepalive: true` 的请求写出（`savePresetKeepalive`），浏览器会在页面消失后把它发完。
  - 提示词编排：双栏（条目顺序 / 条目编辑）。左栏底部的上下文预算条按已启用条目的 token 估算、`openai_max_tokens` 回复预留和 `openai_max_context` 算出对话历史的剩余空间；占比 < 70% 绿色、70–90% 琥珀、> 90% 红色。两个上限留空或无效时分别回落到 8192 和默认回复长度。
  - 采样与上下文参数：分组卡片。
  - 世界书激活预览：输入一段示例对话，调用 `POST /worldinfo/activate` 试算（不落盘），列出命中与被跳过的条目、匹配的关键词、插入位置和 token 估算；预算上限取自当前预设的 `openai_max_context`。
- 条目字段（role、injection_position / depth / order）写回原始定义对象，未知字段原样保留；采样参数无效时拒绝保存并在状态胶囊里说明。
- 监听 `window` 上的 `rusttavern:remote-resource-changed`（`resource === 'preset'`）：无未保存修改时提示「加载最新」。

## 端点

`GET/PUT/DELETE /presets/{type}`、`GET/PUT/DELETE /presets/{type}/{name}`、`POST /worldinfo/activate`（`api.ts`）。

## 依赖

`@/shared/ui`、`@/shared/api`。无其它 feature。
