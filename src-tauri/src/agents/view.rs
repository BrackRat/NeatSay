//! Turning what an agent reports into what the panel shows, and the prompt we
//! send it. Pure functions; the runtime feeds them.

use crate::agents::acp::{AgentEvent, ContentBlock, StopReason};
pub use crate::models::{AgentOptionView, AgentPermissionView, AgentPhase, AgentToolView, AgentView, PlanEntryView};
pub use crate::platform::SceneInfo;
use std::path::{Path, PathBuf};

/// Tools the panel keeps; older ones scroll away.
const MAX_TOOLS: usize = 5;
/// A finished session is reused for the next task within this long.
pub const REUSE_MS: u64 = 600_000;

pub fn new_view(agent_id: &str, agent_name: &str, instruction: &str) -> AgentView {
    AgentView {
        agent_id: agent_id.into(),
        agent_name: agent_name.into(),
        instruction: instruction.into(),
        phase: AgentPhase::Starting,
        text: String::new(),
        tools: Vec::new(),
        plan: Vec::new(),
        permission: None,
        queued: Vec::new(),
        error: None,
    }
}

/// Applies one event. `permission_id` hands out the id the panel answers with.
pub fn apply(view: &mut AgentView, ev: &AgentEvent, mut permission_id: impl FnMut() -> u64) {
    if view.phase.is_finished() {
        return;
    }
    let working = |v: &mut AgentView| {
        if v.permission.is_none() {
            v.phase = AgentPhase::Working;
        }
    };
    match ev {
        AgentEvent::MessageChunk(t) => {
            view.text.push_str(t);
            working(view);
        }
        AgentEvent::ThoughtChunk => {
            if view.permission.is_none() && view.text.is_empty() {
                view.phase = AgentPhase::Thinking;
            }
        }
        AgentEvent::ToolCall { id, title, status } => {
            view.tools.retain(|t| &t.id != id);
            view.tools.push(AgentToolView { id: id.clone(), title: title.clone(), status: status.as_str().into() });
            if view.tools.len() > MAX_TOOLS {
                let extra = view.tools.len() - MAX_TOOLS;
                view.tools.drain(..extra);
            }
            working(view);
        }
        AgentEvent::ToolCallUpdate { id, title, status } => {
            if let Some(t) = view.tools.iter_mut().find(|t| &t.id == id) {
                if let Some(title) = title {
                    t.title = title.clone();
                }
                if let Some(s) = status {
                    t.status = s.as_str().into();
                }
            }
        }
        AgentEvent::Plan(entries) => {
            view.plan = entries.iter().map(|e| PlanEntryView { content: e.content.clone(), status: e.status.clone() }).collect();
        }
        AgentEvent::Permission(ask) => {
            let asked = AgentPermissionView {
                request_id: permission_id(),
                title: ask.title.clone(),
                options: ask
                    .options
                    .iter()
                    .map(|o| AgentOptionView { id: o.id.clone(), label: o.label.clone(), kind: o.kind.clone() })
                    .collect(),
            };
            if view.permission.is_some() {
                view.queued.push(asked);
            } else {
                view.permission = Some(asked);
            }
            view.phase = AgentPhase::Waiting;
        }
        AgentEvent::Exited(reason) => {
            view.phase = AgentPhase::Failed;
            view.permission = None;
            view.queued.clear();
            view.error = Some(reason.clone().unwrap_or_else(|| "Agent 意外退出".into()));
        }
    }
}

/// The user answered (or the runtime dropped) permission `request_id`.
pub fn permission_answered(view: &mut AgentView, request_id: u64) {
    if view.permission.as_ref().is_some_and(|p| p.request_id == request_id) {
        view.permission = (!view.queued.is_empty()).then(|| view.queued.remove(0));
    } else {
        view.queued.retain(|p| p.request_id != request_id);
    }
    if !view.phase.is_finished() && view.phase == AgentPhase::Waiting && view.permission.is_none() {
        view.phase = AgentPhase::Working;
    }
}

/// The turn ended: how `session/prompt` returned.
pub fn finish(view: &mut AgentView, stop: Result<StopReason, String>) {
    view.permission = None;
    view.queued.clear();
    if view.phase.is_finished() {
        return;
    }
    let fail = |v: &mut AgentView, m: &str| {
        v.phase = AgentPhase::Failed;
        v.error = Some(m.into());
    };
    match stop {
        Ok(StopReason::EndTurn) => view.phase = AgentPhase::Done,
        Ok(StopReason::Cancelled) => view.phase = AgentPhase::Cancelled,
        Ok(StopReason::MaxTokens) => fail(view, "回复超出长度上限"),
        Ok(StopReason::MaxTurnRequests) => fail(view, "步骤太多，Agent 停下了"),
        Ok(StopReason::Refusal) => fail(view, "Agent 拒绝了这个任务"),
        Ok(StopReason::Other(_)) => view.phase = AgentPhase::Done,
        Err(m) => fail(view, &m),
    }
}

/// The task as spoken, then what we know of where it was said, then the files.
pub fn build_prompt(instruction: &str, scene: &SceneInfo, app_name: Option<&str>) -> Vec<ContentBlock> {
    let mut blocks = vec![ContentBlock::Text(instruction.into())];
    let mut parts = Vec::new();
    if let Some(app) = app_name.filter(|a| !a.is_empty()) {
        let mut s = format!("用户在「{app}」");
        if let Some(folder) = &scene.folder {
            s.push_str(&format!("中 {}", folder.display()));
        }
        if !scene.selected_files.is_empty() {
            s.push_str(&format!("，选中了 {} 个文件", scene.selected_files.len()));
        }
        parts.push(s);
    } else if let Some(folder) = &scene.folder {
        parts.push(format!("当前文件夹 {}", folder.display()));
    }
    if !scene.window_title.is_empty() {
        parts.push(format!("窗口标题：{}", scene.window_title));
    }
    if !parts.is_empty() {
        blocks.push(ContentBlock::Text(format!("（场景：{}）", parts.join("；"))));
    }
    for f in &scene.selected_files {
        let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        blocks.push(ContentBlock::ResourceLink { uri: file_uri(f), name });
    }
    blocks
}

/// `file:///C:/a%20b.txt`: backslashes become slashes, everything outside the
/// unreserved set (and `/`, `:`) is percent-encoded as UTF-8.
pub fn file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file:///");
    for b in raw.trim_start_matches('/').bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/:".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Whether the last session (agent, cwd, when its turn ended) can take this task.
pub fn should_reuse(last: Option<(&str, &Path, u64)>, agent: &str, cwd: &Path, now_ms: u64) -> bool {
    match last {
        Some((a, c, ended)) => a == agent && c == cwd && now_ms.saturating_sub(ended) <= REUSE_MS,
        None => false,
    }
}

/// Where the agent works: the folder in view, else the user's home.
pub fn task_cwd(scene: &SceneInfo, home: &Path) -> PathBuf {
    scene.folder.clone().unwrap_or_else(|| home.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::acp::{PermOption, PermissionAsk, PlanEntry, ToolStatus};
    use crate::platform::FocusKind;
    use serde_json::json;

    fn view() -> AgentView {
        new_view("claude", "Claude Code", "整理桌面")
    }

    fn tool(id: &str) -> AgentEvent {
        AgentEvent::ToolCall { id: id.into(), title: format!("tool {id}"), status: ToolStatus::Pending }
    }

    #[test]
    fn chunks_accumulate_and_thoughts_set_thinking() {
        let mut v = view();
        assert_eq!(v.phase, AgentPhase::Starting);
        apply(&mut v, &AgentEvent::ThoughtChunk, || 0);
        assert_eq!(v.phase, AgentPhase::Thinking);
        apply(&mut v, &AgentEvent::MessageChunk("你好".into()), || 0);
        apply(&mut v, &AgentEvent::MessageChunk("，世界".into()), || 0);
        assert_eq!(v.text, "你好，世界");
        assert_eq!(v.phase, AgentPhase::Working);
        apply(&mut v, &AgentEvent::Plan(vec![PlanEntry { content: "a".into(), status: "pending".into() }]), || 0);
        assert_eq!(v.plan.len(), 1);
    }

    #[test]
    fn tool_updates_change_status_and_keep_last_five() {
        let mut v = view();
        for i in 0..7 {
            apply(&mut v, &tool(&i.to_string()), || 0);
        }
        assert_eq!(v.tools.len(), 5);
        assert_eq!(v.tools[0].id, "2");
        assert_eq!(v.phase, AgentPhase::Working);
        apply(&mut v, &AgentEvent::ToolCallUpdate { id: "6".into(), title: Some("写文件".into()), status: Some(ToolStatus::Completed) }, || 0);
        let last = v.tools.last().unwrap();
        assert_eq!((last.title.as_str(), last.status.as_str()), ("写文件", "completed"));
        // An update for a tool already dropped is ignored.
        apply(&mut v, &AgentEvent::ToolCallUpdate { id: "0".into(), title: None, status: Some(ToolStatus::Failed) }, || 0);
        assert_eq!(v.tools.len(), 5);
    }

    #[test]
    fn permission_sets_waiting_and_answer_clears() {
        let mut v = view();
        let ask = PermissionAsk {
            rpc_id: json!(9),
            title: "删除 a.txt".into(),
            options: vec![PermOption { id: "ok".into(), label: "允许".into(), kind: "allow_once".into() }],
        };
        apply(&mut v, &AgentEvent::Permission(ask), || 41);
        assert_eq!(v.phase, AgentPhase::Waiting);
        let p = v.permission.clone().unwrap();
        assert_eq!((p.request_id, p.title.as_str(), p.options[0].label.as_str()), (41, "删除 a.txt", "允许"));
        permission_answered(&mut v, 41);
        assert!(v.permission.is_none());
        assert_eq!(v.phase, AgentPhase::Working);
        // A stale id changes nothing.
        permission_answered(&mut v, 41);
        assert_eq!(v.phase, AgentPhase::Working);
    }

    #[test]
    fn second_permission_waits_behind_the_first() {
        let mut v = view();
        let ask = |t: &str| AgentEvent::Permission(PermissionAsk { rpc_id: json!(t), title: t.into(), options: vec![] });
        let mut ids = 0u64;
        apply(&mut v, &ask("a"), || { ids += 1; ids });
        apply(&mut v, &ask("b"), || { ids += 1; ids });
        // The oldest ask is shown; the other waits.
        assert_eq!(v.permission.as_ref().unwrap().title, "a");
        permission_answered(&mut v, 1);
        assert_eq!(v.permission.as_ref().unwrap().title, "b");
        assert_eq!(v.phase, AgentPhase::Waiting);
        permission_answered(&mut v, 2);
        assert!(v.permission.is_none());
        assert_eq!(v.phase, AgentPhase::Working);
        // Answering a queued ask out of order (cancel) drops it from the queue.
        apply(&mut v, &ask("c"), || { ids += 1; ids });
        apply(&mut v, &ask("d"), || { ids += 1; ids });
        permission_answered(&mut v, 4);
        permission_answered(&mut v, 3);
        assert!(v.permission.is_none());
    }

    #[test]
    fn exit_mid_turn_is_failed_with_message() {
        let mut v = view();
        apply(&mut v, &AgentEvent::Exited(Some("boom".into())), || 0);
        assert_eq!(v.phase, AgentPhase::Failed);
        assert_eq!(v.error.as_deref(), Some("boom"));
        let mut v = view();
        apply(&mut v, &AgentEvent::Exited(None), || 0);
        assert_eq!(v.error.as_deref(), Some("Agent 意外退出"));
        // After the turn has ended, exiting changes nothing.
        let mut v = view();
        finish(&mut v, Ok(StopReason::EndTurn));
        apply(&mut v, &AgentEvent::Exited(None), || 0);
        assert_eq!(v.phase, AgentPhase::Done);
    }

    #[test]
    fn cancelled_stop_reason_is_cancelled() {
        let mut v = view();
        finish(&mut v, Ok(StopReason::Cancelled));
        assert_eq!(v.phase, AgentPhase::Cancelled);
        let mut v = view();
        finish(&mut v, Ok(StopReason::Refusal));
        assert_eq!(v.phase, AgentPhase::Failed);
        assert_eq!(v.error.as_deref(), Some("Agent 拒绝了这个任务"));
        let mut v = view();
        finish(&mut v, Err("网络错误".into()));
        assert_eq!((v.phase, v.error.as_deref()), (AgentPhase::Failed, Some("网络错误")));
        // finish also drops an unanswered permission.
        let mut v = view();
        v.permission = Some(AgentPermissionView { request_id: 1, title: String::new(), options: vec![] });
        finish(&mut v, Ok(StopReason::EndTurn));
        assert!(v.permission.is_none());
        assert_eq!(v.phase, AgentPhase::Done);
    }

    #[test]
    fn prompt_has_instruction_scene_and_file_links() {
        let scene = SceneInfo {
            kind: FocusKind::NotEditable,
            window_title: "下载 - 文件资源管理器".into(),
            folder: Some(PathBuf::from("C:\\Users\\me\\Downloads")),
            selected_files: vec![PathBuf::from("C:\\Users\\me\\Downloads\\a b.pdf"), PathBuf::from("C:\\Users\\me\\Downloads\\c.png")],
        };
        let blocks = build_prompt("把这两个文件重命名", &scene, Some("文件资源管理器"));
        assert_eq!(blocks[0], ContentBlock::Text("把这两个文件重命名".into()));
        assert_eq!(
            blocks[1],
            ContentBlock::Text("（场景：用户在「文件资源管理器」中 C:\\Users\\me\\Downloads，选中了 2 个文件；窗口标题：下载 - 文件资源管理器）".into())
        );
        assert_eq!(
            blocks[2],
            ContentBlock::ResourceLink { uri: "file:///C:/Users/me/Downloads/a%20b.pdf".into(), name: "a b.pdf".into() }
        );
        assert_eq!(blocks.len(), 4);
    }

    #[test]
    fn prompt_without_folder_omits_location() {
        let scene = SceneInfo { kind: FocusKind::NotEditable, window_title: "".into(), ..Default::default() };
        assert_eq!(build_prompt("查天气", &scene, None), vec![ContentBlock::Text("查天气".into())]);
        let scene = SceneInfo { window_title: "新标签页".into(), ..Default::default() };
        assert_eq!(
            build_prompt("查天气", &scene, Some("Chrome"))[1],
            ContentBlock::Text("（场景：用户在「Chrome」；窗口标题：新标签页）".into())
        );
    }

    #[test]
    fn reuse_only_same_agent_same_cwd_within_ten_minutes() {
        let cwd = Path::new("C:\\a");
        assert!(should_reuse(Some(("claude", cwd, 1_000)), "claude", cwd, 601_000));
        assert!(!should_reuse(Some(("claude", cwd, 1_000)), "claude", cwd, 601_001));
        assert!(!should_reuse(Some(("codex", cwd, 1_000)), "claude", cwd, 2_000));
        assert!(!should_reuse(Some(("claude", Path::new("C:\\b"), 1_000)), "claude", cwd, 2_000));
        assert!(!should_reuse(None, "claude", cwd, 2_000));
    }

    #[test]
    fn cwd_falls_back_to_home() {
        let home = Path::new("C:\\Users\\me");
        assert_eq!(task_cwd(&SceneInfo::default(), home), home);
        let scene = SceneInfo { folder: Some(PathBuf::from("D:\\work")), ..Default::default() };
        assert_eq!(task_cwd(&scene, home), PathBuf::from("D:\\work"));
    }
}
