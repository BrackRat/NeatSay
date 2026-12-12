//! The client side of the Agent Client Protocol (v1): the few calls NeatSay
//! makes and the updates it reads. Types are hand-written and tolerant: an
//! agent that sends more than we know is fine, one that sends less is too.

use crate::agents::rpc::{Incoming, RpcError, RpcPeer};
use serde_json::{json, Value};
use std::path::Path;

/// JSON-RPC code agents use for "log in first".
const AUTH_REQUIRED: i64 = -32000;
const METHOD_NOT_FOUND: i64 = -32601;

/// What the agent declared at `initialize`. Only the tests read it today;
/// `load_session` and the prompt capabilities are for the next version.
#[allow(dead_code)]
#[derive(Debug, Clone, Default)]
pub struct InitInfo {
    pub protocol_version: u64,
    pub auth_methods: Vec<AuthMethod>,
    pub load_session: bool,
    pub image: bool,
    pub embedded_context: bool,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct AuthMethod {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ContentBlock {
    Text(String),
    ResourceLink { uri: String, name: String },
    /// What NeatSay adds about the moment (scene, screen, interjection), one fact a line:
    /// never part of the user's words.
    Context(Vec<String>),
}

impl ContentBlock {
    /// `embedded`: the agent takes embedded context (`promptCapabilities.embeddedContext`).
    pub fn to_json_for(&self, embedded: bool) -> Value {
        match self {
            ContentBlock::Text(text) => json!({"type":"text","text":text}),
            ContentBlock::ResourceLink { uri, name } => json!({"type":"resource_link","uri":uri,"name":name}),
            ContentBlock::Context(lines) if embedded => json!({"type":"resource","resource":{
                "uri":"neatsay://context","mimeType":"text/plain","text":lines.join("\n")}}),
            // Agents may join text blocks with nothing between them: a paragraph of its own,
            // fenced and labelled, so it never reads as more of what the user said.
            ContentBlock::Context(lines) => json!({"type":"text","text":format!(
                "\n\n<neatsay-context>\n以下由 NeatSay 附上，不是用户说的话。\n{}\n</neatsay-context>",
                lines.join("\n"))}),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum StopReason {
    EndTurn,
    MaxTokens,
    MaxTurnRequests,
    Refusal,
    Cancelled,
    Other(String),
}

impl StopReason {
    pub fn parse(s: &str) -> StopReason {
        match s {
            "end_turn" => StopReason::EndTurn,
            "max_tokens" => StopReason::MaxTokens,
            "max_turn_requests" => StopReason::MaxTurnRequests,
            "refusal" => StopReason::Refusal,
            "cancelled" => StopReason::Cancelled,
            other => StopReason::Other(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    Pending,
    InProgress,
    Completed,
    Failed,
}

impl ToolStatus {
    fn parse(s: &str) -> Option<ToolStatus> {
        Some(match s {
            "pending" => ToolStatus::Pending,
            "in_progress" => ToolStatus::InProgress,
            "completed" => ToolStatus::Completed,
            "failed" => ToolStatus::Failed,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ToolStatus::Pending => "pending",
            ToolStatus::InProgress => "in_progress",
            ToolStatus::Completed => "completed",
            ToolStatus::Failed => "failed",
        }
    }
}

/// Longest tool output or file text kept for the panel; past it, the end is kept.
pub const MAX_TOOL_TEXT: usize = 4000;

/// A tool call as the panel shows it. In an update, `None` means unchanged.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ToolInfo {
    pub id: String,
    pub title: Option<String>,
    /// ACP's kind: read, edit, delete, move, search, execute, think, fetch, other.
    pub kind: Option<String>,
    pub status: Option<ToolStatus>,
    /// `path` or `path:line`.
    pub locations: Option<Vec<String>>,
    pub command: Option<String>,
    pub content: Option<Vec<ToolContent>>,
    pub output: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ToolContent {
    Text(String),
    Diff { path: String, old_text: Option<String>, new_text: String },
}

/// Keeps the last `MAX_TOOL_TEXT` characters, marked with a leading ellipsis.
pub fn keep_tail(s: &str) -> String {
    let n = s.chars().count();
    if n <= MAX_TOOL_TEXT {
        return s.to_string();
    }
    let tail: String = s.chars().skip(n - MAX_TOOL_TEXT).collect();
    format!("…{tail}")
}

fn parse_tool(u: &Value) -> ToolInfo {
    let text = |v: &Value| v.as_str().map(str::to_string);
    let title = u["title"].as_str().map(|s| {
        let s = s.trim();
        s.strip_prefix('`').and_then(|r| r.strip_suffix('`')).unwrap_or(s).to_string()
    });
    let locations = u["locations"].as_array().map(|ls| {
        ls.iter()
            .filter_map(|l| {
                let p = l["path"].as_str()?;
                Some(match l["line"].as_u64() {
                    Some(line) => format!("{p}:{line}"),
                    None => p.to_string(),
                })
            })
            .collect()
    });
    let command = match &u["rawInput"]["command"] {
        Value::String(s) => Some(s.clone()),
        Value::Array(a) => Some(a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")),
        _ => None,
    };
    let content = u["content"].as_array().map(|cs| {
        cs.iter()
            .filter_map(|c| match c["type"].as_str()? {
                "content" => c["content"]["text"].as_str().map(|s| ToolContent::Text(keep_tail(s))),
                "diff" => Some(ToolContent::Diff {
                    path: c["path"].as_str()?.to_string(),
                    old_text: c["oldText"].as_str().map(keep_tail),
                    new_text: keep_tail(c["newText"].as_str().unwrap_or("")),
                }),
                _ => None,
            })
            .collect()
    });
    let raw = &u["rawOutput"];
    let output = match raw {
        Value::String(s) => Some(s.clone()),
        Value::Object(_) => text(&raw["output"]).or_else(|| {
            let parts: Vec<&str> = ["stdout", "stderr"].iter().filter_map(|k| raw[*k].as_str()).filter(|s| !s.is_empty()).collect();
            (!parts.is_empty()).then(|| parts.join("\n"))
        }),
        _ => None,
    }
    .map(|s| keep_tail(&s));
    ToolInfo {
        id: str_of(&u["toolCallId"]),
        title,
        kind: text(&u["kind"]),
        status: u["status"].as_str().and_then(ToolStatus::parse),
        locations,
        command,
        content,
        output,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlanEntry {
    pub content: String,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PermOption {
    pub id: String,
    pub label: String,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PermissionAsk {
    /// The JSON-RPC id the answer goes back to.
    pub rpc_id: Value,
    pub title: String,
    pub options: Vec<PermOption>,
}

/// What a running agent tells us, reduced to what the panel shows.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentEvent {
    MessageChunk(String),
    MessageImage { mime: String, data: String },
    ThoughtChunk(String),
    ToolCall(ToolInfo),
    /// Only the fields the agent sent are `Some`.
    ToolCallUpdate(ToolInfo),
    Plan(Vec<PlanEntry>),
    Permission(PermissionAsk),
    /// The agent's output closed; the reason when known.
    Exited(Option<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum AcpError {
    AuthRequired,
    Rpc(RpcError),
}

impl From<RpcError> for AcpError {
    fn from(e: RpcError) -> Self {
        match e {
            RpcError::Remote { code, .. } if code == AUTH_REQUIRED => AcpError::AuthRequired,
            other => AcpError::Rpc(other),
        }
    }
}

pub struct AcpClient {
    peer: RpcPeer,
    #[allow(dead_code)]
    pub info: InitInfo,
}

impl AcpClient {
    pub async fn connect(peer: RpcPeer) -> Result<AcpClient, AcpError> {
        let result = peer
            .request(
                "initialize",
                json!({
                    "protocolVersion": 1,
                    "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
                    "clientInfo": {"name": "NeatSay", "version": env!("CARGO_PKG_VERSION")},
                }),
            )
            .await?;
        let caps = &result["agentCapabilities"];
        let info = InitInfo {
            protocol_version: result["protocolVersion"].as_u64().unwrap_or(1),
            auth_methods: result["authMethods"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|m| AuthMethod {
                            id: str_of(&m["id"]),
                            name: str_of(&m["name"]),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            load_session: caps["loadSession"].as_bool().unwrap_or(false),
            image: caps["promptCapabilities"]["image"].as_bool().unwrap_or(false),
            embedded_context: caps["promptCapabilities"]["embeddedContext"].as_bool().unwrap_or(false),
        };
        Ok(AcpClient { peer, info })
    }

    pub fn peer(&self) -> &RpcPeer {
        &self.peer
    }

    /// A new session working in `cwd`. No MCP servers in this version.
    pub async fn new_session(&self, cwd: &Path) -> Result<String, AcpError> {
        let result = self
            .peer
            .request("session/new", json!({"cwd": cwd.to_string_lossy(), "mcpServers": []}))
            .await?;
        result["sessionId"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| AcpError::Rpc(RpcError::Io("session/new 没有返回 sessionId".into())))
    }

    pub async fn prompt(&self, session: &str, blocks: Vec<ContentBlock>) -> Result<StopReason, AcpError> {
        let prompt: Vec<Value> = blocks.iter().map(|b| b.to_json_for(self.info.embedded_context)).collect();
        let result = self
            .peer
            .request("session/prompt", json!({"sessionId": session, "prompt": prompt}))
            .await?;
        Ok(StopReason::parse(result["stopReason"].as_str().unwrap_or("end_turn")))
    }

    pub fn cancel(&self, session: &str) {
        let _ = self.peer.notify("session/cancel", json!({"sessionId": session}));
    }

    pub fn answer_permission(&self, rpc_id: Value, option_id: Option<String>) {
        answer_permission(&self.peer, rpc_id, option_id);
    }
}

/// Answers a permission request: the chosen option, or cancelled when `None`.
pub fn answer_permission(peer: &RpcPeer, rpc_id: Value, option_id: Option<String>) {
    let outcome = match option_id {
        Some(id) => json!({"outcome": "selected", "optionId": id}),
        None => json!({"outcome": "cancelled"}),
    };
    peer.respond(rpc_id, Ok(json!({"outcome": outcome})));
}

/// Turns one message from the agent into an event for the panel. Requests we
/// do not serve (files, terminals) are refused here, so the agent goes on.
pub fn route_incoming(msg: Incoming, peer: &RpcPeer) -> Option<AgentEvent> {
    match msg {
        Incoming::Notification { method, params } if method == "session/update" => parse_update(&params["update"]),
        Incoming::Notification { .. } => None,
        Incoming::Barrier(done) => {
            let _ = done.send(());
            None
        }
        Incoming::Request { id, method, params } if method == "session/request_permission" => {
            let options = params["options"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|o| PermOption {
                            id: str_of(&o["optionId"]),
                            label: str_of(&o["name"]),
                            kind: str_of(&o["kind"]),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let title = params["toolCall"]["title"].as_str().unwrap_or("").to_string();
            Some(AgentEvent::Permission(PermissionAsk { rpc_id: id, title, options }))
        }
        Incoming::Request { id, method, .. } => {
            peer.respond(
                id,
                Err(RpcError::Remote {
                    code: METHOD_NOT_FOUND,
                    message: format!("NeatSay does not provide {method}"),
                    data: None,
                }),
            );
            None
        }
    }
}

fn parse_update(u: &Value) -> Option<AgentEvent> {
    match u["sessionUpdate"].as_str()? {
        "agent_message_chunk" => match u["content"]["type"].as_str() {
            Some("image") => Some(AgentEvent::MessageImage {
                mime: str_of(&u["content"]["mimeType"]),
                data: str_of(&u["content"]["data"]),
            }),
            _ => Some(AgentEvent::MessageChunk(u["content"]["text"].as_str()?.to_string())),
        },
        "agent_thought_chunk" => Some(AgentEvent::ThoughtChunk(str_of(&u["content"]["text"]))),
        "tool_call" => Some(AgentEvent::ToolCall(parse_tool(u))),
        "tool_call_update" => Some(AgentEvent::ToolCallUpdate(parse_tool(u))),
        "plan" => Some(AgentEvent::Plan(
            u["entries"]
                .as_array()?
                .iter()
                .map(|e| PlanEntry { content: str_of(&e["content"]), status: str_of(&e["status"]) })
                .collect(),
        )),
        _ => None,
    }
}

fn str_of(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::rpc::{Incoming, RpcPeer};
    use serde_json::json;
    use std::path::Path;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    type Lines = tokio::io::Lines<BufReader<tokio::io::DuplexStream>>;

    fn wired() -> (RpcPeer, tokio::sync::mpsc::UnboundedReceiver<Incoming>, Lines, tokio::io::DuplexStream) {
        let (a, agent_out) = tokio::io::duplex(1 << 16);
        let (agent_in, b) = tokio::io::duplex(1 << 16);
        let (peer, rx) = RpcPeer::spawn(a, b);
        (peer, rx, BufReader::new(agent_in).lines(), agent_out)
    }

    async fn next_json(lines: &mut Lines) -> Value {
        serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap()
    }

    async fn say(w: &mut tokio::io::DuplexStream, v: Value) {
        w.write_all(format!("{v}\n").as_bytes()).await.unwrap();
    }

    async fn answer_init(lines: &mut Lines, w: &mut tokio::io::DuplexStream) -> Value {
        let init = next_json(lines).await;
        say(w, json!({"jsonrpc":"2.0","id":init["id"],"result":{
            "protocolVersion":1,
            "agentCapabilities":{"loadSession":true,"promptCapabilities":{"image":true,"embeddedContext":false}},
            "authMethods":[{"id":"login","name":"Log in"}]
        }})).await;
        init
    }

    #[tokio::test]
    async fn handshake_and_session_new_send_expected_params() {
        let (peer, _rx, mut lines, mut w) = wired();
        let client = tokio::spawn(async move { AcpClient::connect(peer).await });
        let init = answer_init(&mut lines, &mut w).await;
        assert_eq!(init["method"], "initialize");
        assert_eq!(init["params"]["protocolVersion"], 1);
        assert_eq!(init["params"]["clientCapabilities"]["terminal"], false);
        assert_eq!(init["params"]["clientCapabilities"]["fs"]["readTextFile"], false);
        assert_eq!(init["params"]["clientInfo"]["name"], "NeatSay");
        let client = client.await.unwrap().unwrap();
        assert_eq!(client.info.protocol_version, 1);
        assert!(client.info.load_session && client.info.image && !client.info.embedded_context);
        assert_eq!(client.info.auth_methods[0].name, "Log in");

        let client = std::sync::Arc::new(client);
        let c = client.clone();
        let s = tokio::spawn(async move { c.new_session(Path::new("D:\\照片")).await });
        let req = next_json(&mut lines).await;
        assert_eq!(req["method"], "session/new");
        assert_eq!(req["params"]["cwd"], "D:\\照片");
        assert_eq!(req["params"]["mcpServers"], json!([]));
        say(&mut w, json!({"jsonrpc":"2.0","id":req["id"],"result":{"sessionId":"s1"}})).await;
        assert_eq!(s.await.unwrap().unwrap(), "s1");
    }

    #[tokio::test]
    async fn auth_error_is_auth_required() {
        let (peer, _rx, mut lines, mut w) = wired();
        let client = tokio::spawn(async move { AcpClient::connect(peer).await });
        answer_init(&mut lines, &mut w).await;
        let client = client.await.unwrap().unwrap();
        let s = tokio::spawn(async move { client.new_session(Path::new("C:\\")).await });
        let req = next_json(&mut lines).await;
        say(&mut w, json!({"jsonrpc":"2.0","id":req["id"],"error":{"code":-32000,"message":"Authentication required"}})).await;
        assert!(matches!(s.await.unwrap(), Err(AcpError::AuthRequired)));
    }

    fn update(u: Value) -> Incoming {
        Incoming::Notification { method: "session/update".into(), params: json!({"sessionId":"s","update":u}) }
    }

    #[tokio::test]
    async fn session_updates_map_to_events() {
        let (peer, _rx, _lines, _w) = wired();
        let ev = |u| route_incoming(update(u), &peer);
        assert_eq!(
            ev(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"好"}})),
            Some(AgentEvent::MessageChunk("好".into()))
        );
        assert_eq!(
            ev(json!({"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"x"}})),
            Some(AgentEvent::ThoughtChunk("x".into()))
        );
        assert_eq!(
            ev(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"image","mimeType":"image/png","data":"iVBO"}})),
            Some(AgentEvent::MessageImage { mime: "image/png".into(), data: "iVBO".into() })
        );
        assert_eq!(
            ev(json!({"sessionUpdate":"tool_call","toolCallId":"t1","title":"Read a.txt","status":"pending"})),
            Some(AgentEvent::ToolCall(ToolInfo {
                id: "t1".into(),
                title: Some("Read a.txt".into()),
                status: Some(ToolStatus::Pending),
                ..Default::default()
            }))
        );
        assert_eq!(
            ev(json!({"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed"})),
            Some(AgentEvent::ToolCallUpdate(ToolInfo { id: "t1".into(), status: Some(ToolStatus::Completed), ..Default::default() }))
        );
        assert_eq!(
            ev(json!({"sessionUpdate":"plan","entries":[{"content":"压缩图片","priority":"high","status":"in_progress"}]})),
            Some(AgentEvent::Plan(vec![PlanEntry { content: "压缩图片".into(), status: "in_progress".into() }]))
        );
    }

    #[test]
    fn tool_calls_carry_kind_command_diff_and_output() {
        let call = parse_update(&json!({
            "sessionUpdate": "tool_call", "toolCallId": "t2", "title": "`ls -la`", "kind": "execute", "status": "in_progress",
            "locations": [{"path": "C:\\w\\a.txt", "line": 3}],
            "rawInput": {"command": "ls -la", "description": "List"},
            "content": [
                {"type": "content", "content": {"type": "text", "text": "listing"}},
                {"type": "diff", "path": "C:\\w\\a.txt", "oldText": "a\n", "newText": "b\n"},
                {"type": "diff", "path": "C:\\w\\new.txt", "newText": "n"},
                {"type": "terminal", "terminalId": "x"}
            ]
        }));
        assert_eq!(
            call,
            Some(AgentEvent::ToolCall(ToolInfo {
                id: "t2".into(),
                title: Some("ls -la".into()),
                kind: Some("execute".into()),
                status: Some(ToolStatus::InProgress),
                locations: Some(vec!["C:\\w\\a.txt:3".into()]),
                command: Some("ls -la".into()),
                content: Some(vec![
                    ToolContent::Text("listing".into()),
                    ToolContent::Diff { path: "C:\\w\\a.txt".into(), old_text: Some("a\n".into()), new_text: "b\n".into() },
                    ToolContent::Diff { path: "C:\\w\\new.txt".into(), old_text: None, new_text: "n".into() },
                ]),
                output: None,
            }))
        );
        // Output comes as a string or as an object with the text inside; a command as an argv list.
        let out = |raw: Value| match parse_update(&json!({"sessionUpdate":"tool_call_update","toolCallId":"t2","rawOutput": raw})) {
            Some(AgentEvent::ToolCallUpdate(t)) => t.output,
            other => panic!("{other:?}"),
        };
        assert_eq!(out(json!("done\n")), Some("done\n".into()));
        assert_eq!(out(json!({"output": "o", "exitCode": 0})), Some("o".into()));
        assert_eq!(out(json!({"stdout": "s", "stderr": "e"})), Some("s\ne".into()));
        assert_eq!(out(json!({"exitCode": 0})), None);
        let argv = parse_update(&json!({"sessionUpdate":"tool_call","toolCallId":"t3","rawInput":{"command":["git","status"]}}));
        assert!(matches!(argv, Some(AgentEvent::ToolCall(t)) if t.command.as_deref() == Some("git status")));
        // Long output keeps its end, where the result usually is.
        let long = "x".repeat(10_000) + "END";
        let kept = out(json!(long)).unwrap();
        assert!(kept.chars().count() <= MAX_TOOL_TEXT + 1 && kept.ends_with("END") && kept.starts_with('…'));
    }

    #[tokio::test]
    async fn unknown_update_kinds_are_ignored() {
        let (peer, _rx, _lines, _w) = wired();
        assert_eq!(route_incoming(update(json!({"sessionUpdate":"available_commands_update","availableCommands":[]})), &peer), None);
        assert_eq!(route_incoming(update(json!({"sessionUpdate":"usage_update","used":1})), &peer), None);
        let other = Incoming::Notification { method: "auth/status_update".into(), params: json!({}) };
        assert_eq!(route_incoming(other, &peer), None);
    }

    #[tokio::test]
    async fn fs_request_is_refused_with_method_not_found() {
        let (peer, _rx, mut lines, _w) = wired();
        let req = Incoming::Request { id: json!(9), method: "fs/read_text_file".into(), params: json!({}) };
        assert_eq!(route_incoming(req, &peer), None);
        let reply = next_json(&mut lines).await;
        assert_eq!(reply["id"], 9);
        assert_eq!(reply["error"]["code"], -32601);
    }

    fn permission_request() -> Incoming {
        Incoming::Request {
            id: json!(5),
            method: "session/request_permission".into(),
            params: json!({
                "sessionId":"s",
                "toolCall":{"toolCallId":"t2","title":"Run rm -rf build"},
                "options":[
                    {"optionId":"allow-once","name":"允许一次","kind":"allow_once"},
                    {"optionId":"allow-always","name":"总是允许","kind":"allow_always"},
                    {"optionId":"reject","name":"拒绝","kind":"reject_once"}
                ]
            }),
        }
    }

    #[tokio::test]
    async fn permission_options_keep_order_and_answer_selected_id() {
        let (peer, _rx, mut lines, _w) = wired();
        let Some(AgentEvent::Permission(ask)) = route_incoming(permission_request(), &peer) else {
            panic!("not a permission");
        };
        assert_eq!(ask.title, "Run rm -rf build");
        let ids: Vec<&str> = ask.options.iter().map(|o| o.id.as_str()).collect();
        assert_eq!(ids, ["allow-once", "allow-always", "reject"]);
        assert_eq!(ask.options[0].label, "允许一次");
        assert_eq!(ask.options[2].kind, "reject_once");
        answer_permission(&peer, ask.rpc_id, Some("allow-once".into()));
        let reply = next_json(&mut lines).await;
        assert_eq!(reply, json!({"jsonrpc":"2.0","id":5,"result":{"outcome":{"outcome":"selected","optionId":"allow-once"}}}));
    }

    #[tokio::test]
    async fn cancelled_permission_answer_shape() {
        let (peer, _rx, mut lines, _w) = wired();
        answer_permission(&peer, json!(5), None);
        let reply = next_json(&mut lines).await;
        assert_eq!(reply["result"], json!({"outcome":{"outcome":"cancelled"}}));
    }

    #[tokio::test]
    async fn prompt_returns_stop_reason_and_cancel_notifies() {
        let (peer, _rx, mut lines, mut w) = wired();
        let client = tokio::spawn(async move { AcpClient::connect(peer).await });
        answer_init(&mut lines, &mut w).await;
        let client = std::sync::Arc::new(client.await.unwrap().unwrap());
        let c = client.clone();
        let p = tokio::spawn(async move {
            c.prompt("s1", vec![ContentBlock::Text("hi".into())]).await
        });
        let req = next_json(&mut lines).await;
        assert_eq!(req["method"], "session/prompt");
        assert_eq!(req["params"]["sessionId"], "s1");
        assert_eq!(req["params"]["prompt"], json!([{"type":"text","text":"hi"}]));
        client.cancel("s1");
        let cancel = next_json(&mut lines).await;
        assert_eq!(cancel["method"], "session/cancel");
        assert!(cancel.get("id").is_none());
        say(&mut w, json!({"jsonrpc":"2.0","id":req["id"],"result":{"stopReason":"cancelled"}})).await;
        assert_eq!(p.await.unwrap().unwrap(), StopReason::Cancelled);
    }

    #[tokio::test]
    async fn prompt_resolves_with_error_when_agent_exits_mid_turn() {
        let (peer, _rx, mut lines, mut w) = wired();
        let client = tokio::spawn(async move { AcpClient::connect(peer).await });
        answer_init(&mut lines, &mut w).await;
        let client = client.await.unwrap().unwrap();
        let p = tokio::spawn(async move { client.prompt("s1", vec![]).await });
        let _ = next_json(&mut lines).await;
        drop(w);
        assert!(matches!(p.await.unwrap(), Err(AcpError::Rpc(crate::agents::rpc::RpcError::Closed))));
    }

    #[test]
    fn content_blocks_serialize_as_acp() {
        assert_eq!(
            ContentBlock::Text("x".into()).to_json_for(false),
            json!({"type":"text","text":"x"})
        );
        assert_eq!(
            ContentBlock::ResourceLink { uri: "file:///D:/a.jpg".into(), name: "a.jpg".into() }.to_json_for(false),
            json!({"type":"resource_link","uri":"file:///D:/a.jpg","name":"a.jpg"})
        );
    }

    #[test]
    fn neatsay_context_is_embedded_or_set_apart_and_marked() {
        let ctx = ContentBlock::Context(vec!["场景：用户在「Zen」".into(), "屏幕：截图 C:\\T\\screen.png".into()]);
        // An agent that takes embedded context gets it as an attachment, not as words.
        assert_eq!(
            ctx.to_json_for(true),
            json!({"type":"resource","resource":{"uri":"neatsay://context","mimeType":"text/plain",
                "text":"场景：用户在「Zen」\n屏幕：截图 C:\\T\\screen.png"}})
        );
        // Otherwise text, in its own paragraph even when the agent joins blocks with nothing
        // between them, and saying it is not the user's words.
        let Value::String(t) = ctx.to_json_for(false)["text"].clone() else { panic!() };
        assert!(t.starts_with("\n\n<neatsay-context>\n"), "{t}");
        assert!(t.ends_with("\n</neatsay-context>"), "{t}");
        assert!(t.contains("不是用户说的话"));
        assert!(t.contains("场景：用户在「Zen」\n屏幕：截图"));
        // The other blocks do not depend on it.
        assert_eq!(ContentBlock::Text("x".into()).to_json_for(true), json!({"type":"text","text":"x"}));
    }

    #[test]
    fn stop_reasons_parse() {
        assert_eq!(StopReason::parse("end_turn"), StopReason::EndTurn);
        assert_eq!(StopReason::parse("refusal"), StopReason::Refusal);
        assert_eq!(StopReason::parse("weird"), StopReason::Other("weird".into()));
    }
}
