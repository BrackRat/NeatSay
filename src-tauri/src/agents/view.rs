//! Turning what an agent reports into what the panel shows, and the prompt we
//! send it. Pure functions; the runtime feeds them.

use crate::agents::acp::{AgentEvent, ContentBlock, StopReason, ToolContent, ToolInfo};
pub use crate::models::{
    AgentStep, AgentOptionView, AgentPermissionView, AgentPhase, AgentToolContent, AgentToolView, AgentView, PastTurn,
    PlanEntryView,
};
pub use crate::platform::SceneInfo;
use std::path::{Path, PathBuf};

/// Timeline entries the panel keeps; older ones are dropped.
pub const MAX_ENTRIES: usize = 120;
/// Largest picture kept (base64 bytes).
const MAX_IMAGE: usize = 3 << 20;
/// A finished session is reused for the next task within this long.
pub const REUSE_MS: u64 = 600_000;
/// Earlier turns of a session the panel shows, and how many steps of each.
pub const MAX_TURNS: usize = 6;
pub const MAX_TURN_ENTRIES: usize = 40;

pub fn new_view(agent_id: &str, agent_name: &str, instruction: &str) -> AgentView {
    AgentView {
        agent_id: agent_id.into(),
        agent_name: agent_name.into(),
        instruction: instruction.into(),
        phase: AgentPhase::Starting,
        text: String::new(),
        entries: Vec::new(),
        dropped: 0,
        plan: Vec::new(),
        permission: None,
        earlier: Vec::new(),
        attention_thumb: None,
        queued: Vec::new(),
        error: None,
    }
}

/// A finished turn as it is read back later: the reply and the tool rows, without
/// thoughts, pictures or tool output, so the panel stays light.
pub fn past_turn(v: &AgentView) -> PastTurn {
    let mut entries: Vec<AgentStep> = v
        .entries
        .iter()
        .filter_map(|e| match e {
            AgentStep::Text { .. } => Some(e.clone()),
            AgentStep::Tool { tool } => {
                Some(AgentStep::Tool { tool: AgentToolView { output: None, content: Vec::new(), ..tool.clone() } })
            }
            _ => None,
        })
        .collect();
    if entries.len() > MAX_TURN_ENTRIES {
        entries.drain(..entries.len() - MAX_TURN_ENTRIES);
    }
    PastTurn {
        instruction: v.instruction.clone(),
        entries,
        phase: v.phase,
        error: v.error.clone(),
        attention_thumb: v.attention_thumb.clone(),
    }
}

/// Adds `turn` to a session's turns, keeping the last `MAX_TURNS`.
pub fn remember(turns: &mut Vec<PastTurn>, turn: PastTurn) {
    turns.push(turn);
    if turns.len() > MAX_TURNS {
        turns.drain(..turns.len() - MAX_TURNS);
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
            match view.entries.last_mut() {
                Some(AgentStep::Text { text }) => text.push_str(t),
                _ => {
                    if !view.text.is_empty() {
                        view.text.push_str("\n\n");
                    }
                    push_entry(view, AgentStep::Text { text: t.clone() });
                }
            }
            view.text.push_str(t);
            working(view);
        }
        AgentEvent::MessageImage { mime, data } => {
            if data.len() <= MAX_IMAGE {
                push_entry(view, AgentStep::Image { mime: mime.clone(), data: data.clone() });
            }
            working(view);
        }
        AgentEvent::ThoughtChunk(t) => {
            match view.entries.last_mut() {
                Some(AgentStep::Thought { text }) => text.push_str(t),
                _ => push_entry(view, AgentStep::Thought { text: t.clone() }),
            }
            if view.permission.is_none() && view.text.is_empty() {
                view.phase = AgentPhase::Thinking;
            }
        }
        AgentEvent::ToolCall(info) | AgentEvent::ToolCallUpdate(info) => {
            let found = view.entries.iter_mut().find_map(|e| match e {
                AgentStep::Tool { tool } if tool.id == info.id => Some(tool),
                _ => None,
            });
            match found {
                Some(tool) => merge_tool(tool, info),
                None => {
                    let mut tool = AgentToolView { id: info.id.clone(), status: "pending".into(), kind: "other".into(), ..Default::default() };
                    merge_tool(&mut tool, info);
                    push_entry(view, AgentStep::Tool { tool });
                }
            }
            if matches!(ev, AgentEvent::ToolCall(_)) {
                working(view);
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

fn push_entry(view: &mut AgentView, entry: AgentStep) {
    view.entries.push(entry);
    if view.entries.len() > MAX_ENTRIES {
        let extra = view.entries.len() - MAX_ENTRIES;
        view.entries.drain(..extra);
        view.dropped += extra as u32;
    }
}

/// Fills in what `info` carries; what it leaves out stays as it was.
fn merge_tool(tool: &mut AgentToolView, info: &ToolInfo) {
    if let Some(v) = &info.title {
        tool.title = v.clone();
    }
    if let Some(v) = &info.kind {
        tool.kind = v.clone();
    }
    if let Some(v) = info.status {
        tool.status = v.as_str().into();
    }
    if let Some(v) = &info.locations {
        tool.locations = v.clone();
    }
    if let Some(v) = &info.command {
        tool.command = Some(v.clone());
    }
    if let Some(v) = &info.output {
        tool.output = Some(v.clone());
    }
    if let Some(v) = &info.content {
        tool.content = v
            .iter()
            .map(|c| match c {
                ToolContent::Text(text) => AgentToolContent::Text { text: text.clone() },
                ToolContent::Diff { path, old_text, new_text } => {
                    AgentToolContent::Diff { path: path.clone(), old_text: old_text.clone(), new_text: new_text.clone() }
                }
            })
            .collect();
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
/// Said while the agent worked: its turn was stopped for these words.
pub const INTERJECTION_NOTE: &str = "插话：用户在你上一轮工作时打断了你，那一轮已停止；请按用户这句话调整后继续。";

/// The user's words alone, then one context block with the scene and `extra` lines
/// (each a short "标签：…" fact), then links to the selected files.
pub fn build_prompt(instruction: &str, scene: &SceneInfo, app_name: Option<&str>, extra: &[String]) -> Vec<ContentBlock> {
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
    let mut lines = Vec::new();
    if !parts.is_empty() {
        lines.push(format!("场景：{}", parts.join("；")));
    }
    lines.extend(extra.iter().cloned());
    if !lines.is_empty() {
        blocks.push(ContentBlock::Context(lines));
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
    use crate::agents::acp::{PermOption, PermissionAsk, PlanEntry, ToolContent, ToolInfo, ToolStatus};
    use crate::platform::FocusKind;
    use serde_json::json;

    fn view() -> AgentView {
        new_view("claude", "Claude Code", "整理桌面")
    }

    fn tool(id: &str) -> AgentEvent {
        AgentEvent::ToolCall(ToolInfo {
            id: id.into(),
            title: Some(format!("tool {id}")),
            kind: Some("execute".into()),
            status: Some(ToolStatus::Pending),
            ..Default::default()
        })
    }

    fn tool_of(v: &AgentView, i: usize) -> &AgentToolView {
        match &v.entries[i] {
            AgentStep::Tool { tool } => tool,
            other => panic!("entry {i} is {other:?}"),
        }
    }

    #[test]
    fn the_timeline_keeps_arrival_order() {
        let mut v = view();
        assert_eq!(v.phase, AgentPhase::Starting);
        apply(&mut v, &AgentEvent::ThoughtChunk("先看".into()), || 0);
        apply(&mut v, &AgentEvent::ThoughtChunk("看文件".into()), || 0);
        assert_eq!(v.phase, AgentPhase::Thinking);
        apply(&mut v, &AgentEvent::MessageChunk("你好".into()), || 0);
        apply(&mut v, &AgentEvent::MessageChunk("，我来看看。".into()), || 0);
        apply(&mut v, &tool("t1"), || 0);
        apply(&mut v, &AgentEvent::MessageChunk("好了".into()), || 0);
        apply(&mut v, &AgentEvent::MessageImage { mime: "image/png".into(), data: "AA".into() }, || 0);
        assert_eq!(
            v.entries,
            vec![
                AgentStep::Thought { text: "先看看文件".into() },
                AgentStep::Text { text: "你好，我来看看。".into() },
                AgentStep::Tool { tool: tool_of(&v, 2).clone() },
                AgentStep::Text { text: "好了".into() },
                AgentStep::Image { mime: "image/png".into(), data: "AA".into() },
            ]
        );
        // The reply as one text (copy, history) joins the paragraphs said around the tools.
        assert_eq!(v.text, "你好，我来看看。\n\n好了");
        assert_eq!(v.phase, AgentPhase::Working);
        apply(&mut v, &AgentEvent::Plan(vec![PlanEntry { content: "a".into(), status: "pending".into() }]), || 0);
        assert_eq!(v.plan.len(), 1);
    }

    #[test]
    fn tool_updates_fill_in_the_call_in_place() {
        let mut v = view();
        apply(&mut v, &tool("t1"), || 0);
        apply(&mut v, &tool("t2"), || 0);
        apply(
            &mut v,
            &AgentEvent::ToolCallUpdate(ToolInfo {
                id: "t1".into(),
                status: Some(ToolStatus::Completed),
                command: Some("ls".into()),
                output: Some("a.txt".into()),
                content: Some(vec![ToolContent::Diff { path: "a".into(), old_text: None, new_text: "x".into() }]),
                locations: Some(vec!["C:\\a".into()]),
                ..Default::default()
            }),
            || 0,
        );
        let t = tool_of(&v, 0);
        assert_eq!((t.title.as_str(), t.kind.as_str(), t.status.as_str()), ("tool t1", "execute", "completed"));
        assert_eq!(t.command.as_deref(), Some("ls"));
        assert_eq!(t.output.as_deref(), Some("a.txt"));
        assert_eq!(t.locations, vec!["C:\\a".to_string()]);
        assert_eq!(t.content, vec![AgentToolContent::Diff { path: "a".into(), old_text: None, new_text: "x".into() }]);
        assert_eq!(tool_of(&v, 1).status, "pending");
        // An update for a call never seen adds it, rather than losing it.
        apply(&mut v, &AgentEvent::ToolCallUpdate(ToolInfo { id: "t9".into(), title: Some("late".into()), ..Default::default() }), || 0);
        assert_eq!(tool_of(&v, 2).title, "late");
    }

    #[test]
    fn a_long_timeline_drops_its_oldest_entries() {
        let mut v = view();
        for i in 0..(MAX_ENTRIES + 5) {
            apply(&mut v, &tool(&i.to_string()), || 0);
        }
        assert_eq!(v.entries.len(), MAX_ENTRIES);
        assert_eq!(v.dropped, 5);
        assert_eq!(tool_of(&v, 0).id, "5");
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
        let blocks = build_prompt("把这两个文件重命名", &scene, Some("文件资源管理器"), &[]);
        assert_eq!(blocks[0], ContentBlock::Text("把这两个文件重命名".into()));
        assert_eq!(
            blocks[1],
            ContentBlock::Context(vec![
                "场景：用户在「文件资源管理器」中 C:\\Users\\me\\Downloads，选中了 2 个文件；窗口标题：下载 - 文件资源管理器".into()
            ])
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
        assert_eq!(build_prompt("查天气", &scene, None, &[]), vec![ContentBlock::Text("查天气".into())]);
        let scene = SceneInfo { window_title: "新标签页".into(), ..Default::default() };
        assert_eq!(
            build_prompt("查天气", &scene, Some("Chrome"), &[])[1],
            ContentBlock::Context(vec!["场景：用户在「Chrome」；窗口标题：新标签页".into()])
        );
    }

    #[test]
    fn what_neatsay_adds_is_one_context_block_apart_from_the_words() {
        let scene = SceneInfo { window_title: "新标签页".into(), ..Default::default() };
        let extra = vec![INTERJECTION_NOTE.to_string(), "屏幕：截图 C:\\T\\screen.png".to_string()];
        let blocks = build_prompt("不是 Data，是 Date", &scene, Some("Chrome"), &extra);
        assert_eq!(blocks[0], ContentBlock::Text("不是 Data，是 Date".into()));
        let ContentBlock::Context(lines) = &blocks[1] else { panic!("{blocks:?}") };
        assert!(lines[0].starts_with("场景：") && lines[1].starts_with("插话：") && lines[2].starts_with("屏幕："));
        assert!(lines.iter().all(|l| !l.starts_with('（')));
        // Nothing about the scene, but something to add: the block still comes.
        assert_eq!(build_prompt("查天气", &SceneInfo::default(), None, &extra).len(), 2);
    }

    #[test]
    fn remembered_turns_are_capped_and_light() {
        let mut v = view();
        apply(&mut v, &AgentEvent::ThoughtChunk("想".into()), || 0);
        apply(&mut v, &AgentEvent::MessageChunk("看".into()), || 0);
        apply(&mut v, &AgentEvent::MessageImage { mime: "image/png".into(), data: "AA".into() }, || 0);
        apply(&mut v, &tool("t1"), || 0);
        if let Some(AgentStep::Tool { tool }) = v.entries.last_mut() {
            tool.output = Some("很长的输出".into());
            tool.content = vec![AgentToolContent::Text { text: "x".into() }];
        }
        v.attention_thumb = Some("T".into());
        finish(&mut v, Ok(StopReason::Cancelled));
        let t = past_turn(&v);
        assert_eq!(t.instruction, "整理桌面");
        assert_eq!(t.phase, AgentPhase::Cancelled);
        assert_eq!(t.attention_thumb.as_deref(), Some("T"));
        // Only what is read back: the reply and the tool rows, without their output.
        assert_eq!(t.entries.len(), 2);
        assert_eq!(t.entries[0], AgentStep::Text { text: "看".into() });
        assert!(matches!(&t.entries[1], AgentStep::Tool { tool } if tool.output.is_none() && tool.content.is_empty()));

        let mut turns = Vec::new();
        for i in 0..(MAX_TURNS + 2) {
            let mut v = new_view("claude", "Claude Code", &format!("第{i}句"));
            for n in 0..(MAX_TURN_ENTRIES + 5) {
                apply(&mut v, &tool(&format!("x{n}")), || 0);
            }
            remember(&mut turns, past_turn(&v));
        }
        assert_eq!(turns.len(), MAX_TURNS);
        assert_eq!(turns[0].instruction, "第2句");
        assert_eq!(turns.last().unwrap().entries.len(), MAX_TURN_ENTRIES);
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
