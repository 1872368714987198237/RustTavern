# RustTavern for Android / HarmonyOS 4.2

Kotlin + Jetpack Compose client. Skia draws on the GPU through the platform's
Vulkan/GL backend; the app contains **no WebView, no Electron, no Tauri**.
Chinese input goes through the system IME (`BasicTextField` + Huawei's
keyboard on HarmonyOS 4.2), exactly as in every other native app.

## Zero-WebView HarmonyOS 4.2 notes

- Chat, Markdown, reasoning blocks, dice cards, interactive state, widget
  event queues, and tool-run cards are **pure Jetpack Compose**.
- The only HTML escape hatch is `StatusBarCustomTab.kt`: when the user taps an
  interactive HTML status-bar card it opens a Chrome Custom Tab in the user's
  browser. Normal chat never loads Huawei's modified system WebView.
- LAN discovery uses Android `NsdManager` (`_http._tcp.`) plus an OkHttp /24
  subnet probe (`LanDiscovery.kt`) that verifies `/api/v1/health == "ok"`.
  No WebView, no browser needed.

Verify the source tree contains zero WebKit imports:

```bash
rg -i webkit clients/android/app/src/main   # must print nothing
rg -n "android\.webkit" clients/android    # must print nothing
```

## Features

- **Wave A connections**: `GET /api/v1/connections` and
  `POST /api/v1/connections/quick-switch`; top-bar pill opens
  `QuickSwitchSheet.kt` (Material 3 `ModalBottomSheet`) to switch connection
  profile, cached/custom model, preset, reasoning effort, and thought display
  in one tap.
- **Quick Assistant topics**: `POST /api/v1/assistant/ensure` behind the
  `+ 纯助手话题` shortcut in `CharactersScreen.kt` (creates/opens a fresh
  assistant topic chat).
- **Wave B interactive panel**: `InteractiveSheet.kt` has three tabs:
  - **🎲 骰子盘** — d4..d100, 优势/劣势, DC / COC targets, label, optional
    `record_event`, plus native `DiceRollCard` kept/dropped chips and NAT 20
    gold / NAT 1 crimson badges.
  - **📊 实时状态** — structured state key/value cards, version history, and
    one-tap rollback (`POST /api/v1/interactive/state/rollback`).
  - **⚡ 工具开关** — toggles `enable_tools` for subsequent generations.
- **Widget event queue bar**: `WidgetEventQueueBar.kt` sits above the composer
  showing pending dice / Blackjack / status-bar events, with one-tap
  **让 TA 回应** (`quiet_prompt` reaction generation) and `队列`/`自动`/`静默`
  reaction mode switching (`PATCH /api/v1/interactive/state`).
- **Tool run cards**: `ToolRunCard.kt` renders live SSE `tool_call_request` /
  `tool_result` frames and persisted `extra.tool_runs` for dice, state, recall,
  calc, and custom Pi extension tools. Delegated extension calls that Android
  cannot execute are settled immediately with a clear failure so generation
  does not hang.

## Source layout (`app/src/main/java/tt/client/`)

- `Model.kt` / `InteractiveModels.kt` — chat, connection, dice, state, widget
  event, and tool-run models + JSON parsers/serializers.
- `SseParser.kt` / `SseEvent.kt` — SSE line parser and typed stream frames
  (`started`, `delta`, `tool_call_request`, `tool_result`, `done`, `error`).
- `RustTavernApiClient.kt` — OkHttp client for `/api/v1/*`; every
  state-changing request and stream carries `x-tt-invoke: 1` and Basic auth
  when the server has `authMode: basic`.
- `LanDiscovery.kt` — `NsdManager` + subnet probe discovery.
- `ChatViewModel.kt` — state, streaming, slash commands, interactive state,
  dice/events, quick switch, assistant topic, LAN scan.
- `ChatScreen.kt` / `MessageBubble.kt` / `MarkdownText.kt` — LazyColumn,
  glass bubbles, collapsible reasoning, native Markdown, quick-switch pill,
  interactive trigger, widget queue bar.
- `QuickSwitchSheet.kt`, `InteractiveSheet.kt`, `DiceRollCard.kt`,
  `WidgetEventQueueBar.kt`, `ToolRunCard.kt` — pure Compose Wave A/B UI.
- `CharactersScreen.kt`, `SettingsScreen.kt` — library / chat list, assistant
  topic shortcut, connection + settings + LAN discovery.
- `StatusBarCustomTab.kt` — interactive HTML status-bar cards open in a
  Chrome Custom Tab only when tapped.

## Build APK

Prerequisites: JDK 17, Android SDK Platform 34 + Build Tools 34, and either
Android Studio Ladybug (or newer) or `ANDROID_HOME` set to your SDK path.

### Android Studio

1. Open the `clients/android/` folder (not the repository root).
2. Let Gradle sync (AGP 8.5.2, Kotlin 2.0.20, Compose BOM 2024.09.02).
3. **Build → Build Bundle(s) / APK(s) → Build APK(s)**, or run
   `./gradlew :app:assembleDebug` from the Android Studio terminal.
4. Debug APK output:
   `clients/android/app/build/outputs/apk/debug/app-debug.apk`.

### Command line with Gradle

There is no checked-in `gradlew` wrapper; generate it once with Gradle 8.7+:

```bash
cd clients/android
gradle wrapper --gradle-version 8.8
./gradlew :app:assembleDebug          # debug APK
./gradlew :app:testDebugUnitTest      # SSE / dice / state / quick-switch tests
./gradlew :app:assembleRelease        # R8 release APK (needs signing config)
```

Unit tests cover SSE `tool_call_request` / `tool_result` frames, dice and
interactive-state JSON parsing, persisted tool runs, and quick-switch /
state-patch payload serialization.

## Connect

The client is a thin display layer over a running `rusttavern` server.
Settings → 服务器地址: `http://127.0.0.1:8000` for a server on the phone
(Termux build), or `http://<电脑局域网 IP>:8000` for the desktop build.
Settings → 局域网发现 → 扫描局域网 uses NSD `_http._tcp.` plus a local /24
subnet probe and fills the discovered address without typing an IP. The
server's IP whitelist must include the phone.
