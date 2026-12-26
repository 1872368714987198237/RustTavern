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

Markdown, the `<think>` block, code blocks with copy, quotes, lists and
tables are drawn natively; only the bubbles in view are laid out, so a
thousand-message chat costs the same as ten. `$math$` is shown as its source
until native math layout lands (see the plan).

## Build and run

Standalone Cargo project — not part of the root workspace, so the root
CI and Termux builds never need GUI libraries.

```bash
cd clients/desktop
cargo run --release            # Linux: needs a display (X11 or Wayland)
cargo test                     # 18 unit tests: SSE, frames, Markdown, list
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
