# 非输入场景交给本地 Agent（Agent mode）

## 意图

同一个听写快捷键，按下时 NeatSay 先看用户在哪：

- 在输入框里 → 照旧听写并粘贴；有选区 → 照旧“选中改写”。
- 不在输入框里（桌面、文件管理器的文件列表、网页正文……）→ 这句话是一个任务，交给用户电脑上已经装好、已经登录的 Agent（Claude Code、Codex、Antigravity、Pi）去做，过程和结果显示在胶囊里。

NeatSay 不做 Agent、不做 harness、不转卖 token。它是一层透明的前端与调度：知道场景、听懂一句话、找到合适的 Agent 并把它尽可能快地拉起来，把它干活的过程好看地呈现出来。各家 Agent 在自己的 harness 里表现最好，我们只借用它们。

## 目标 / 非目标 / 反目标

- 目标：桌面或文件管理器里按住热键说“把这些图片压缩到 1080p”，松开后选定的 Agent 在当前文件夹开始干活，胶囊里能看到它在想什么、在调什么工具，需要授权时能在胶囊里点允许/拒绝，结束后能复制结果。
- 目标：检测出本机装了哪些 Agent，用户选一个默认的；用用户已有的登录，NeatSay 不出现任何账号环节。
- 非目标（第二版）：NeatSay 自己的 MCP 工具（读界面、点按钮）注入给 Agent；从 ACP Registry 安装 Agent 本体；读浏览器网址；单独的 Agent 快捷键；自动识别“输入框里说的话其实是命令”。
- 反目标：在用户本想打字的地方启动 Agent（误判输入框比漏判严重得多）；替用户登录、保存或转发任何凭据；Agent 在用户不知情时执行写操作（授权一律交给用户或 Agent 自己的规则）；为了 Agent 拖慢普通听写。

## 约束

- 产品实际只在 Windows 上；平台相关代码按 CLAUDE.md 的规则放在 `platform/`，macOS 存根返回 `None` / `Err(UNSUPPORTED)`，从不假装成功。
- 场景判断在按键时同步进行，与现有读选区一样放在单独的 COM 线程、有时间上限，超时视为“不确定”。
- 用户机器上的 Agent CLI 通过 PATH 找到；NeatSay 常由开机自启拉起，其 PATH 可能早于用户安装 Agent。
- ACP 适配器（Claude、Codex、Pi）是 Node 程序，需要本机有 Node；Antigravity 原生支持 ACP（`agy acp`，要求 1.5.1+）。
- Anthropic 条款：调用用户自己安装的 `claude`，不用适配器自带的那份（适配器支持 `CLAUDE_CODE_EXECUTABLE`，要求 Claude Code 2.1.328+）。
- UI：不加说明性文字；不改光标（CLAUDE.md）。

## 方案

- A（采用）：NeatSay 直接做 ACP 客户端（官方 Rust SDK `agent-client-protocol`），内置一份 Agent 目录，Claude/Codex/Pi 走官方或社区的 ACP 适配器，Antigravity 走原生 ACP。上游适配器的改进我们直接受益；我们只写场景、调度和呈现。
- B：内置极简 harness，直接调用用户配置的 LLM API。用户否决：重复造轮子，效果和 token 开销都比不过各家自己的 harness。
- C：嵌入 Rivet Sandbox Agent（Rust 守护进程 + HTTP/SSE，底层同样是这些 ACP 适配器）。多一个常驻进程、多一跳 HTTP，面向云端沙箱、自管安装目录，对“按下热键秒起”不划算；它的 `agent-management` 可作参考。
- D：Paseo / T3 Code 那样对主流 Agent 写原生适配。几千行一家，换来的回滚、子 Agent、用量等深度功能 NeatSay 用不上。

## 已定的做法

### 1. 场景判断（新平台能力 `FocusContext`）

按键时读一次，得到：

```
FocusKind = Editable | NotEditable | Unknown
SceneInfo { kind, app (现有 AppIdentity), window_title, folder: Option<PathBuf>, selected_files: Vec<PathBuf> }
```

- 现有选区读取优先：读到可改写的选区 → 改写，场景判断不参与。
- 只有 `NotEditable` 进 Agent 模式；`Editable` 与 `Unknown` 都是普通听写。
- `NotEditable` 的判定从保守开始，只收确定的情况：
  - 前台是桌面（`Progman` / `WorkerW`）或任务栏（`Shell_TrayWnd`）；
  - 前台是文件管理器（`CabinetWClass`），焦点不在地址栏/搜索框（焦点控件不是可写的 Edit）；
  - 焦点控件是只读的 Document（浏览器网页正文：有 ValuePattern 且 `IsReadOnly`，或无 ValuePattern 且不可键盘输入——以探针实测为准）；
  - 焦点控件类型是 List / ListItem / Tree / TreeItem / Button / Image / Hyperlink / MenuItem。
  - `Pane`、`Custom`、拿不到焦点元素、超时 → `Unknown`（微信等自绘应用就是 Pane，可能是输入框）。
- 文件管理器：用 Shell COM `IShellWindows` 找到与前台窗口句柄相同的那个窗口，读当前文件夹和选中的文件（最多 50 个）。前台是桌面时，文件夹为用户桌面目录，选中项同样读取。
- 时间上限 200 ms（与选区读取并行或串行均可，总共不超过 250 ms）。
- 实测基准：用 `tools/uia-probe` 扩展打印焦点控件的 ControlType、ClassName、ValuePattern.IsReadOnly、是否有 TextPattern，覆盖桌面、资源管理器（列表/地址栏/搜索框）、Chrome/Edge/Zen（地址栏、网页正文、网页输入框）、微信、记事本、VS Code、Word，结果写进 `tools/uia-probe` 的 README 作为判定依据。

### 2. Agent 目录与检测：完全可插拔

NeatSay 本体里只有一个通用的 ACP 客户端，没有任何针对某个 Agent 的代码。每个 Agent 都只是一条数据（“插件条目”）：

```
AgentEntry {
  id, name, icon?,
  requires: Option<String>,          // 需要的本体命令，如 "claude"；检测用
  launch: Launch,                    // 见下
  env: Map<String, Template>,        // 可引用 ${requires_path} 等
  quirks: { supports_mcp_servers: bool, ... },
  experimental: bool,
}
Launch = Command { program, args }                         // 直接起，如 agy acp
       | NpmAdapter { package, version, bin, args }        // 适配器，见下
```

- 内置条目以一份 JSON 随程序带上（几 KB），不写成 Rust 代码；用户在设置里可以新增自定义条目（填命令与参数，一行一个参数，不经 shell 展开），也可以停用任何内置条目。以后接 ACP Registry 只是多一个条目来源。
- 适配器不随安装包分发，按需准备，随时可删：
  1. 先找用户自己装的：适配器的 bin（如 `claude-agent-acp`）在 PATH 或 npm 全局目录里 → 直接用，NeatSay 不装任何东西。
  2. 否则在用户点“准备”时安装到 NeatSay 数据目录（见下），可在设置里删除；删除后条目回到“适配器未准备”。
- 安装包体积不变：ACP 客户端用 `agent-client-protocol-schema`（只有 serde 类型）加自己写的 stdio JSON-RPC 收发（基于已有的 tokio + serde_json），不引入官方 SDK 的进程/异步运行时依赖。实现后对比 release 版 `neatsay.exe`（当前约 34.8 MB）的大小，增量目标 < 300 KB；超过就去掉 schema crate，只手写用到的几个消息类型。

内置条目：

| id | 名称 | 需要的本体 | 启动方式 |
|---|---|---|---|
| `claude` | Claude Code | `claude` | 适配器 `@agentclientprotocol/claude-agent-acp`，环境变量 `CLAUDE_CODE_EXECUTABLE=<找到的 claude 绝对路径>` |
| `codex` | Codex | `codex` | 适配器 `@agentclientprotocol/codex-acp` |
| `antigravity` | Antigravity | `agy` | `agy acp`（无需适配器） |
| `pi` | Pi | `pi` | 适配器 `pi-acp`（社区，标记为实验） |

- 适配器版本在内置条目里固定（写代码时取 npm 当前版本：claude-agent-acp 0.117.1、codex-acp 2.14.0、pi-acp 0.0.36，以写代码那天的版本为准），升级随 NeatSay 发版。
- 适配器不走每次 `npx`：需要 NeatSay 来装时（用户没有自己装），在用户点“准备”时用 `npm install --prefix <app_local_data>/agents/<id>/<version> --omit=optional --no-audit --no-fund <pkg>@<version>` 装一次，之后直接 `node <prefix>/node_modules/<pkg>/<bin>` 启动。安装过程在设置里显示进度与失败原因。
- 体积：适配器会顺带依赖一份完整的 Agent 本体（`claude-agent-acp` → Claude Agent SDK 的 Windows 二进制约 300 MB；`codex-acp` → `@openai/codex` 的平台二进制）。这些都是 npm 的可选依赖，而我们本来就让适配器调用用户自己装的本体，所以 `--omit=optional` 不装它们，目标是每个适配器 20 MB 以内。实现第一步先验证：不装可选依赖时适配器能否正常启动并调用用户的本体（Claude 用 `CLAUDE_CODE_EXECUTABLE`；Codex 查 `codex-acp` 是否支持指定 codex 路径）。验证不通过的那一个，在设置页的“准备”按钮旁显示将要占用的大小，由用户决定。
- 试验结果（2026-12-12）：`claude-agent-acp` 0.117.1 加 `--omit=optional` 安装 58 s、占 73 MB（大头是 Agent SDK 的 JS 与 zod 等，没有 300 MB 的本体），用用户的 `claude` 2.1.332 跑通；`initialize` 0.6 s，`session/new` 1.8 s。未登录（OAuth 过期）时 `session/prompt` 返回 `-32000 Authentication required`，并先发一段说明文字。`agy acp` 1.5.27：`initialize` 0.3 s，`session/new` 5.5 s，一句话往返 11.6 s，因此预热是必须的。
- 升级或换版本时删除旧版本目录；设置页显示适配器总占用，并可“清除”。
- Agent 干活产生的数据不经过 NeatSay 的目录：文件写在任务的工作目录里，会话记录、worktree 等由 Agent 自己按它的规则存放（`~/.claude`、`~/.codex`、仓库内等），与用户在终端里使用它完全一样。NeatSay 的数据目录只放适配器，不随任务增长。
- 检测：
  - 本体：在“新鲜的 PATH”中找（Windows 上从注册表 `HKCU\Environment` 与 `HKLM\...\Session Manager\Environment` 重新拼 PATH，避免开机自启时的旧 PATH），再找已知安装位置（如 `%LOCALAPPDATA%\agy\bin`、WinGet Links、`~\.pi\agent\bin`、npm 全局目录）。解析 `.cmd` / `.ps1` 包装：`.exe` 直接起，`.cmd` 通过 `cmd.exe /d /s /c` 起。
  - 版本：`<bin> --version`，3 s 超时，结果缓存到下次打开设置页。
  - Node：需要适配器的 Agent 要求找到 `node`；找不到时该 Agent 状态为“需要 Node.js”。
  - 登录：不预先检查；ACP `session/new` 返回需要认证（`auth_required`）时，胶囊报“<Agent> 未登录，请先在终端运行 `<命令>` 登录”。
- 状态（设置页显示）：未安装 / 需要 Node.js / 适配器未准备 / 可用 / 检测失败（附原因）。

### 3. 拉起与会话（`agents/` 模块，Rust）

- ACP v1，客户端见上（schema 类型 + 自写 stdio JSON-RPC，逐行 JSON）；子进程走 tokio `Command`，`CREATE_NO_WINDOW`，stdio 管道。Windows 上把子进程放进 Job Object（`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`），NeatSay 退出时 node 及其子进程一起结束。Job Object 属于平台层。
- 环境：继承 NeatSay 的环境，PATH 换成上面的“新鲜 PATH”，再加目录里每项的额外变量。
- `initialize`：声明不提供 fs / terminal 客户端能力（Agent 用它自己的工具）。
- `session/new`：`cwd` = 场景文件夹（资源管理器当前目录、桌面目录），否则用户主目录；`mcpServers` = 空。
- 预热：按键时若场景为 `NotEditable` 且 Agent 模式开着，立即在后台拉起进程并完成 `initialize` + `session/new`，与录音并行。录音被取消或判定无语音时，预热的进程保留（见空闲回收）。
- 复用：一个 Agent 进程常驻，空闲 10 分钟回收。同一 Agent、同一 cwd、距上一轮结束 10 分钟内 → 复用同一会话（可以接着说“再把它们改成黑白的”）；否则新会话。
- 同时只有一个任务。任务进行中再按热键：在非输入场景 → 胶囊提示“上一个任务还在进行”，不录音；在输入场景 → 普通听写照常（Agent 任务在后台继续，面板暂时让位，听写结束后回到面板）。

### 4. 送给 Agent 的内容

- 识别与润色和普通听写完全一样：用这次听写选定的风格（默认风格、按应用规则、聆听中用 1–4 或胶囊切换的风格），由用户自己决定；选“原文”就是不润色。词典、豆包实时识别、Gemini 一步模式都照旧。不新增专用提示词。
- `session/prompt` 内容：
  1. 文本块：用户原话；
  2. 文本块：场景说明，例如“（场景：用户在「文件资源管理器」的 D:\照片\旅行 中，选中了 3 个文件；窗口标题：旅行）”；
  3. 每个选中文件一个 `resource_link`（`file:///` URI，名称为文件名）。
- 不附截图（第二版）。

### 5. 胶囊

新增 `OverlayState::Agent`，`OverlayPayload` 增加 `agent: Option<AgentView>`：

```
AgentView {
  agent_id, agent_name, instruction,            // 用户原话
  phase: Starting | Thinking | Working | Waiting | Done | Failed | Cancelled,
  text,                                         // 累计的 agent_message_chunk（纯文本，保留换行）
  tools: [{ id, title, status: pending|in_progress|completed|failed }],   // 只保留最近 5 个
  plan: [{ content, status }],                  // Agent 给计划时
  permission: Option<{ request_id, title, options: [{ id, label, kind }] }>,
  error: Option<String>,
}
```

- 录音时胶囊与普通听写相同，但标签显示目标 Agent 的名称（和改写模式“修改中”同一位置），让人在说话时就知道这句话会交给谁。
- 松开后胶囊展开成面板（可点击），宽约 440、高随内容增长到上限约 360（逻辑像素），内容超出时内部滚动并贴底跟随。显示：Agent 名 + 状态、用户原话（一行，可截断）、计划、最近的工具调用、流式回复。`agent_thought_chunk` 不显示文字，只让状态显示为 Thinking。
- 授权：`session/request_permission` 到来时面板显示该请求标题和 Agent 提供的选项按钮（按原顺序，回传原 `optionId`）。等待用户，无超时。热键 1–4 不用于授权。
- 结束：面板停留，有“复制”和“关闭”；不自动隐藏。Esc：进行中 → `session/cancel`，挂起的授权回 `Cancelled`，状态 Cancelled；已结束 → 关闭面板。
- 错误（启动失败、未登录、进程崩溃）：面板显示一行错误，可关闭。
- 动效沿用胶囊现有语言（`capsuleMotion.ts`），面板展开/收起的具体动效留给实现者。

### 6. 历史

`HistoryItem` 增加 `agent: Option<AgentRecord { agent_id, agent_name, cwd, outcome }>`；`raw_text` = 用户原话，`polished_text` = Agent 最终回复文本，`status` 按结果。历史列表里标注 Agent 名，不提供“重试”（重新执行任务有副作用），提供复制。录音照普通听写的规则保存；Agent 的中间过程（工具调用、计划）不保存。Agent 任务不计入打字统计（`daily_stats` 的字数与省时）。

### 7. 设置

新增“Agent”页：

- 开关“不在输入框时交给 Agent”（默认关；检测到至少一个可用 Agent 且用户选了默认 Agent 后才能打开）。
- 检测到的 Agent 列表：图标、名称、版本、状态；需要适配器的显示“准备”按钮（执行上面的 npm 安装）；“重新检测”。
- 默认 Agent 单选。
- 前端类型与 `models.rs` 同步；`mock.ts` 跟上（浏览器预览里给出几个假 Agent 和一段假的任务流，便于看面板）。

### 8. 平台层新增

- `FocusContext::scene() -> SceneInfo`（Windows：UIA + 窗口类名 + IShellWindows；macOS：`kind: Unknown`）。
- `AgentHost`：`fresh_path() -> OsString`、`resolve_command(name) -> Option<PathBuf>`、`prepare_child(&mut Command)`（CREATE_NO_WINDOW、加入 Job Object）。macOS：`Err(UNSUPPORTED)`。

## 留给实现者

- JSON-RPC 收发的细节（请求 id、并发请求、Agent 发来的请求与通知的分发、未知方法回 `-32601`）。
- 自定义条目的设置界面细节。
- `NotEditable` 判定表以探针实测为准，可以比上面更保守，不可以更激进。
- 面板的视觉细节、滚动与动效。
- 只转写路径在 `pipeline` 里的具体接法。
- Codex 本机没有安装，代码按 ACP 写好，真机验证待有 Codex 的环境。
