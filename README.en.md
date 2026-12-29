<div align="center">

# RustTavern

[![CI](https://github.com/1872368714987198237/RustTavern/actions/workflows/ci.yml/badge.svg)](https://github.com/1872368714987198237/RustTavern/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/1872368714987198237/RustTavern)](https://github.com/1872368714987198237/RustTavern/releases)
[![License](https://img.shields.io/github/license/1872368714987198237/RustTavern)](LICENSE)

[简体中文](README.md) · **English**

</div>

> [!NOTE]
> `main` and `dev` are synchronized through **`v2.3.0` (Phase 1–6)**: **Phase 1 (backend slimming) + Phase 2 (full Rust `/api/v1` core engine) + Phase 3 (React 19 TypeScript WebUI and statusbar runtime) + Phase 4 (Waves A–D: daily usability, Pi-style reactive chat core, SillyTavern/Cherry Studio depth, zero-WebView native clients) + Phase 5 (B/S + Thin-Client wrap-up, `v2.2.0`: Cherry Studio import, conflict-free multi-device sync, cold backups with one-click rollback, controllable auto-retry, auto-saving Preset Studio, 5-tab Prompt/Payload Inspector, and GPUI / Compose native clients) + Phase 6 (Power-User upgrades, `v2.3.0`: ring-buffer replay on reconnect and cursor-ahead `resync` after restart, cross-device streaming follow, target-scoped incremental refresh, API gzip, optimistic-lock 409 conflict UI, `tail`/`before` pagination and stable `message_id`, per-message checkpoint branching, character/chat-level prompt overrides, Cherry Studio `topic_id` dedup, native state-card API, GPUI / Android message actions and 5-tab Prompt Inspector, Preset Studio context budget bar and live world-info preview)**. The new WebUI is mounted at `/`; the legacy SillyTavern frontend remains at `/legacy` and `/__tt/invoke` during the transition. Design and evolution records: [`docs/plan/rewrite.md`](docs/plan/rewrite.md), [`docs/plan/phase2-worklog.md`](docs/plan/phase2-worklog.md), and [`docs/plan/ledger.json`](docs/plan/ledger.json).

**RustTavern** is a high-performance local AI chat platform for pure conversation and interactive storytelling (an alternative to SillyTavern / Cherry Studio / RikkaHub):
**all heavy computation (regex, Markdown rendering and sanitization, macro evaluation, world-info activation, prompt assembly and token budget calibration, multi-turn streaming tool loops, D&D/COC dice and BM25 long-chat retrieval, generation state machine, SSE streaming replay, Slash commands) runs inside a single Rust binary backend**, while **the frontend only handles interaction, visualization, and hosting H5 mini-games / single-file JS extensions** (React 19 + TypeScript strict mode). Zero-WebView native clients ship alongside: Windows pure Rust **Zed GPUI (`gpui 0.3.0`) + Longbridge `gpui-kit 1.1.0`**, and Android / HarmonyOS 4.2 Jetpack Compose.

## Core Features

- **All-in Rust backend** — single-binary HTTP server on axum + tokio + mimalloc; no Node.js runtime required at deploy time. 12 Clean Architecture crates with strictly inward dependencies, 4 Custom API formats (OpenAI / Claude / Google / Custom), multiple connection profiles, secure key storage, and remote model fetch + liveness checks.
- **Complete server-side chat engine (`/api/v1` REST + SSE, 86 `/api/v1` routes, 208 `ts-rs` exported types)**:
  - Four-scope regex engine (global / character / preset / chat, `regress` for JS-compatible regex)
  - Server-side Markdown rendering and HTML sanitization via `comrak` + `ammonia` (preserves statusbar HTML code-block markers)
  - Full macro evaluator, world-info activation, server-side prompt assembly, token share breakdown, and per-connection calibration
  - Multimodal image/text attachment pass-through (OpenAI / Claude / Gemini compatible) and "assistant-only / topic" modes
  - Race-free SSE streaming replay generation state machine (`normal` / `swipe` / `regenerate` / `continue` / `impersonate` / `branch` / concurrent `compare` multi-model side-by-side)
  - Group chat CRUD, quick replies, cross-chat full-text search, character card creation with JSON/PNG export, and chat-level author notes
  - **100% SillyTavern data compatibility + Cherry Studio import**: `POST /api/v1/import/cherry-studio` handles v1.x / v0.x / single-file / Markdown, preserves reasoning content, and provides a dry-run preview modal in the WebUI
  - **Conflict-free multi-device sync and resume**: `X-RT-Client-Id` client identity, conflict-free `PATCH /api/v1/settings`, `/api/v1/events` SSE pushes `resource_changed` with `id: <revision>`, ring-buffer replay via `Last-Event-ID` / `since_revision` and `resync` (also triggered when the cursor is ahead after a server restart); `generation_started` carries `generation_id` so Web / GPUI / Android can follow the same streaming generation across devices; full-resource broadcast plus target-scoped incremental refresh; gzip on `/api/v1` JSON responses
  - **Optimistic locking and long-chat pagination**: `PUT /api/v1/chats/{character}/{file}` supports `base_hash` / `If-Match` (`409 conflict` on mismatch; Web / GPUI / Android all surface conflict prompts with reload); `GET` supports `?tail=&before=` pagination windows with `total_messages` / `offset` / `has_more`, and every message carries a stable `message_id`
  - **Per-message checkpoint branching and prompt overrides**: `POST /api/v1/chats/checkpoint` rolls back to any message and automatically saves a sibling branch file; character-card / chat-level `prompt_overrides` toggle individual preset prompt entries without rewriting the preset file; Cherry Studio import dedups by `topic_id`
  - **Native state cards**: `GET /api/v1/interactive/cards` maps interactive chat state into native cards (`WidgetStateCard` / rows / badges / actions), rendered natively by GPUI and Android Compose
  - **SillyTavern-grade cold backups and one-click visual rollback**: `/api/v1/backups*` atomic restore with a pre-restore safety snapshot; WebUI / GPUI / Android all provide a "Cold Backup" drawer
  - **Controllable auto-retry**: `rusttavern_auto_retry` settings with CJK-aware `min_tokens`, `max_retries`, delay/backoff, and an abortable `retry_scheduled` SSE countdown
  - **5-tab Prompt & Payload Inspector**: `Assembly Timeline` / `Preset Entry Activation` / `World Info Hits` / `Macros & Regex Effects` / `Raw API Payload` (redacted wire payload; fresh installs fall back to default prompt order)
  - Legacy auto-updater error popups removed; mobile IME select-all-delete input lock fixed with regression tests
- **Pi-style lightweight reactive chat core (chat-first, not a heavy coding agent)**:
  - **Multi-turn streaming micro-tool loop** (built-in Rust tools + host-delegated extension tools): built-in `roll_dice` (full D&D / COC dice pools, `kh/kl/dl/dh`, advantage/disadvantage, exploding dice, DC and COC checks), `get_state` / `update_state` (RFC 7396 merge and version rollback), `recall_chat` (pure-Rust bilingual BM25 long-chat retrieval), and `calc`.
  - **Statusbar ↔ chat bidirectional event bridge**: H5 interactive mini-games (Blackjack, poker, mahjong, turn-based combat, …) report results via `RustTavern.reportEvent`, syncing structured state into the prompt's `[Real-time State & Interactive Events]`. Default is a `queue` bar above the input with one-click **"Let them respond"**, or per-card/per-game `auto` debounced replies / `silent` sync.
  - **Single-file JS extension runtime (`/api/v1/extensions` + browser hot reload)**: `export default function(pi)` registers custom tools, slash commands, and event hooks; two editable seed extensions ship built in (`Blackjack Dealer Link` and `D&D One-Shot Check`).
- **React 19 + TypeScript WebUI (`web/`)** — blends **MaoXiang** immersive fullscreen portrait chat, **Tavo** structure, and **Cherry Studio / RikkaHub** high-efficiency pure chat (top-bar model/preset/thinking-intensity quick-switch popover, `Ctrl+K` command palette, `/` slash autocomplete, context token share bar + TTFT/tok/s rates, multi-model side-by-side comparison, cross-chat search, branch-tree drawer, code syntax highlighting, lazy-loaded Mermaid diagrams and KaTeX math, virtualized long lists, and statusbar first-screen code splitting). **2-Pane auto-saving Preset Studio** (600ms debounced whole-preset autosave + keepalive flush on switch/unmount, drag & reorder, quick macro pills, sampling tabs, context budget bar, and live world-info activation preview). Phase 6 adds the chat 409 conflict banner, pagination and per-message checkpoint branching, character/chat-level prompt override panel, Cherry import dedup preview, and target-scoped incremental refresh. Strict FSD five-layer architecture, ≤ 250 lines per file.
- **Full statusbar runtime (same-origin sandbox-free iframe)** — natively runs HTML/JS statusbars and interactive mini-games from character cards, compatible with 169 non-MVU SillyTavern Assistant APIs; the upgraded `Blackjack.json` passes **15 / 15 host self-checks** plus real-device validation of live settlement linkage to "Let them respond".
- **Zero-WebView native clients (`clients/`)** — completely bypass Windows Electron and HarmonyOS 4.2 / Android system WebView stutter and heat: Windows pure Rust **Zed GPUI (`gpui 0.3.0`) + Longbridge `gpui-kit 1.1.0`** client ([`clients/desktop/`](clients/desktop/), **DirectX 11 (not Vulkan)** on Windows, strict 60Hz with zero overdraw, 0% idle CPU, 33ms coalesced streaming refresh, O(1) cached message-height storage, Win32 DirectWrite and IME, quick model switch, native dice/state rollback, tool cards, cold-backup drawer, plus Phase 6 message actions, 409 conflict bar, cross-device stream follow, native state cards, 5-tab Prompt Inspector, and CJK height heuristics) and an Android / HarmonyOS 4.2 zero-WebView Kotlin Jetpack Compose client ([`clients/android/`](clients/android/), Phase 5 live SSE sync, auto-retry countdown, cold-backup sheet; Phase 6 message actions, 409 conflict dialog, cross-device stream follow, native state cards, Prompt Inspector, and Compose performance caching; APK built with Gradle).
- **SillyTavern data format compatibility & secure defaults** — keeps the `default-user`, `characters`, `chats`, `worlds`, `presets`, `QuickReplies` directory layout and V2 character-card compatibility; listens only on `127.0.0.1` by default and enforces `basic` auth or `whitelist` for non-loopback addresses.

## Quick Start

### Run the compiled server

```bash
# Build the new React frontend + start the Rust server (default http://127.0.0.1:8000)
cd web && pnpm install && pnpm run build && cd ..
cargo run --bin rusttavern -- --web-root ./web/dist
```

Open in a browser:
- `http://127.0.0.1:8000/` — new React 19 WebUI
- `http://127.0.0.1:8000/legacy` — transitional legacy SillyTavern WebUI

Prebuilt packages from [Releases](https://github.com/1872368714987198237/RustTavern/releases) also ship service management scripts:

| Script | Platform | Common commands |
| --- | --- | --- |
| `packaging/termux/start.sh` | Termux / Linux / macOS | `./start.sh start \| stop \| restart \| status \| health \| url \| logs [N]` |
| `packaging/windows/start.ps1` | Windows (PowerShell) | `.\start.ps1 start \| stop \| restart \| status \| health \| url \| logs [N]` |
| `packaging/windows/start.cmd` | Windows (cmd) | Same as `start.ps1` |

Environment overrides (per invocation): `TT_HOST=0.0.0.0`, `TT_PORT=9000`, `TT_DATA_ROOT=/srv/tt`.

## Command-line Flags

```bash
rusttavern [--host 127.0.0.1] [--port 8000] [--data-root <dir>] [--config <file>] [--resources <dir>] [--web-root <dir>] [--no-open-browser]
```

| Flag | Meaning |
| --- | --- |
| `--host` | Listen address, default `127.0.0.1` |
| `--port` | Listen port, default `8000` |
| `--data-root` | Data directory; takes precedence over `dataRoot` in `config.yaml` |
| `--config` | Config file path, default `<exe dir>/config.yaml` |
| `--resources` | Resources root (contains `default/` and legacy frontend templates) |
| `--web-root` | New frontend static build directory (auto-detects `web/dist`; falls back to legacy `src/` if missing) |
| `--no-open-browser` | Do not open a browser on startup (services / mobile) |

## Configuration

`config.yaml` is generated on first start:

| Field | Meaning |
| --- | --- |
| `listen.host` / `listen.port` | Listen address and port (default `127.0.0.1:8000`) |
| `dataRoot` | Data directory (default `<exe dir>/data`; overridden by `--data-root`) |
| `autoOpenBrowser` | Whether to open a browser on startup |
| `security.authMode` | `basic` enables username/password auth, or `none` |
| `security.username` / `security.password` | Credentials for `authMode: basic` |
| `security.whitelist` | Allowed peers: single IPs, CIDR, and `192.168.1.*` wildcards |

> [!IMPORTANT]
> Binding a non-loopback address requires at least one of `authMode: basic` or `whitelist`, otherwise the server refuses to start (fail-fast). Put an HTTPS reverse proxy in front for public deployments.

## Build and Verification

**Prerequisites**: Rust stable (edition 2024, with clippy) · Node.js 22+ · pnpm

```bash
# Install root and new-frontend dependencies
pnpm install
pnpm --dir web install

# Backend compile, static checks, and full tests
cargo clippy --workspace --all-targets --keep-going -- -D warnings
cargo test --workspace --no-fail-fast

# New React frontend type check, unit tests, and production build
pnpm --dir web exec tsc --noEmit
pnpm --dir web exec vitest run
pnpm --dir web run build

# Full engineering gate (frontend FSD guardrails + types + logging boundary + Rust crate boundaries + contract tests + clippy)
pnpm run check
pnpm run check:ts-bindings
node --test tests/statusbar-blackjack-fixture.test.mjs

# End-to-end /api/v1 smoke test against a running real server
node scripts/api-v1-smoke.mjs --base http://127.0.0.1:8000
```

Pure-Rust desktop client (standalone Cargo project, outside the root workspace):

```bash
cargo test --manifest-path clients/desktop/Cargo.toml
cargo run --manifest-path clients/desktop/Cargo.toml
```

`v2.3.0` verification metrics: **86 `/api/v1` routes · 208 `ts-rs` generated types · 1,222+ Rust tests · 620 contract tests · 370 Vitest frontend tests · 75 GPUI desktop tests · 115/115 real `/api/v1` smoke checks · 0 browser console/page errors**; cross-device streaming follow and Cherry Studio import verified live with OpenKodo DeepSeek; GLM-5.4 heterogeneous audit passed with P1 fixed (cursor-ahead `resync` after server restart); all 5 platform binaries/APKs (Windows x64 / Linux x64 / macOS arm64 / Termux Android arm64 / Android APK) built in the cloud and published to GitHub Release `v2.3.0`.

## Data and Compatibility

The compatibility target is **SillyTavern semantics observable by user data and external interfaces**. RustTavern's private state lives under `_tauritavern/` inside the data root.

> [!NOTE]
> **About the deliberately preserved `tauritavern` naming**: RustTavern descends from upstream SillyTavern and the earlier TauriTavern. For backward compatibility with existing users' on-disk formats, the following contract names are intentionally kept:
> `_tauritavern/`, `tauritavern-settings.json`, `data.extensions.tauritavern`, `extra.tauritavern`, `SILLYTAVERN_*`.

## Project Structure

```text
RustTavern/
├── Cargo.toml                    # Rust workspace root (12 member crates)
├── package.json                  # Root toolchain, ts-rs binding export/check, and engineering gates
├── crates/                       # Clean Architecture Rust backend
├── web/                          # React 19 + TypeScript + Vite + Tailwind v4 new frontend (FSD five layers)
│   └── src/
│       ├── app/                  # Entry, routing, QueryClient, theme, and error boundary
│       ├── pages/                # Route-level pages (Chat / Characters / Studio / Connections / Settings)
│       ├── features/             # Mutually exclusive business slices (including statusbar runtime)
│       ├── entities/             # Cross-feature domain views and query keys
│       ├── shared/               # API/SSE clients, design system, Zustand fine-grained stores
│       └── generated/            # 208 /api/v1 types auto-exported from Rust via ts-rs
├── clients/
│   ├── desktop/                  # Windows/Linux zero-WebView pure Rust (Zed GPUI + gpui-kit) client
│   └── android/                  # Android / HarmonyOS 4.2 zero-WebView Kotlin Jetpack Compose client
├── src/                          # Transitional legacy SillyTavern frontend (mounted at /legacy)
├── default/                      # First-run scaffold (default characters, presets, themes, config template)
├── resources/                    # Assets shipped with the binary (Claude tokenizer)
├── scripts/                      # Engineering guards, ts-rs export/drift checks, /api/v1 smoke and packaging scripts
├── tests/                        # Contract tests and Blackjack statusbar fixture test
└── docs/                         # Architecture, API v1 spec, React handbook, statusbar runtime, rewrite plan
```

The 12 backend crates depend strictly outside-in (enforced by `scripts/check-rust-crate-boundaries.mjs`):

| Crate | Responsibility |
| --- | --- |
| `rusttavern` | axum HTTP server host, `/api/v1` REST/SSE facade, `ts-rs` binding export, static frontend hosting, and composition root |
| `tt-application` | Use-case services (regex, rendering, macros, world info, prompt assembly, generation state machine, Slash commands, chats/characters/settings) |
| `tt-domain` | Domain models, pure macro engine, regex/world-info rules, value objects, and domain errors |
| `tt-contracts` | Cross-crate DTOs, events, and host resource contracts |
| `tt-ports` | repository / provider / rendering / generation_control abstract ports |
| `tt-adapter-http` | Shared HTTP client pool and timeout policy |
| `tt-adapter-provider-http` | Custom four-format (OpenAI / Claude / Google / Custom) LLM streaming and model-list adapter |
| `tt-adapter-render` | `comrak` + `ammonia` Markdown rendering and HTML sanitization adapter |
| `tt-adapter-tokenization` | Claude tokenizer approximate counting adapter |
| `tt-adapter-storage-core` | `DataDirectory`, base filesystem, and atomic chat-header storage |
| `tt-adapter-storage-userdata` | Character cards, world info, presets, personas, and settings storage |
| `tt-adapter-media` | Avatars, backgrounds, user media, and host resources |

## Documentation

- [`docs/api/v1.md`](docs/api/v1.md) — full `/api/v1` REST & SSE interface contract
- [`docs/frontend/handbook/REACT.md`](docs/frontend/handbook/REACT.md) — React 19 frontend stack and FSD hard boundaries
- [`docs/frontend/statusbar-runtime/README.md`](docs/frontend/statusbar-runtime/README.md) — same-origin sandbox-free iframe statusbar runtime spec
- [`docs/plan/native-clients.md`](docs/plan/native-clients.md) — Windows pure Rust (Zed GPUI) + Android / HarmonyOS 4.2 zero-WebView client architecture
- [`docs/plan/rewrite.md`](docs/plan/rewrite.md) — rewrite master plan and phase decision records
- [`CHANGELOG.md`](CHANGELOG.md) — version evolution and Git commit changelog
- [`docs/README.md`](docs/README.md) — full documentation index

## License and Acknowledgements

Built on [SillyTavern](https://github.com/SillyTavern/SillyTavern). Released under [AGPL-3.0](LICENSE) (the same license family as SillyTavern).
