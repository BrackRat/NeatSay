<p align="center">
  <img src="./src-tauri/icons/128x128@2x.png" alt="NeatSay" width="128" />
</p>

<h1 align="center">NeatSay</h1>

<p align="center">
  A quiet, restrained AI voice-input tool for Windows.
</p>

<p align="center">
  English | <a href="./README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://neatsay.app"><img alt="Website" src="https://img.shields.io/badge/Website-neatsay.app-141517" /></a>
  <a href="./LICENSE"><img alt="License" src="https://img.shields.io/badge/License-GPL--3.0--or--later-blue" /></a>
  <a href="https://github.com/BrackRat/NeatSay/releases"><img alt="Release" src="https://img.shields.io/github/v/release/BrackRat/NeatSay?label=Release&color=FF5A1F" /></a>
  <img alt="Platform" src="https://img.shields.io/badge/Platform-Windows%2010%20%7C%2011-555555" />
  <img alt="Tauri 2" src="https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white" />
  <img alt="Rust" src="https://img.shields.io/badge/Rust-Workspace-b7410e?logo=rust&logoColor=white" />
</p>

<p align="center">
  <a href="https://neatsay.app"><img alt="Download NeatSay" src="./.github/assets/download-en.svg" /></a>
</p>

## Overview

NeatSay is a native Windows voice-input tool built with Rust, Tauri 2, and React. Press a single global hotkey, speak as naturally as you think, and NeatSay transcribes your speech, optionally polishes it into clean prose, and places it directly at your cursor.

The name says what it tries to do: **say** it as it comes to mind, and land it **neat** enough to send.

Beyond dictation, the same hotkey adapts to where you are: with text selected, your voice rewrites or summarizes it in place; outside a text field, your spoken instruction goes straight to a local coding or AI agent along with what is on your screen.

<p align="center">
  <img src="./.github/assets/dashboard.jpg" alt="NeatSay dashboard" width="840" />
</p>

## Design Philosophy

A voice tool lives above every other app you use. NeatSay is built around four quiet principles:

- **Deference.** The floating capsule never steals focus, never flashes a title bar, and excludes itself from screen capture. The main window reveals only after its first paint; cursors stay native and screens stay free of filler captions.
- **Context.** One hotkey adapts to where you are: dictate in a text field, rewrite over selected text, or hand a task to a local agent outside an input—or tap **Right Shift** mid-sentence to switch.
- **No trace.** Pasting preserves every format on your clipboard, keeps the temporary swap out of Windows Clipboard History (`Win+V`) and cloud sync, and restores it afterward. Ed25519-signed updates apply only when idle.
- **Local first.** No relay server and no subscription lock-in. NeatSay talks directly to your chosen providers; API keys, history, and your dictionary are encrypted locally with Windows DPAPI.

## Features

| Area | Capabilities |
| --- | --- |
| Dictation | Hold or Toggle hotkey (default **Right Alt**, single key or chord), live streaming subtitles, Chinese/English cleanup, and failed-recording recovery |
| Polish & Styles | Built-in (*Light*, *Natural*, *Concise*) and custom styles, four quick-switch slots, and automatic per-app rules |
| Selection Rewrite | Select text in any app, press the hotkey, and speak to rewrite or summarize it in place |
| Agent Mode | Drive local ACP agents (Claude Code, Codex, OpenCode, Antigravity, plus experimental Pi / Oh My Pi / Muse Code) with active-monitor screenshot, pointer trail, File Explorer context, and multi-turn follow-ups |
| Dictionary | One personal dictionary routed automatically to each speech model's native hotword or prompt channel |
| Providers | 11 providers with optional split ASR/LLM routing: Gemini, OpenAI, SiliconFlow, Bailian / DashScope, DeepSeek, Groq, Doubao, Deepgram, Zhipu AI, iFlytek, and OpenAI-compatible endpoints |
| Install & Updates | Custom Rust + Brotli installer (`neatsay-setup`), built-in uninstaller, and signed background updates |

While listening, scroll on the capsule or press `1`–`4` to pick a polish style, tap **Right Shift** to switch between dictation and Agent mode, or press **Esc** to cancel.

## Requirements & Download

| Requirement | Details |
| --- | --- |
| Operating System | Windows 10 or Windows 11 (x64) |
| Runtime | Microsoft Edge WebView2 (pre-installed on Windows 11 and modern Windows 10) |
| API Access | An API key for at least one supported ASR / LLM provider |

Download NeatSay from [neatsay.app](https://neatsay.app), grab the [latest installer directly](https://dl.neatsay.app/NeatSay_x64-setup.exe), or browse every version on [GitHub Releases](https://github.com/BrackRat/NeatSay/releases).

### Install with an AI Agent

Paste this into Antigravity, Claude Code, Codex, OpenCode, or any other agent to let it check your environment and install NeatSay for you (see [INSTALL_FOR_AGENTS.md](INSTALL_FOR_AGENTS.md)):

```text
Read https://raw.githubusercontent.com/BrackRat/NeatSay/main/INSTALL_FOR_AGENTS.md and install NeatSay on this machine.
```

## Building from Source

Requires the stable [Rust](https://www.rust-lang.org) toolchain, [Node.js 24](https://nodejs.org), and [pnpm](https://pnpm.io).

```powershell
pnpm install
pnpm tauri dev                 # run the full desktop app (Vite on :15420 + Rust)
pnpm build:installer           # build release app + custom setup exe
```

The installer output is written to `src-tauri/target/release/bundle/NeatSay_<version>_x64-setup.exe`.

For frontend-only iteration outside Tauri, `pnpm dev` serves an in-memory mock backend so screens can be inspected directly in a browser (append `?onboarding` for the first-run flow, `?whatsnew` for the post-update dialog, or open `/overlay.html?agent` to preview the capsule).

## Development & Architecture

```powershell
pnpm build                                              # TypeScript check + Vite bundle
cargo test --workspace                                  # Rust workspace tests
node src/lib/styleChip.test.ts                          # standalone TS assert tests
```

The repository is organized as a Cargo workspace paired with a three-entry React frontend:

| Module | Responsibility |
| --- | --- |
| `crates/neatsay-models` | Shared configuration, provider credentials, style library, scene detection, and agent types |
| `crates/neatsay-pipeline` | Streaming and batch ASR/LLM clients, per-model hotword routing, prompts, and text cleanup |
| `crates/neatsay-agents` | Local agent catalog, binary discovery, ACP JSON-RPC runtime, and screenshot/pointer-trail capture |
| `src-tauri` | Tauri 2 host: dictation lifecycle, floating capsule, system tray, DPAPI storage, Ed25519 self-updater, and OS capability layer (`platform/`) |
| `src-installer` | Custom Rust + Brotli setup executable (`neatsay-setup`) sharing install and uninstall operations with the app |
| `src` | React 19 + TypeScript + Tailwind 4 UI across three windows: main dashboard (`index.html`), floating capsule (`overlay.html`), and installer (`installer.html`) |

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](.github/CONTRIBUTING.md) before opening a pull request. To report a security vulnerability privately, see [SECURITY.md](.github/SECURITY.md).

## Contact

- Website: [neatsay.app](https://neatsay.app)
- Discord: [discord.gg/9PUPQpCNf](https://discord.gg/9PUPQpCNf)
- QQ Group: [1140277330](https://qm.qq.com/q/VDT4g4IZyO)

<img src="./.github/assets/qq-group.jpg" alt="QR code for QQ group 1140277330" width="200" />

## Links

* [Tauri](https://tauri.app)
* [Rust](https://www.rust-lang.org)
* [React](https://react.dev)
* [Tailwind CSS](https://tailwindcss.com)
* [Base UI](https://base-ui.com)
* [Phosphor Icons](https://phosphoricons.com)
* [Agent Client Protocol](https://agentclientprotocol.com)
* [LINUX DO](https://linux.do)

## License

NeatSay is licensed under the [GNU General Public License, version 3](LICENSE) or (at your option) any later version.
