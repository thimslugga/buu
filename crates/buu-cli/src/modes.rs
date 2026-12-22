//! Non-interactive front ends: print, JSON and RPC.

use std::io::Write;

use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;

use buu_agent::driver::{ApprovalRequest, UiEvent};
use buu_agent::exit;
use buu_agent::service::{Command, Service};

/// Runs one prompt, then shuts the agent down. `json` selects one-event-per-line
/// output on `out`; otherwise assistant text goes to `out` and tool markers and
/// notices go to `err`. Returns the process exit code.
pub async fn run_oneshot(
    mut svc: Service,
    prompt: String,
    json: bool,
    out: &mut impl Write,
    err: &mut impl Write,
) -> i32 {
    let _ = svc.commands.send(Command::Prompt(prompt));
    let _ = svc.commands.send(Command::Shutdown);
    let mut code = exit::AGENT_ERROR;
    while let Some(ev) = svc.events.recv().await {
        if let Err(e) = print_event(&ev, json, out, err) {
            // Nobody reads the output. The run stops, so that it uses no more tokens.
            svc.cancel.notify_one();
            code = if e.kind() == std::io::ErrorKind::BrokenPipe {
                exit::OK
            } else {
                let _ = writeln!(err, "error: failed to write the output: {e}");
                exit::AGENT_ERROR
            };
            break;
        }
        match ev {
            UiEvent::Done { .. } => code = exit::OK,
            UiEvent::Cancelled => code = exit::CANCELLED,
            UiEvent::Error { .. } => code = exit::AGENT_ERROR,
            _ => {}
        }
        if ev.is_terminal() {
            break;
        }
    }
    let _ = svc.task.await;
    code
}

/// Writes one event of a one-shot run. Returns the error of a write to `out`. A write
/// to `err` that fails is not an error: the output is what the caller reads.
fn print_event(
    ev: &UiEvent,
    json: bool,
    out: &mut impl Write,
    err: &mut impl Write,
) -> std::io::Result<()> {
    if json {
        let line = serde_json::to_string(ev).map_err(std::io::Error::other)?;
        writeln!(out, "{line}")?;
        return out.flush();
    }
    match ev {
        UiEvent::Text { text } => {
            write!(out, "{text}")?;
            out.flush()?;
        }
        UiEvent::ToolStart { name, .. } => {
            let _ = writeln!(err, "[{name}]");
        }
        UiEvent::ToolEnd {
            name, ok: false, ..
        } => {
            let _ = writeln!(err, "[{name} failed]");
        }
        UiEvent::Notice { message } => {
            let _ = writeln!(err, "{message}");
        }
        UiEvent::Error { message } => {
            let _ = writeln!(err, "error: {message}");
        }
        UiEvent::Cancelled => {
            let _ = writeln!(err, "cancelled");
        }
        UiEvent::Done { .. } => {
            writeln!(out)?;
            out.flush()?;
        }
        UiEvent::ToolEnd { .. }
        | UiEvent::Usage { .. }
        | UiEvent::Todos { .. }
        | UiEvent::Setting { .. }
        | UiEvent::Ponytail { .. }
        | UiEvent::Lsp { .. }
        | UiEvent::Goal { .. }
        | UiEvent::AutoPrompt { .. }
        | UiEvent::Aside { .. }
        | UiEvent::AsideFailed { .. }
        | UiEvent::AgentSwitched { .. }
        | UiEvent::History { .. } => {}
    }
    Ok(())
}

/// One input line of the RPC protocol.
#[derive(Debug, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum RpcIn {
    Prompt { text: String },
    Cancel,
    Model { model: String },
    NewSession,
    Fork,
    Compact,
    History,
    Resume { id: String },
    Approval { id: u64, approve: bool },
    Shutdown,
}

/// JSON-lines RPC: reads commands from `input`, writes events to `output`.
///
/// Output lines are `UiEvent` objects plus `{"type":"ready","session":..}` and
/// `{"type":"approval_request","id":N,"prompt":..}`. A malformed input line
/// gets `{"type":"error","message":..}` and does not stop the server.
pub async fn serve_rpc<R, W>(
    mut svc: Service,
    mut approvals: mpsc::UnboundedReceiver<ApprovalRequest>,
    session_id: String,
    input: R,
    mut output: W,
) -> i32
where
    R: tokio::io::AsyncBufRead + Unpin,
    W: AsyncWrite + Unpin,
{
    async fn emit<W: AsyncWrite + Unpin>(w: &mut W, v: serde_json::Value) {
        let _ = w.write_all(format!("{v}\n").as_bytes()).await;
        let _ = w.flush().await;
    }
    emit(&mut output, json!({"type": "ready", "session": session_id})).await;
    let mut lines = input.lines();
    let mut waiting: std::collections::HashMap<u64, tokio::sync::oneshot::Sender<bool>> =
        std::collections::HashMap::new();
    let mut next_id = 0u64;
    loop {
        tokio::select! {
            line = lines.next_line() => {
                let line = match line {
                    Ok(Some(line)) => line,
                    // The reader took the whole line, so the next one is read as usual.
                    Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                        emit(&mut output, json!({"type": "error", "message": format!("bad input: {e}")})).await;
                        continue;
                    }
                    Ok(None) | Err(_) => break,
                };
                if line.trim().is_empty() { continue }
                match serde_json::from_str::<RpcIn>(&line) {
                    Ok(RpcIn::Prompt { text }) => { let _ = svc.commands.send(Command::Prompt(text)); }
                    Ok(RpcIn::Cancel) => svc.cancel.notify_one(),
                    Ok(RpcIn::Model { model }) => { let _ = svc.commands.send(Command::SwitchModel(model)); }
                    Ok(RpcIn::Compact) => {
                        let _ = svc.commands.send(Command::Compact);
                    }
                    Ok(RpcIn::History) => {
                        let _ = svc.commands.send(Command::History);
                    }
                    Ok(RpcIn::Fork) => {
                        let _ = svc.commands.send(Command::Fork);
                    }
                    Ok(RpcIn::NewSession) => { let _ = svc.commands.send(Command::NewSession); }
                    Ok(RpcIn::Resume { id }) => { let _ = svc.commands.send(Command::Resume(id)); }
                    Ok(RpcIn::Approval { id, approve }) => {
                        if let Some(tx) = waiting.remove(&id) { let _ = tx.send(approve); }
                    }
                    Ok(RpcIn::Shutdown) => break,
                    Err(e) => emit(&mut output, json!({"type": "error", "message": format!("bad input: {e}")})).await,
                }
            }
            Some(req) = approvals.recv() => {
                next_id += 1;
                waiting.insert(next_id, req.reply);
                emit(&mut output, json!({"type": "approval_request", "id": next_id, "prompt": req.prompt})).await;
            }
            Some(ev) = svc.events.recv() => {
                if let Ok(v) = serde_json::to_value(&ev) { emit(&mut output, v).await; }
            }
        }
    }
    // Pending approvals are denied by dropping their senders. With the receiver gone, an
    // approval that comes later is denied too, so the agent task cannot wait on one.
    drop(waiting);
    drop(approvals);
    svc.cancel.notify_one();
    let _ = svc.commands.send(Command::Shutdown);
    let _ = svc.task.await;
    exit::OK
}
