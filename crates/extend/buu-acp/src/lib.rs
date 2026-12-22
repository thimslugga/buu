//! Agent Client Protocol (ACP) front end: JSON-RPC 2.0 over stdin and stdout,
//! one message per line. An editor starts buu with `buu acp` and drives it.
//! <https://agentclientprotocol.com/protocol/overview>
//!
//! Covered: `initialize`, `session/new`, `session/load`, `session/prompt`,
//! `session/cancel`, `session/update` (text, tool calls and the to-do list as a plan) and
//! `session/request_permission`. Not covered yet: the MCP servers a client
//! passes with a session, and images, audio or embedded resources in a prompt.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::JoinHandle;

use buu_agent::driver::{ApprovalRequest, HistoryItem, Todo, TodoStatus, UiEvent};
use buu_agent::exit;
use buu_agent::service::{Command, Service};

/// The ACP version this front end speaks.
const PROTOCOL_VERSION: u64 = 1;

/// JSON-RPC error codes.
mod code {
    pub const PARSE: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL: i64 = -32603;
}

/// Option ids of a permission request.
const ALLOW: &str = "allow";
const REJECT: &str = "reject";

/// Longest tool-call title, in chars.
const MAX_TITLE: usize = 80;

/// A session that `serve_acp` asked for.
pub struct Started {
    /// The session id.
    pub id: String,
    /// The running agent.
    pub service: Service,
    /// The saved conversation of a loaded session. Empty for a new one.
    pub history: Vec<HistoryItem>,
}

/// What a session's agent task sends to the server loop.
enum FromSession {
    Event(UiEvent),
    Approval(ApprovalRequest),
}

/// One open session.
struct Session {
    commands: mpsc::UnboundedSender<Command>,
    cancel: Arc<Notify>,
    /// Finishes after `Command::Shutdown`.
    agent: JoinHandle<()>,
    /// Forwards the agent's events and approval requests to the server loop.
    pump: JoinHandle<()>,
    /// The id of the `session/prompt` request that is running, if any.
    prompt: Option<Value>,
    /// Permission requests whose tool call has not started: the id the client
    /// knows the call by, and the tool name when the request gave one.
    asked: Vec<(String, Option<String>)>,
    /// The driver's id of a running call to the id the client knows it by.
    alias: HashMap<String, String>,
}

/// Serves ACP until `input` ends. Returns the process exit code.
///
/// `new_session` builds the agent for a working directory. It gets the id of a
/// saved session to load, or `None` for a new session, and the channel on which
/// the agent asks for approvals. buu uses the process working directory, so
/// every session of one process has to name the same directory.
pub async fn serve_acp<R, W, F, Fut>(input: R, mut output: W, mut new_session: F) -> i32
where
    R: tokio::io::AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
    F: FnMut(PathBuf, Option<String>, mpsc::UnboundedSender<ApprovalRequest>) -> Fut,
    Fut: Future<Output = Result<Started, String>>,
{
    let mut lines = input.lines();
    let (from_tx, mut from_rx) = mpsc::unbounded_channel::<(String, FromSession)>();
    let mut sessions: HashMap<String, Session> = HashMap::new();
    let mut cwd: Option<PathBuf> = None;
    // Permission requests the client has not answered: request id to session and reply.
    let mut waiting: HashMap<u64, (String, oneshot::Sender<bool>)> = HashMap::new();
    let mut next_id = 0u64;

    loop {
        tokio::select! {
            line = lines.next_line() => {
                let line = match line {
                    Ok(Some(line)) => line,
                    // The reader took the whole line, so the next one is read as usual.
                    Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                        send(&mut output, &error(&Value::Null, code::PARSE, &format!("bad input: {e}"))).await;
                        continue;
                    }
                    Ok(None) | Err(_) => break,
                };
                if line.trim().is_empty() { continue }
                let msg = match serde_json::from_str::<Value>(&line) {
                    Ok(v) if v.is_object() => v,
                    Ok(_) => {
                        send(&mut output, &error(&Value::Null, code::INVALID_REQUEST, "expected one JSON object")).await;
                        continue;
                    }
                    Err(e) => {
                        send(&mut output, &error(&Value::Null, code::PARSE, &format!("bad JSON: {e}"))).await;
                        continue;
                    }
                };
                let id = msg.get("id").cloned();
                let params = msg.get("params").cloned().unwrap_or(Value::Null);
                let Some(method) = msg.get("method").and_then(Value::as_str) else {
                    // A response: the answer to a permission request.
                    if let Some((_, reply)) = id.as_ref().and_then(Value::as_u64).and_then(|n| waiting.remove(&n)) {
                        let _ = reply.send(allowed(&msg));
                    }
                    continue;
                };
                let reply = match method {
                    "initialize" => Ok(initialize()),
                    "session/new" | "session/load" => {
                        let load = method == "session/load";
                        match start_session(load, &params, &mut cwd, &sessions, &mut new_session, &from_tx).await {
                            Ok((sid, session, replay)) => {
                                for out in &replay {
                                    send(&mut output, out).await;
                                }
                                sessions.insert(sid.clone(), session);
                                Ok(if load { json!({}) } else { json!({"sessionId": sid}) })
                            }
                            Err(e) => Err(e),
                        }
                    }
                    "session/prompt" => match start_prompt(&params, &mut sessions, id.as_ref()) {
                        // The answer follows when the turn ends.
                        Ok(()) => continue,
                        Err(e) => Err(e),
                    },
                    "session/cancel" => {
                        let sid = params.get("sessionId").and_then(Value::as_str).unwrap_or_default();
                        if let Some(s) = sessions.get(sid).filter(|s| s.prompt.is_some()) {
                            s.cancel.notify_one();
                            // Dropping a reply denies the call that waits for it.
                            waiting.retain(|_, (owner, _)| owner != sid);
                        }
                        continue;
                    }
                    _ => Err((code::METHOD_NOT_FOUND, format!("unknown method: {method}"))),
                };
                // A notification gets no answer.
                let Some(id) = id else { continue };
                let out = match reply {
                    Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                    Err((code, message)) => error(&id, code, &message),
                };
                send(&mut output, &out).await;
            }
            Some((sid, from)) = from_rx.recv() => {
                let Some(session) = sessions.get_mut(&sid) else { continue };
                match from {
                    FromSession::Approval(req) => {
                        next_id += 1;
                        let (call, tool) = permission_call(&req.prompt, next_id);
                        session.asked.push((format!("permission-{next_id}"), tool));
                        waiting.insert(next_id, (sid.clone(), req.reply));
                        send(&mut output, &permission_request(&sid, next_id, &call)).await;
                    }
                    FromSession::Event(ev) => {
                        for out in on_event(&sid, session, ev) {
                            send(&mut output, &out).await;
                        }
                    }
                }
            }
        }
    }

    // Pending approvals are denied by dropping their senders.
    drop(waiting);
    stop(sessions).await;
    exit::OK
}

/// Cancels each session and waits for its tasks to end.
async fn stop(sessions: HashMap<String, Session>) {
    for (_, s) in sessions {
        s.cancel.notify_one();
        let _ = s.commands.send(Command::Shutdown);
        let _ = s.agent.await;
        let _ = s.pump.await;
    }
}

async fn send<W: AsyncWrite + Unpin>(w: &mut W, v: &Value) {
    let _ = w.write_all(format!("{v}\n").as_bytes()).await;
    let _ = w.flush().await;
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn initialize() -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "agentCapabilities": {
            "loadSession": true,
            "promptCapabilities": {"image": false, "audio": false, "embeddedContext": false},
        },
        "agentInfo": {"name": "buu", "title": "buu", "version": env!("CARGO_PKG_VERSION")},
        "authMethods": [],
    })
}

/// Handles `session/new` and `session/load`: builds the agent and starts the
/// task that forwards what it sends. Returns the session and, for a loaded one,
/// the messages that show its saved conversation to the client.
async fn start_session<F, Fut>(
    load: bool,
    params: &Value,
    cwd: &mut Option<PathBuf>,
    sessions: &HashMap<String, Session>,
    new_session: &mut F,
    from_tx: &mpsc::UnboundedSender<(String, FromSession)>,
) -> Result<(String, Session, Vec<Value>), (i64, String)>
where
    F: FnMut(PathBuf, Option<String>, mpsc::UnboundedSender<ApprovalRequest>) -> Fut,
    Fut: Future<Output = Result<Started, String>>,
{
    let invalid = |m: String| (code::INVALID_PARAMS, m);
    let dir = params
        .get("cwd")
        .and_then(Value::as_str)
        .map(Path::new)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| invalid("cwd must be an absolute path".to_owned()))?;
    if let Some(first) = cwd.as_deref().filter(|first| *first != dir) {
        return Err(invalid(format!(
            "this buu process works in {}; start another one for {}",
            first.display(),
            dir.display()
        )));
    }
    let saved = if load {
        let id = params
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("sessionId must be a string".to_owned()))?;
        if sessions.contains_key(id) {
            return Err(invalid(format!("session {id} is already open")));
        }
        Some(id.to_owned())
    } else {
        None
    };
    let (appr_tx, mut appr_rx) = mpsc::unbounded_channel();
    let Started {
        id: sid,
        service,
        history,
    } = new_session(dir.to_path_buf(), saved, appr_tx)
        .await
        .map_err(|e| (code::INTERNAL, e))?;
    *cwd = Some(dir.to_path_buf());

    let Service {
        commands,
        mut events,
        cancel,
        task,
        aside: _,
    } = service;
    let pump = {
        let tx = from_tx.clone();
        let sid = sid.clone();
        tokio::spawn(async move {
            loop {
                // Events first: the start of a tool call is then known before
                // the request to approve it.
                let from = tokio::select! {
                    biased;
                    ev = events.recv() => match ev {
                        Some(ev) => FromSession::Event(ev),
                        None => break,
                    },
                    Some(req) = appr_rx.recv() => FromSession::Approval(req),
                };
                if tx.send((sid.clone(), from)).is_err() {
                    break;
                }
            }
        })
    };
    let mut session = Session {
        commands,
        cancel,
        agent: task,
        pump,
        prompt: None,
        asked: Vec::new(),
        alias: HashMap::new(),
    };
    let mut replay = Vec::new();
    for item in history {
        match item {
            HistoryItem::User(text) => replay.push(update(
                &sid,
                &json!({
                    "sessionUpdate": "user_message_chunk",
                    "content": {"type": "text", "text": text},
                }),
            )),
            HistoryItem::Agent(ev) => replay.extend(on_event(&sid, &mut session, ev)),
        }
    }
    Ok((sid, session, replay))
}

/// A `session/update` notification.
fn update(sid: &str, update: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {"sessionId": sid, "update": update},
    })
}

/// Handles `session/prompt`: queues the prompt and remembers the request id.
fn start_prompt(
    params: &Value,
    sessions: &mut HashMap<String, Session>,
    id: Option<&Value>,
) -> Result<(), (i64, String)> {
    let invalid = |m: &str| (code::INVALID_PARAMS, m.to_owned());
    let id = id.ok_or((
        code::INVALID_REQUEST,
        "session/prompt needs an id".to_owned(),
    ))?;
    let session = params
        .get("sessionId")
        .and_then(Value::as_str)
        .and_then(|sid| sessions.get_mut(sid))
        .ok_or_else(|| invalid("unknown session"))?;
    if session.prompt.is_some() {
        return Err((
            code::INVALID_REQUEST,
            "a prompt is already running in this session".to_owned(),
        ));
    }
    let blocks = params
        .get("prompt")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("prompt must be an array of content blocks"))?;
    let text = prompt_text(blocks).map_err(|m| (code::INVALID_PARAMS, m))?;
    session
        .commands
        .send(Command::Prompt(text))
        .map_err(|_| (code::INTERNAL, "the agent has stopped".to_owned()))?;
    session.prompt = Some(id.clone());
    Ok(())
}

/// The prompt as text. A resource link becomes its URI. The other block types
/// need capabilities that `initialize` does not announce.
fn prompt_text(blocks: &[Value]) -> Result<String, String> {
    let mut parts = Vec::new();
    for b in blocks {
        let field = |name: &str| b.get(name).and_then(Value::as_str);
        match field("type") {
            Some("text") => parts.push(field("text").unwrap_or_default().to_owned()),
            Some("resource_link") => parts.push(field("uri").unwrap_or_default().to_owned()),
            other => {
                return Err(format!(
                    "unsupported content block: {}",
                    other.unwrap_or("no type")
                ));
            }
        }
    }
    Ok(parts.join("\n"))
}

/// True when the client's answer to a permission request picks the allow option.
fn allowed(response: &Value) -> bool {
    let outcome = &response["result"]["outcome"];
    outcome["outcome"] == "selected" && outcome["optionId"] == ALLOW
}

/// The `toolCall` of a permission request, and the name of the tool when the
/// request gives it.
///
/// The driver asks before the call starts and passes only a description, so the
/// client learns of the call here, under an id made for the request. The start
/// event that follows is tied to that id (see `on_event`).
fn permission_call(prompt: &str, n: u64) -> (Value, Option<String>) {
    let mut call = json!({
        "toolCallId": format!("permission-{n}"),
        "title": prompt,
        "status": "pending",
    });
    let Some((tool, input)) = parse_approval(prompt) else {
        return (call, None);
    };
    call["title"] = title(tool, input).into();
    call["kind"] = kind(tool).into();
    if let Ok(raw) = serde_json::from_str::<Value>(input) {
        call["rawInput"] = raw;
    }
    (call, Some(tool.to_owned()))
}

/// The `session/request_permission` request with id `n` for `call`.
fn permission_request(sid: &str, n: u64, call: &Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": n,
        "method": "session/request_permission",
        "params": {
            "sessionId": sid,
            "toolCall": call,
            "options": [
                {"optionId": ALLOW, "name": "Allow", "kind": "allow_once"},
                {"optionId": REJECT, "name": "Reject", "kind": "reject_once"},
            ],
        },
    })
}

/// The tool name and the input from the harness's approval text:
/// `Approve "NAME"?`, then a line `Input: JSON`.
fn parse_approval(prompt: &str) -> Option<(&str, &str)> {
    let (tool, rest) = prompt.strip_prefix("Approve \"")?.split_once("\"?")?;
    let input = rest.trim_start().strip_prefix("Input:")?.trim();
    Some((tool, input))
}

/// The messages that one agent event becomes.
fn on_event(sid: &str, session: &mut Session, ev: UiEvent) -> Vec<Value> {
    let update = |u: Value| update(sid, &u);
    let text = |t: &str| json!({"type": "content", "content": {"type": "text", "text": t}});
    let stop = match ev {
        UiEvent::Text { text } => {
            return vec![update(json!({
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": text},
            }))];
        }
        UiEvent::ToolStart {
            id, name, input, ..
        } => {
            // A call the client was asked about already has an id there.
            let asked = session
                .asked
                .iter()
                .position(|(_, tool)| tool.as_ref().is_none_or(|t| *t == name));
            if let Some(i) = asked {
                let (shown, _) = session.asked.remove(i);
                session.alias.insert(id, shown.clone());
                return vec![update(json!({
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": shown,
                    "status": "in_progress",
                }))];
            }
            let mut call = json!({
                "sessionUpdate": "tool_call",
                "toolCallId": id,
                "title": title(&name, &input),
                "kind": kind(&name),
                "status": "in_progress",
            });
            if let Ok(raw) = serde_json::from_str::<Value>(&input) {
                call["rawInput"] = raw;
            }
            return vec![update(call)];
        }
        UiEvent::ToolEnd {
            id,
            ok,
            output,
            diff,
            ..
        } => {
            let id = session.alias.remove(&id).unwrap_or(id);
            let mut content = vec![text(&output)];
            content.extend(diff.as_deref().map(text));
            return vec![update(json!({
                "sessionUpdate": "tool_call_update",
                "toolCallId": id,
                "status": if ok { "completed" } else { "failed" },
                "content": content,
            }))];
        }
        UiEvent::Todos { items } => {
            return vec![update(json!({
                "sessionUpdate": "plan",
                "entries": items.iter().map(plan_entry).collect::<Vec<_>>(),
            }))];
        }
        UiEvent::Usage { .. }
        | UiEvent::Notice { .. }
        | UiEvent::Setting { .. }
        | UiEvent::Ponytail { .. }
        | UiEvent::Lsp { .. }
        | UiEvent::Goal { .. }
        | UiEvent::AutoPrompt { .. }
        | UiEvent::Aside { .. }
        | UiEvent::AsideFailed { .. }
        | UiEvent::AgentSwitched { .. }
        | UiEvent::History { .. } => {
            return Vec::new();
        }
        UiEvent::Done { stop_reason } => Ok(if stop_reason == "MaxTokens" {
            "max_tokens"
        } else {
            "end_turn"
        }),
        UiEvent::Cancelled => Ok("cancelled"),
        UiEvent::Error { message } => Err(message),
    };
    session.asked.clear();
    session.alias.clear();
    let Some(id) = session.prompt.take() else {
        return Vec::new();
    };
    vec![match stop {
        Ok(reason) => json!({"jsonrpc": "2.0", "id": id, "result": {"stopReason": reason}}),
        Err(message) => error(&id, code::INTERNAL, &message),
    }]
}

/// One entry of an ACP plan. The to-do list has no priorities, so each is `medium`.
fn plan_entry(todo: &Todo) -> Value {
    json!({
        "content": todo.content,
        "priority": "medium",
        "status": match todo.status {
            TodoStatus::Pending => "pending",
            TodoStatus::InProgress => "in_progress",
            TodoStatus::Completed => "completed",
        },
    })
}

/// The ACP kind of one of buu's tools.
fn kind(tool: &str) -> &'static str {
    match tool {
        "read" => "read",
        "write" | "edit" => "edit",
        "shell" => "execute",
        "web_fetch" => "fetch",
        _ => "other",
    }
}

/// A one-line title for a tool call: the tool name and the start of its input.
fn title(tool: &str, input: &str) -> String {
    let line = format!("{tool} {input}");
    let line = line.lines().next().unwrap_or_default();
    if line.chars().count() > MAX_TITLE {
        let cut: String = line.chars().take(MAX_TITLE - 1).collect();
        format!("{cut}…")
    } else {
        line.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_text_joins_text_and_links_and_rejects_the_rest() {
        let blocks = [
            json!({"type": "text", "text": "look at"}),
            json!({"type": "resource_link", "name": "a", "uri": "file:///a.rs"}),
        ];
        assert_eq!(prompt_text(&blocks).unwrap(), "look at\nfile:///a.rs");
        assert!(prompt_text(&[json!({"type": "image", "data": ""})]).is_err());
    }

    #[test]
    fn only_the_allow_option_allows() {
        let answer = |outcome: Value| json!({"id": 1, "result": {"outcome": outcome}});
        assert!(allowed(&answer(
            json!({"outcome": "selected", "optionId": ALLOW})
        )));
        assert!(!allowed(&answer(
            json!({"outcome": "selected", "optionId": REJECT})
        )));
        assert!(!allowed(&answer(json!({"outcome": "cancelled"}))));
        assert!(!allowed(
            &json!({"id": 1, "error": {"code": -1, "message": "x"}})
        ));
    }

    #[test]
    fn a_permission_request_describes_the_call() {
        let (call, tool) = permission_call("Approve \"write\"?\n  Input: {\"path\":\"a\"}", 7);
        assert_eq!(tool.as_deref(), Some("write"));
        assert_eq!(call["toolCallId"], "permission-7");
        assert_eq!(call["kind"], "edit");
        assert_eq!(call["title"], "write {\"path\":\"a\"}");
        assert_eq!(call["rawInput"]["path"], "a");

        let (call, tool) = permission_call("May I?", 8);
        assert_eq!(tool, None);
        assert_eq!(call["title"], "May I?");
        assert!(call.get("kind").is_none());
    }

    #[test]
    fn long_titles_are_cut() {
        let t = title("shell", &"x".repeat(200));
        assert_eq!(t.chars().count(), MAX_TITLE);
        assert_eq!(title("read", "{\"path\":\"a\"}"), "read {\"path\":\"a\"}");
    }
}
