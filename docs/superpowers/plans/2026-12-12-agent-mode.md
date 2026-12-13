# Agent mode Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** When the hotkey is pressed outside any text field, the spoken (and styled) sentence goes as a task to the user's own ACP agent, shown live in an expanded capsule panel.

**Architecture:** A generic ACP v1 client (hand-written line-delimited JSON-RPC over the child's stdio) in a new `src-tauri/src/agents/` module; agents are data entries (built-in JSON + user custom); OS specifics (fresh PATH, command lookup, no-window + Job Object, focus/scene reading) behind two new platform traits. Dictation decides at the press: selection → rewrite, `NotEditable` scene + agent mode → agent task, else dictation.

**Tech Stack:** Rust (tokio, serde_json, windows 0.62 UIA + Shell COM), React 19 / TS / Tailwind 4, Node (only at runtime, for adapters).

**Spec:** `docs/superpowers/specs/2026-12-12-agent-mode-design.md`

## Global Constraints

- Only `NotEditable` scenes start an agent; `Unknown` and `Editable` always dictate. Classification may be more conservative than the spec's table, never more aggressive.
- No agent-specific Rust code: every agent is an `AgentEntry` (built-in `agents/catalog.json` or user custom). Quirks are data.
- Adapters never ship in the installer. Resolution order: adapter bin found on fresh PATH / npm global → else NeatSay-managed install under `<app_local_data>/agents/<id>/<version>` via `npm install --prefix … --omit=optional --no-audit --no-fund <pkg>@<version>`, only when the user clicks “准备”.
- Pinned adapter versions: `@agentclientprotocol/claude-agent-acp` 0.117.1, `@agentclientprotocol/codex-acp` 2.14.0, `pi-acp` 0.0.36 (re-check `npm view <pkg> version` on the day; pin what it says).
- Claude launches with `CLAUDE_CODE_EXECUTABLE=<resolved claude path>`; Antigravity launches `agy acp`.
- No ACP SDK crate: hand-written serde types. Release `neatsay.exe` growth target < 300 KB (baseline 34,783,744 bytes).
- Instruction text uses the dictation's chosen style exactly like normal dictation; no new prompt.
- NeatSay never logs in, stores or forwards agent credentials. Auth-required → message only.
- One task at a time. Agent process idle reap: 10 min. Session reuse: same agent + same cwd + ≤ 10 min since last turn ended.
- Scene read: own COM thread, 200 ms limit, timeout = `Unknown`.
- Panel: ~440 logical wide, height grows to ~360, clickable; done panel never auto-hides.
- Platform rule: callers use only `platform/mod.rs` functions; macOS stubs return `None`/`Err(UNSUPPORTED)`.
- UI: no explanatory captions; never set `cursor:` styles. UI strings Chinese.
- Commit after each task; branch `feat/agent-mode` (on `main` now: branch first).

## Review Focus

1. Agent process dies mid-turn (crash, killed, adapter throws) → panel shows Failed with a one-line error, `is_processing` cleared, next press works. Test in Task 4 (EOF mid-prompt resolves `prompt` with an error) and Task 8 (reducer maps `Exited` to Failed).
2. Agent sends a request NeatSay does not implement (`fs/read_text_file`, `terminal/create`) → reply JSON-RPC error `-32601`, turn continues. Test in Task 3.
3. Esc while a permission request is pending → that request answered `{"outcome":"cancelled"}` before `session/cancel` is sent, no hang. Test in Task 4.
4. Stdout noise: adapters printing non-JSON lines (warnings) or very long lines → ignored/handled, no parse panic. Test in Task 3.
5. Hotkey pressed while a task runs in a `NotEditable` scene → no recording starts, capsule says “上一个任务还在进行”; in an editable scene dictation works. Test in Task 9 (`route_press` pure fn).

---

## File map

- Create `src-tauri/src/agents/mod.rs` — module root, `AgentRuntime` handle re-export.
- Create `src-tauri/src/agents/catalog.json` + `catalog.rs` — `AgentEntry`, built-ins, merge with config.
- Create `src-tauri/src/agents/rpc.rs` — line JSON-RPC peer over async read/write.
- Create `src-tauri/src/agents/acp.rs` — ACP v1 types + client calls + update parsing.
- Create `src-tauri/src/agents/detect.rs` — status of each entry, version probe, adapter path resolution, npm install/remove/size.
- Create `src-tauri/src/agents/view.rs` — `AgentView` reducer and prompt building (pure).
- Create `src-tauri/src/agents/runtime.rs` — process/session lifecycle, prewarm, run task, cancel, permission answer, idle reap.
- Create `src-tauri/src/platform/windows/scene.rs`, `platform/scene_logic.rs` (pure classifier), `platform/windows/agent_host.rs`.
- Modify `platform/mod.rs`, `platform/macos.rs`, `platform/windows/mod.rs`, `models.rs`, `state.rs`, `dictation/mod.rs`, `overlay.rs`, `lib.rs`, `events.rs`, `commands/` (+ `agents.rs`), `Cargo.toml` (windows features).
- Frontend: `src/lib/types.ts`, `src/lib/tauri/{bridge,mock}.ts`, `src/overlay/AgentPanel.tsx`, `src/overlay/OverlayApp.tsx`, `src/components/settings/AgentSection.tsx`, `SettingsView.tsx`, `src/lib/agentView.ts` (+ test).
- `tools/uia-probe` — focus facts dump + results in `uia-probe-results.md`.

---

### Task 1: Spike — adapters without optional deps, handshake timing (throwaway)

**Files:** none in the repo; scratch dir only. Results go into the spec's “体积” bullet as a one-line note.

- [ ] **Step 1:** In the session scratchpad: `npm install --prefix claude-acp --omit=optional --no-audit --no-fund @agentclientprotocol/claude-agent-acp@<pinned>`; record `du -sh`.
- [ ] **Step 2:** Write a tiny Node script that spawns `node claude-acp/node_modules/@agentclientprotocol/claude-agent-acp/dist/index.js` with `CLAUDE_CODE_EXECUTABLE=<where claude>`, sends `initialize` (protocolVersion 1), `session/new` (cwd = scratch dir, mcpServers []), `session/prompt` “只回答：OK”, prints every line and timings.
Expected: a `session/update` with `agent_message_chunk` containing OK and `stopReason: "end_turn"`. Record cold start → first chunk ms.
- [ ] **Step 3:** Same script against `agy acp` (no adapter). Record timings.
- [ ] **Step 4:** If Step 2 fails only because the optional binary is missing, note it; the plan then marks Claude as “准备时显示约 300 MB” (Task 6 `size_hint_mb`). Write the outcome into the spec. Commit spec change only.

### Task 2: Agent catalog (data, merge with config)

**Files:**
- Create: `src-tauri/src/agents/mod.rs`, `src-tauri/src/agents/catalog.rs`, `src-tauri/src/agents/catalog.json`
- Modify: `src-tauri/src/models.rs` (AppConfig fields), `src-tauri/src/lib.rs` (`mod agents;`), `src/lib/types.ts`

**Interfaces — Produces:**
```rust
// catalog.rs
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentEntry {
    pub id: String, pub name: String,
    #[serde(default)] pub requires: Option<String>,       // e.g. "claude"
    pub launch: Launch,
    #[serde(default)] pub env: BTreeMap<String, String>,  // values may contain ${requires_path}
    #[serde(default)] pub quirks: Quirks,
    #[serde(default)] pub experimental: bool,
    #[serde(default)] pub builtin: bool,                  // set by loader, never by JSON
}
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Launch {
    Command { program: String, #[serde(default)] args: Vec<String> },
    NpmAdapter { package: String, version: String, bin: String, #[serde(default)] args: Vec<String> },
}
#[derive(Default)] pub struct Quirks { #[serde(default = "yes")] pub supports_mcp_servers: bool }
pub fn builtin_entries() -> Vec<AgentEntry>;                       // parses include_str!("catalog.json"), builtin=true
pub fn effective_entries(config: &AppConfig) -> Vec<AgentEntry>;   // builtins minus disabled, then custom (custom id wins)
pub fn expand_env(entry: &AgentEntry, requires_path: Option<&Path>) -> Vec<(String, String)>;
```
AppConfig additions (all `#[serde(default)]`): `agent_mode: bool`, `default_agent: Option<String>`, `custom_agents: Vec<AgentEntry>`, `disabled_agents: Vec<String>`. TS mirrors with the same snake_case names.

catalog.json entries: `claude` (requires `claude`, NpmAdapter claude-agent-acp, bin `claude-agent-acp`, env `CLAUDE_CODE_EXECUTABLE=${requires_path}`), `codex` (requires `codex`, NpmAdapter codex-acp, bin `codex-acp`), `antigravity` (requires `agy`, Command `agy` `["acp"]`), `pi` (requires `pi`, NpmAdapter pi-acp, bin `pi-acp`, experimental).

- [ ] **Step 1: tests** in `catalog.rs`:
```rust
#[test] fn builtins_parse_and_cover_four_agents() { ids == ["claude","codex","antigravity","pi"]; all builtin; pi experimental }
#[test] fn disabled_and_custom_merge() { disabled "codex" removed; custom "claude" replaces builtin claude (builtin=false); custom "mine" appended last }
#[test] fn env_expands_requires_path() { expand_env(claude, Some("C:\\x\\claude.exe")) == [("CLAUDE_CODE_EXECUTABLE","C:\\x\\claude.exe")]; with None the var is dropped }
#[test] fn old_config_without_agent_fields_loads() { toml without the fields → agent_mode false, default_agent None }
```
- [ ] **Step 2:** `cargo test --manifest-path src-tauri/Cargo.toml catalog` → FAIL (missing module).
- [ ] **Step 3:** Implement. `${requires_path}` is the only placeholder.
- [ ] **Step 4:** tests PASS; `pnpm build` passes with TS fields added.
- [ ] **Step 5:** Commit `feat(agents): agent catalog as data`.

### Task 3: Line-delimited JSON-RPC peer

**Files:** Create `src-tauri/src/agents/rpc.rs`

**Interfaces — Produces:**
```rust
pub struct RpcPeer { /* writer task, pending map */ }
pub enum Incoming {
    Notification { method: String, params: Value },
    Request { id: Value, method: String, params: Value },   // answer with RpcPeer::respond
}
impl RpcPeer {
    pub fn spawn<R: AsyncRead+Unpin+Send+'static, W: AsyncWrite+Unpin+Send+'static>(read: R, write: W)
        -> (RpcPeer, tokio::sync::mpsc::UnboundedReceiver<Incoming>);
    pub async fn request(&self, method: &str, params: Value) -> Result<Value, RpcError>;
    pub fn notify(&self, method: &str, params: Value) -> Result<(), RpcError>;
    pub fn respond(&self, id: Value, result: Result<Value, RpcError>);
}
#[derive(Debug, Clone, PartialEq)] pub enum RpcError { Remote { code: i64, message: String, data: Option<Value> }, Closed, Io(String) }
```
Each message is one JSON object per `\n` line. On EOF every pending request resolves `Err(Closed)` and the receiver closes. Non-JSON lines are logged (first 200 chars) and skipped. Lines up to 16 MiB.

- [ ] **Step 1: tests** (tokio duplex pairs):
```rust
#[tokio::test] async fn request_gets_matching_response_out_of_order()
#[tokio::test] async fn remote_error_maps_to_rpc_error() // code -32000 message "Authentication required"
#[tokio::test] async fn incoming_request_and_notification_are_delivered()
#[tokio::test] async fn unknown_request_answered_method_not_found_by_caller() // caller replies via respond(Err(Remote{code:-32601,..})); peer sees {"error":{"code":-32601}}
#[tokio::test] async fn non_json_and_blank_lines_are_skipped()
#[tokio::test] async fn eof_fails_pending_requests_with_closed()
```
- [ ] **Step 2:** run `cargo test … rpc` → FAIL.
- [ ] **Step 3:** Implement with `tokio::io::BufReader::lines`-style manual read (keep a max length), `Arc<Mutex<HashMap<u64, oneshot::Sender<…>>>>`, writes through an mpsc → writer task.
- [ ] **Step 4:** PASS. **Step 5:** Commit `feat(agents): json-rpc peer`.

### Task 4: ACP client

**Files:** Create `src-tauri/src/agents/acp.rs`

**Interfaces — Consumes:** `RpcPeer`, `Incoming`. **Produces:**
```rust
pub struct AcpClient { peer: RpcPeer, pub agent_info: InitInfo }
pub struct InitInfo { pub protocol_version: u64, pub auth_methods: Vec<AuthMethod>, pub load_session: bool, pub image: bool, pub embedded_context: bool }
pub struct AuthMethod { pub id: String, pub name: String }
pub enum ContentBlock { Text(String), ResourceLink { uri: String, name: String } } // serialize {"type":"text","text"} / {"type":"resource_link","uri","name"}
pub enum StopReason { EndTurn, MaxTokens, MaxTurnRequests, Refusal, Cancelled, Other(String) }
pub enum AgentEvent {
    MessageChunk(String), ThoughtChunk,
    ToolCall { id: String, title: String, status: ToolStatus },
    ToolCallUpdate { id: String, title: Option<String>, status: Option<ToolStatus> },
    Plan(Vec<PlanEntry>),
    Permission(PermissionAsk),           // carries the JSON-RPC id inside
    Exited(Option<String>),              // stream closed; reason if known
}
pub enum ToolStatus { Pending, InProgress, Completed, Failed }
pub struct PlanEntry { pub content: String, pub status: String }
pub struct PermissionAsk { pub rpc_id: Value, pub title: String, pub options: Vec<PermOption> }
pub struct PermOption { pub id: String, pub label: String, pub kind: String }
pub enum AcpError { AuthRequired, Rpc(RpcError) }
impl AcpClient {
    pub async fn connect(peer: RpcPeer) -> Result<AcpClient, AcpError>;     // sends initialize {protocolVersion:1, clientCapabilities:{fs:{readTextFile:false,writeTextFile:false},terminal:false}, clientInfo:{name:"NeatSay",version}}
    pub async fn new_session(&self, cwd: &Path, mcp_servers_ok: bool) -> Result<String, AcpError>; // mcpServers: [] always in v1
    pub async fn prompt(&self, session: &str, blocks: Vec<ContentBlock>) -> Result<StopReason, AcpError>;
    pub fn cancel(&self, session: &str);
    pub fn answer_permission(&self, rpc_id: Value, option_id: Option<String>); // None → {"outcome":{"outcome":"cancelled"}}
}
pub fn route_incoming(msg: Incoming, peer: &RpcPeer) -> Option<AgentEvent>; // session/update → event; session/request_permission → Permission; other requests → respond -32601, None
```
`AuthRequired` = remote error code `-32000` (any message).

- [ ] **Step 1: tests** with a fake agent on a duplex that scripts JSON lines:
```rust
#[tokio::test] async fn handshake_and_session_new_send_expected_params() // assert initialize params protocolVersion==1, session/new cwd string
#[tokio::test] async fn auth_error_on_session_new_is_auth_required()
#[test] fn session_updates_map_to_events() // agent_message_chunk text, agent_thought_chunk, tool_call{toolCallId,title,status:"pending"}, tool_call_update{status:"completed"}, plan{entries}
#[test] fn unknown_update_kinds_are_ignored() // available_commands_update → None
#[tokio::test] async fn fs_request_is_refused_with_method_not_found()
#[tokio::test] async fn permission_options_keep_order_and_answer_selected_id() // reply {"outcome":{"outcome":"selected","optionId":"allow-once"}}
#[tokio::test] async fn cancelled_permission_answer_shape()
#[tokio::test] async fn prompt_resolves_with_error_when_agent_exits_mid_turn()
#[test] fn content_blocks_serialize_as_acp()
```
- [ ] **Step 2:** FAIL. **Step 3:** Implement (serde_json `Value` access, tolerant of missing optional fields). **Step 4:** PASS. **Step 5:** Commit `feat(agents): ACP v1 client`.

### Task 5: Platform — agent host (fresh PATH, lookup, child setup)

**Files:** Create `platform/windows/agent_host.rs`, pure helpers in `platform/agent_host_logic.rs`; modify `platform/mod.rs`, `platform/macos.rs`, `platform/windows/mod.rs`, `src-tauri/Cargo.toml` (`Win32_System_JobObjects` on `windows`).

**Interfaces — Produces** (in `platform/mod.rs`):
```rust
pub trait AgentHost {
    fn fresh_path() -> std::ffi::OsString;                              // HKCU\Environment PATH + HKLM Session Manager PATH, %VARS% expanded, deduped, then current process PATH entries not already present
    fn extra_bin_dirs() -> Vec<PathBuf>;                                 // %LOCALAPPDATA%\agy\bin, %LOCALAPPDATA%\Microsoft\WinGet\Links, ~\.pi\agent\bin, %APPDATA%\npm
    fn prepare_child(cmd: &mut tokio::process::Command) -> Result<(), String>; // CREATE_NO_WINDOW
    fn adopt_child(child: &tokio::process::Child) -> Result<(), String>;      // assign to a process-wide Job Object with KILL_ON_JOB_CLOSE (created once, OnceLock)
}
pub fn fresh_path() -> OsString; pub fn find_command(name: &str) -> Option<PathBuf>;
pub fn prepare_agent_child(cmd: &mut tokio::process::Command) -> Result<(), String>;
pub fn adopt_agent_child(child: &tokio::process::Child) -> Result<(), String>;
pub fn command_for(program: &Path, args: &[String]) -> tokio::process::Command; // .cmd/.bat → cmd.exe /d /s /c "<program>" args…; else direct
```
`agent_host_logic.rs` (OS-independent, tested): `merge_paths(first: &[&str], then: &[&str]) -> Vec<String>` (case-insensitive dedupe, empty skipped), `find_in_dirs(name, dirs, exts: &[&str]) -> Option<PathBuf>` (exts tried in order `.exe`, `.cmd`, `.bat`, `` on Windows).

- [ ] **Step 1: tests:** `merge_paths_dedupes_case_insensitively_and_keeps_order`, `find_prefers_exe_over_cmd` (temp dir with `pi.cmd` and `pi.exe`), `find_returns_none_when_missing`, macOS stub test added to `macos_stubs_never_fake_success` (`prepare_child` Err, `find_command` None).
- [ ] **Step 2:** FAIL. **Step 3:** Implement; `find_command` = `find_in_dirs` over `fresh_path` dirs then `extra_bin_dirs`. **Step 4:** PASS; `cargo build` OK. **Step 5:** Commit `feat(platform): agent process host`.

### Task 6: Detection, adapters (status, versions, prepare, remove)

**Files:** Create `src-tauri/src/agents/detect.rs`; Modify `src-tauri/src/commands/mod.rs` (+ `commands/agents.rs`), `lib.rs` (register), `src/lib/types.ts`, `src/lib/tauri/{bridge,mock}.ts`

**Interfaces — Produces:**
```rust
#[derive(Serialize, Clone, Debug, PartialEq)] #[serde(tag = "state", rename_all = "snake_case")]
pub enum AgentStatus { Missing, NeedsNode, AdapterMissing { size_hint_mb: Option<u32> }, Ready, Error { message: String } }
#[derive(Serialize, Clone)] pub struct AgentInfo { pub entry: AgentEntry, pub status: AgentStatus, pub version: Option<String>, pub adapter_source: Option<String> /* "user" | "neatsay" */ }
pub struct Launchable { pub program: PathBuf, pub args: Vec<String>, pub env: Vec<(String,String)> }
pub fn adapters_root(app: &AppHandle) -> PathBuf;                     // app_local_data_dir()/agents
pub fn managed_bin(root: &Path, entry_id: &str, package: &str, version: &str, bin: &str) -> PathBuf; // <root>/<id>/<version>/node_modules/<package>/<bin resolved from its package.json "bin">
pub fn status_of(entry: &AgentEntry, root: &Path, find: impl Fn(&str)->Option<PathBuf>) -> (AgentStatus, Option<Launchable>, Option<String>);
pub async fn probe_version(requires_path: &Path) -> Option<String>; // `--version`, 3 s, first non-empty line
pub async fn prepare_adapter(root: &Path, entry: &AgentEntry, on_line: impl Fn(&str)) -> Result<(), String>; // npm install … into <root>/<id>/<version>; removes other version dirs of that id after success
pub fn remove_adapter(root: &Path, entry_id: &str) -> Result<(), String>;
pub fn adapters_size_bytes(root: &Path) -> u64;
```
Rules: `requires` not found → Missing. NpmAdapter: bin found by `find(bin)` → Ready (adapter_source "user", launch `command_for(that bin)`); else node missing → NeedsNode; managed bin exists → Ready (source "neatsay", launch `node <js>`); else AdapterMissing (`size_hint_mb` from Task 1: `Some(300)` for claude only if the spike failed, otherwise None). Command launch: Ready if `requires` found.
Commands: `list_agents() -> Vec<AgentInfo>`, `prepare_agent_adapter(id) -> Vec<AgentInfo>` (emits `agent-prepare-log` lines), `remove_agent_adapter(id) -> Vec<AgentInfo>`, `agent_adapters_size() -> u64`.

- [ ] **Step 1: tests** (fake `find` closure + temp root): `missing_body_is_missing`, `user_adapter_on_path_wins_over_managed`, `managed_adapter_ready_runs_with_node`, `no_node_and_no_adapter_needs_node`, `command_entry_ready_when_body_found` (antigravity → program agy, args ["acp"]), `env_carries_claude_path`, `remove_adapter_deletes_only_that_id`, `size_counts_all_files`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement; npm via `find_command("npm")` + `command_for`, `prepare_agent_child`. **Step 4:** PASS. **Step 5:** Commit `feat(agents): detect agents and manage adapters`.

### Task 7: Scene detection (UIA + Explorer)

**Files:** Create `platform/scene_logic.rs` (pure), `platform/windows/scene.rs`; Modify `platform/mod.rs`, `platform/macos.rs`, `platform/windows/mod.rs`, `Cargo.toml` features if needed (`Win32_System_Ole`, `Win32_System_Variant` for IShellWindows), `tools/uia-probe/src` + `uia-probe-results.md`

**Interfaces — Produces:**
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)] #[serde(rename_all="snake_case")]
pub enum FocusKind { Editable, NotEditable, Unknown }
pub struct FocusFacts { pub window_class: String, pub control_type: Option<i32>, pub class_name: String,
    pub has_text_pattern: bool, pub value_read_only: Option<bool>, pub keyboard_focusable: bool, pub is_password: bool }
pub fn classify(f: &FocusFacts) -> FocusKind;                   // scene_logic.rs
#[derive(Debug, Clone, Default)] pub struct SceneInfo { pub kind: FocusKind /*Default Unknown*/, pub window_title: String, pub folder: Option<PathBuf>, pub selected_files: Vec<PathBuf> }
pub trait Scene { fn read_scene() -> SceneInfo; }               // 200 ms limit on own MTA thread; timeout → Default
pub fn read_scene() -> SceneInfo;
```
`classify` rules (control type ids are UIA constants: List 50008, ListItem 50007, Tree 50023, TreeItem 50024, Button 50000, Image 50006, Hyperlink 50005, MenuItem 50011, Edit 50004, Document 50030, Pane 50033, Custom 50025):
- window_class in {`Progman`,`WorkerW`,`Shell_TrayWnd`} and control not Edit → NotEditable
- Edit with `value_read_only != Some(true)` → Editable; password → Editable (never agent)
- Document: `value_read_only == Some(false)` → Editable; `Some(true)` → NotEditable; None → Unknown (refine from probe results)
- List/ListItem/Tree/TreeItem/Button/Image/Hyperlink/MenuItem → NotEditable
- everything else (Pane, Custom, None) → Unknown
Explorer: if foreground class `CabinetWClass` or desktop, `IShellWindows` → match HWND → `IShellBrowser`/`IFolderView` → folder path + selected item paths (≤ 50). Desktop folder = `FOLDERID_Desktop`.

- [ ] **Step 1:** Extend `tools/uia-probe` to print `FocusFacts` + `classify` every 2 s; run it over: desktop, Explorer list/address/search, Chrome/Edge/Zen address bar, page body, page input, WeChat input, Notepad, VS Code, Word (whatever is installed). Paste the table into `uia-probe-results.md`. Adjust the Document/None rule to what the table shows (more conservative only).
- [ ] **Step 2: tests** for `classify`: one `#[test]` per probe row (`desktop_icon_is_not_editable`, `explorer_list_item_is_not_editable`, `explorer_address_edit_is_editable`, `browser_page_document_readonly_is_not_editable`, `browser_input_is_editable`, `wechat_pane_is_unknown`, `password_is_editable`, `no_focus_is_unknown`).
- [ ] **Step 3:** FAIL → implement `classify` → PASS.
- [ ] **Step 4:** Implement `read_scene` (Windows) and macOS stub (`SceneInfo::default()`), add `#[ignore] live_scene_explorer` that opens `explorer.exe <temp dir with 2 files>`, selects nothing, asserts kind NotEditable and folder == temp dir.
- [ ] **Step 5:** `cargo test … scene` PASS; run the ignored test once by hand. Commit `feat(platform): read the scene at the hotkey press`.

### Task 8: Runtime + view reducer + prompt

**Files:** Create `agents/view.rs`, `agents/runtime.rs`; Modify `models.rs` (`OverlayState::Agent`, `AgentView` types, `HistoryItem.agent`), `state.rs` (`agent: AgentRuntime`), `events.rs`, `src/lib/types.ts`, `src/lib/agentView.ts` (TS helpers only if needed)

**Interfaces — Produces:**
```rust
// models.rs (serde snake_case, mirrored in types.ts)
pub enum AgentPhase { Starting, Thinking, Working, Waiting, Done, Failed, Cancelled }
pub struct AgentToolView { pub id: String, pub title: String, pub status: String }
pub struct AgentPermissionView { pub request_id: u64, pub title: String, pub options: Vec<AgentOptionView> }
pub struct AgentOptionView { pub id: String, pub label: String, pub kind: String }
pub struct AgentView { pub agent_id: String, pub agent_name: String, pub instruction: String, pub phase: AgentPhase,
    pub text: String, pub tools: Vec<AgentToolView>, pub plan: Vec<PlanEntryView>, pub permission: Option<AgentPermissionView>, pub error: Option<String> }
pub struct AgentRecord { pub agent_id: String, pub agent_name: String, pub cwd: String, pub outcome: String }
// OverlayPayload gains `agent: Option<AgentView>`; HistoryItem gains `#[serde(default)] agent: Option<AgentRecord>`

// view.rs
pub fn apply(view: &mut AgentView, ev: &AgentEvent, permission_id: impl FnMut() -> u64);  // tools keep last 5; Exited while not Done/Cancelled → Failed with message
pub fn finish(view: &mut AgentView, stop: Result<StopReason, String>);
pub fn build_prompt(instruction: &str, scene: &SceneInfo, app_name: Option<&str>) -> Vec<ContentBlock>;
pub fn should_reuse(last: Option<(&str /*agent*/, &Path /*cwd*/, u64 /*ended_ms*/)>, agent: &str, cwd: &Path, now_ms: u64) -> bool; // ≤ 600_000 ms
pub fn task_cwd(scene: &SceneInfo, home: &Path) -> PathBuf;   // scene.folder else home

// runtime.rs
pub struct AgentRuntime { /* Mutex<Option<Live>>, current task, permission map u64→rpc id */ }
impl AgentRuntime {
    pub fn new() -> Self;
    pub fn is_busy(&self) -> bool;
    pub fn prewarm(&self, app: &AppHandle, entry: AgentEntry, launch: Launchable, cwd: PathBuf);
    pub async fn run(&self, app: &AppHandle, state: &Arc<SharedState>, entry: AgentEntry, launch: Launchable, cwd: PathBuf, prompt: Vec<ContentBlock>, instruction: String) -> AgentView; // pushes overlay updates, returns final view
    pub fn answer(&self, request_id: u64, option_id: Option<String>);
    pub fn cancel(&self);              // pending permissions → cancelled first, then session/cancel
    pub fn reap_idle(&self, now_ms: u64); // kill process idle ≥ 600_000 ms (called from a 60 s ticker in lib.rs setup)
}
```
Prompt text block 2 (only parts that exist): `（场景：用户在「{app}」{中 folder}{，选中了 N 个文件}；窗口标题：{title}）`. Each selected file → `ResourceLink { uri: file:///…, name }`. `auth_required` → Failed with `{name} 未登录，请先在终端运行 {requires} 登录`. Process spawn failure → Failed with the OS message. Overlay updates throttled to ≤ 1 per 50 ms (coalesce chunks).

- [ ] **Step 1: tests** (view.rs): `chunks_accumulate_and_thoughts_set_thinking`, `tool_updates_change_status_and_keep_last_five`, `permission_sets_waiting_and_answer_clears`, `exit_mid_turn_is_failed_with_message`, `cancelled_stop_reason_is_cancelled`, `prompt_has_instruction_scene_and_file_links`, `prompt_without_folder_omits_location`, `reuse_only_same_agent_same_cwd_within_ten_minutes`, `cwd_falls_back_to_home`. Runtime: `#[tokio::test] run_against_fake_agent_reaches_done` using a fake agent = `cargo` test binary? → use a tiny node script written to temp (`#[ignore]` if node missing) OR inject a duplex-backed `Live` via a `#[cfg(test)] fn with_transport`. Use the injection.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** PASS. **Step 5:** Commit `feat(agents): runtime, panel view and prompt`.

### Task 9: Dictation routing

**Files:** Modify `dictation/mod.rs`, `state.rs` (`agent_job: Mutex<Option<AgentJob>>`), `overlay.rs` (`listening_payload` shows agent name), `hotkey.rs` (Esc → agent cancel/close when the panel is up), `commands/agents.rs` (`agent_answer_permission(request_id, option_id: Option<String>)`, `agent_cancel()`, `agent_close()`), `lib.rs` (register, 60 s reap ticker)

**Interfaces — Produces:**
```rust
pub struct AgentJob { pub entry: AgentEntry, pub launch: Launchable, pub scene: SceneInfo, pub cwd: PathBuf }
pub enum PressRoute { Rewrite, Agent, Dictate, Busy }   // Busy = agent running and scene NotEditable
pub fn route_press(has_selection: bool, scene: FocusKind, agent_ready: bool, agent_busy: bool) -> PressRoute;
```
`route_press`: selection → Rewrite; scene NotEditable && agent_ready && busy → Busy; NotEditable && agent_ready → Agent; else Dictate. `agent_ready` = `config.agent_mode && default_agent` resolves to a Ready entry (status cached from the last `list_agents`, refreshed on config save and at startup in background — never probed at the press).
Flow: `begin_recording` reads scene (after selection), routes; Agent → store `AgentJob`, `prewarm`, overlay listening payload gets `agent_name` (new `OverlayPayload.agent_target: Option<String>`). Busy → Silent-style capsule with `上一个任务还在进行` for 2.2 s, no recording. `finish_recording`/`process_recorded_audio`: when an `AgentJob` was taken → run the normal transcription+style pipeline, then instead of pasting: history item (agent record, outcome later), `runtime.run(…)`, update history `polished_text` = final text, `status` from phase; overlay stays `Agent` until closed. Daily stats not recorded for agent items.

- [ ] **Step 1: tests:** `route_press` table (5 cases incl. Review Focus #5); `agent_items_are_not_counted_in_stats` (pure check used by `record_stat_and_emit`).
- [ ] **Step 2:** FAIL → implement → PASS; `cargo test` all green.
- [ ] **Step 3:** Commit `feat(dictation): route presses outside text fields to the agent`.

### Task 10: Capsule panel (frontend)

**Files:** Create `src/overlay/AgentPanel.tsx`, `src/lib/agentPanel.ts` + `agentPanel.test.ts`; Modify `src/overlay/OverlayApp.tsx`, `overlay.rs` (size: Agent → width 440, height = `agent_panel_height(view)` clamp 140..=360 computed from line estimate; clickable), `src/lib/tauri/{bridge,mock}.ts` (+ commands; mock emits a scripted run behind `?agent`), `CLAUDE.md` (mention `?agent` preview)

**Interfaces — Consumes:** `AgentView` types; commands `agentAnswerPermission(requestId, optionId|null)`, `agentCancel()`, `agentClose()`, `copyText`.
TS helpers (tested): `phaseLabel(phase): string` (`准备中`/`思考中`/`执行中`/`等待你确认`/`完成`/`失败`/`已取消`), `toolGlyph(status)`, `tailLines(text, n)`.

- [ ] **Step 1:** `node src/lib/agentPanel.test.ts` tests for the helpers → FAIL → implement → PASS.
- [ ] **Step 2:** Panel: header (agent name + phase), instruction line (1 line, ellipsis), plan list, last tools, streaming text (scroll, stick to bottom), permission buttons in order, footer 复制/关闭 when finished, 取消 while running. Listening capsule shows the agent name where the rewrite label sits. Motion from `capsuleMotion.ts` for the dots; expand with a height transition.
- [ ] **Step 3:** `pnpm build` passes; preview `web` at `/overlay.html?agent` (mock run) — screenshot each phase.
- [ ] **Step 4:** Commit `feat(overlay): agent panel`.

### Task 11: Settings — Agent section

**Files:** Create `src/components/settings/AgentSection.tsx`; Modify `SettingsView.tsx`, `bridge.ts`/`mock.ts` (list/prepare/remove/size + `agent-prepare-log` event).

- [ ] **Step 1:** Section rows: switch “不在输入框时交给 Agent” (disabled until default agent is Ready); list of agents (icon/name/version/status chip; “准备”/“删除”/“停用” actions; experimental tag for Pi); default agent radio among Ready; “添加 ACP 命令” form (name, program, args one per line); adapters size + “清除”. No helper captions.
- [ ] **Step 2:** `pnpm build`; preview in `web` with mock (several statuses), screenshot.
- [ ] **Step 3:** Commit `feat(settings): agent section`.

### Task 12: End-to-end verification

- [ ] `cargo test --manifest-path src-tauri/Cargo.toml` all pass; every `node src/lib/*.test.ts` passes; `pnpm build` passes.
- [ ] Live: `cargo test … live_ -- --ignored --nocapture` for scene + an ignored `live_agy_roundtrip` / `live_claude_roundtrip` (spawn via `status_of` + runtime, prompt “只回答：OK”, expect Done with text containing OK).
- [ ] `pnpm build:installer` (or `tauri build --no-bundle`) and compare `neatsay.exe` size to 34,783,744; record delta in the PR description.
- [ ] `pnpm tauri dev` manual pass: desktop → agent; Explorer folder with selected files → agent in that folder; Notepad → dictation; text selected → rewrite; Esc during permission; second press while busy.
- [ ] Commit any fixes; summarize what could not be verified (Codex not installed).
