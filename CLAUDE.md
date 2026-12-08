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
```

There is no lint script and no TS test runner; run each `src/lib/*.test.ts` with `node`. TS imports in tested modules use explicit `.ts` extensions so `node` can resolve them.

Browser-only UI preview: `.claude/launch.json` defines `web` (Vite on :5188). Outside Tauri, `src/lib/tauri.ts` returns an in-memory mock `BootstrapState` (`isTauriRuntime()` gates every `invoke`), so screens render without the backend. Append `?onboarding` to see the first-run flow.

## Architecture

### Three frontends, one Vite build
`index.html` → `main.tsx` → `App.tsx` (main window: dashboard, history, styles, dictionary, settings, onboarding). `overlay.html` → `OverlayApp.tsx` (the floating transparent "capsule" shown while dictating). `installer.html` → `InstallerApp.tsx` (setup/uninstall UI). Both Tauri windows (`main`, `overlay`) are declared in `src-tauri/tauri.conf.json`; the main window starts hidden and is frameless (custom `TitleBar`).

### Frontend ↔ backend
All `invoke` calls and event listening go through `src/lib/tauri.ts`; shared shapes live in `src/lib/types.ts` and must stay in sync with the serde structs in `src-tauri/src/models.rs` (snake_case fields). Backend pushes state via events: `config-updated`, `history-updated`, `stats-updated`, `overlay-state`, `toast-warning`, `navigate`. Overlay payloads carry a `gen` counter that the overlay acks (`ack_overlay_state`) so the backend knows which state was rendered.

### Rust backend (`src-tauri/src/`)
- `lib.rs` — the hub: `SharedState`, all `#[tauri::command]`s (registered in `invoke_handler` inside `run()`), tray menu, hotkey event dispatch, and the dictation lifecycle (`begin_recording` → `finish_recording` → `process_recorded_audio`, plus cancel/retry/interrupted-save), overlay show/hide/sizing. Also contains an `uninstaller` module: running the app exe with `--uninstall` launches the uninstaller UI instead of the app.
- `pipeline.rs` — provider HTTP: ASR + LLM polish, streaming (OpenAI-style and Gemini SSE parsing), prompt building, thinking-mode params, model listing, connection tests, Chinese text cleanup/number normalization.
- `models.rs` — config/history/provider types (`AppConfig`, `ProviderId`, `PolishStyle`, `StyleDef`, …).
- `styles.rs` — the ordered style library in `AppConfig.styles`; the first 4 are the "quick switch" (capsule picker, keys 1–4, tray submenu). `normalize` repairs config.
- `style_select.rs` — which style a single dictation uses: per-app rule (by foreground exe) or default at start, changeable while listening, locked once recording stops.
- `storage.rs` — files in the Tauri app-data dir: `config.toml`, `daily_stats.toml`, and DPAPI-encrypted `secrets.dat` / `history.dat` / `dictionary.dat`; migrates legacy `*.json` files.
- `audio.rs` — cpal microphone capture. `app_icons.rs` — exe icon extraction/cache for per-app rules.
- `platform/windows.rs` — low-level keyboard hook (hotkey, Esc cancel, digit style slots), foreground-app detection, clipboard-preserving paste, overlay window styling/topmost, autostart registry. `platform/mod.rs` has non-Windows stubs; the product is Windows-only in practice.
- Release-only behavior is gated with `#[cfg(not(debug_assertions))]` (e.g. syncing autostart with the registry), so `tauri dev` won't touch it.

### Installer (`src-installer/`, `scripts/build-installer.mjs`)
Not Tauri's NSIS bundler. The script builds `neatsay.exe` with `tauri build --no-bundle`, builds `dist-installer/` via `vite.installer.config.ts`, Brotli-compresses the exe into `src-installer/payload/neatsay.exe.br` (8-byte LE size header), then compiles the `neatsay-setup` crate which `include_bytes!`s that payload. The setup crate shares code by `#[path]`-including `src-tauri/src/install_ops.rs` — changes there affect both the app's uninstaller and the setup exe. The setup crate won't compile until the payload exists.

### Design references
`design/` holds standalone prototypes (`art-bible.html`, `capsule-motion.js`, `pixel-icons.js`). `src/lib/capsuleMotion.ts` is a port of `design/capsule-motion.js` (the dot-pool capsule animation: listening/polishing/done/error states); keep them aligned when changing the motion. `docs/superpowers/specs|plans/` contain dated design specs and implementation plans for past features.

## UI conventions

- No filler hint text: don't add subtitles, tips, or explanatory captions to screens.
- Keep the native cursor; never set custom `cursor:` styles. The app should feel native, not web.
- UI primitives live in `src/components/ui/` (shadcn-style on `@base-ui/react`, config in `components.json`); `@/` aliases `src/`.
