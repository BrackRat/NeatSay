# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

NeatSay (`neatsay`): a Windows AI voice-input tool. Hold/toggle a global hotkey, speak, and the audio goes to a cloud ASR provider, the text is optionally "polished" by an LLM in a chosen style, then pasted into the foreground app. Tauri 2 (Rust) backend + React 19 / TypeScript / Tailwind 4 frontend. UI strings and many error messages are Chinese.

## Commands

Package manager is pnpm. Node 24 (TS tests run directly with native type stripping).

```powershell
pnpm tauri dev                 # full app (Vite on :15420 + Rust)
pnpm build                     # tsc --noEmit + vite build (the frontend type check)
pnpm build:installer           # release app + custom setup exe -> src-tauri/target/release/bundle/NeatSay_<ver>_x64-setup.exe
cargo test --manifest-path src-tauri/Cargo.toml                 # all Rust tests
cargo test --manifest-path src-tauri/Cargo.toml style_select    # filter by test/module name
node src/lib/styleChip.test.ts # a single TS test (each *.test.ts is a plain-assert script, no runner)
node scripts/release/version.test.mjs  # release-script tests (also changelog.test.mjs, sign.test.mjs)
pnpm release prepare           # on main: bump version from commits, write changelog/<ver>.md draft
pnpm release tag               # commit release files, tag v<ver>, push: CI builds, waits for owner approval, then signs + uploads to R2
pnpm release:publish           # local fallback (key from 1Password): build, sign, upload to R2, tag, push
```

There is no lint script and no TS test runner; run each `src/lib/*.test.ts` with `node`. TS imports in tested modules use explicit `.ts` extensions so `node` can resolve them.

Browser-only UI preview: `.claude/launch.json` defines `web` (Vite on :5188). Outside Tauri, `src/lib/tauri/` serves `mock.ts` (in-memory state) instead of `bridge.ts`, so screens render without the backend. Append `?onboarding` to see the first-run flow, `?whatsnew` to see the post-update dialog; `/overlay.html?agent` plays a scripted agent task in the capsule panel (`?agent=N` holds step N).

### Versions and releases
Versions are SemVer and derived from Conventional Commit prefixes since the last `v*` tag (`feat` → minor, `fix`/others → patch, `!`/`BREAKING CHANGE` → major); never edit version numbers by hand — `pnpm release prepare` rewrites all five files (`package.json`, both `Cargo.toml`, both `tauri.conf.json`). Normal path is CI (`.github/RELEASING.md`): `build.yml` builds with no secrets (pushes, PRs, forks; artifact `neatsay-windows-x64`); `release.yml` runs on `v*` tags, and its `publish` job only gets the signing key and R2 credentials (environment secrets of `production`, owner-approved) — it signs via `release.mjs sign` (node built-ins only, no `pnpm install`), uploads with the AWS CLI in `uploadPlan` order, then `github-release` attaches the same installer. Between `prepare` and `tag`/`publish`, rewrite `changelog/<ver>.md` for users in Chinese, only `## 新增` / `## 改进` / `## 修复` with `- ` items, and delete the `<!-- draft -->` line; every file in `changelog/` is rebuilt into the signed `releases.json`. The Ed25519 private signing key never touches the repo: `publish` reads its PEM from `NEATSAY_SIGNING_KEY` (locally injected from 1Password with `pnpm release:publish` (wraps `op run --account shupian.1password.com --no-masking --env-file .env.release`; masking off so cargo keeps its progress bar); references use IDs because `op://` rejects non-ASCII names; in CI, a secret), else from a file (`NEATSAY_SIGNING_KEY_PATH`, default `%USERPROFILE%\.neatsay\release-signing.key`, which is where `keygen` writes). Its public half is `src-tauri/src/updater/public_key.txt`. Losing the private key means installed clients can never auto-update again.

## Architecture

### Three frontends, one Vite build
`index.html` → `main.tsx` → `App.tsx` (main window: dashboard, history, styles, dictionary, settings, onboarding). `overlay.html` → `overlay/OverlayApp.tsx` (the floating transparent "capsule" shown while dictating). `installer.html` → `InstallerApp.tsx` (setup/uninstall UI). Both Tauri windows (`main`, `overlay`) are declared in `src-tauri/tauri.conf.json`; the main window starts hidden and is frameless (custom `TitleBar`).

### Frontend ↔ backend
All `invoke` calls and event listening go through `src/lib/tauri/`: `bridge.ts` is the real backend, `mock.ts` the browser stand-in with the same exports (`index.ts` picks one; a mock that falls behind the bridge fails to type-check), `window.ts` the window controls. The installer has its own `src/installer/bridge.ts`. Shared shapes live in `src/lib/types.ts` and must stay in sync with the serde structs in `src-tauri/src/models.rs` (snake_case fields). Backend pushes state via events: `config-updated`, `history-updated`, `stats-updated`, `overlay-state`, `toast-warning`, `navigate`, `update-status`. Overlay payloads carry a `gen` counter that the overlay acks (`ack_overlay_state`) so the backend knows which state was rendered.

### Platform on the frontend
`BootstrapState.platform` (`"windows" | "macos"`, from `platform::NAME`) is stored by `App.tsx` via `setCurrentPlatform`. OS-specific UI lives in `src/lib/platform/`: `keymap.<os>.ts` turns browser key events into the stored Windows VK codes and lists hotkey presets (macOS: empty for now); chord logic that doesn't depend on the OS is in `src/lib/hotkeys.ts`. `TitleBar` draws its own window buttons only on Windows.

### Rust backend (`src-tauri/src/`)
- `lib.rs` — `run()`: plugins, setup, the `invoke_handler` list (commands by full path, e.g. `commands::config::get_bootstrap_state`), and the `--uninstall` dispatch (running the app exe with it launches the uninstaller UI from `platform/windows/install/uninstaller.rs`).
- `state.rs` — `SharedState` and the recording claim. `events.rs` — every event name pushed to the webviews.
- `commands/` — all `#[tauri::command]`s, one file per area (config, dictation, dictionary, history, hotkey, overlay, provider, misc).
- `dictation/` — the lifecycle (`begin_recording` → `finish_recording` → `process_recorded_audio`, plus cancel/retry/interrupted-save); `dictation/style.rs` the per-dictation style.
- `overlay.rs` (capsule show/hide/sizing), `tray.rs` (tray menu), `hotkey.rs` (hotkey event dispatch).
- `pipeline/` — provider HTTP: `mod.rs` the public API (dictate, repolish, connection test); `openai.rs` / `gemini.rs` streaming, `prompts.rs`, `models_list.rs`, `http.rs`, `text.rs` (Chinese cleanup/number normalization).
- `models.rs` — config/history/provider types (`AppConfig`, `ProviderId`, `PolishStyle`, `StyleDef`, …).
- `updater/` — self-update. `manifest.rs` verifies the signed `releases.json`; `payload.rs` checks sha256 and Brotli-decodes the exe; `runtime.rs` runs background checks (60 s after start, then every 6 h), downloads to `app_local_data_dir()/updates/`, emits `update-status`; `apply.rs` swaps the running exe (rename to `.old`, copy new) when not dictating, main window hidden and the system idle ≥ 5 min, then relaunches with `--wait-pid <old pid>` so the single-instance lock is free. `NEATSAY_UPDATE_URL` points it at another manifest (still signature-checked); debug builds honour `NEATSAY_UPDATE_IDLE_MS`.
- `styles.rs` — the ordered style library in `AppConfig.styles`; the first 4 are the "quick switch" (capsule picker, keys 1–4, tray submenu). `normalize` repairs config.
- `style_select.rs` — which style a single dictation uses: per-app rule (by foreground exe) or default at start, changeable while listening, locked once recording stops.
- `storage.rs` — files in the Tauri app-data dir: `config.toml`, `daily_stats.toml`, and DPAPI-encrypted `secrets.dat` / `history.dat` / `dictionary.dat`; migrates legacy `*.json` files.
- `audio.rs` — cpal microphone capture. `app_icons.rs` — exe icon extraction/cache for per-app rules.
- `platform/` — everything OS-specific. `mod.rs` defines one trait per capability (hotkeys, paste, foreground app/icons, windowing, autostart, secrets, system, self-update), implemented by `Windows` (`platform/windows/`, one file per capability, plus `install/` = installer ops + uninstaller, Windows-only) and `MacOs` (`platform/macos.rs`: stubs that return `Err(UNSUPPORTED)`/`None`, never fake success). `Current` is chosen by `cfg`; the rest of the app calls only the plain functions in `mod.rs` and never uses `cfg(windows)` itself (sole exception: the `--uninstall` dispatch in `run()`). `macos.rs` has no `cfg`, so Windows builds type-check it. OS-independent pieces (`hotkey_logic.rs`, `overlay_geometry.rs`) and their tests sit beside them. The product is Windows-only in practice; config still stores Windows VK codes and exe names.
- Release-only behavior is gated with `#[cfg(not(debug_assertions))]` (e.g. syncing autostart with the registry), so `tauri dev` won't touch it.

### Installer (`src-installer/`, `scripts/build-installer.mjs`)
Not Tauri's NSIS bundler. The script builds `neatsay.exe` with `tauri build --no-bundle`, builds `dist-installer/` via `vite.installer.config.ts`, Brotli-compresses the exe into `src-installer/payload/neatsay.exe.br` (8-byte LE size header), then compiles the `neatsay-setup` crate which `include_bytes!`s that payload. The setup crate shares code by `#[path]`-including `src-tauri/src/platform/windows/install/ops.rs` — changes there affect both the app's uninstaller and the setup exe. The setup crate won't compile until the payload exists.

### Capsule motion
`src/lib/capsuleMotion.ts` is the dot-pool capsule animation (listening/polishing/done/error states).

## UI conventions

- No filler hint text: don't add subtitles, tips, or explanatory captions to screens.
- Keep the native cursor; never set custom `cursor:` styles. The app should feel native, not web.
- UI primitives live in `src/components/ui/` (shadcn-style on `@base-ui/react`, config in `components.json`); `@/` aliases `src/`.
