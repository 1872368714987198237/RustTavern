# RustTavern Desktop

A pure-Rust native client (egui + eframe, OpenGL) for Windows, Linux and
macOS. **No WebView, no Electron, no Tauri.** It talks to a running
`rusttavern` server over `/api/v1/*`:

| UI | Request |
|---|---|
| connection dot | `GET /api/v1/health` |
| sidebar, characters / chats | `GET /api/v1/characters`, `/characters/{name}/chats`, `/chats/{c}/{f}`; `POST /api/v1/chats/{c}` |
| Send / Stop, swipe, continue… | `POST /api/v1/generation/start`, `GET /api/v1/stream/{id}`, `POST /api/v1/generation/abort` |
| `/command` in the composer | `POST /api/v1/slash/execute` |
| model pill, preset pill, 设置 | `GET`/`PATCH /api/v1/settings`, `GET /api/v1/presets/chat_completion` |
| 档案 · 模型 pill (profile, model, effort, thoughts) | `GET /api/v1/connections`, `POST /api/v1/connections/quick-switch` |
| 「＋ 纯助手新话题」 | `POST /api/v1/assistant/ensure` (`create_chat`) |
| 「互动」 panel: dice tray | `POST /api/v1/dice/roll` |
| 「互动」 panel: state, history, rollback | `GET`/`PATCH /api/v1/interactive/state`, `POST /api/v1/interactive/state/rollback` |
| event bar: 清空 / 让 TA 回应, reaction mode | `POST /api/v1/interactive/events/consume`, `PATCH /api/v1/interactive/state` |
| 「工具环」 switch | `enable_tools` on `POST /api/v1/generation/start` |

Markdown, the `<think>` block, code blocks with copy, quotes, lists and
tables are drawn natively; only the bubbles in view are laid out, so a
thousand-message chat costs the same as ten. `$math$` is shown as its source
until native math layout lands (see the plan). Code blocks in Rust, TS/JS,
Python, JSON and shell get keyword / string / comment / number colours
(`highlight.rs`, a line-wise scanner, not a parser).

## Interactive chat

- **Quick switch.** The top-bar pill shows `profile · model (effort)`. Its
  menu switches the connection profile, the model (the profile's
  `models_cache`), the reasoning effort (`auto` / `low` / `medium` / `high`)
  or `show_thoughts`; each pick is one `quick-switch` and leaves the other
  fields alone.
- **Assistant mode.** 「＋ 纯助手新话题」 in the sidebar ensures the built-in
  「助手」 card, creates a topic chat and opens it.
- **Tool runs.** `tool_call_request` / `tool_result` stream frames and the
  stored `extra.tool_runs` are drawn as collapsible cards above the reply;
  a `card_kind: "dice"` result is laid out as dice chips.
- **Dice tray** (「互动」 in the top bar): `d4`–`d100`, advantage
  `2d20kh1`, disadvantage `2d20kl1`, or a custom formula with label, DC or a
  COC roll-under target. 「记入互动事件」 queues the roll as a `dice_rolled`
  event of the open chat. Chips: gold for a natural 20 / critical success,
  crimson for a natural 1 / fumble, faded when dropped.
- **State.** The chat's `state` object as a key-value tree, the version
  history newest first, and 「回滚」 to any snapshot.
- **Event bar.** Pending widget events are listed above the composer with
  「让 TA 回应」 (consume, then send a reply request naming them) and 「清空」.
  The reaction mode (`队列` / `自动` / `静默`) and the 「工具环」 switch sit
  next to it.

## Local server

The client can start `rusttavern` itself, so the desktop app runs on its
own: 「设置」 → 「本地启动 rusttavern 服务」 looks for `rusttavern.exe` /
`rusttavern` next to the client's executable and then on `PATH`, starts it
with `--no-open-browser --port <the connection's port>`, and waits for
`/api/v1/health`. The process is terminated when the client exits. That is a
hard stop (`TerminateProcess` / SIGKILL), not a graceful shutdown: an answer
being generated at that moment is lost. 「随客户端一起启动本地服务」 saves
that choice in the config.

## Build and run

Standalone Cargo project — not part of the root workspace, so the root
CI and Termux builds never need GUI libraries.

```bash
cd clients/desktop
cargo run --release            # Linux: needs a display (X11 or Wayland)
cargo test                     # 46 unit tests: SSE, frames, API client, Markdown, highlighting, dice, launcher
```

Windows: `rustup target add x86_64-pc-windows-msvc`, then
`cargo build --release` with the MSVC toolchain (or `-gnu` with MinGW);
no system libraries beyond the OS. The exe is `target/release/rusttavern-desktop.exe`.
Linux needs no `-dev` packages: X11/xkbcommon/wayland are loaded at runtime
(`libxkbcommon`, `libwayland-cursor` from the normal desktop install).

Connection: 「连接」 button → server address (default
`http://127.0.0.1:8000`), user/password when `authMode: basic`. Saved in
`%APPDATA%\RustTavernDesktop\config.json` / `~/.config/RustTavernDesktop/config.json`.

CJK fonts are picked up from the system (`msyh.ttc` on Windows, Noto Sans
CJK / WenQuanYi on Linux, PingFang on macOS) at start-up.
