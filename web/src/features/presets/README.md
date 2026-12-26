# presets

服务端预设（`chat_completion` / `sysprompt` / `reasoning` / `instruct` / `context`）的浏览与编辑。

- `PresetsPanel`：分类标签 + 列表。聊天补全预设打开 `PresetStudio`，其余类型用 `PresetEditorDrawer` 直接编辑 JSON。
- `PresetStudio`：双栏创作台（提示词编排 / 采样参数）。**所有修改 600ms 防抖后自动整份保存**；切换预设、返回列表、卸载前立即 flush（`useAutoSave`）。
- 条目字段（role、injection_position / depth / order）写回原始定义对象，未知字段原样保留；采样参数无效时拒绝保存并在状态胶囊里说明。
- 监听 `window` 上的 `rusttavern:remote-resource-changed`（`resource === 'preset'`）：无未保存修改时提示「加载最新」。

## 端点

`GET/PUT/DELETE /presets/{type}`、`GET/PUT/DELETE /presets/{type}/{name}`（`api.ts`）。

## 依赖

`@/shared/ui`、`@/shared/api`。无其它 feature。
