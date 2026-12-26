# 原生客户端（Windows + Android / HarmonyOS 4.2）架构与计划

> 状态：**Phase 6 完成（2026-12-26，`v2.3.0`）**。`clients/desktop` 为 **Zed GPUI (`gpui 0.3.0`) + Longbridge `gpui-kit 1.1.0`** 独立 Cargo 项目；`clients/android` 为零 WebView Jetpack Compose 客户端，面向 Android 与 HarmonyOS 4.2，已完成 Gradle APK 构建验证。两端均已接入 Phase 5 实时 SSE 同步、自动重试倒计时与冷备份，以及 Phase 6 消息操作、409 冲突处理、跨设备流式跟随、原生状态卡片与 Prompt 检查器。两者都不进根 workspace，不改 `crates/`、`src/`、`web/`、CI。

## 0. 目标与不变量

- **定位**：取代 SillyTavern 和 Cherry Studio 这类纯聊天客户端。不做 agent/harness。
- **分工不变量**：正则、Markdown/HTML、宏、世界书激活、Prompt 组装、token 校准、生成状态机、SSE、斜杠命令**全部留在 Rust 后端**（`tt-application` + `/api/v1/*`）。客户端只是显示与交互层。
- **平台不变量**：Windows 与 HarmonyOS 4.2 都是**真原生 GPU 渲染**，聊天路径零 WebView、零 Electron、零 Tauri 2。原因：HarmonyOS 4.2 的系统 WebView 是华为改过的版本，之前的轻量 WebView 壳卡、发热、显示异常，逼用户回 Chrome。
- **遵守** `AGENTS.md` 的七条原则；fail fast——服务器错误按 `{"error":{code,message}}` 原样显示，不猜测、不降级。

## 1. 为什么原生能赢

### 1.1 问题根因

WebView 壳慢不是"包装"的错，是架构的错：每条消息都要在浏览器进程里跑 DOM + CSS + JS 正则 + KaTeX，长上下文下 DOM 节点数随历史线性增长，重排随节点数增长；Electron 再叠一层 Chromium 多进程。Rust 后端已经把重活干完，却把结果（HTML）再交给一个浏览器去排版——重复计算。

原生客户端直接排结构化文本：没有 DOM，没有 JS，布局成本只随**可见区域**增长。

### 1.2 Windows：引擎对比

| | egui / eframe | iced | slint | gpui |
|---|---|---|---|---|
| 渲染 | glow(OpenGL) / wgpu，即时模式 | wgpu / tiny-skia，保留模式 | 自有标记语言，wgpu/skia/femtovg | Zed 引擎，Metal 为主，Windows DirectX 后端 |
| 依赖系统库 | 无（X11/Wayland/xkbcommon 运行时 dlopen） | 无 | 无 | 需 cmake + 较多原生依赖 |
| 跨平台交叉编译 | 干净 | 干净 | 需构建脚本 | Windows 支持较新，偶有踩坑 |
| 中文 IME | winit IME 事件，可用 | 同上 | 自带输入法栈，体验最好 | 可用 |
| CJK 字体 | 需手动加载系统字体（已做） | 同上 | 需字体配置 | 同上 |
| 长列表 | 自己做行高缓存虚拟化（已做 `virtual_list.rs`） | 需自己实现 | 有 `ListView` 模型 | 原生支持好 |
| 包体 | ~8–12 MB | 相近 | 相近 | 大 |

**Phase 5 最终选择：Zed GPUI (`gpui 0.3.0`) + Longbridge `gpui-kit 1.1.0`**（取代首版 `egui`）。Windows 走 **DirectX 11（非 Vulkan）**，严格 **60Hz 零过度重绘**，空闲 **0% CPU**，流式刷新以 **33ms 合流**，历史消息高度采用 **O(1) 存储缓存**，中文输入走 **Win32 DirectWrite + IME**。相比 `egui`：原生 GPU 渲染与布局缓存更稳，DirectWrite 解决 CJK 与 IME 体验，60Hz 帧调度避免无意义重绘。代价：原生依赖更多（需 cmake 等构建工具）。早期 `egui` 备选保留作历史记录。

### 1.3 Android / HarmonyOS 4.2：引擎对比

| | Kotlin + Jetpack Compose | Flutter (Impeller) | 纯 Rust egui/slint via `android-activity` |
|---|---|---|---|
| 渲染 | Skia → GPU（Vulkan/GL），华为机型驱动适配由系统完成 | Impeller Vulkan；HarmonyOS 4.2 为改版 Android，旧 Mali/ Maleoon 驱动上 Impeller 兼容性要实测 | wgpu/glow on EGL，驱动兼容性自己扛 |
| 中文 IME | **系统输入法，`BasicTextField` 原生对接**，华为输入法零差异 | Flutter 自己桥接 IME，组合态在高版本华为系统上有已知抖动 | winit Android IME 仍在补全，组合态容易丢字 |
| 与系统分享/文件/通知 | 一等公民 | 插件桥接 | 全部自己写 JNI |
| WebView | 不引入；`androidx.browser` 只在用户点开交互式 HTML 卡片时拉起 Custom Tab | 同左 | 同左 |
| 与 Rust 核心共用代码 | 无（DTO 两份） | 无 | 可直接调 `tt-application` |
| 包体 | ~8 MB | ~25 MB 起步 | ~10 MB |
| 团队/生态 | Material 3、Compose 稳定，中文社区资料多 | 大 | 小 |

**选择 Kotlin + Jetpack Compose**：HarmonyOS 4.2 的硬约束是**华为输入法 + 华为 GPU 驱动**，这两件事只有平台原生栈是"别人已经测好"的。Rust 引擎方案在 IME 组合态上风险最大，正是用户最在意的日常体验。Flutter 可行但 IME 桥接与包体都不占优。代价：DTO 与 SSE 解析与桌面端各写一份（都很薄，且契约由 Rust 导出/文档固定，见 §5）。

## 2. 双客户端共享一个 Rust 核心

```
            ┌──────────── rusttavern (Rust) ────────────┐
            │ tt-application / tt-ports / tt-adapter-*   │
            │ 正则·渲染·宏·世界书·Prompt·校准·生成·SSE·命令 │
            └───────────────┬────────────────────────────┘
              axum  /api/v1/* + /api/v1/stream/{id} + /api/v1/events
                 HTTP + SSE（本机回环 或 局域网），x-tt-invoke: 1
              ┌──────────────┴───────────────┐
 Windows: clients/desktop (GPUI)     Android/HarmonyOS: clients/android (Compose)
   同进程内的本机 rusttavern.exe         OkHttp → 局域网电脑 或 Termux 内 rusttavern
```

**为什么先走 HTTP + SSE 而不是 FFI/UniFFI**：

1. 零重复：`/api/v1` 已有的 86 条路由（角色、聊天、生成、斜杠命令、预设、世界书、变量、正则、渲染、导入、备份、同步事件、检查点与原生状态卡片）客户端当天就有全部功能。
2. 契约唯一：错误体、CSRF 头、鉴权、流帧格式只有一份，三个前端（旧 Web、桌面、手机）共用，后端改一处。
3. 进程隔离：后端崩溃/升级不带走 UI；手机端天然是远程客户端。
4. 直连 `tt-application`（桌面同进程）留作**可选的嵌入式模式**：Windows 上可把 `rusttavern` 作为库链接进 `rusttavern-desktop.exe`，省掉回环 HTTP（每帧 SSE 解析除外，延迟本就 <1 ms）。收益小、耦合大（桌面项目要进根 workspace，CI 需要构建 GUI），**暂不做**，等实测有需要再说。
5. Android 嵌入 `.so`（JNI/UniFFI）同理：Termux 版 `rusttavern` 已能跑在手机上，先用它当本机服务器；等 Termux 包体积或启动时间成为问题再做 cdylib。

## 3. Windows 桌面客户端（`clients/desktop/`）

- 独立 `[workspace]`，核心依赖 **`gpui 0.3.0` + Longbridge `gpui-kit 1.1.0`** + `ureq` / `serde` / `base64`。
- 渲染：Windows 走 **DirectX 11（非 Vulkan）**；严格 **60Hz 零过度重绘**，空闲 **0% CPU**；流式刷新 **33ms 合流**；历史消息高度使用 **O(1) 存储缓存**；中文输入走 **Win32 DirectWrite + IME**。
- 线程模型：UI 线程永不阻塞。一个 worker 线程串行处理请求（本机毫秒级），每次生成另起一个流读取线程，所以**停止按钮永远能送达**；通过通道回传事件并在帧循环中消费。
- Markdown：自写块级解析（标题、段落、围栏代码+复制、引用、列表、表格、`<think>` 块）渲染为原生布局（粗体/斜体/删除线/行内代码/`$数学$`）。
- 主题：Cherry Studio/猫箱暗色玻璃，紫罗兰用户气泡、石板灰 AI 气泡；系统 CJK 字体（msyh / Noto CJK / 文泉驿 / PingFang）启动时加载。
- 设置：连接弹窗（地址、Basic 认证）+ 设置弹窗（模型/预设显示、`show_thoughts` 开关、任意 JSON merge patch）。
- Phase 5：接入实时 SSE 同步（`resource_changed` + `resync`）、自动重试倒计时、冷备份抽屉与原子恢复。
- Phase 6：新增消息操作菜单、409 冲突提示栏（`base_hash` 乐观锁）、跨设备流式跟随（`generation_started.generation_id` → `/api/v1/stream/{id}`）、原生状态卡片（`GET /api/v1/interactive/cards`）、5 标签 Prompt 检查器与 CJK 高度启发式；75 项 GPUI 单测全绿。

## 4. Android / HarmonyOS 客户端（`clients/android/`）

见 `clients/android/README.md`。零 WebView Jetpack Compose 客户端，面向 Android 与 HarmonyOS 4.2：`LazyColumn` 只组合可见气泡；`BasicTextField` 走系统 IME；SSE 用 OkHttp `BufferedSource.readUtf8Line()` + 与桌面同规则的 `SseParser`；交互式 HTML 状态栏卡片只经 `StatusBarCustomTab` 打开 Chrome Custom Tab。Phase 5 接入实时 SSE 同步（`resource_changed` + `resync`）、自动重试倒计时、冷备份 sheet；Phase 6 新增消息操作、409 冲突对话框、跨设备流式跟随、原生状态卡片、Prompt 检查器与 Compose 性能缓存，并已通过 Gradle 完成 APK 构建验证。

## 5. LaTeX 与 Markdown 的原生渲染策略

分三层，按收益排序：

1. **现在**：客户端自解析 Markdown 为原生布局（已做）。服务器仍是正则/HTML 的所有者（`POST /api/v1/render` 用于校验与外部浏览器快照）。`$…$` 暂按原文着色显示。
2. **下一步（数学）**：Rust 侧加一个 **AST 出口**——`POST /api/v1/render` 增加 `{"format":"ast"}`，返回 pulldown-cmark 事件 + 数学片段（行内/块级、TeX 源）。客户端：
   - 桌面：对每个公式做 **TeX → 布局盒 → egui `Shape`**（参考 `mathjax-rs`/`latex2mathml` 的词法，自写一个覆盖 95% 聊天场景的排版器：上下标、分式、根号、求和/积分、矩阵、希腊字母、常见运算符），结果按 TeX 源哈希缓存为 `Shape` 列表（`Mutex<HashMap<u64, Vec<Shape>>>`），流式重排不重算。
   - Android：同一思路用 Compose `Canvas`/`Text`，或先退一步用服务器端预渲染的 **SVG → `ImageBitmap`**（Rust 用 `resvg` 渲 TeX→SVG 的路径由 `mathjax`-类 Rust 实现或离线 Node 生成一次性资源——不推荐常驻 JS）。首选仍是原生布局，避免任何 JS 运行时。
3. **长期**：若公式复杂度超出 95%，把 TeX→SVG 放在 **Rust 后端**（`tt-application::services::math_render`，纯 Rust，例如 `rex`/`mathjax-rs` 类库），客户端只解码 SVG 路径为原生矢量——**没有任何浏览器参与**。

HTML 代码块（`data-render="html"`，如交互式状态栏卡片）：不在原生聊天里渲染；点击 → 系统浏览器 / Chrome Custom Tab（桌面端 `webbrowser` 已是 egui 依赖，直接 `ctx.open_url`）。这是唯一的逃生口，且默认不触发。

## 6. 长上下文流畅度

- 只布局可见项（桌面 GPUI 虚拟列表，Android `LazyColumn`）。
- 流式期间只重排**正在生成的那一条**消息；桌面端历史消息高度使用 **O(1) 存储缓存**，Android 高度缓存不变。
- 帧率：桌面严格 **60Hz 零过度重绘**、空闲 **0% CPU**，流式刷新 **33ms 合流**；Android 滚动由 GPU 合成与 vsync 驱动。
- 待做：超长单条消息（>20k 字）分段布局。

## 7. 包体、内存、发热（预期，待实测）

| | 桌面 | Android |
|---|---|---|
| 包体 | release 约 8–12 MB | debug ~8 MB，release + R8 约 4–5 MB |
| 常驻内存 | 60–120 MB（OpenGL 上下文 + 字体图集） | 80–150 MB（Skia + 系统缓存） |
| 发热 | 无 JS、无 DOM；空闲 0% CPU | 同左；流式时 UI 线程每 token 一次重组，仅最后一条 |

## 8. 分阶段路线

| 阶段 | 内容 | 状态 |
|---|---|---|
| 0 | 本文档 + `clients/desktop` 首版（连接、角色/聊天、流式、停止、斜杠命令、Markdown、思考块、预设/模型 pill、设置、虚拟化）+ 18 个单测 | 完成（历史首版） |
| 0' | `clients/android` Compose 客户端 + SSE/帧/Markdown 单测 | 完成；Gradle APK 构建验证通过 |
| 1 | CI：`clients-desktop.yml`（ubuntu/windows/macos `cargo test` + release 构建，上传 artifact）；`clients-android.yml`（`gradlew :app:testDebugUnitTest :app:assembleDebug`，上传 apk）。只由 `clients/**` 变更触发 | 待做 |
| 2 | 桌面端真机联调（对真实 `rusttavern` + 用户数据副本）：流式、swipe、continue、impersonate、`/trigger` 接管流、Basic 认证、断线重连 | 待做 |
| 3 | Android 端构建、装到 HarmonyOS 4.2 手机、连电脑服务器联调；记录发热/帧率 | 待做 |
| P5 | **Phase 5 收官**：桌面升级 Zed GPUI 0.3.0 + `gpui-kit 1.1.0`（DX11、60Hz 零过度重绘、0% 空闲 CPU、33ms 合流刷新、O(1) 高度缓存、DirectWrite + IME）；Android 接入实时 SSE 同步、自动重试倒计时、冷备份 sheet；5 平台产物云端编译并发布于 `v2.2.0` | 完成 |
| P6 | **Phase 6 收官（`v2.3.0`）**：两端接入消息操作、409 冲突处理、跨设备流式跟随、原生状态卡片与 Prompt 检查器；GPUI 增加 5 标签 Prompt 检查器与 CJK 高度启发式（75 项单测），Android 增加 Compose 性能缓存；5 平台产物发布 `v2.3.0` | 完成 |
| 4 | 数学：`/api/v1/render` AST 出口 + 原生公式布局（桌面先行，Android 跟进） | 待做 |
| 5 | 猫箱式沉浸角色背景（立绘 + 高斯气泡，需宿主资源路由提供头像/立绘）、头像显示、swipe 左右切换、编辑/删除消息、角色卡导入 | 待做 |
| 6 | 可选：桌面嵌入 `rusttavern` 同进程（省回环 HTTP）、Android cdylib | 评估 |

## 9. 已知限制与风险

- 桌面端 GPUI 使用 DirectX 11（非 Vulkan），60Hz 零过度重绘与 0% 空闲 CPU 已在实现中固定；CI 独立工作流（阶段 1）仍待补。
- Win32 DirectWrite + IME 已接入；中文输入法下"回车确认候选词"与"回车发送"的边界建议在 Windows 真机继续观察。
- 流式结束后客户端会重新拉一次聊天文件以同步 model/token/swipe 等元数据（本机毫秒级）。
- Android 客户端已完成 Gradle APK 构建验证（AGP 8.5.2 / Kotlin 2.0.20 / Compose BOM 2024.09.02），设备侧发热/帧率记录待补。
- 行内链接暂不可点击；图片不显示（聊天中的立绘/头像属于后续阶段）。
