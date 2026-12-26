# RustTavern for Android / HarmonyOS 4.2

Kotlin + Jetpack Compose. Skia draws on the GPU through the platform's
Vulkan/GL backend; the app contains **no WebView, no Electron, no Tauri**.
Chinese input goes through the system IME (`BasicTextField` + Huawei's
keyboard on HarmonyOS 4.2), exactly as in every other native app.

- `RustTavernApiClient.kt` — OkHttp client for `/api/v1/*`; every
  state-changing request and stream carries `x-tt-invoke: 1`, Basic auth
  when the server has `authMode: basic`.
- `SseParser.kt` — the `GET /api/v1/stream/{id}` frame reader.
- `ChatViewModel.kt` — state, streaming, slash commands, preset switch.
- `ChatScreen.kt` / `MessageBubble.kt` / `MarkdownText.kt` — LazyColumn,
  glass bubbles, collapsible reasoning, native Markdown.
- `CharactersScreen.kt`, `SettingsScreen.kt` — library / chat list and the
  connection + settings drawers.
- `StatusBarCustomTab.kt` — interactive HTML status-bar cards open in a
  Chrome Custom Tab (the user's browser), only when tapped.

## Build

```bash
# Android Studio (Ladybug or newer): open this folder, or on the command
# line with ANDROID_HOME set:
./gradlew :app:assembleDebug          # app/build/outputs/apk/debug/app-debug.apk
./gradlew :app:testDebugUnitTest      # SSE / frame / Markdown tests
```

There is no `gradlew` wrapper checked in; Android Studio generates it, or
run `gradle wrapper` once with Gradle 8.7+.

## Connect

The client is a thin display layer over a running `rusttavern` server.
Settings → 服务器地址: `http://127.0.0.1:8000` for a server on the phone
(Termux build), or `http://<电脑局域网 IP>:8000` for the desktop build.
The server's IP whitelist must include the phone.

Status: skeleton — compiles against Compose BOM 2024.09 / AGP 8.5, **not
yet built or run on a device** (no Android SDK on the machine that wrote
it). See `docs/plan/native-clients.md` for the roadmap.
