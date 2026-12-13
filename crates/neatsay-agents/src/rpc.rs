//! JSON-RPC 2.0 over a child's stdio, one JSON object per line (ACP's transport).

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot};

/// Lines longer than this are dropped (an agent gone wrong, not a message).
const MAX_LINE: usize = 16 << 20;

#[derive(Debug, Clone, PartialEq)]
pub enum RpcError {
    Remote { code: i64, message: String, data: Option<Value> },
    Closed,
    Io(String),
}

/// What the other side sent that is not an answer to one of our requests.
#[derive(Debug)]
pub enum Incoming {
    Notification { method: String, params: Value },
    /// Must be answered with [`RpcPeer::respond`].
    Request { id: Value, method: String, params: Value },
    /// Put in line by [`RpcPeer::barrier`]: everything read before it has
    /// been handed over once it comes out. Answer it by sending on the sender.
    Barrier(oneshot::Sender<()>),
}

type Pending = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Result<Value, RpcError>>>>>>;

pub struct RpcPeer {
    out: mpsc::UnboundedSender<String>,
    pending: Pending,
    next_id: AtomicU64,
    /// Weak, so the incoming channel still closes when the agent's output ends.
    incoming: mpsc::WeakUnboundedSender<Incoming>,
}

impl RpcPeer {
    pub fn spawn<R, W>(read: R, write: W) -> (RpcPeer, mpsc::UnboundedReceiver<Incoming>)
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();
        let (in_tx, in_rx) = mpsc::unbounded_channel();
        let pending: Pending = Arc::new(Mutex::new(Some(HashMap::new())));

        tokio::spawn(async move {
            let mut write = write;
            while let Some(line) = out_rx.recv().await {
                if write.write_all(line.as_bytes()).await.is_err() || write.flush().await.is_err() {
                    break;
                }
            }
        });

        let pending_r = pending.clone();
        let in_barrier = in_tx.downgrade();
        tokio::spawn(async move {
            let mut reader = BufReader::new(read);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                if buf.len() > MAX_LINE {
                    continue;
                }
                let text = String::from_utf8_lossy(&buf);
                let text = text.trim();
                if text.is_empty() {
                    continue;
                }
                let Ok(msg) = serde_json::from_str::<Value>(text) else {
                    let shown: String = text.chars().take(200).collect();
                    eprintln!("[agent] non-JSON line: {shown}");
                    continue;
                };
                dispatch(msg, &pending_r, &in_tx);
            }
            // Fail everything still waiting, and refuse new requests.
            if let Some(map) = pending_r.lock().unwrap().take() {
                for (_, tx) in map {
                    let _ = tx.send(Err(RpcError::Closed));
                }
            }
        });

        (RpcPeer { out: out_tx, pending, next_id: AtomicU64::new(1), incoming: in_barrier }, in_rx)
    }

    pub async fn request(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        match self.pending.lock().unwrap().as_mut() {
            Some(map) => {
                map.insert(id, tx);
            }
            None => return Err(RpcError::Closed),
        }
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))?;
        rx.await.unwrap_or(Err(RpcError::Closed))
    }

    /// Resolves once whoever reads the incoming messages has taken everything
    /// that arrived before this call (e.g. the updates sent before a response).
    pub fn barrier(&self) -> oneshot::Receiver<()> {
        let (tx, rx) = oneshot::channel();
        // Reader gone: `tx` drops and `rx` resolves at once.
        if let Some(incoming) = self.incoming.upgrade() {
            let _ = incoming.send(Incoming::Barrier(tx));
        }
        rx
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), RpcError> {
        self.send(json!({"jsonrpc":"2.0","method":method,"params":params}))
    }

    pub fn respond(&self, id: Value, result: Result<Value, RpcError>) {
        let msg = match result {
            Ok(v) => json!({"jsonrpc":"2.0","id":id,"result":v}),
            Err(RpcError::Remote { code, message, data }) => {
                let mut err = json!({"code":code,"message":message});
                if let Some(d) = data {
                    err["data"] = d;
                }
                json!({"jsonrpc":"2.0","id":id,"error":err})
            }
            Err(other) => json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":format!("{other:?}")}}),
        };
        let _ = self.send(msg);
    }

    fn send(&self, msg: Value) -> Result<(), RpcError> {
        self.out.send(format!("{msg}\n")).map_err(|_| RpcError::Closed)
    }
}

fn dispatch(msg: Value, pending: &Pending, incoming: &mpsc::UnboundedSender<Incoming>) {
    let method = msg.get("method").and_then(Value::as_str).map(str::to_string);
    let id = msg.get("id").cloned().filter(|v| !v.is_null());
    match (method, id) {
        (Some(method), Some(id)) => {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            let _ = incoming.send(Incoming::Request { id, method, params });
        }
        (Some(method), None) => {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            let _ = incoming.send(Incoming::Notification { method, params });
        }
        (None, Some(id)) => {
            let Some(key) = id.as_u64() else { return };
            let tx = pending.lock().unwrap().as_mut().and_then(|m| m.remove(&key));
            let Some(tx) = tx else { return };
            let result = match msg.get("error") {
                Some(err) => Err(RpcError::Remote {
                    code: err.get("code").and_then(Value::as_i64).unwrap_or(0),
                    message: err.get("message").and_then(Value::as_str).unwrap_or("").to_string(),
                    data: err.get("data").cloned(),
                }),
                None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
            };
            let _ = tx.send(result);
        }
        (None, None) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    /// A peer wired to a scripted "agent": returns the peer, its incoming
    /// receiver, the agent's line reader (what the peer wrote) and the agent's writer.
    fn wired() -> (
        RpcPeer,
        tokio::sync::mpsc::UnboundedReceiver<Incoming>,
        tokio::io::Lines<BufReader<tokio::io::DuplexStream>>,
        tokio::io::DuplexStream,
    ) {
        let (peer_side_in, agent_out) = tokio::io::duplex(1 << 16);
        let (agent_in, peer_side_out) = tokio::io::duplex(1 << 16);
        let (peer, rx) = RpcPeer::spawn(peer_side_in, peer_side_out);
        (peer, rx, BufReader::new(agent_in).lines(), agent_out)
    }

    async fn next_json(lines: &mut tokio::io::Lines<BufReader<tokio::io::DuplexStream>>) -> Value {
        serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap()
    }

    async fn say(w: &mut tokio::io::DuplexStream, v: Value) {
        w.write_all(format!("{v}\n").as_bytes()).await.unwrap();
    }

    #[tokio::test]
    async fn request_gets_matching_response_out_of_order() {
        let (peer, _rx, mut lines, mut w) = wired();
        let peer = std::sync::Arc::new(peer);
        let (p1, p2) = (peer.clone(), peer.clone());
        let a = tokio::spawn(async move { p1.request("a", json!({"n": 1})).await });
        let first = next_json(&mut lines).await;
        let b = tokio::spawn(async move { p2.request("b", json!({})).await });
        let second = next_json(&mut lines).await;
        assert_eq!(first["method"], "a");
        assert_eq!(first["params"], json!({"n": 1}));
        assert_eq!(first["jsonrpc"], "2.0");
        say(&mut w, json!({"jsonrpc":"2.0","id": second["id"],"result":"B"})).await;
        say(&mut w, json!({"jsonrpc":"2.0","id": first["id"],"result":"A"})).await;
        assert_eq!(a.await.unwrap().unwrap(), json!("A"));
        assert_eq!(b.await.unwrap().unwrap(), json!("B"));
    }

    #[tokio::test]
    async fn barrier_after_a_response_comes_after_its_notifications() {
        let (peer, mut rx, mut lines, mut w) = wired();
        let peer = std::sync::Arc::new(peer);
        let p = peer.clone();
        let call = tokio::spawn(async move { p.request("session/prompt", json!({})).await });
        let req = next_json(&mut lines).await;
        say(&mut w, json!({"jsonrpc":"2.0","method":"session/update","params":{"last":true}})).await;
        say(&mut w, json!({"jsonrpc":"2.0","id":req["id"],"result":{}})).await;
        call.await.unwrap().unwrap();
        let done = peer.barrier();
        assert!(matches!(rx.recv().await, Some(Incoming::Notification { .. })));
        match rx.recv().await {
            Some(Incoming::Barrier(tx)) => tx.send(()).unwrap(),
            other => panic!("expected barrier, got {other:?}"),
        }
        done.await.unwrap();
    }

    #[tokio::test]
    async fn remote_error_maps_to_rpc_error() {
        let (peer, _rx, mut lines, mut w) = wired();
        let call = tokio::spawn(async move { peer.request("session/prompt", json!({})).await });
        let req = next_json(&mut lines).await;
        say(&mut w, json!({"jsonrpc":"2.0","id":req["id"],"error":{"code":-32000,"message":"Authentication required"}})).await;
        assert_eq!(
            call.await.unwrap().unwrap_err(),
            RpcError::Remote { code: -32000, message: "Authentication required".into(), data: None }
        );
    }

    #[tokio::test]
    async fn incoming_request_and_notification_are_delivered() {
        let (_peer, mut rx, _lines, mut w) = wired();
        say(&mut w, json!({"jsonrpc":"2.0","method":"session/update","params":{"x":1}})).await;
        say(&mut w, json!({"jsonrpc":"2.0","id":7,"method":"session/request_permission","params":{"y":2}})).await;
        match rx.recv().await.unwrap() {
            Incoming::Notification { method, params } => {
                assert_eq!(method, "session/update");
                assert_eq!(params, json!({"x":1}));
            }
            other => panic!("{other:?}"),
        }
        match rx.recv().await.unwrap() {
            Incoming::Request { id, method, params } => {
                assert_eq!(id, json!(7));
                assert_eq!(method, "session/request_permission");
                assert_eq!(params, json!({"y":2}));
            }
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn respond_writes_result_and_error() {
        let (peer, _rx, mut lines, _w) = wired();
        peer.respond(json!(7), Ok(json!({"ok": true})));
        peer.respond(
            json!("x"),
            Err(RpcError::Remote { code: -32601, message: "Method not found".into(), data: None }),
        );
        let ok = next_json(&mut lines).await;
        assert_eq!(ok, json!({"jsonrpc":"2.0","id":7,"result":{"ok":true}}));
        let err = next_json(&mut lines).await;
        assert_eq!(err["id"], "x");
        assert_eq!(err["error"]["code"], -32601);
    }

    #[tokio::test]
    async fn non_json_and_blank_lines_are_skipped() {
        let (_peer, mut rx, _lines, mut w) = wired();
        w.write_all(b"warning: something odd\n\n   \n").await.unwrap();
        say(&mut w, json!({"jsonrpc":"2.0","method":"later","params":null})).await;
        match rx.recv().await.unwrap() {
            Incoming::Notification { method, params } => {
                assert_eq!(method, "later");
                assert_eq!(params, Value::Null);
            }
            other => panic!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn notify_writes_without_id() {
        let (peer, _rx, mut lines, _w) = wired();
        peer.notify("session/cancel", json!({"sessionId":"s"})).unwrap();
        let n = next_json(&mut lines).await;
        assert_eq!(n, json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":"s"}}));
    }

    #[tokio::test]
    async fn eof_fails_pending_requests_with_closed() {
        let (peer, mut rx, mut lines, w) = wired();
        let call = tokio::spawn(async move { peer.request("x", json!({})).await });
        let _ = next_json(&mut lines).await;
        drop(w);
        assert_eq!(call.await.unwrap().unwrap_err(), RpcError::Closed);
        assert!(rx.recv().await.is_none());
    }

    #[tokio::test]
    async fn request_after_close_fails_fast() {
        let (peer, mut rx, _lines, w) = wired();
        drop(w);
        assert!(rx.recv().await.is_none());
        assert_eq!(peer.request("x", json!({})).await.unwrap_err(), RpcError::Closed);
    }
}
