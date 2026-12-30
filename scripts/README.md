# Scripts

这个目录存放仓库内的开发、构建与工程守护脚本。日常入口都通过根目录 `package.json` 的 pnpm script 调用。

## 构建与开发

- `build-server.mjs`
  构建服务器发布版：React 前端（`pnpm --dir web run build`，产物 `web/dist/`）→ cargo release 二进制 → 打 zip（二进制 + `web/dist/` + `default/` + `templates/`）。
  对应 `pnpm run build`；`--skip-web-build` 跳过前端重建，`--out-dir` 指定输出目录。
- `dev-server.mjs`
  开发模式：并行启动 Vite 前端 dev server（`pnpm --dir web run dev`）与 cargo run（`server:dev`）。对应 `pnpm run dev`。
- `pack-dist.mjs`
  把已构建的发行产物（含 `web/dist/`）打包成对外分发的压缩包。
- `pack-termux.mjs`
  打包 Android/Termux 的 aarch64 发行包（`web/dist/` + 二进制 + `default/` + `config.yaml` + `start.sh`）。
- `local-android-build.sh`
  本机 Android 交叉编译辅助脚本（依赖本机 NDK 路径，见 `.cargo/config.toml`）。

## 工程守护

- `check-frontend-guardrails.mjs`
  校验 `web/src/` 的 React 19 FSD 依赖方向、跨 feature 引用、禁用后端引擎包与 fetch/API 调用边界；超过 250 行的文件仅输出非阻断的 `[guardrails:soft-warn]`。
  对应 `pnpm run check:frontend`。
- `check-logging-boundaries.mjs`
  守 logging target 的使用边界。对应 `pnpm run check:logging-boundaries`。
- `check-rust-crate-boundaries.mjs`
  守 Rust workspace 的 crate 依赖方向（硬约束），并输出 `server/api/` 薄处理器、直接 FS IO 与 Rust 源文件体积的软约束遥测。对应 `pnpm run check:rust-boundaries`。
  本地无 cargo 时可用 `--source-only` 跳过 metadata/tree 仅跑静态检查；`--strict-api-io` 可将 `server/api/` 直接 FS IO 升级为硬失败。
- `ci/verify-release-version.mjs`
  校验发布 tag 与前端、Cargo、Cargo lock 和 Nix 包版本一致。

## 本机专用

- `patch-imports.mjs`
  **本机测试环境专用，不属于产品**。本机是精简 Windows 镜像，kernel32 缺少
  `WaitOnAddress` 系列 API，导致 Rust 二进制启动即 `0xc0000139`。该脚本改写 exe 导入表，
  迫使 loader 加载同目录的桩 DLL（`stub-synch.c` 等，见根目录，已被 gitignore）。

## 维护约定

- 面向仓库内部的脚本，优先通过 pnpm script 或 CI 调用，不额外扩散入口。
- 新增守护脚本时，同步在根 `package.json` 的 `check` 链路里注册。
