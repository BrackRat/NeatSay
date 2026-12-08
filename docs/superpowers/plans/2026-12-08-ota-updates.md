# OTA 自动更新与版本发布 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** NeatSay 能检查、下载、校验并在闲置时自我替换更新，更新后展示日志；配套一条命令完成版本推算、日志、构建、签名和上传到 Cloudflare R2。

**Architecture:** 发版端是 Node 脚本（`scripts/release/*`），从 Conventional Commits 推算版本、从 `changelog/*.md` 重建并用 Ed25519 签名 `releases.json`，经 wrangler 上传 R2（`dl.neatsay.app`）。客户端新增 Rust 模块 `src-tauri/src/updater/`：验签清单 → 下载 Brotli payload → sha256 校验 → 闲置时改名替换自身 exe → `--wait-pid` 重启。前端新增"关于"页、品牌区版本号与小红点、更新后日志弹窗。

**Tech Stack:** Rust（Tauri 2、`ed25519-dalek` 2、`sha2` 0.10、`semver` 1、`brotli-decompressor` 6、`windows-sys` 0.59），React 19 + TypeScript，Node 24（`node:crypto` Ed25519、`node file.test.mjs` 纯 assert 测试），wrangler（devDependency）。

**Spec:** `docs/superpowers/specs/2026-12-08-ota-updates-design.md`

## Global Constraints

- 版本号格式 `主.次.修订`（SemVer），tag `vX.Y.Z`；版本号位置共 5 处：`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`、`src-installer/Cargo.toml`、`src-installer/tauri.conf.json`（外加两个 `Cargo.lock`）。
- 版本推算：`BREAKING CHANGE:`（正文）或 `type!:` → 主；有 `feat:` → 次（修订归零）；否则 → 修订。合并提交不计入。
- 分发域名 `https://dl.neatsay.app`；R2 桶 `neatsay-releases`；路径与缓存：`/releases.json`、`/releases.json.sig` → `max-age=300`；`/v/<version>/neatsay.exe.br`、`/v/<version>/NeatSay_<version>_x64-setup.exe` → `public, max-age=31536000, immutable`；`/NeatSay_x64-setup.exe` → `max-age=300`。
- 上传顺序：先 payload 和安装包，最后 `.sig`，再 `releases.json`。
- 签名：Ed25519，对 `releases.json` 原始字节签名，`.sig` 内容为 Base64。私钥 `%USERPROFILE%\.neatsay\release-signing.key`（PKCS#8 PEM），仓库外；公钥（32 字节原始公钥的 Base64）写入 `src-tauri/src/updater/public_key.txt`。
- payload 格式：8 字节小端原始长度 + Brotli 数据（与 `scripts/build-installer.mjs` 一致）。
- 客户端：启动后 60 秒首次检查，之后每 6 小时；闲置阈值 5 分钟（300 000 ms）；每 60 秒评估一次是否应用；连续失败 3 次后停止自动应用；`--wait-pid` 最多等 10 秒。
- 清单地址默认 `https://dl.neatsay.app/releases.json`，环境变量 `NEATSAY_UPDATE_URL` 覆盖（`.sig` 地址 = 清单地址 + `.sig`）。验签失败时附 `?t=<unix 毫秒>` 重取一次。
- 下载目录：`app_local_data_dir()/updates/`。
- `AppConfig` 新字段：`auto_update: bool`（serde 默认 `true`）、`last_seen_version: String`（默认空）。
- UI：不加说明性小字/副标题；不设置自定义 `cursor`（沿用现有 `cursor-default` 写法）。UI 文案中文。
- 关闭自动更新时：仍检查（为了小红点），不下载、不自动应用。

## Review Focus

1. **离线或 DNS 失败**（用户开机时没网）：后台检查静默失败、不弹任何东西、不崩溃，下个周期重试；只有"关于"页手动检查才显示错误。→ Task 5 测试 `check_failure_is_silent_when_background`。
2. **被篡改的清单或更新包**（错误签名、错公钥、sha256 不符、大小不符）：一律拒绝，不落地、不执行。→ Task 3 测试。
3. **安装目录含空格或中文**（如 `D:\我的 软件\NeatSay`）：替换与重启参数都要正确。→ Task 6 测试 `swap_exe_handles_unicode_and_spaces`。
4. **判断可以更新后、真正替换前用户开始听写**：替换前必须立刻再检查一次忙碌状态，不能重启。→ Task 6 测试 `should_auto_apply` 的 busy 用例 + 替换前二次检查的步骤。
5. **跨版本更新**（0.2.0 直接到 0.4.0）与**格式异常的版本号**（`"1.2"`、空串）：弹窗列出 0.3.0 和 0.4.0 两个版本的日志；异常版本号不 panic、视为不更新。→ Task 3 测试 `notes_between_spans_skipped_versions`、`is_newer_rejects_malformed`。

---

### Task 0: 分支与已有文档

**Files:** `CLAUDE.md`、`docs/superpowers/specs/2026-12-08-ota-updates-design.md`、本计划

- [ ] **Step 1:** 从 `main` 建分支：`git switch -c feat/ota-updates main`（未跟踪的文档会随工作区带过来）。
- [ ] **Step 2: Commit**

```bash
git add CLAUDE.md docs/superpowers/specs/2026-12-08-ota-updates-design.md docs/superpowers/plans/2026-12-08-ota-updates.md
git commit -m "docs: add CLAUDE.md and OTA update design/plan"
```

---

### Task 1: 发版纯函数——版本推算、版本号写入、日志解析、清单构建

**Files:**
- Create: `scripts/release/version.mjs`、`scripts/release/changelog.mjs`
- Test: `scripts/release/version.test.mjs`、`scripts/release/changelog.test.mjs`

**Interfaces:**
- Produces（`version.mjs`）：
  - `parseSemver(s: string): [number, number, number] | null`
  - `compareSemver(a: string, b: string): number`（-1/0/1；非法版本抛错）
  - `classifyCommit(subject: string, body: string): { type: string, breaking: boolean }`（不匹配 `type(scope)?!?:` 的 type 为 `"other"`）
  - `bumpLevel(commits: {subject, body}[]): "major" | "minor" | "patch"`（空数组抛 `"没有新提交"`）
  - `nextVersion(current: string, level): string`
  - `VERSION_FILES: string[]`（上述 5 个相对路径）
  - `setVersionInFiles(root: string, version: string): void`（JSON 文件改顶层 `version`，Cargo.toml 只改 `[package]` 段的 `version = "…"`，保留其余格式）
- Produces（`changelog.mjs`）：
  - `DRAFT_MARKER = "<!-- draft -->"`
  - `draftFromCommits(commits: {subject, body}[]): string` — `feat`→`## 新增`，`fix`→`## 修复`，`perf`→`## 改进`；其他类型不进草稿；条目为去掉 `type(scope):` 前缀后的标题；首行是 `DRAFT_MARKER`
  - `parseChangelog(md: string): { new: string[], improved: string[], fixed: string[] }`（含 `DRAFT_MARKER` 或零条目时抛错；未知小节标题抛错）
  - `buildManifest(notesByVersion: Map<string, Notes>, existing: Manifest | null, current: { version, date, payload: { url, size, sha256 } }): Manifest` — releases 按版本降序；每个版本的 `date`/`payload` 取自 `current`（版本相同时）或 `existing` 中同版本条目；两者都没有则抛错；`latest = current.version`；`schema: 1`

- [ ] **Step 1: 写失败测试 `version.test.mjs`**（与 `src/lib/*.test.ts` 同风格：本地 `assert(cond, msg)`，最后打印 `version.test.mjs: all checks passed`）。断言：
  - `bumpLevel([{subject:"fix: a",body:""}]) === "patch"`
  - `bumpLevel([{subject:"fix: a",body:""},{subject:"feat(ui): b",body:""}]) === "minor"`
  - `bumpLevel([{subject:"feat!: drop old config",body:""}]) === "major"`
  - `bumpLevel([{subject:"fix: x",body:"BREAKING CHANGE: y"}]) === "major"`
  - `bumpLevel([{subject:"chore: deps",body:""}]) === "patch"`
  - `bumpLevel([])` 抛错
  - `nextVersion("0.3.7","minor") === "0.4.0"`、`nextVersion("0.3.7","major") === "1.0.0"`、`nextVersion("0.3.7","patch") === "0.3.8"`
  - `compareSemver("0.10.0","0.9.9") === 1`；`parseSemver("1.2") === null`
  - `setVersionInFiles`：在临时目录放 5 个最小样例文件（Cargo.toml 含 `[package]` 与 `[dependencies] tauri = { version = "2" }`），写入 `"1.2.3"` 后 package 版本变、依赖的 `version = "2"` 不变。
- [ ] **Step 2:** `node scripts/release/version.test.mjs` → FAIL（模块不存在）。
- [ ] **Step 3:** 实现 `version.mjs`。
- [ ] **Step 4:** `node scripts/release/version.test.mjs` → `all checks passed`。
- [ ] **Step 5: 写失败测试 `changelog.test.mjs`**。断言：
  - `draftFromCommits([{subject:"feat(styles): 支持拖拽排序",body:""},{subject:"fix: 修复托盘菜单",body:""},{subject:"chore: bump",body:""}])` 以 `DRAFT_MARKER` 开头，含 `## 新增\n- 支持拖拽排序` 和 `## 修复\n- 修复托盘菜单`，不含 `bump`
  - `parseChangelog("## 新增\n- A\n## 修复\n- B\n")` 深等于 `{new:["A"],improved:[],fixed:["B"]}`
  - `parseChangelog` 对草稿、空内容、`## 其他` 小节都抛错
  - `buildManifest`：notes 有 `0.2.0`、`0.3.0`，existing 有 `0.2.0` 的条目，current 为 `0.3.0` → `releases[0].version === "0.3.0"`，`releases[1].payload` 等于 existing 中的，`latest === "0.3.0"`；若 notes 里多一个从未发布的 `0.2.5` → 抛错
- [ ] **Step 6:** 运行 → FAIL；**Step 7:** 实现 `changelog.mjs`；**Step 8:** 运行 → PASS。
- [ ] **Step 9: Commit** `feat(release): add version bump and changelog helpers`

---

### Task 2: 发版命令 `pnpm release`（keygen / prepare / publish）

**Files:**
- Create: `scripts/release.mjs`、`scripts/release/sign.mjs`、`scripts/release/sign.test.mjs`、`changelog/.gitkeep`、`src-tauri/src/updater/public_key.txt`（先为空文件）
- Modify: `package.json`（`"release": "node scripts/release.mjs"`，devDependency `wrangler`）

**Interfaces:**
- Consumes: Task 1 全部导出。
- Produces（`sign.mjs`）：
  - `KEY_PATH`：环境变量 `NEATSAY_SIGNING_KEY` 若设置则用它（仅供 Task 9 用临时密钥测试），否则 `path.join(os.homedir(), ".neatsay", "release-signing.key")`
  - `generateKeyPair(): { privatePem: string, publicRawB64: string }`
  - `signBytes(privatePem: string, bytes: Buffer): string`（Base64）
  - `verifyBytes(publicRawB64: string, bytes: Buffer, sigB64: string): boolean`（测试与 Rust 对拍用）
- Produces：`src-tauri/src/updater/public_key.txt` 的格式——单行 Base64、32 字节原始公钥；空文件表示"未配置"。

子命令行为（按规格第 5 节）：

- `keygen`：`KEY_PATH` 已存在则报错退出；否则生成，写私钥（创建目录），把公钥写入 `public_key.txt`，打印"请离线备份私钥：<路径>"。
- `prepare [--major|--minor|--patch|--version x.y.z] [--dry-run]`：检查工作区干净（`git status --porcelain` 为空）且分支为 `main`；最近 tag 用 `git describe --tags --abbrev=0 --match "v*"`，没有 tag 时必须给 `--version`；提交用 `git log <tag>..HEAD --no-merges --format=%s%x1f%b%x1e`（无 tag 时取全部历史）；`setVersionInFiles`；对两个 crate 跑 `cargo update --workspace --manifest-path <crate>/Cargo.toml`；写 `changelog/<version>.md` 草稿；打印下一步提示。`--dry-run` 只打印推算出的版本与草稿内容。
- `publish [--dry-run]`：从 `src-tauri/tauri.conf.json` 读版本；`parseChangelog(changelog/<version>.md)`；`public_key.txt` 为空或 `KEY_PATH` 不存在 → 报错；`git add` 5 个版本文件、两个 `Cargo.lock` 与 `changelog/<version>.md`，提交 `chore(release): v<version>`，`git tag v<version>`；`node scripts/build-installer.mjs`；读 `src-installer/payload/neatsay.exe.br` 算 size 与 sha256；GET 线上 `https://dl.neatsay.app/releases.json`（404 视为 `null`）；`buildManifest` → 写 `dist-release/releases.json`（2 空格缩进）与 `.sig`；用 `verifyBytes` 自检；按 Global Constraints 的路径、`--cache-control`、`--content-type` 依序 `pnpm exec wrangler r2 object put neatsay-releases/<key> --file <f> --remote`；最后 `git push origin main --follow-tags`。`--dry-run` 做到写出 `dist-release/` 为止（不 commit、不 tag、不构建，payload 用现有文件），不上传不推送。
- 把 `dist-release/` 加进 `.gitignore`。

- [ ] **Step 1: 写失败测试 `sign.test.mjs`**：`generateKeyPair` 的 `publicRawB64` 解码后长度 32；`verifyBytes(pub, b, signBytes(priv, b)) === true`；改 1 字节后为 `false`；另一对密钥的公钥验证为 `false`。另外把一组固定向量（固定 PEM 私钥、消息 `"neatsay"`、得到的签名和公钥 Base64）打印出来，**复制进 Task 3 的 Rust 测试**，保证两端互通。
- [ ] **Step 2:** 运行 → FAIL；**Step 3:** 实现 `sign.mjs`（`crypto.generateKeyPairSync("ed25519")`，公钥导出 `format:"jwk"` 取 `x` 转标准 Base64）；**Step 4:** 运行 → PASS。
- [ ] **Step 5:** 实现 `scripts/release.mjs` 三个子命令。
- [ ] **Step 6: 验证** `pnpm release prepare --version 0.2.0 --dry-run` 打印 `0.2.0` 和含 `## 新增` 的草稿，且 `git status --porcelain` 仍为空（除本任务改动外）；在没有 `KEY_PATH` 的情况下 `pnpm release publish --dry-run` 报"找不到签名私钥"。
- [ ] **Step 7: Commit** `feat(release): add release command with signing and R2 upload`

---

### Task 3: Rust 更新核心（纯逻辑）

**Files:**
- Create: `src-tauri/src/updater/mod.rs`（此任务只声明子模块与 `pub fn public_key() -> Option<[u8; 32]>`）、`src-tauri/src/updater/manifest.rs`、`src-tauri/src/updater/payload.rs`
- Modify: `src-tauri/Cargo.toml`（`ed25519-dalek = "2"`、`sha2 = "0.10"`、`semver = "1"`、`brotli-decompressor = "6"`）、`src-tauri/src/lib.rs`（`mod updater;`）

**Interfaces:**
- Produces（`manifest.rs`）：
  ```rust
  #[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
  pub struct Manifest { pub schema: u32, pub latest: String, pub releases: Vec<Release> }
  pub struct Release { pub version: String, pub date: String, pub notes: ReleaseNotes, pub payload: PayloadInfo }
  pub struct ReleaseNotes { #[serde(default)] pub new: Vec<String>, #[serde(default)] pub improved: Vec<String>, #[serde(default)] pub fixed: Vec<String> }
  pub struct PayloadInfo { pub url: String, pub size: u64, pub sha256: String }
  pub fn verify_manifest(bytes: &[u8], sig_b64: &str, pubkey: &[u8; 32]) -> Result<Manifest, String>;
  pub fn is_newer(candidate: &str, current: &str) -> bool; // 任一方非法 → false
  pub fn latest_release(m: &Manifest) -> Option<&Release>;  // 按 m.latest 查找
  pub fn notes_between(m: &Manifest, from_exclusive: &str, to_inclusive: &str) -> Vec<Release>; // 降序
  ```
  （上述 struct 都派生 `Debug, Clone, Serialize, Deserialize, PartialEq`；序列化字段名与 JSON 一致，前端直接复用。）
- Produces（`payload.rs`）：`pub fn verify_and_decode(br: &[u8], info: &PayloadInfo) -> Result<Vec<u8>, String>` —— 先比 `br.len() == info.size`，再比 sha256（hex 小写，忽略大小写），再用 `install_ops::parse_payload_header` 取原始长度并 Brotli 解压，解压后长度须等于头部长度。
- Produces（`mod.rs`）：`pub fn public_key() -> Option<[u8; 32]>`，读 `include_str!("public_key.txt")`，trim 后为空或解码失败 → `None`。

- [ ] **Step 1: 写失败测试**（`manifest.rs`、`payload.rs` 内 `#[cfg(test)]`）：
  - `verify_manifest_accepts_node_signature`：用 Task 2 Step 1 的固定向量（公钥 + 对一段固定 JSON 的签名）验证通过并解析出 `latest`
  - `verify_manifest_rejects_tampered`（JSON 改 1 字节）、`verify_manifest_rejects_wrong_key`、`verify_manifest_rejects_bad_base64`
  - `is_newer("0.10.0","0.9.0")`、`!is_newer("0.2.0","0.2.0")`、`is_newer_rejects_malformed`：`!is_newer("1.2","0.1.0")`、`!is_newer("","0.1.0")`
  - `notes_between_spans_skipped_versions`：releases 为 0.4.0/0.3.0/0.2.0，`notes_between(m,"0.2.0","0.4.0")` 的版本为 `["0.4.0","0.3.0"]`
  - `payload_roundtrip`（不引入压缩依赖）：测试里放一段已知 Brotli 字节常量（Node `zlib.brotliCompressSync(Buffer.from("hello neatsay"))` 的输出，作为常量写进测试）加 8 字节头，`verify_and_decode` 得到 `b"hello neatsay"`
  - `payload_rejects_sha_mismatch`、`payload_rejects_size_mismatch`
- [ ] **Step 2:** `cargo test --manifest-path src-tauri/Cargo.toml updater` → FAIL（编译失败）。
- [ ] **Step 3:** 实现 `manifest.rs`、`payload.rs`、`mod.rs::public_key`。
- [ ] **Step 4:** 同命令 → PASS。
- [ ] **Step 5: Commit** `feat(updater): manifest verification and payload decoding`

---

### Task 4: 配置字段与"新版本"检测

**Files:**
- Modify: `src-tauri/src/models.rs`（`AppConfig` 加 `auto_update`、`last_seen_version`，`Default` 同步）、`src-tauri/src/updater/mod.rs`、`src/lib/types.ts`、`src/lib/tauri.ts`（mock 默认值）

**Interfaces:**
- Produces（`updater/mod.rs`）：`pub fn whats_new_from(last_seen: &str, current: &str) -> (Option<String>, bool)` —— 返回（需要展示的"起始旧版本"，是否需要把 `last_seen_version` 写回为 `current`）。规则：空 → `(None, true)`；`is_newer(current, last_seen)` → `(Some(last_seen), true)`；相等 → `(None, false)`；`last_seen` 更新或非法 → `(None, true)`。
- Produces（TS `types.ts`）：`AppConfig.auto_update: boolean`、`AppConfig.last_seen_version: string`。

- [ ] **Step 1: 失败测试** `whats_new_tests`：上面四种情况各一条；以及 `config_defaults_auto_update_on`：`toml::from_str` 一份不含新字段的旧配置，`auto_update == true` 且 `last_seen_version == ""`。
- [ ] **Step 2:** `cargo test --manifest-path src-tauri/Cargo.toml whats_new` → FAIL。
- [ ] **Step 3:** 实现（`auto_update` 用 `#[serde(default = "default_true")]`）。TS 类型与 mock 补字段（mock：`auto_update: true`、`last_seen_version: "0.1.0"`）。
- [ ] **Step 4:** Rust 测试 PASS；`pnpm build` 无错误。
- [ ] **Step 5: Commit** `feat(updater): add auto_update and last_seen_version config`

---

### Task 5: 更新运行时——检查、下载、状态、命令、事件

**Files:**
- Create: `src-tauri/src/updater/runtime.rs`
- Modify: `src-tauri/src/updater/mod.rs`、`src-tauri/src/lib.rs`（`setup` 中 `app.manage(UpdaterState)`、启动循环；启动时调用 `whats_new_from` 并按需写回配置；注册命令）

**Interfaces:**
- Consumes: Task 3 全部；Task 4 `whats_new_from`。
- Produces：
  ```rust
  #[derive(Clone, Copy, Serialize, PartialEq, Debug)] #[serde(rename_all = "snake_case")]
  pub enum UpdatePhase { Idle, Checking, Available, Downloading, Ready, Error }
  #[derive(Clone, Serialize, Debug)]
  pub struct UpdateStatus {
      pub current_version: String,          // env!("CARGO_PKG_VERSION")
      pub latest_version: Option<String>,   // 仅当比当前新时为 Some
      pub phase: UpdatePhase,
      pub progress: Option<u8>,             // Downloading 时 0..=100
      pub error: Option<String>,
      pub whats_new_from: Option<String>,
  }
  pub struct UpdaterState { /* Mutex<UpdateStatus>, Mutex<Option<Manifest>>, ready_exe: Mutex<Option<PathBuf>>, failures: AtomicU32 */ }
  pub fn manifest_url() -> String;  // NEATSAY_UPDATE_URL 或默认
  pub fn spawn_update_loop(app: AppHandle);
  pub async fn check_now(app: &AppHandle, user_initiated: bool) -> UpdateStatus;
  pub async fn download_latest(app: &AppHandle) -> Result<PathBuf, String>; // 返回解压后的 exe 路径
  ```
  命令（加入 `invoke_handler`）：`get_update_status() -> UpdateStatus`、`check_for_updates() -> UpdateStatus`（`user_initiated = true`）、`install_update_now() -> Result<(), String>`（下载如未就绪 → 调 Task 6 的 `apply_update(app, relaunch_visible)`）、`get_release_notes() -> Vec<Release>`（来自内存或磁盘缓存清单）、`ack_whats_new()`（清空 `whats_new_from`）。
  事件：`update-status`，payload 为 `UpdateStatus`，每次状态变化时发出。
- 缓存：验签成功后把清单原文和签名存到 `app_local_data_dir()/updates/releases.json(.sig)`；启动时若存在且验签通过就载入（离线也能显示历史日志和弹窗）。
- `public_key()` 为 `None` 时：不发网络请求，`check_now` 返回 `phase = Error, error = Some("更新未配置")`（后台调用时 phase 保持 Idle）。
- 下载：`reqwest` 流式读取，按 ≥1% 变化发进度；写 `updates/<version>.br` → `verify_and_decode` → 写 `updates/<version>.exe`；失败删掉两个文件。已有就绪的同版本 exe 不重复下载。
- 后台循环：`sleep(60s)` → 循环 { `check_now(false)`；若有新版本且 `config.auto_update` → `download_latest`；`sleep(6h)` }。下载/检查失败只记日志（复用 `log_hotkey` 的同类写法或 `eprintln!`），后台不把 phase 置为 Error。

- [ ] **Step 1: 失败测试**（`runtime.rs` 纯函数部分）：
  - `fn status_after_check(current: &str, m: &Manifest) -> (Option<String>, UpdatePhase)`：有更新 → `(Some(latest), Available)`；无 → `(None, Idle)`
  - `fn background_error_phase(prev: UpdatePhase, user_initiated: bool) -> UpdatePhase`：`check_failure_is_silent_when_background` —— `user_initiated = false` 时返回 `prev`（`Checking` 时回到 `Idle`），`true` 时返回 `Error`
  - `manifest_url_honors_env`：设置 `NEATSAY_UPDATE_URL` 后返回该值（测试结束恢复）
- [ ] **Step 2:** `cargo test --manifest-path src-tauri/Cargo.toml updater::runtime` → FAIL。
- [ ] **Step 3:** 实现 runtime 与命令注册、`setup` 接线。
- [ ] **Step 4:** 测试 PASS；`cargo build --manifest-path src-tauri/Cargo.toml` 通过。
- [ ] **Step 5: Commit** `feat(updater): background check, download and status events`

---

### Task 6: 应用更新——闲置判断、替换 exe、重启与清理

**Files:**
- Create: `src-tauri/src/updater/apply.rs`
- Modify: `src-tauri/src/platform/windows.rs` 与 `platform/mod.rs`（`pub fn system_idle_ms() -> u64` 用 `GetLastInputInfo`/`GetTickCount`；`pub fn wait_for_pid_exit(pid: u32, timeout_ms: u32)` 用 `OpenProcess(SYNCHRONIZE)` + `WaitForSingleObject`；非 Windows stub 分别返回 `0` / 空操作）、`src-tauri/src/install_ops.rs`（`pub fn update_registry_version(version: &str, exe_bytes: u64) -> Result<(), String>`：仅当卸载项存在时更新 `DisplayVersion`、`EstimatedSize`）、`src-tauri/src/lib.rs`（`run()` 开头处理 `--wait-pid`；setup 末尾清理；runtime 循环加 60 秒的应用检查）

**Interfaces:**
- Consumes: Task 5 `UpdaterState.ready_exe`、`failures`。
- Produces：
  ```rust
  pub struct ApplyConditions { pub auto_update: bool, pub busy: bool, pub main_visible: bool, pub idle_ms: u64, pub failures: u32 }
  pub fn should_auto_apply(c: &ApplyConditions, idle_threshold_ms: u64) -> bool; // auto_update && !busy && !main_visible && idle_ms >= idle_threshold_ms && failures < 3
  pub fn idle_threshold_ms() -> u64; // 300_000；仅 debug 构建下读取环境变量 NEATSAY_UPDATE_IDLE_MS 覆盖（Task 9 用）
  pub fn swap_exe(current_exe: &Path, new_exe: &Path) -> Result<(), String>;
  pub fn parse_wait_pid<I: IntoIterator<Item = S>, S: AsRef<str>>(args: I) -> Option<u32>;
  pub fn cleanup_after_update(current_exe: &Path, updates_dir: &Path, current_version: &str);
  pub fn apply_update(app: &AppHandle, relaunch_visible: bool) -> Result<(), String>;
  ```
- `swap_exe`：`<exe>.old` 已存在先删；`rename(current, <exe>.old)`；`copy(new, current)`；复制失败则删掉不完整的 `current` 并 `rename(.old, current)` 还原，返回错误。
- `apply_update`：**在函数开头再取一次 `is_recording || is_processing`，为真则返回 `Err("busy")` 不计失败**；`swap_exe` → `update_registry_version` → 用 `Command::new(current_exe)` 启动，参数 `["--wait-pid", <本进程 pid>]`，`relaunch_visible == false` 时再加 `"--silent"` → `app.exit(0)`。失败时 `failures += 1`。
- `run()`：在 `--uninstall` 判断之后、`tauri::Builder` 之前：`if let Some(pid) = parse_wait_pid(std::env::args()) { platform::wait_for_pid_exit(pid, 10_000) }`。
- setup 末尾（托盘建好后）：`cleanup_after_update` —— 删 `<exe>.old`，删 `updates/` 下除 `releases.json(.sig)` 外、文件名版本 ≤ 当前版本的 `.br`/`.exe`。
- 应用检查循环（60 秒）：`main_visible` 取 `get_webview_window("main").is_visible() && !is_minimized()`；`busy` 取 `is_recording || is_processing`；条件满足且 `ready_exe` 为 Some → `apply_update(app, false)`。

- [ ] **Step 1: 失败测试**：
  - `should_auto_apply`（阈值传 300_000）：全满足 → true；`auto_update=false`、`busy=true`、`main_visible=true`、`idle_ms=299_999`、`failures=3` 各自 → false
  - `parse_wait_pid(["neatsay.exe","--wait-pid","1234","--silent"]) == Some(1234)`；缺值或非数字 → None
  - `swap_exe_handles_unicode_and_spaces`：临时目录下建 `我的 软件/neatsay.exe`（内容 "old"）与新文件（内容 "new"），调用后 `neatsay.exe` 内容为 "new"、`neatsay.exe.old` 内容为 "old"；再调用一次（`.old` 已存在）仍成功
  - `swap_exe_restores_on_copy_failure`：`new_exe` 指向不存在的路径 → 返回 Err，`neatsay.exe` 内容仍为 "old"，无 `.old` 残留
  - `cleanup_removes_old_and_applied`：`.old` 被删；`updates/0.2.0.exe`（当前 0.2.0）被删，`updates/0.3.0.exe` 和 `releases.json` 保留
- [ ] **Step 2:** `cargo test --manifest-path src-tauri/Cargo.toml updater::apply` → FAIL。
- [ ] **Step 3:** 实现 `apply.rs`、platform 函数、`install_ops::update_registry_version`、`run()` 与 setup 接线。
- [ ] **Step 4:** 测试 PASS；`cargo build --manifest-path src-tauri/Cargo.toml` 与 `cargo build --manifest-path src-installer/Cargo.toml`（需已有 payload；没有就跳过并说明）通过。
- [ ] **Step 5: Commit** `feat(updater): apply update when idle and relaunch`

---

### Task 7: 卸载清理

**Files:** Modify `src-tauri/src/install_ops.rs`（`perform_uninstall`、`schedule_self_delete`）

- [ ] **Step 1: 失败测试** `uninstall_paths_include_update_leftovers`：抽出 `pub fn uninstall_file_targets(inst_dir: &Path) -> Vec<PathBuf>`，断言包含 `neatsay.exe`、`neatsay.exe.old`、`uninstall.exe`。
- [ ] **Step 2:** 运行 → FAIL。
- [ ] **Step 3:** 实现：`perform_uninstall`（非自删分支）删除 `uninstall_file_targets` 中所有存在的文件；不论 `delete_data`，都删除 `app_data_dirs().1/updates`；`schedule_self_delete` 的 `del` 命令覆盖同一列表，并追加 `rmdir /S /Q "<local>\updates"`。
- [ ] **Step 4:** `cargo test --manifest-path src-tauri/Cargo.toml uninstall_paths` → PASS。
- [ ] **Step 5: Commit** `fix(uninstall): remove update leftovers`

---

### Task 8: 前端——关于页、版本号与小红点、更新后弹窗

**Files:**
- Create: `src/lib/updateStatus.ts`、`src/lib/updateStatus.test.ts`、`src/components/AboutView.tsx`、`src/components/WhatsNewDialog.tsx`
- Modify: `src/lib/types.ts`（`UpdatePhase`、`UpdateStatus`、`Release`、`ReleaseNotes`，字段与 Task 3/5 的 Rust 一致）、`src/lib/tauri.ts`（`getUpdateStatus`、`checkForUpdates`、`installUpdateNow`、`getReleaseNotes`、`ackWhatsNew` 及浏览器 mock：当前 `0.1.0`、最新 `0.2.0`、phase `available`、两条示例版本日志）、`src/App.tsx`

**Interfaces:**
- Consumes: Task 5 的命令与 `update-status` 事件。
- Produces（`updateStatus.ts`）：
  - `hasUpdateBadge(s: UpdateStatus | null): boolean` — `latest_version !== null` 且 phase 为 `available | downloading | ready`
  - `statusLine(s: UpdateStatus): string` — `idle`→`已是最新版本`；`checking`→`正在检查…`；`available`→`发现新版本 ${v}`；`downloading`→`正在下载 ${p}%`；`ready`→`已就绪，将在闲置时更新`；`error`→`检查失败：${error}`
  - `primaryAction(s: UpdateStatus): "check" | "install" | null` — `available`/`ready`→`install`；`downloading`/`checking`→`null`；其他→`check`
  - `notesSections(n: ReleaseNotes): { title: string, items: string[] }[]` — 顺序 `新增`、`改进`、`修复`，空小节省略

UI 要求：
- 品牌区（`App.tsx` 中 `BrandMark` + "NeatSay" 那一行）：在 "NeatSay" 右侧加一个 `button`，文字为 `current_version`（`text-[11px] text-ink-3`），点击 `setTab("about")`；`hasUpdateBadge` 为真时右上角一个 `h-1.5 w-1.5 rounded-full bg-err` 圆点。`NavTab` 增加 `"about"`，但不加入 `navItems`。按钮保持 `cursor-default`，不阻断该行的 `data-tauri-drag-region`（按钮自身不带该属性）。
- `AboutView`：版本号（大字）+ `statusLine` + 主按钮（`检查更新` / `立即更新`，`primaryAction` 为 null 时禁用）；`自动更新` 开关（复用 `ui/switch`，经 `saveConfig` 保存 `auto_update`）；历史更新日志列表（版本、日期、`notesSections`）。不加任何说明性小字。
- `WhatsNewDialog`：`whats_new_from` 非空时，在主窗口可见（挂载时以及 `window` 的 `focus` 事件）弹出；标题 `已更新到 ${current_version}`；内容为 `whats_new_from`（不含）到当前版本（含）之间各版本的 `notesSections`（前端用 `getReleaseNotes()` 结果过滤，版本比较放在 `updateStatus.ts` 的 `compareVersions(a, b): number`）；拿不到日志时只显示标题；按钮 `知道了` → `ackWhatsNew()`。视觉沿用 `TypingGameDialog` 的对话框写法。
- 监听 `update-status` 事件实时刷新状态。

- [ ] **Step 1: 失败测试 `updateStatus.test.ts`**（plain assert，导入用 `./updateStatus.ts`）：`hasUpdateBadge` 对 available/ready 为 true、idle 与 null 为 false；`statusLine` 对 downloading 45 返回 `正在下载 45%`；`primaryAction` 对 downloading 返回 null；`notesSections({new:["A"],improved:[],fixed:["B"]})` 只有 `新增`、`修复` 两节；`compareVersions("0.10.0","0.9.1") === 1`。
- [ ] **Step 2:** `node src/lib/updateStatus.test.ts` → FAIL。
- [ ] **Step 3:** 实现 `updateStatus.ts`。
- [ ] **Step 4:** 测试 PASS。
- [ ] **Step 5:** 实现类型、`tauri.ts` 封装与 mock、`AboutView`、`WhatsNewDialog`、`App.tsx` 接线。
- [ ] **Step 6: 验证**：`pnpm build` 无错误；用预览 `web` 打开，确认品牌区显示 `0.1.0` 和小红点、点击进入关于页、显示 `发现新版本 0.2.0` 与历史日志；mock 中把 `whats_new_from` 设为 `"0.0.9"` 时打开即弹出 `已更新到 0.1.0`，点 `知道了` 消失。截图。
- [ ] **Step 7: Commit** `feat(ui): about page, update badge and what's-new dialog`

---

### Task 9: 端到端验证（本地静态服务器）

**Files:** 无新文件（临时文件放 scratchpad / `dist-release/`）

- [ ] **Step 1:** 设 `NEATSAY_SIGNING_KEY` 为 scratchpad 下的临时路径，运行 `pnpm release keygen` 生成测试密钥（会写入 `public_key.txt`；测试结束改回原值），构建 `0.1.0` 版本，安装并运行。
- [ ] **Step 2:** 把版本临时改为 `0.1.1`、写一份 `changelog/0.1.1.md`，`build-installer` 后手工组装 `dist-release/`（payload + 签名清单，URL 指向 `http://127.0.0.1:8787/...`），用 `pnpm exec vite preview --outDir dist-release --port 8787` 或 `npx serve` 提供。
- [ ] **Step 3:** 以 `NEATSAY_UPDATE_URL=http://127.0.0.1:8787/releases.json` 启动已安装的 0.1.0：确认关于页出现小红点 →（为加速，用 debug 构建并设 `NEATSAY_UPDATE_IDLE_MS=10000`）隐藏主窗口不动 → 进程重启为 0.1.1 → 打开主窗口弹出 `已更新到 0.1.1` → 注册表 `DisplayVersion` 为 `0.1.1` → `neatsay.exe.old` 已删除。
- [ ] **Step 4:** 篡改 `releases.json` 1 字节再检查：关于页手动检查显示 `检查失败：…`，没有下载。
- [ ] **Step 5:** 还原临时改动（版本号、`public_key.txt`、`changelog/0.1.1.md`），确认 `git status` 干净。本任务不产生提交；发现的问题回到对应任务修复。

---

### Task 10: 首次正式密钥与文档

- [ ] **Step 1:** 与用户一起运行 `pnpm release keygen`，提醒其离线备份 `%USERPROFILE%\.neatsay\release-signing.key`；提交 `public_key.txt`。
- [ ] **Step 2:** 在 `CLAUDE.md` 的 Commands 中加入 `pnpm release prepare|publish` 的一行说明与 `changelog/` 的写法要求（面向用户的中文，三个小节）；Architecture 中加一段 `updater/` 的简述。
- [ ] **Step 3: Commit** `chore(release): add signing public key and release docs`

（R2 桶创建、`dl.neatsay.app` 绑定、`wrangler login` 由用户在 Cloudflare 控制台完成；计划执行者只在 Task 10 结尾列出这些步骤。）
