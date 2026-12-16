<p align="center">
  <a href="./README.md">English</a> · <strong>简体中文</strong>
</p>

<p align="center">
  <img src="./.github/assets/hero-zh.webp" alt="NeatSay — 不止写字，开口就能办事" width="840" />
</p>

<h1 align="center">NeatSay</h1>

<p align="center">
  <strong>不止写字，开口就能办事。</strong><br />
  简单、质朴、克制的 Windows &amp; macOS AI 语音输入与本机 Agent 入口。
</p>

<p align="center">
  <img alt="Windows 10 | 11 x64" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-FF5A1F?style=flat-square&labelColor=141517" />
  <img alt="macOS 12+ Apple Silicon | Intel" src="https://img.shields.io/badge/macOS-12%2B%20Apple%20Silicon%20%7C%20Intel-FF5A1F?style=flat-square&logo=apple&logoColor=white&labelColor=141517" />
  <a href="https://github.com/BrackRat/NeatSay/releases/latest"><img alt="Latest Release" src="https://img.shields.io/github/v/release/BrackRat/NeatSay?style=flat-square&label=Release&color=FF5A1F&labelColor=141517" /></a>
  <a href="./LICENSE"><img alt="License GPL-3.0-or-later" src="https://img.shields.io/badge/License-GPL--3.0--or--later-FF5A1F?style=flat-square&labelColor=141517" /></a>
  <a href="https://discord.gg/9PUPQpCNf"><img alt="Discord" src="https://img.shields.io/badge/Discord-Join-FF5A1F?style=flat-square&logo=discord&logoColor=white&labelColor=141517" /></a>
  <a href="https://qm.qq.com/q/VDT4g4IZyO"><img alt="QQ Group 1140277330" src="https://img.shields.io/badge/QQ%20Group-1140277330-FF5A1F?style=flat-square&logo=qq&logoColor=white&labelColor=141517" /></a>
</p>

<p align="center">
  <a href="https://neatsay.app"><strong>官网</strong></a> ·
  <a href="https://github.com/BrackRat/NeatSay/releases/latest">下载</a> ·
  <a href="#功能总览">功能总览</a> ·
  <a href="#运行环境与下载">运行环境</a> ·
  <a href="#从源代码构建">源码构建</a> ·
  <a href="#联系我们">社区交流</a>
</p>

<p align="center">
  <a href="https://github.com/BrackRat/NeatSay/releases/latest"><img alt="下载 NeatSay Windows 版" src="./.github/assets/download-win-zh.svg" /></a>
  &nbsp;
  <a href="https://github.com/BrackRat/NeatSay/releases/latest"><img alt="下载 NeatSay macOS 版" src="./.github/assets/download-mac-zh.svg" /></a>
</p>

## 概述

NeatSay 是基于 Rust、Tauri 2 与 React 构建的 Windows 与 macOS 原生 AI 语音输入工具。**说出口的念头（Say），落到屏幕上就已经妥帖整洁（Neat）。** 没有月费订阅，不经过中转服务器，不抢夺窗口焦点，也不弄乱剪贴板。

按下同一个全局热键（Windows 默认 **右 Alt**，macOS 默认 **右 Option**，支持按住说话或按一下切换），NeatSay 会顺应你此刻所处的上下文：

- **在输入框内**：实时流式听写并按所选风格润色，直接落入光标处；
- **选中文字时**：口述修改意图，就地改写或概述替换；
- **非输入区 / 轻点右 Shift**：自动带上屏幕截图与鼠标轨迹，直接交给本机 Coding Agent 动手完成。

<p align="center">
  <img src="./.github/assets/showcase-intro.webp" alt="NeatSay 实时听写实机演示" width="840" />
</p>

## 指着屏幕说，直接交给本机 Agent 去办

很多时候看到屏幕上的内容想顺手查一下，或者有一堆本地文件想批量处理，没必要切回终端或新开网页。用鼠标圈一下屏幕上的任意位置、开口提问或下达指令，NeatSay 会自动带上**屏幕截图、鼠标轨迹与资源管理器 / 访达（Finder）上下文**，经 **ACP（Agent Client Protocol）** 驱动你本机的 **OpenCode、Claude Code、Codex、Antigravity、Pi、Muse Code、Gemini CLI** 或任意自定义 ACP 命令执行。

### 圈选屏幕，开口就问

<p align="center">
  <img src="./.github/assets/showcase-cursor.webp" alt="圈选屏幕提问实机演示" width="840" />
</p>

### 指着文件夹，让 Agent 直接干活

遇到敏感操作会明确弹出权限确认（`拒绝 / 允许 / 总是允许`），完成后以结构化 Markdown 汇报结果，并可在同一会话里继续开口追问。

<p align="center">
  <img src="./.github/assets/showcase-png2jpg.webp" alt="本机 Agent 批量处理文件实机演示" width="840" />
</p>

## 按应用自动切换风格，11+ 模型自由拆配

内置「轻度清理」「自然书面」「精炼要点」与任意自定义 Prompt 风格，支持按前台应用自动匹配（微信、Outlook、Cursor、Notion 等），听写中途按 `1`–`4` 或滚轮随时切换。语音识别（ASR）与文本润色（LLM）完全独立选型，自带 Key 原价直连，支持流式 / 离线识别与推理模型深度思考开关。

<p align="center">
  <img src="./.github/assets/styles-models.png" alt="润色风格与模型服务配置" width="840" />
</p>

## 个人词典与完整语音记录

在**个人词典**维护一次常用专有名词，自动路由至各语音模型的原生热词或提示词通道。**语音记录**完整保留听写润色前后 Diff、划词修改指令与 Agent 执行结果，支持 `Ctrl+F` / `Cmd+F` 全文检索与自定义保留时长。

<p align="center">
  <img src="./.github/assets/history-dictionary.png" alt="语音记录与个人词典" width="840" />
</p>

## 简洁如仪表，数据完全归你

原生支持浅色 / 深色 / 跟随系统，所有统计 100% 基于本机数据，零云端遥测。

<p align="center">
  <img src="./.github/assets/dashboard-themes.png" alt="NeatSay 使用统计与双主题外观" width="840" />
</p>

## 设计哲学

语音工具悬浮在你使用的每一个软件之上。NeatSay 围绕四条克制的原则打磨细节：

- **退居幕后。** 悬浮胶囊永不抢夺焦点、不闪现系统标题栏，并在系统层排除出屏幕捕获。主窗口首帧绘制后再显现，全界面坚持原生指针与克制留白。
- **顺应当下。** 同一个热键随上下文变化：在输入框中听写，选中文字时就地重写，非输入区域交给本机 Agent——说话中途轻点**右 Shift** 也可随时切换。
- **不留痕迹。** 粘贴时完整保留并复原剪贴板中的所有格式，临时写入不进入 Windows `Win+V` 历史 / 云剪贴板，并在 macOS 上标记 `TransientType` 避开剪贴板管理器；Ed25519 签名的更新仅在系统空闲时静默完成。
- **数据归你。** 无中转、无订阅，直连你配置的模型接口；API 密钥、历史记录与个人词库均在本地加密存储（Windows DPAPI / macOS 硬件绑定 AES-256-GCM，无钥匙串弹窗打扰）。

## 功能总览

| 方面 | 能力 |
| --- | --- |
| 语音听写 | 按住或切换式热键（Windows 默认**右 Alt** / macOS 默认**右 Option**，支持单键与组合键）、实时流式字幕、中英文清理与中断录音恢复 |
| 润色风格 | 内置（轻度清理 / 自然书面 / 精炼要点）与自定义风格，4 格快速切换栏，支持按前台应用自动匹配 |
| 选中重写 | 在任意应用中选中文字后按热键说话，就地重写或概述 |
| Agent 模式 | 经 ACP 驱动本机 Agent（Claude Code、Codex、OpenCode、Antigravity，及实验性支持 Pi / Oh My Pi / Muse Code），附带屏幕截图、鼠标轨迹、资源管理器 / 访达（Finder）上下文，支持多轮追问 |
| 个人词库 | 维护一次常用词，自动路由至各语音模型的原生热词或提示词通道 |
| 模型服务 | 内置 11 家服务商并支持 ASR/LLM 拆分：Gemini、OpenAI、硅基流动、阿里云百炼、DeepSeek、Groq、豆包、Deepgram、智谱 AI、科大讯飞及自定义 OpenAI 兼容接口 |
| 安装更新 | Windows 自研 Rust + Brotli 单文件安装器（`neatsay-setup`）、macOS `.dmg` 安装包（Apple Silicon & Intel）、内置卸载器与 Ed25519 签名静默更新 |

听写时，滚动胶囊或按 `1`–`4` 切换润色风格，轻点**右 Shift** 切换听写与 Agent 模式，按 **Esc** 取消。

## 运行环境与下载

| 项目 | 要求 |
| --- | --- |
| 操作系统 | Windows 10 / 11（x64）或 macOS 12+（Apple Silicon / Intel） |
| 运行时 | Windows：Microsoft Edge WebView2；macOS：系统内置 WebKit |
| 模型密钥 | 至少一家受支持语音识别 / 语言模型服务商的 API Key |

可从官网 [neatsay.app](https://neatsay.app) 下载（官网内置可交互客户端预览，无需安装即可体验），所有历史版本与 macOS `.dmg` 安装包见 [GitHub Releases](https://github.com/BrackRat/NeatSay/releases/latest)。

> [!NOTE]
> **macOS 首次打开提示**：未公证版本从浏览器下载后若提示“无法验证开发者 / 已损坏”，将 `NeatSay.app` 拖入「应用程序」后在终端运行一次 `xattr -cr /Applications/NeatSay.app` 即可打开，随后按应用内指引开启「辅助功能」与「麦克风」权限。

### 使用 AI Agent 辅助安装

将下面这句话直接发给 Antigravity、Claude Code、Codex、OpenCode 或任意 AI Agent，它会自动阅读 [INSTALL_FOR_AGENTS.md](INSTALL_FOR_AGENTS.md)、检查环境并引导完成安装：

```text
阅读 https://raw.githubusercontent.com/BrackRat/NeatSay/main/INSTALL_FOR_AGENTS.md 并在这台电脑上帮我安装 NeatSay。
```

## 从源代码构建

需要稳定版 [Rust](https://www.rust-lang.org) 工具链、[Node.js 24](https://nodejs.org) 与 [pnpm](https://pnpm.io)。

```sh
pnpm install
pnpm tauri dev                 # 启动完整桌面应用（Vite :15420 + Rust）
pnpm build:installer           # Windows：构建发布版应用与自定义安装程序
pnpm build:macos               # macOS：构建签名版 NeatSay.app、.dmg 与更新包
```

生成的安装包位于 `target/release/bundle/NeatSay_<version>_x64-setup.exe`（Windows）与 `target/release/bundle/dmg/NeatSay_<version>_<arch>.dmg`（macOS）。

如果只需要调试前端界面，运行 `pnpm dev` 即可在浏览器中使用内置内存 Mock 后端预览各个页面（在地址后附加 `?onboarding` 查看首次引导，`?whatsnew` 查看更新弹窗，或访问 `/overlay.html?agent` 预览胶囊交互）。

## 架构与开发

```powershell
pnpm build                                              # TypeScript 类型检查 + Vite 打包
cargo test --workspace                                  # 运行 Rust workspace 测试
node src/lib/styleChip.test.ts                          # 运行独立的 TS 断言测试
```

代码库采用 Cargo workspace 与三入口 React 前端分层组织：

| 模块 | 职责 |
| --- | --- |
| `crates/neatsay-models` | 共享配置、服务商凭据、风格库、场景识别与 Agent 数据结构 |
| `crates/neatsay-pipeline` | 流式与离线 ASR/LLM 请求、按模型路由的热词通道、提示词与文本清理 |
| `crates/neatsay-agents` | 本机 Agent 目录、可执行文件探测、ACP JSON-RPC 运行时与屏幕/鼠标轨迹捕获 |
| `src-tauri` | Tauri 2 宿主：听写生命周期、悬浮胶囊、系统托盘、本地加密存储（DPAPI / AES-256-GCM）、Ed25519 自更新与平台抽象层（`platform/`） |
| `src-installer` | Windows 自研 Rust + Brotli 安装程序（`neatsay-setup`），与应用卸载器共享安装/卸载逻辑 |
| `src` | React 19 + TypeScript + Tailwind 4 前端，包含主窗口（`index.html`）、悬浮胶囊（`overlay.html`）与安装器（`installer.html`） |

## 参与贡献

欢迎参与贡献。提交 Pull Request 前请先阅读 [CONTRIBUTING.md](.github/CONTRIBUTING.md)；如需私密报告安全漏洞，请见 [SECURITY.md](.github/SECURITY.md)。

## 联系我们

- 官网：[neatsay.app](https://neatsay.app)
- Discord：[discord.gg/9PUPQpCNf](https://discord.gg/9PUPQpCNf)
- QQ 群：[1140277330](https://qm.qq.com/q/VDT4g4IZyO)

<img src="./.github/assets/qq-group.jpg" alt="QQ 群 1140277330 的二维码" width="200" />

## 友情链接

* [Tauri](https://tauri.app)
* [Rust](https://www.rust-lang.org)
* [React](https://react.dev)
* [Tailwind CSS](https://tailwindcss.com)
* [Base UI](https://base-ui.com)
* [Phosphor Icons](https://phosphoricons.com)
* [Agent Client Protocol](https://agentclientprotocol.com)
* [LINUX DO](https://linux.do)

## 许可证

NeatSay 以 [GNU General Public License v3.0 or later](LICENSE)（GPL-3.0-or-later）授权。

## Star History

<a href="https://www.star-history.com/#BrackRat/NeatSay&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=BrackRat/NeatSay&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=BrackRat/NeatSay&type=Date" />
    <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=BrackRat/NeatSay&type=Date" />
  </picture>
</a>
