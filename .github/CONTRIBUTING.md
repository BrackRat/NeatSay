# Contributing to NeatSay

Thank you for your interest in contributing to NeatSay.

## Design Ethos

NeatSay aims to stay **simple, honest, and restrained**:

- **Respect the foreground.** The app should never steal focus, add visual clutter, or interrupt the user's flow.
- **Feel native.** Keep native cursors, avoid filler captions or redundant settings, and prefer quiet craft over feature bloat.
- **Keep boundaries clean.** OS-specific code belongs behind `src-tauri/src/platform/mod.rs`; shared types in `src/lib/types.ts` must stay in sync with `crates/neatsay-models`.

For non-trivial features or UI changes, please open an issue first so we can align on the design before you spend time coding.

## Development Setup

Prerequisites: stable [Rust](https://www.rust-lang.org), [Node.js 24](https://nodejs.org), and [pnpm](https://pnpm.io).

```powershell
pnpm install
pnpm tauri dev                 # full desktop app (Vite :15420 + Rust)
```

For UI-only work outside Tauri, `pnpm dev` runs the frontend with an in-memory mock backend (`src/lib/tauri/mock.ts`). When adding or changing a Tauri command in `src/lib/tauri/bridge.ts`, keep `mock.ts` in sync.

## Before Opening a Pull Request

Run the checks relevant to your change:

```powershell
pnpm build                     # TypeScript type check + Vite build
cargo test --workspace         # Rust workspace tests
```

If you modified a module with a standalone TypeScript test (such as `src/lib/styleChip.test.ts`), run it directly with `node`:

```powershell
node src/lib/styleChip.test.ts
```

## Commit Messages & Versioning

NeatSay derives SemVer versions automatically from [Conventional Commits](https://www.conventionalcommits.org/):

- `feat:` — new user-facing capability (bumps minor version)
- `fix:` — bug fix (bumps patch version)
- `refactor:`, `perf:`, `docs:`, `chore:`, `test:` — maintenance and polish

Please do not edit version numbers (`package.json`, `Cargo.toml`, `tauri.conf.json`) by hand; the release script manages them.

## License

By contributing to NeatSay, you agree that your contributions will be licensed under the [GNU General Public License v3.0 or later](../LICENSE).
