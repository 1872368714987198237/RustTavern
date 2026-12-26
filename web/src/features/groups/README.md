# features/groups

SillyTavern 群聊管理界面。

## 职责

- `GroupsPanel`：加载并展示全部群聊（成员头像/名称胶囊、激活策略徽章、描述），支持新建、编辑、删除与「进入群聊」回调。
- `GroupEditorModal`：创建/编辑群聊名称、描述、成员（至少 2 位，支持上下移动调整顺序）与激活策略、是否允许连续自我回应。
- `GroupMemberEditor`：有序成员选择器（从角色库添加、移除、上移/下移）。
- `GroupCard`：单个群聊卡片与操作按钮。
- 激活策略：`0` 自然轮流、`1` 手动点名、`2` 池化随机、`3` 按顺序。

## 用到的端点

| 方法 | 路径 | 用途 |
| --- | --- | --- |
| GET | `/api/v1/groups` | 群聊列表 |
| POST | `/api/v1/groups` | 新建群聊 |
| PUT | `/api/v1/groups/{id}` | 保存群聊（回传完整群聊负载） |
| DELETE | `/api/v1/groups/{id}` | 删除群聊 |

## 对接约定

- 组件只接收 props：`availableCharacters`（`{ avatar, name }[]`，`avatar` 即 `group.members` 中保存的头像文件名）和 `onEnterGroup(group)`；不导入其他 feature。
- `Group`、`GroupCreateRequest`、`GroupUpdateRequest`、`GroupDeleteResponse` 均来自 `@/generated`；`description` 走组的附加字段随 POST/PUT 负载发送。
- 成员头像地址经 `@/entities/character` 的 `characterAvatarUrl` 生成。

## 依赖

`@/shared/api`、`@/shared/ui`、`@/shared/lib/cn`、`@/shared/model/uiStore`、`@/entities/character`、`@/generated`。
