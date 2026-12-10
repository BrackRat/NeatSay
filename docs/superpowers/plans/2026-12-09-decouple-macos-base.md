# 架构解耦与 macOS 基座 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把 NeatSay 前后端按职责拆开，平台能力收到编译期接口后面，并留好始终参与编译的 macOS 空实现；行为零变化。

**Architecture:** `src-tauri/src/platform/` 为每个平台能力定义一个 trait，由零大小类型 `Windows`（`platform/windows/`）与 `MacOs`（`platform/macos.rs`，不加 cfg）实现；`pub type Current` 按 cfg 选定，`platform/mod.rs` 提供薄函数门面供业务代码调用。之后拆 `lib.rs` / `pipeline.rs`，最后前端加平台信息并拆 `tauri.ts` 与大组件。

**Tech Stack:** Rust（Tauri 2，windows / windows-sys / winreg），React 19 + TypeScript + Vite，Node 24 原生 TS 测试。

**Spec:** `docs/superpowers/specs/2026-12-09-decouple-macos-base-design.md`

## Global Constraints

- 纯重构：用户可感知行为、界面、文案、配置/历史/密钥落盘格式全部不变。
- 每个 commit 前必须全绿：`cargo test --manifest-path src-tauri/Cargo.toml`；`cargo check --release --manifest-path src-tauri/Cargo.toml`（覆盖 `cfg(not(debug_assertions))` 代码）；`pnpm build`；`src/lib/*.test.ts` 逐个 `node`；`node scripts/release/version.test.mjs`（及 changelog/sign）。
- 涉及 `install_ops.rs` 的 commit 额外：`cargo check --manifest-path src-installer/Cargo.toml`（payload 已存在）。
- 测试只搬家不删除、不放宽。
- 业务代码（`platform/` 以外）不得出现 `cfg(windows)` / `cfg(target_os)`，唯一例外：`run()` 中 `--uninstall` 分发一行。
- macOS 实现不加 cfg，不依赖 Mac 专属库；不假装成功：`Result` → `Err(UNSUPPORTED)`，`Option` → `None`，副作用 → 空操作；`UNSUPPORTED = "macOS 尚未支持"`。例外：`open_url` 保留 `open <url>` 真实实现。`system_idle_ms` → 0。
- 既非 Windows 也非 macOS：`compile_error!`。
- 不新增依赖；Windows 依赖留在 `[target.'cfg(windows)'.dependencies]`。
- `#[tauri::command]` 函数名、事件名、`invoke` 命令名不变；`types.ts` 与 `models.rs` 同步。
- 提交类型 `refactor:`（文档 `docs:`）。UI：不加提示文字，不改光标。

## Review Focus

1. 发布构建：`is_autostart_enabled` 只在 release 用到 → 每个 Phase 1 任务跑 `cargo check --release`（已列入全局约束）。
2. 旧数据可读：已有 `secrets.dat` / `history.dat` 必须仍能解密 → Task 3 加 `protect`→`unprotect` 往返测试，并保留 `ENC_MAGIC` 与 entropy 常量不变。
3. 安装器 crate 的 `#[path]` 引用 → Task 5 跑 `cargo check --manifest-path src-installer/Cargo.toml`。
4. 热键钩子在模块移动后仍是唯一实例（`HOOK_RUNTIME` 静态量）→ Task 6 保持 `OnceLock` 位于同一模块，`pnpm tauri dev` 手测热键。
5. 浏览器预览（`web`，`?onboarding` / `?whatsnew`）在 `tauri.ts` 拆分后仍能渲染 → Task 10 用预览检查控制台无错。

---

## Phase 1：平台层

### Task 1: 平台能力 trait、门面与 macOS 空实现

**Files:**
- Modify: `src-tauri/src/platform/mod.rs`（重写）
- Create: `src-tauri/src/platform/macos.rs`
- Move: `src-tauri/src/platform/windows.rs` → `src-tauri/src/platform/windows/mod.rs`（本任务只搬位置，内容不拆）

**Interfaces（Produces，后续任务全部依赖）:**

```rust
// platform/mod.rs
pub enum HotkeyEvent { /* 原样 */ }
pub const UNSUPPORTED: &str = "macOS 尚未支持";

pub trait HotkeyControl: Send + Sync + 'static {
    fn update_binding(&self, binding: HotkeyBinding, mode: TriggerMode);
    fn set_paused(&self, paused: bool);
    fn is_paused(&self) -> bool;
    fn set_active(&self, active: bool);
    fn set_style_keys_enabled(&self, enabled: bool);
    fn set_listening(&self, listening: bool);
}
pub trait Hotkeys { type Controller: HotkeyControl;
    fn start_listener(binding: HotkeyBinding, mode: TriggerMode)
        -> Result<(Self::Controller, mpsc::Receiver<HotkeyEvent>), String>; }
pub trait TextInput { fn paste_text_preserving_clipboard(text: &str) -> Result<String, String>; }
pub trait Foreground {
    fn foreground_app() -> Option<(AppIdentity, String)>;
    fn app_icon_png(path: &str) -> Option<Vec<u8>>; }
pub trait Windowing {
    fn prepare_webview_window(window: &WebviewWindow);          // 原 disable_default_context_menu
    fn apply_overlay_style_and_position(window: &WebviewWindow, width_logical: f64, clickable: bool);
    fn ensure_overlay_topmost(window: &WebviewWindow);
    fn hide_overlay_window(window: &WebviewWindow); }
pub trait Autostart { fn is_enabled() -> bool; fn set_enabled(enabled: bool) -> Result<(), String>; }
pub trait Secrets {
    fn protect(plain: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String>;
    fn unprotect(cipher: &[u8], entropy: &[u8]) -> Result<Vec<u8>, String>; }
pub trait System {
    fn system_idle_ms() -> u64;
    fn wait_for_pid_exit(pid: u32, timeout_ms: u32);
    fn open_url(url: &str) -> Result<(), String>; }
pub trait SelfUpdate {
    fn swap_in(current_exe: &Path, new_exe: &Path) -> Result<(), String>;
    fn undo_swap(current_exe: &Path) -> Result<(), String>;
    fn discard_backup(current_exe: &Path);
    fn record_installed_version(version: &str, current_exe: &Path); }

pub struct Windows;  // impl 在 windows/
pub struct MacOs;    // impl 在 macos.rs
#[cfg(windows)] pub type Current = Windows;
#[cfg(target_os = "macos")] pub type Current = MacOs;
#[cfg(not(any(windows, target_os = "macos")))] compile_error!("NeatSay 只支持 Windows 与 macOS");
pub type HotkeyController = <Current as Hotkeys>::Controller;

// 门面：业务代码只用这些（名字与现有调用一致，减少改动）
pub fn start_hotkey_listener(..) -> Result<(HotkeyController, Receiver<HotkeyEvent>), String>;
pub fn paste_text_preserving_clipboard(text: &str) -> Result<String, String>;
pub fn foreground_app() -> Option<(AppIdentity, String)>;
pub fn extract_exe_icon_png(path: &str) -> Option<Vec<u8>>;   // → Foreground::app_icon_png
pub fn prepare_webview_window(w: &WebviewWindow);
pub fn apply_overlay_style_and_position(..); pub fn ensure_overlay_topmost(..); pub fn hide_overlay_window(..);
pub fn is_autostart_enabled() -> bool; pub fn set_autostart(enabled: bool) -> Result<(), String>;
pub fn protect_secret(..) / unprotect_secret(..);
pub fn system_idle_ms() -> u64; pub fn wait_for_pid_exit(..); pub fn open_url(url: &str) -> Result<(), String>;
pub mod update { swap_in, undo_swap, discard_backup, record_installed_version }  // 或扁平门面，实施者定
```

`HotkeyControl` 的 trait 需要在 `lib.rs` 里 `use platform::HotkeyControl;` 才能调方法——这是允许的（trait 名不是平台名）。门面函数没有 `#[allow(dead_code)]` 之外的修饰；`is_autostart_enabled` 只在 release 用，门面上加 `#[cfg_attr(debug_assertions, allow(dead_code))]`。

- [ ] **Step 1:** 移动 `windows.rs` → `windows/mod.rs`（`git mv`），在其中为 `super::Windows` 实现上述全部 trait（委托给原函数；`SelfUpdate` 本任务先委托到 `crate::updater::apply` 现有函数，Task 4 再搬；`Secrets` 先委托到 `storage` 现有 DPAPI 函数需要改为 `pub(crate)`，Task 3 再搬；`prepare_webview_window` 委托 `install_ops::disable_default_context_menu`；`open_url` 搬入原 `lib.rs` 的 rundll32 分支）。原 `HotkeyController` 结构体改实现 `HotkeyControl`。
- [ ] **Step 2:** 写 `macos.rs`：`MacOs` 实现全部 trait，`MacHotkeyController` 空实现（`is_paused` 返回 false），`start_listener` 返回从不发送的通道（保留 tx 不 drop 会无用，可直接 drop：接收端 `recv` 立刻返回 Err，需确认 `lib.rs` 的热键线程在 `recv` 出错时直接退出而非空转——如空转则保留 sender 于控制器内），`hide_overlay_window` 调 `window.hide()`，`open_url` 用 `std::process::Command::new("open")`，其余按全局约束。
- [ ] **Step 3:** 重写 `mod.rs`（上方接口），删除旧 `stub` 模块；更新 `lib.rs`、`app_icons.rs`、`updater/apply.rs` 的调用为门面；`lib.rs` 的 `open_url` 命令只留协议校验并调 `platform::open_url`；两处 `#[cfg(windows)] install_ops::disable_default_context_menu` 改为 `platform::prepare_webview_window`。
- [ ] **Step 4:** 加测试 `platform::tests::macos_stubs_never_fake_success`（在所有平台运行）：
  ```rust
  assert_eq!(<MacOs as TextInput>::paste_text_preserving_clipboard("x").unwrap_err(), UNSUPPORTED);
  assert!(<MacOs as Secrets>::protect(b"k", b"e").is_err());
  assert!(<MacOs as Secrets>::unprotect(b"k", b"e").is_err());
  assert!(<MacOs as Autostart>::set_enabled(true).is_err());
  // 关闭自启动在 Mac 上如实成立（本来就没开），save_config 每次都会调用它
  assert!(<MacOs as Autostart>::set_enabled(false).is_ok());
  assert!(!<MacOs as Autostart>::is_enabled());
  assert!(<MacOs as SelfUpdate>::swap_in(Path::new("a"), Path::new("b")).is_err());
  assert!(<MacOs as Foreground>::foreground_app().is_none());
  assert_eq!(<MacOs as System>::system_idle_ms(), 0);
  ```
- [ ] **Step 5:** 全局约束里的检查全部通过；`grep -n "cfg(windows)\|cfg(target_os" src-tauri/src --include=*.rs -r` 在 `platform/`、`install_ops.rs`、`storage.rs`（Task 3 前）、`updater/apply.rs`（Task 4 前）、`lib.rs` 的 `--uninstall`/`mod install_ops`/`mod uninstaller` 之外无结果。
- [ ] **Step 6:** Commit `refactor(platform): capability traits with an always-compiled macOS stub`

### Task 3: 本地加密移入 `platform::secrets`

**Files:** Modify `src-tauri/src/storage.rs:411-535`；Create `src-tauri/src/platform/windows/secrets.rs`
**Interfaces:** Consumes `Secrets` trait、`platform::protect_secret/unprotect_secret`。

- [ ] **Step 1:** 写测试 `platform::windows::secrets::tests::protect_roundtrip`（`#[cfg(windows)]` 模块内）：`unprotect(&protect(b"hello", b"neatsay")?, b"neatsay")? == b"hello"`，且 `unprotect` 用错误 entropy 返回 `Err`。
- [ ] **Step 2:** 把 `dpapi_protect` / `dpapi_unprotect`（Windows 版）搬到 `windows/secrets.rs` 作为 `Secrets` 实现；删除 `storage.rs` 中两个 `cfg(not(windows))` 明文直通版本；`protect_payload` / `unprotect_payload` 改调门面。`ENC_MAGIC`、entropy 取值不动。
- [ ] **Step 3:** 全绿后 Commit `refactor(platform): move DPAPI encryption behind platform::secrets`

### Task 4: 自更新替换移入 `platform::update`

**Files:** Modify `src-tauri/src/updater/apply.rs`；Create `src-tauri/src/platform/windows/update.rs`
- [ ] **Step 1:** `old_exe_path`、`swap_exe`、`undo_swap` 及其测试（`swap_exe_handles_unicode_and_spaces`、`undo_swap_restores_original`、`swap_exe_restores_on_copy_failure`）搬到 `windows/update.rs`，作为 `SelfUpdate::{swap_in, undo_swap}`；`discard_backup` = 删除 `.old`；`record_installed_version` = 原 `install_ops::update_registry_version(version, size)`。
- [ ] **Step 2:** `apply.rs`：`apply_update` 改调门面，删掉 `#[cfg(windows)]` 块；`cleanup_after_update` 第一行改为 `platform::update::discard_backup(current_exe)`；`cleanup_removes_old_and_applied` 测试保留在 apply.rs（它在 Windows 上仍验证 `.old` 被删）。
- [ ] **Step 3:** 全绿后 Commit `refactor(platform): move exe swap behind platform::update`

### Task 5: Windows 安装/卸载代码归位

**Files:** Move `src-tauri/src/install_ops.rs` → `src-tauri/src/platform/windows/install/ops.rs`；Move `lib.rs` 中 `mod uninstaller`（约 2176-2354 行）→ `src-tauri/src/platform/windows/install/uninstaller.rs`；Create `platform/windows/install/mod.rs`；Modify `src-installer/src/main.rs:3` 的 `#[path]`。
- [ ] **Step 1:** 移动文件；`install/mod.rs` 声明 `pub mod ops; pub mod uninstaller;`；`lib.rs` 删除 `mod install_ops;` 与 `mod uninstaller`，`run()` 中保留唯一一行 `#[cfg(windows)] if … --uninstall { platform::windows::install::uninstaller::run_uninstaller(); return; }`（`platform::windows` 模块需 `pub(crate)`）。所有 `crate::install_ops` 引用改为新路径（ops.rs 自身若引用 `crate::` 需注意它也被安装器 crate 以 `#[path]` 引入——保持它不引用 `crate::` 内其他模块，现状即如此）。
- [ ] **Step 2:** `src-installer/src/main.rs` 的 `#[path]` 改为 `"../../src-tauri/src/platform/windows/install/ops.rs"`；运行 `cargo check --manifest-path src-installer/Cargo.toml` 通过；更新 `CLAUDE.md` 中提到 `install_ops.rs` 的路径。
- [ ] **Step 3:** 全绿后 Commit `refactor(platform): group Windows installer and uninstaller code`

### Task 6: 拆分 `platform/windows/mod.rs`

**Files:** `platform/windows/{hotkey.rs, input.rs (粘贴 + clipboard_raw), foreground.rs (前台应用 + 图标), overlay.rs, autostart.rs, system.rs, secrets.rs, update.rs, install/}`；`platform/hotkey_logic.rs`（平台无关）。
- [ ] **Step 1:** 平台无关纯函数移到 `platform/` 公共位置并带走测试：`is_chord_satisfied`、`is_vk_satisfied`、`key_belongs_to_chord`、`is_within_repeat_window`（及 `SWALLOWED_REPEAT_WINDOW_MS`）→ `platform/hotkey_logic.rs`；`compute_overlay_rect` → `platform/overlay_geometry.rs`；`exe_name_from_path` → `platform/foreground_util.rs`（文件名由实施者定）。这些测试此后在任何平台运行。若函数签名用到 `windows_sys` 类型（如 `RECT`），改用本地纯结构体，Windows 实现处转换。
- [ ] **Step 2:** 其余按能力切到 `windows/*.rs`，`windows/mod.rs` 只剩 `mod` 声明与 trait impl 委托。`HOOK_RUNTIME` 与钩子回调留在 `hotkey.rs` 同一模块。
- [ ] **Step 3:** 全绿；`pnpm tauri dev` 手测：热键开始/停止、Esc 取消、数字键切风格、粘贴、浮窗置顶、按应用规则识别前台应用。Commit `refactor(platform): split the Windows backend by capability`

### Task 7: Phase 1 收尾

- [ ] 复查全局约束中的 grep；更新 `CLAUDE.md` 架构段落里的 `platform/` 描述（一两行，说明 trait + Current + macOS 空实现始终编译）。Commit `docs: describe the platform layer`。停下来给用户看。

---

## Phase 2：后端核心拆分（Phase 1 验收后开始；开工前按当时代码细化本节）

### Task 8: 拆 `lib.rs`
- Create `state.rs`（`SharedState`、`TriggerSource`、`claim_trigger`/`is_duplicate_trigger` + `trigger_dedup_tests`、`monotonic_ms`）、`events.rs`（事件名常量：`config-updated`、`history-updated`、`stats-updated`、`overlay-state`、`toast-warning`、`navigate`、`update-status`）、`overlay.rs`、`tray.rs`、`dictation/`（`begin_recording`…`save_interrupted_dictation`、风格选择、重试）、`commands/{config,history,dictionary,provider,dictation,overlay,misc}.rs`。
- `lib.rs` 只留 mod 声明、`run()`、`invoke_handler!` 列表（命令路径更新为 `commands::x::fn`，函数名不变）。
- 测试随代码移动。每个模块一个 commit。

### Task 9: 拆 `pipeline.rs`
- `pipeline/{mod.rs, text.rs, prompts.rs, openai.rs, gemini.rs, http.rs, models_list.rs}`；`mod.rs` re-export 现有全部 `pub` 项，调用方路径不变。测试随代码移动。

---

## Phase 3：前端（Phase 2 验收后开始；开工前细化本节）

### Task 10: 平台信息与 `tauri.ts` 拆分
- `models.rs`：`#[serde(rename_all = "lowercase")] pub enum Platform { Windows, Macos }`，`BootstrapState.platform`，值来自 `platform::NAME`（Phase 1 门面补一个 `pub const NAME: Platform`）；`types.ts`：`platform: "windows" | "macos"`；mock 返回 `"windows"`；`bootstrapState.test.ts` 补断言。
- `src/lib/tauri.ts` → `src/lib/tauri/{index.ts, bridge.ts, mock.ts}`，导入路径 `@/lib/tauri` 不变；`TitleBar.tsx`、`InstallerApp.tsx` 不再直接 import `@tauri-apps`。
- 验证：`web` 预览 `/`、`?onboarding`、`?whatsnew` 控制台无错。

### Task 11: 键码映射与标题栏按平台
- `providers.ts` 的 `codeToVkAndLabel`、`keyBelongsToHotkey` 等 → `src/lib/platform/keymap.windows.ts`；`keymap.macos.ts` 对所有键返回 `null`；`src/lib/platform/index.ts` 按 `platform` 选择；测试随之移动，新增 `keymap.macos` 返回 null 的断言。
- `TitleBar`：窗口按钮抽为 `WindowsWindowControls`；macOS 渲染 `null`。

### Task 12: 拆大组件
- `SettingsView.tsx` → `src/components/settings/`；`OverlayApp.tsx` → `src/overlay/`；`ThemeHeroStep.tsx` 按区块拆。只搬结构；`web` 预览逐屏对比截图无差异。

### Task 13: 收尾
- `pnpm build:installer` 打包、安装、卸载一遍；更新 `CLAUDE.md`。
