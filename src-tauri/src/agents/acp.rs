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
}

impl ContentBlock {
    pub fn to_json(&self) -> Value {
        match self {
            ContentBlock::Text(text) => json!({"type":"text","text":text}),
            ContentBlock::ResourceLink { uri, name } => json!({"type":"resource_link","uri":uri,"name":name}),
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
    ThoughtChunk,
    ToolCall { id: String, title: String, status: ToolStatus },
    ToolCallUpdate { id: String, title: Option<String>, status: Option<ToolStatus> },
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
        let prompt: Vec<Value> = blocks.iter().map(ContentBlock::to_json).collect();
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
        "agent_message_chunk" => {
            let text = u["content"]["text"].as_str()?;
            Some(AgentEvent::MessageChunk(text.to_string()))
        }
        "agent_thought_chunk" => Some(AgentEvent::ThoughtChunk),
        "tool_call" => Some(AgentEvent::ToolCall {
            id: str_of(&u["toolCallId"]),
            title: str_of(&u["title"]),
            status: u["status"].as_str().and_then(ToolStatus::parse).unwrap_or(ToolStatus::Pending),
        }),
        "tool_call_update" => Some(AgentEvent::ToolCallUpdate {
            id: str_of(&u["toolCallId"]),
            title: u["title"].as_str().map(str::to_string),
            status: u["status"].as_str().and_then(ToolStatus::parse),
        }),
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
            Some(AgentEvent::ThoughtChunk)
        );
        assert_eq!(
            ev(json!({"sessionUpdate":"tool_call","toolCallId":"t1","title":"Read a.txt","status":"pending"})),
            Some(AgentEvent::ToolCall { id: "t1".into(), title: "Read a.txt".into(), status: ToolStatus::Pending })
        );
        assert_eq!(
            ev(json!({"sessionUpdate":"tool_call_update","toolCallId":"t1","status":"completed"})),
            Some(AgentEvent::ToolCallUpdate { id: "t1".into(), title: None, status: Some(ToolStatus::Completed) })
        );
        assert_eq!(
            ev(json!({"sessionUpdate":"plan","entries":[{"content":"压缩图片","priority":"high","status":"in_progress"}]})),
            Some(AgentEvent::Plan(vec![PlanEntry { content: "压缩图片".into(), status: "in_progress".into() }]))
        );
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
            ContentBlock::Text("x".into()).to_json(),
            json!({"type":"text","text":"x"})
        );
        assert_eq!(
            ContentBlock::ResourceLink { uri: "file:///D:/a.jpg".into(), name: "a.jpg".into() }.to_json(),
            json!({"type":"resource_link","uri":"file:///D:/a.jpg","name":"a.jpg"})
        );
    }

    #[test]
    fn stop_reasons_parse() {
        assert_eq!(StopReason::parse("end_turn"), StopReason::EndTurn);
        assert_eq!(StopReason::parse("refusal"), StopReason::Refusal);
        assert_eq!(StopReason::parse("weird"), StopReason::Other("weird".into()));
    }
}
