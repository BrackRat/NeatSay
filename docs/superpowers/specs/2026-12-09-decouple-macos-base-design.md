# 架构解耦与 macOS 基座 — 设计

日期：2026-12-09
分支：`fix/decouple-macos-base`

## 意图

NeatSay 目前在 Windows 上运行，代码里平台相关的逻辑和业务逻辑缠在一起，几个核心文件过大（`lib.rs` 2524 行、`pipeline.rs` 1941 行、`platform/windows.rs` 1402 行、`SettingsView.tsx` 1040 行）。

这次要做两件事：

1. 把前后端按职责拆开、去掉耦合，让后续改动只碰需要碰的地方。
2. 为将来支持 macOS 留好位置：所有平台相关的能力都收到统一接口后面，将来加 Mac 只需要填 macOS 那一份实现，而不需要再动业务代码。

## 目标

- 后端：平台相关代码全部只在 `platform/` 里出现；业务代码只调用平台接口，不出现 `cfg(windows)`（`install_ops` 与安装器/卸载器这一块除外，见下）。
- 每个平台能力都有一份 macOS 空实现，**在 Windows 上编译时也会一起被类型检查**，接口一改它就跟着报错，不会悄悄过时。
- `lib.rs`、`pipeline.rs`、`platform/windows.rs` 按职责拆成多个文件；`lib.rs` 只剩模块声明、`run()` 的组装和命令注册。
- 前端：知道自己运行在什么平台；与平台相关的部分（热键按键映射、标题栏）按平台选择实现，macOS 那份留空；`tauri.ts` 与过大的组件拆开。

## 非目标

- 真正实现 macOS 的任何功能（热键、粘贴、加密、自更新、安装等）。我们没有 Mac 设备，也无法编译 macOS 目标。
- 在 CI 或本机加入 macOS/Linux 交叉编译检查。
- 修改配置、历史、密钥等落盘数据的格式。热键继续存 Windows VK 键码，按应用规则继续按 exe 名匹配。
- 任何用户可感知的行为或界面变化。
- 修改发版流程、更新清单格式（`releases.json`）、安装器的打包方式。

## 反目标（技术上完成了但算失败）

- 任何用户可感知的行为回归：热键、粘贴、浮窗、风格切换、自更新、卸载有任何一点和重构前不同。
- macOS 空实现"假装成功"：例如加密直接返回明文、粘贴返回 Ok。将来有人在 Mac 上跑起来时会默默丢数据或泄露密钥。空实现必须明确返回"未支持"错误、`None` 或无副作用的空操作。
- 只是把代码挪了个文件，耦合原样保留（例如拆出的 `dictation` 模块仍然直接调用 Win32 函数）。
- 为了"抽象"引入运行时开销或大量样板代码，读起来比现在更绕。

## 约束

- 每完成一步都必须通过：`cargo test --manifest-path src-tauri/Cargo.toml`、`pnpm build`、以及 `src/lib/*.test.ts`（用 `node` 逐个运行）和 `scripts/release/*.test.mjs`。
- 现有测试只能搬家，不能删除或放宽断言；测试跟着被测代码一起移动。
- `src-installer/src/main.rs` 通过 `#[path = "../../src-tauri/src/install_ops.rs"]` 引用安装操作。如果移动 `install_ops.rs`，必须同步改这个路径，且安装器 crate 仍能编译（`pnpm build:installer` 需要先有 payload，可在三期结束时跑一次完整打包验证）。
- `src/lib/types.ts` 与 `src-tauri/src/models.rs` 的 serde 结构必须保持一致（snake_case）。
- 前端被 `node` 直接运行测试的模块，导入时保留显式 `.ts` 扩展名。
- 发布专用行为仍用 `#[cfg(not(debug_assertions))]` 门控，`tauri dev` 不能碰注册表自启动。
- UI 约定照旧：不加提示文字，不改光标。
- 版本号不手改；提交用 Conventional Commit，本次以 `refactor:` 为主（发版时按 patch 处理）。

## 方案

考虑过三种，用户选了 A。

- **A. 按功能拆模块 + 每个平台能力一个编译期接口（选定）。** 平台能力用 trait 描述，Windows 与 macOS 各一个零大小类型实现；当前平台在编译期选定，静态分发，无运行时开销。macOS 实现不依赖任何 Mac 专属库，因此不加 `cfg`，Windows 编译时一并检查。
- B. 在 A 的基础上把平台做成运行时注入的对象（`Arc<dyn Platform>` 放进状态），便于在测试里塞假实现。改动面大得多，所有调用点和 `SharedState` 都要改；现有测试主要测纯逻辑，用不上这个好处。未选。
- C. 只拆 `lib.rs`，`platform/` 保持现状。DPAPI、换 exe、`install_ops` 等 Windows 代码仍漏在外面，达不到"给 macOS 打好基座"。未选。

## 设计

整体分三期，都在本分支上，每期若干个 commit。**每期结束停下来给用户看一次，再进下一期。**

### 第一期：平台层

目标结构（文件名为建议，按能力分组是定死的）：

```
src-tauri/src/platform/
  mod.rs            // 声明各能力 trait；`pub type Current = …` 按 cfg 选定；对外的薄函数门面
  hotkey.rs         // trait + 与平台无关的部分（HotkeyEvent、和弦判断等纯逻辑）
  input.rs          // 粘贴（保留剪贴板）
  foreground.rs     // 前台应用识别 + 应用图标提取
  overlay.rs        // 浮窗样式/定位/置顶/隐藏
  autostart.rs
  secrets.rs        // 本地数据加密（现 DPAPI）
  system.rs         // 系统空闲时长、等待进程退出、打开网址
  updates.rs        // 自更新：替换正在运行的程序 + 重启 + 更新后的系统登记
  windows/          // 每个能力一个文件，原 windows.rs 拆分到这里
  macos.rs          // 或 macos/ 目录；所有能力的空实现，不加 cfg
```

规则：

- **调用方式**：业务代码通过 `platform::` 下的函数门面调用（例如 `platform::paste_text_preserving_clipboard(text)`），门面内部转发到 `<Current as Trait>::…`。业务代码里不出现 trait 名、`Current` 或 `cfg(windows)`。
- **纯逻辑上移**：和平台无关、但现在写在 `windows.rs` 里的纯逻辑（和弦是否满足 `is_chord_satisfied`、`key_belongs_to_chord`、`compute_overlay_rect`、`exe_name_from_path`、重复键窗口判断等）移到对应能力的公共文件里，它们的单元测试一起移动，这样在任何平台都能跑。
- **热键控制器**：`HotkeyController` 现在是一个具体类型。改为 trait 的关联类型（或公共的控制器 trait + 每平台一个实现），`SharedState` 持有 `platform::HotkeyController`（类型别名指向当前平台的实现）。
- **收拢现在漏在外面的平台代码**：
  - `storage.rs` 的 `dpapi_protect` / `dpapi_unprotect`（含非 Windows 的明文直通版本）→ `platform::secrets`。`storage.rs` 只保留文件格式（`ENC_MAGIC` 前缀等）。非 Windows 的明文直通实现删除，换成 macOS 空实现返回错误。
  - `lib.rs` 的 `open_url` 中按平台分支的启动浏览器代码 → `platform::system`。URL 协议校验留在命令里。
  - `updater/apply.rs` 中替换 exe、`.old` 回滚、带 `--wait-pid` 重启、`#[cfg(windows)] install_ops::update_registry_version` → `platform::updates`。`apply.rs` 保留"什么时候可以应用更新"的判断（`ApplyConditions`）和流程编排。下载、校验签名、sha256、Brotli 解码这些与平台无关的部分不动。
  - `lib.rs` 里 `#[cfg(windows)] install_ops::disable_default_context_menu(&win)` → 归入 `platform::overlay`（或一个窗口相关的能力），业务代码无条件调用，macOS 实现为空操作。
- **安装器 / 卸载器**：`install_ops.rs`（注册表、快捷方式、WebView2、自删除）和 `lib.rs` 里的 `mod uninstaller` 是 Windows 安装器的专属代码，不做跨平台抽象。把它们一起归到一个明确标为 Windows 专属的位置（例如 `src-tauri/src/platform/windows/install/`），保持 `cfg(windows)`，并同步修改 `src-installer/src/main.rs` 的 `#[path]`。`--uninstall` 参数的分发在 `run()` 里保留一行 `cfg(windows)` 调用即可——这是唯一允许留在 `platform/` 外的 `cfg(windows)`。
- **自启动**：`set_autostart` 目前转发到 `install_ops::set_autostart_for_exe`。抽象后 `platform::autostart` 的 Windows 实现可以继续复用 `install_ops` 里的注册表代码。
- **macOS 空实现**：
  - 返回 `Result` 的：`Err("macOS 尚未支持")`（统一一句中文错误文案，放一个常量）。
  - 返回 `Option` 的：`None`。
  - 无返回值的副作用：空操作（隐藏浮窗这类可以直接调用 Tauri 的跨平台 API，例如 `window.hide()`，与现在的 stub 一致）。
  - 热键监听：返回一个从不发事件的通道和一个空控制器（与现 stub 一致）。
  - `system_idle_ms`：返回 0（这会让自更新永远不满足空闲条件，是安全方向）。
  - 例外：`open_url` 现在已有可用的 macOS 分支（`open <url>`，不依赖 Mac 专属库），保留为 macOS 的真实实现，不改成"未支持"。规则针对的是"假装成功"，不是禁止真实实现。（实施时的判断）
- **其他平台**：只支持 Windows 与 macOS。`platform/mod.rs` 对既非 Windows 也非 macOS 的目标用 `compile_error!` 明确报错，而不是静默套用 macOS 空实现；原来 `open_url` 的 Linux（`xdg-open`）分支随之删除。（实施时的判断）
- **`Cargo.toml`**：不新增依赖；Windows 依赖继续放在 `[target.'cfg(windows)'.dependencies]`。

### 第二期：后端核心拆分

`lib.rs` 拆分（模块名为建议）：

```
src-tauri/src/
  lib.rs            // mod 声明、run()（插件、窗口初始化、托盘、热键线程、invoke_handler 注册）
  state.rs          // SharedState 及其构造、TriggerSource/去重逻辑（含 trigger_dedup_tests）
  dictation/        // begin_recording / finish_recording / process_recorded_audio、取消、重试、中断保存、风格选择相关的函数
  overlay.rs        // 浮窗 payload、宽度计算、show/hide、hover、ack
  tray.rs           // 托盘菜单与风格子菜单
  stats.rs          // record_stat_and_emit 等统计与事件发送（如果独立成文件更清楚的话）
  commands/         // 所有 #[tauri::command]，按领域分文件：config、history、dictionary、provider、dictation、overlay、updater、misc
```

- `#[tauri::command]` 函数保持函数名不变（前端 `invoke` 的命令名不变）。命令函数只做参数解包、调用对应模块、返回结果，业务逻辑放在模块里。
- `lib.rs` 里的 `mod tests` 按被测内容分到对应模块。
- 事件名（`config-updated`、`overlay-state` 等）集中成常量，避免字符串散落。

`pipeline.rs` 拆分：

```
src-tauri/src/pipeline/
  mod.rs            // 对外接口：dictate_streaming、repolish_text、test_connection、fetch_provider_models 及结果/错误类型
  text.rs           // clean_asr_text、has_meaningful_speech_text、中文数字规整、句尾标点处理
  prompts.rs        // default_style_prompt、default_prompts_map、build_polish_instruction
  openai.rs         // OpenAI 兼容：转写、chat completions、SSE delta 解析、base/model 解析
  gemini.rs         // Gemini：单步流式、SSE 解析、interaction 文本解析、base 规整、模型排序
  http.rs           // http_client、状态检查、reqwest 错误映射
  models_list.rs    // 模型列表请求与解析
```

具体切分以可读为准，由实施者决定，但 `text` / `prompts` / 各服务商 / 传输层要分开。现有公有函数签名保持不变；`lib.rs` 外部对 `pipeline::xxx` 的调用路径如有变化同步更新。

`storage.rs`、`audio.rs`、`models.rs`、`styles.rs`、`style_select.rs`、`updater/` 其余部分：第二期只做必要的跟随调整，不主动拆分（目前大小合理）。

### 第三期：前端

- **平台信息**：`BootstrapState` 增加 `platform: "windows" | "macos"`（Rust 侧 `models.rs` 用枚举，serde 小写；`types.ts` 同步）。浏览器预览的 mock 返回 `"windows"`。这是给前端的运行时信息，不写入配置文件。
- **`tauri.ts` 拆分**：变成目录 `src/lib/tauri/`：
  - `index.ts`：对外导出（保证现有 `@/lib/tauri` 的导入路径不变）。
  - `bridge.ts`：真实的 `invoke` / 事件监听封装。
  - `mock.ts`：浏览器预览用的内存 mock（`BootstrapState`、图标等）。
  - `isTauriRuntime()` 的门控语义不变。
  - `TitleBar.tsx`、`InstallerApp.tsx` 现在直接 import `@tauri-apps`，改为通过 `src/lib/tauri/`（或安装器自己的桥接文件）调用。
- **热键按键映射**：`src/lib/providers.ts` 里的 `codeToVkAndLabel`、`keyBelongsToHotkey` 等键码映射不属于 providers，移到 `src/lib/platform/keymap.windows.ts`；新增 `keymap.macos.ts` 空实现（不认识任何键，返回 `null`）；`src/lib/platform/index.ts` 根据 bootstrap 的 `platform` 选用。`HotkeyPicker` 只依赖这个入口。相关测试同步移动。
- **标题栏**：`TitleBar` 内的窗口控制按钮抽成 Windows 版；macOS 版留空（将来用系统红绿灯按钮），根据 `platform` 选择。当前在 Windows 上渲染结果必须完全不变。
- **拆大组件**：`SettingsView.tsx`、`OverlayApp.tsx`、`ThemeHeroStep.tsx` 按界面分区拆成子组件 / hook，放在 `src/components/settings/`、`src/overlay/` 这类按功能分的目录里。`App.tsx` 若有明显独立的状态逻辑（事件订阅、引导流程判断）可抽成 hook。拆分只搬结构，不改样式、文案和交互。其他组件不做硬性要求。

### 验证

- 每个 commit：上面"约束"里的全部测试通过。
- 每期结束：`pnpm tauri dev` 手动走一遍核心路径（主要由用户执行）：热键开始/停止听写 → 浮窗动画 → 转写 + 润色 → 粘贴到前台应用；数字键切风格；Esc 取消；按应用规则；托盘切风格；设置保存；历史重试。第三期额外用 `web` 预览（`?onboarding`、`?whatsnew`）确认界面无变化。
- 三期全部结束：跑一次 `pnpm build:installer`，确认安装器能打包、安装、卸载。

## 留给实施者的

- 各文件、模块的最终命名和切分粒度（上面的目录树是建议；"按能力分组"、"macOS 实现不加 cfg"、"业务代码不出现 cfg(windows)"是硬性的）。
- 热键控制器用关联类型还是独立 trait。
- 第二期 `dictation` 内部怎么分文件。
- 前端大组件的具体拆法。
- commit 的划分（建议每个能力 / 每个被拆的文件一个 commit，便于回看）。
