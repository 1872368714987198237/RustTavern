# RustTavern Desktop

Pure-Rust native thin client over a running `rusttavern` server's `/api/v1/*`.
Built with **Zed GPUI 0.3.0** through the single umbrella dependency
**`gpui-kit = "1.1.0"`** (Longbridge `gpui-component` + `gpui-base` +
`gpui-kit-assets`). **No WebView, no Electron, no Tauri.** All Markdown,
regex, macros, prompt assembly, tokenization, generation and SSE live in the
Rust backend; the client only displays and interacts.

| Platform | Renderer | Notes |
|---|---|---|
| Windows 10/11 | **DirectX 11** (GPUI native) | No Vulkan requirement; release `.exe` uses `windows_subsystem = "windows"` (no console window) |
| Linux | Vulkan / GL via GPUI platform | Dynamic Wayland/X11 loading; no `-dev` packages needed |
| macOS | Metal | System fallback fonts |

## 60 Hz / zero-overdraw design

Built for a 60 Hz monitor and integrated GPUs without Vulkan:

- **Zero idle redraw.** GPUI renders only on input or `cx.notify()`. The API
  worker / SSE reader threads send effects through a channel that wakes an
  async foreground task only when data actually arrives; there is no
  always-on timer, tick or spinner while idle.
- **33 ms coalesced streaming flush.** While a generation streams, tokens are
  applied to the in-memory reply immediately but `cx.notify()` is called at
  most once per `33 ms` (~30 fps). The flush timer stops the moment the
  stream ends. See `src/coalesce.rs` and its unit tests.
- **Opaque obsidian surfaces.** Every panel is a crisp opaque fill from the
  semantic dark theme with 1 px borders (`src/theme.rs`); no backdrop blur
  filters, no stacked translucent overlays, no multi-pass shaders.
- **Virtualized chat history.** Messages are rendered through GPUI's
  variable-height `v_virtual_list`: only the rows in view are built and laid
  out, so 500+ message chats stay fast and low-memory.
- **Native IME.** The composer is a `gpui-component` multi-line `Textarea`
  (`TextareaState`), giving full Win32 DirectWrite Chinese + IME support:
  `Enter` sends, `Shift+Enter` inserts a newline.

## Layout and feature set

- **Left sidebar:** connection status badge + quick server URL switcher
  (local PC vs phone Termux LAN IP, remembered for the session), character
  search/list, `＋ 纯助手新话题`, active character's chat list + `＋ 新建对话`.
- **Top bar:** character & chat title, quick-switch pill (connection profile
  / model / reasoning effort / `show_thoughts` via
  `POST /api/v1/connections/quick-switch`), preset pill, operation pill
  (`发送` / `重摇` / `重新生成` / `继续` / `代写`), `冷备份`, `浏览器 WebUI`
  (opens the system browser — zero WebView), `互动`, `设置`.
- **Chat viewport:** user bubbles right / assistant left, collapsible
  reasoning panel, syntax-coloured code blocks (`highlight.rs` supports Rust,
  TS/JS, Python, JSON, shell), inline collapsible tool-run cards (D&D dice
  layout with NAT 20 gold / NAT 1 crimson chips), and an amber auto-retry
  countdown banner when the server emits `retry_scheduled`.
- **Bottom composer dock:** pending widget-event queue bar (shown only when
  events are pending): summaries, `让 TA 回应`, `清空`, reaction mode
  (`队列` / `自动` / `静默`), `工具环` switch; notice line; multi-line input
  and `发送` / `■ 停止`.
- **Right interactive panel (`互动`):** D&D/COC dice tray (`d4`–`d100`,
  advantage `2d20kh1`, disadvantage `2d20kl1`, custom formula, label, DC /
  COC roll-under target, `记入互动事件`), live chat state tree, version
  history with one-click rollback, and tool-loop toggle.
- **Modals:** connection (server URL, Basic Auth, local server launch),
  settings (`show_thoughts`, local `rusttavern` binary detection / launch /
  auto-start, JSON merge patch), cold backups (list, create, preview, restore
  with server-side safety backup), Cherry Studio JSON import (file path or
  paste, dry-run preview then import).

## Phase 5 thin-client protocol

| UI / behavior | Request |
|---|---|
| Multi-client write tag | `X-RT-Client-Id` header on every write (`POST`/`PATCH`) |
| Live remote refresh | background SSE `GET /api/v1/events`, `resource_changed` frame; ignores own `origin_client_id`, auto-refreshes characters / chats / settings / connections / presets |
| Auto-retry countdown | generation SSE frame `retry_scheduled` (`attempt`, `max_retries`, `delay_ms`, `reason`) |
| Cold backups | `GET /api/v1/backups`, `POST /api/v1/backups/create`, `POST /api/v1/backups/restore` |
| Cherry Studio import | `POST /api/v1/import/cherry-studio` (`{ data, dry_run }`) |

Existing `/api/v1` requests (health, characters, chats, generation start /
abort, `/api/v1/stream/{id}`, slash commands, settings, presets,
connections, assistant ensure, dice, interactive state, widget events)
remain unchanged.

## Local server launcher

「设置」 → 「本地启动 rusttavern 服务」 looks for `rusttavern.exe` /
`rusttavern` beside the client executable and then on `PATH`, starts it with
`--no-open-browser --port <the connection's port>`, and waits for
`/api/v1/health`. The process is terminated when the client exits. 「随客户端一起启动本地服务」 saves that choice in the config.

## Build and run

Standalone Cargo project — not part of the root workspace, so the root CI
and Termux builds never need GUI libraries.

```bash
cd clients/desktop
cargo run --release                     # Linux (X11/Wayland) / Windows / macOS
cargo test                              # unit tests: SSE, frames, API, Markdown, highlighting, dice, coalescer, launcher
cargo clippy --all-targets -- -D warnings
cargo xwin check --target x86_64-pc-windows-msvc   # Windows DirectX 11 target check from Linux
```

Connection: saved in `%APPDATA%\RustTavernDesktop\config.json` /
`~/.config/RustTavernDesktop/config.json`; editable from the sidebar server
switcher or 「设置」.
