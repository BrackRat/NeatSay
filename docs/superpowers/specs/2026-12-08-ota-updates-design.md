# OTA 自动更新与版本发布 — 设计

日期：2026-12-08

## 意图

NeatSay 即将开始频繁发版，需要：

1. 已安装的 NeatSay 能自己发现新版本，在不打扰用户的时机把自己更新掉，更新后告诉用户变了什么。
2. 安装包和更新包从 `neatsay.app`（Cloudflare 托管 DNS）对全球用户快速分发。
3. 一套有明确含义、不需要手动改版本号的版本管理和发版流程，因为开发节奏快。

## 目标

- 自动更新默认开启，用户可在设置中关闭。
- 后台检查 → 下载 → 校验 → 在合适时机替换 exe 并重启，全程无弹窗打断。
- 更新完成后，用户下次看到主窗口时弹出"已更新到 x.y.z"及本次更新日志。
- 主窗口左上角品牌区（应用图标 + "NeatSay"）右侧有入口进入"关于"页：当前版本、手动检查/立即更新、历史更新日志。
- 有可用新版本时，该入口显示小红点。
- 版本号 `主.次.修订`，由提交记录自动推算；一条命令完成改版本号、生成日志、打 tag、构建、签名、上传。

## 非目标

- 代码签名证书 / SmartScreen（浏览器首次下载安装包时的"未知发布者"提示）。以后再处理。
- CI（GitHub Actions）构建发版。先在本机发版。
- 增量（差分）更新、多渠道（beta/stable）、灰度发布、强制更新。
- 中国大陆专用下载源（用户面向全球）。
- 自动回滚到旧版本（见"失败处理"，只做最基本的保护）。

## 反目标（技术上能用但算失败的情况）

- 用户正在听写、润色或正在操作主窗口时被重启。
- 更新过程中出现任何需要管理员权限的提示（UAC）。
- 未经签名校验的文件被执行。
- 关闭了自动更新的用户仍被静默下载或替换。

## 约束（来自现有代码）

- 程序是单个 `neatsay.exe`（release 约 33 MB），装在用户选择的目录；安装程序的 `validate_install_dir` 已保证该目录无需提权即可写入。注册表只写 HKCU。
- 现有安装包流程（`scripts/build-installer.mjs`）已产出 `src-installer/payload/neatsay.exe.br`：8 字节小端原始长度 + Brotli 数据，约 20 MB。更新包直接复用此格式。安装程序已用 `brotli-decompressor` 解压，主程序可同样使用。
- 版本号目前分散在 `package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`、`src-installer/Cargo.toml`（安装程序用它写注册表 `DisplayVersion`）、`src-installer/tauri.conf.json`。代码里用 `env!("CARGO_PKG_VERSION")` 取版本。
- 已有单实例插件 `tauri_plugin_single_instance`：第二个实例启动时只会唤起第一个，然后退出。重启时新进程必须等旧进程退出后才能初始化。
- 已有 `--autostart` / `--silent` 静默启动参数（`is_silent_launch`）。
- 提交信息已采用 `feat:` / `fix:` 前缀。
- GitHub 仓库是私有的，GitHub Releases 无法匿名下载。
- UI 约定：不加说明性小字；使用原生光标。

## 方案比较

**自我更新机制**

1. **自建：签名的版本清单 + 替换 exe（已选）。** R2 上放 `releases.json`，程序下载 Brotli 压缩的 exe，校验后替换自身。复用现有 payload 格式，不依赖安装程序，历史日志与更新共用同一份数据。
2. Tauri 官方 updater 插件：要求 NSIS/MSI 安装包，与自建安装程序冲突。放弃。
3. 下载完整安装包并静默运行：每次约 46 MB，还需给安装程序加静默模式。放弃。

**版本号自动化**

A. **按 Conventional Commits 推算（已选）。** 有 `feat` 升次版本，仅 `fix` 等升修订号，`BREAKING CHANGE` / `feat!` 升主版本；日志草稿由提交生成，再改写成面向用户的中文。
B. 修订号 = 构建序号：机械，但版本号不反映变化大小。放弃。

**发版位置**：本机 `pnpm release`（已选）；CI 以后再说。

## 设计

### 1. 版本号规则

`主.次.修订`（SemVer）：

- **主**：大改版，或旧配置/数据不再兼容。提交里出现 `BREAKING CHANGE:` 或 `type!:` 时升级。
- **次**：新功能。上个版本以来有 `feat:` 提交时升级，修订号归零。
- **修订**：修复、调整。只有 `fix:` / `perf:` / `refactor:` / `style:` / `chore:` 等时升级。

`0.x` 阶段同样按此规则（不特殊处理）。发版命令接受 `--major` / `--minor` / `--patch` 覆盖推算结果，`--version x.y.z` 直接指定（用于首个正式版本）。

Git tag 为 `vX.Y.Z`，打在发版提交上。

### 2. 分发：Cloudflare R2

- R2 存储桶（如 `neatsay-releases`），绑定自定义域名 `dl.neatsay.app`，走 Cloudflare 缓存。
- 路径：
  - `/releases.json` — 版本清单，`Cache-Control: max-age=300`。
  - `/releases.json.sig` — 清单的 Ed25519 签名（Base64），同样短缓存。
  - `/v/<version>/neatsay.exe.br` — 更新包，`Cache-Control: public, max-age=31536000, immutable`。
  - `/v/<version>/NeatSay_<version>_x64-setup.exe` — 该版本安装包，长缓存。
  - `/NeatSay_x64-setup.exe` — 最新安装包的固定地址（官网下载按钮用），短缓存。
- 费用：R2 下载流量免费；缓存命中不计读请求。预计长期在免费额度内。

### 3. 版本清单 `releases.json`

包含所有历史版本（新的在前），由仓库里的日志文件完整重建：

```json
{
  "schema": 1,
  "latest": "0.3.0",
  "releases": [
    {
      "version": "0.3.0",
      "date": "2026-12-20",
      "notes": {
        "new": ["……"],
        "improved": ["……"],
        "fixed": ["……"]
      },
      "payload": {
        "url": "https://dl.neatsay.app/v/0.3.0/neatsay.exe.br",
        "size": 21096456,
        "sha256": "<压缩包的 sha256，hex>"
      }
    }
  ]
}
```

**签名**：发版脚本用 Ed25519 私钥对 `releases.json` 的原始字节签名，产出 `releases.json.sig`。公钥编译进程序。程序先校验签名，再解析 JSON；更新包靠清单里的 `sha256` 校验。这样一个签名同时保护日志、下载地址和更新包。

**私钥**：存放在仓库外（如 `%USERPROFILE%\.neatsay\release-signing.key`），由 `pnpm release keygen` 生成（见第 5 节），`publish` 找不到私钥时直接报错。私钥需离线备份。私钥丢失 = 已安装的客户端再也无法自动更新，必须在文档里强调。

### 4. 仓库里的更新日志

- 每个版本一个文件：`changelog/<version>.md`，提交进仓库。
- 格式固定，便于解析：

  ```markdown
  ## 新增
  - ……
  ## 改进
  - ……
  ## 修复
  - ……
  ```

  三个小节都可省略，但至少要有一条。映射到清单的 `new` / `improved` / `fixed`。
- 面向普通用户，中文，说"用户感受到了什么"，不写内部实现。

### 5. 发版命令 `pnpm release`

分两步，中间留给人（或 Claude）改写日志：

**`pnpm release keygen`**（只在第一次发版前运行一次）：生成 Ed25519 密钥对，私钥写到仓库外的固定位置，打印公钥。公钥必须先写进代码，之后构建出的 exe 才能校验更新，所以生成密钥不能放在 `publish` 里。已存在私钥时拒绝覆盖。

**`pnpm release prepare [--major|--minor|--patch|--version x.y.z]`**

1. 检查：工作区干净、当前在 `main`。
2. 找到最近的 `v*` tag，读取其后的提交，推算新版本号（无 tag 时要求 `--version`）。
3. 改写所有版本号位置：`package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json`、`src-installer/Cargo.toml`、`src-installer/tauri.conf.json`，并刷新两个 `Cargo.lock`。
4. 生成 `changelog/<version>.md` 草稿：按提交类型分进三个小节，原样列出提交标题（跳过 `Merge pull request` 等合并提交），文件顶部加一行标记 `<!-- draft -->`。
5. 打印下一步提示后退出。

**（人工）** 把草稿改写成面向用户的中文并删除 `<!-- draft -->` 标记。

**`pnpm release publish`**

1. 检查：日志文件存在、无 draft 标记、能解析出至少一条。
2. 提交 `chore(release): vX.Y.Z`（版本号改动 + 日志），打 tag `vX.Y.Z`。
3. 运行现有 `build-installer` 流程，得到 payload 和安装包。
4. 从 `changelog/*.md` 重建完整 `releases.json`（历史版本的 `payload` 信息从当前线上清单沿用），写入新版本条目，签名。
5. 上传顺序：先更新包和安装包，最后 `releases.json.sig` 与 `releases.json`（避免客户端看到清单时文件还没上传完）。上传用 `wrangler r2 object put`（devDependency），需事先 `wrangler login`。
6. 推送提交和 tag 到 `origin`。

脚本放在 `scripts/release.mjs`，与 `build-installer.mjs` 同风格（Node 内置模块，Node 自带 `crypto` 支持 Ed25519）。

### 6. 客户端：检查与下载

新增 Rust 模块 `src-tauri/src/updater.rs`。

- **何时检查**：启动后约 1 分钟一次，之后每 6 小时一次；"关于"页的"检查更新"按钮立即检查。
- **清单地址**：默认 `https://dl.neatsay.app/releases.json`；环境变量 `NEATSAY_UPDATE_URL` 可覆盖，用于端到端测试。由于始终验签，覆盖地址不会带来安全问题。
- **检查**：GET `releases.json` 与 `.sig`，验签（两个文件分别缓存，发版后几分钟内可能拿到新清单配旧签名：验签失败时带 `?t=<时间戳>` 绕过缓存重取一次），比较 `latest` 与当前 `CARGO_PKG_VERSION`（SemVer 比较）。不论是否开启自动更新都会检查——这是小红点的来源。
- **下载**（仅当自动更新开启，或用户在"关于"页点了"立即更新"）：下载到本地（非漫游）应用数据目录 `app_local_data_dir()` 下 `updates/<version>.br`，校验大小与 sha256，解压为 `updates/<version>.exe`，标记为"已就绪"。同一版本只下载一次；失败下次检查时重试。
- 网络失败、验签失败一律静默，只写日志；"关于"页手动检查时才把失败原因显示出来。

### 7. 客户端：何时替换并重启

满足全部条件时应用已就绪的更新：

- 自动更新开启（关闭时即使已有就绪文件也不自动应用，只能在"关于"页手动"立即更新"）；
- 没有在听写、润色或处理录音；
- 主窗口不可见（隐藏在托盘或最小化）；
- 系统空闲（`GetLastInputInfo`）不少于 5 分钟。

每分钟检查一次这些条件。用户在"关于"页点"立即更新"时跳过这些条件，下载完立即替换。

**替换步骤**（旧进程中）：

1. 把当前 exe 改名为 `neatsay.exe.old`（运行中的 exe 允许改名）。
2. 把新 exe 复制到原路径。任一步失败则改回原名并放弃本次更新。
3. 更新注册表 HKCU 卸载项的 `DisplayVersion` 和 `EstimatedSize`。
4. 启动新 exe：`neatsay.exe --silent --wait-pid <旧 PID>`；若是用户点"立即更新"且主窗口可见，则不带 `--silent`，让新版本直接显示主窗口。
5. 旧进程退出。

**新进程启动时**：若带 `--wait-pid`，在初始化 Tauri（含单实例插件）之前等待该 PID 退出（最多约 10 秒）；完成正常启动（setup 成功、托盘建立）后，再删除同目录下的 `neatsay.exe.old` 和 `updates/` 中已应用版本的残留文件。

### 8. 更新后的"新版本"弹窗

- 配置新增 `last_seen_version: String`。
- 启动时：若为空（新安装），直接写入当前版本，不弹窗；若低于当前版本，记下"待展示"，写回当前版本。
- "待展示"时，主窗口下次变为可见时弹出对话框：标题"已更新到 x.y.z"，列出该版本（以及跳过的中间版本）的新增/改进/修复，一个"知道了"按钮。日志内容从缓存的 `releases.json` 读取；读不到时只显示标题。
- 这样也覆盖了用户手动运行新安装包覆盖安装的情况。

### 9. "关于"页与小红点

- 入口：左侧栏顶部品牌区（`BrandMark` + "NeatSay"）右侧，显示版本号文字（如 `0.3.0`），点击进入"关于"页（不在导航列表里占位）。有可用新版本时，版本号旁显示小红点。
- "关于"页内容：
  - 当前版本；状态行（已是最新 / 发现 x.y.z / 下载中 / 已就绪，将在闲置时更新）；按钮"检查更新"或"立即更新"。
  - 开关"自动更新"（即配置 `auto_update`）。
  - 历史更新日志：按版本倒序列出，每个版本显示日期与三类条目。
- 小红点：存在比当前版本新、且尚未应用的版本时显示；应用后消失。
- 遵循 UI 约定：不加说明性小字。

### 10. 配置与前后端接口

- `AppConfig` 新增 `auto_update: bool`（serde 默认 `true`）、`last_seen_version: String`（默认空）。`types.ts` 与浏览器 mock 同步。
- 新命令：`get_update_status`、`check_for_updates`、`install_update_now`、`get_release_notes`、`ack_whats_new`。
- 新事件：`update-status`（状态变化时推送，驱动小红点和"关于"页）。
- 状态：`idle | checking | available{version} | downloading{progress} | ready{version} | error{message}`，附当前版本与最新版本。

### 11. 失败处理

- 替换过程中任何一步失败：恢复原 exe，保留就绪文件，下次满足条件时再试；连续失败 3 次后停止自动应用，仅在"关于"页显示错误。
- 新版本启动崩溃：不做自动回滚（非目标）。`neatsay.exe.old` 只在新版本正常完成启动后才删除，必要时可手动恢复。

### 12. 卸载

现有卸载流程用非递归方式删除安装目录，残留的 `neatsay.exe.old` 会导致目录删不掉。卸载时需一并删除 `neatsay.exe.old` 和本地应用数据目录下的 `updates/`。

### 13. 测试

- Rust 单元测试：SemVer 比较、清单解析、签名校验（正确/篡改/错误公钥）、sha256 校验、payload 头解析、"可否应用"的条件判断（纯函数）。
- TS 测试（`node *.test.ts`）：前端用到的状态/版本格式化逻辑。
- 发版脚本：版本推算与日志解析写成可单独测试的函数，`--dry-run` 不改文件、不上传。
- 端到端手动验证：发布一个测试版本到 R2 上的临时前缀（或本地静态服务器），用旧版本走完 检查 → 下载 → 闲置替换 → 重启 → 弹窗。

## 留给实现者的决定

- 检查间隔、闲置阈值的具体数值（以上为默认建议）。
- 下载进度的上报频率。
- "关于"页与弹窗的具体视觉，沿用现有组件与样式。
- 用 `wrangler` 还是 R2 的 S3 兼容 API 上传（推荐 wrangler，省去管理密钥）。
