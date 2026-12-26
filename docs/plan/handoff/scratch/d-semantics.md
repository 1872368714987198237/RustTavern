

已读出来的语义（照搬即可，省得再翻 JS）：

- **求值**（`MacroEngine.evaluate`）：先做两个预处理——旧的 `{{time_UTC±n}}` 改写成 `{{time::UTC±n}}`，旧标记 `<USER>` `<BOT>` `<CHAR>` `<GROUP>` 改写成同名宏；然后解析、求值，参数里的嵌套宏先于处理函数求值；不认识的宏、执行出错的宏原样保留 `{{…}}`；最后做后处理——`\{` 变 `{`、`\}` 变 `}`，旧式孤立的 `{{trim}}` 连同前后的换行一起删掉。结果归一化：null / undefined → 空，对象 → JSON，其它 `String()`。
- **作用域内容去缩进**（`trimScopedContent`）：取第一条非空行的缩进为基准，所有行去掉这么多前导空白（不够去的首部全去），整体再 `trim`；带 `#` 标志时不 `trim`。
- **`{{if}}`**：写法 `{{if 条件}}…{{/if}}` 或 `{{if::条件::内容}}`；条件前导的 `!` 取反；条件先求值，若是 `.名` / `$名` 就取对应变量，若恰好是一个无参宏名就求值该宏；**假** = 空串或 `off` / `false` / `0`（去空白、不分大小写），其余为真；内容按顶层 `{{else}}` 切成两支，只求值选中的那支。
- **变量**（`variables.js`）：聊天级存在 `chat_metadata.variables[名]`，全局存在 `extension_settings.variables.global[名]`；存的是给什么存什么。取值：空串（去空白后）→ 空；`Number()` 不是 NaN 就返回数字，否则原样。`setvar` 存值返回空；`addvar`：当前值（无则 0）若是 JSON 数组就追加元素并存回 JSON，否则两边都能转数字就相加存数字，否则字符串拼接；`incvar` = add 1，`decvar` = add −1，都返回新值；`getvar` 返回值；`hasvar` 返回 true / false 字符串；`deletevar` 删除。全局版同名加 `global`。
- **`random::a::b::c`**：随机取一项；只剩一个参数时按旧写法用逗号拆开。`roll::1d20`：droll 骰子公式（`3d6+4`），纯数字当 `1dN`，返回总数。
- **时间宏**用的是 moment 格式：`time` → `LT`，`date` → `LL`，`weekday` → `dddd`，`isotime` → `HH:mm`，`isodate` → `YYYY-MM-DD`，`datetimeformat::格式`，`idleDuration`，`timeDiff::左::右`。`LT` / `LL` / `dddd` 跟浏览器语言走（中文手机上是中文）；Rust 先做英文星期名 + 24 小时制，等 Phase 3 定了界面语言再接本地化格式。
- **聊天宏**：`lastMessage`、`lastUserMessage`、`lastCharMessage` 取对应消息的 `mes`；`lastMessageId` 等取下标；`lastSwipeId` / `currentSwipeId` 是 1 起的 swipe 序号。具体取哪条（是否排除系统消息）实现时对照 `script.js` 的 `getLastMessage()` 等四个函数。
