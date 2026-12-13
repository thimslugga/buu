//! Runs the driver on its own task so a front end can queue prompts, cancel,
//! and switch model or session without blocking on a run.

use std::collections::VecDeque;
use std::sync::Arc;

use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;

use crate::driver::{AgentDriver, UiEvent};

/// A command for the agent task. Commands run in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Run a prompt.
    Prompt(String),
    /// Rebuild on another model.
    SwitchModel(String),
    /// Start a new session.
    NewSession,
    /// Switch to an existing session.
    Resume(String),
    /// Branch the current session into a new one and switch to it.
    Fork,
    /// Summarize the conversation to free context.
    Compact,
    /// Change a setting of the running agent. See `AgentDriver::set`.
    Set { key: String, value: String },
    /// Flush and stop the task.
    Shutdown,
}

/// Handle to a running agent task.
pub struct Service {
    /// Send commands here.
    pub commands: mpsc::UnboundedSender<Command>,
    /// Events from the agent.
    pub events: mpsc::UnboundedReceiver<UiEvent>,
    /// Cancels the current run and drops queued prompts.
    pub cancel: Arc<Notify>,
    /// Finishes after `Command::Shutdown`.
    pub task: JoinHandle<()>,
}

/// Spawns the agent task.
pub fn spawn(mut driver: AgentDriver) -> Service {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<Command>();
    let (ev_tx, ev_rx) = mpsc::unbounded_channel::<UiEvent>();
    let cancel = driver.cancel_handle();
    let task = tokio::spawn(async move {
        let mut pending: VecDeque<Command> = VecDeque::new();
        loop {
            let cmd = match pending.pop_front() {
                Some(c) => c,
                None => match cmd_rx.recv().await {
                    Some(c) => c,
                    None => break,
                },
            };
            let notice = |m: String| {
                let _ = ev_tx.send(UiEvent::Notice { message: m });
            };
            match cmd {
                Command::Prompt(p) => {
                    let (inner_tx, mut inner_rx) = mpsc::unbounded_channel();
                    let fwd = {
                        let ev_tx = ev_tx.clone();
                        tokio::spawn(async move {
                            let mut cancelled = false;
                            while let Some(e) = inner_rx.recv().await {
                                cancelled |= matches!(e, UiEvent::Cancelled);
                                let _ = ev_tx.send(e);
                            }
                            cancelled
                        })
                    };
                    driver.run(&p, &inner_tx).await;
                    drop(inner_tx);
                    if fwd.await.unwrap_or(false) {
                        // Cancel clears queued prompts, as in pi; other commands stay.
                        while let Ok(c) = cmd_rx.try_recv() {
                            pending.push_back(c);
                        }
                        pending.retain(|c| !matches!(c, Command::Prompt(_)));
                    }
                }
                Command::SwitchModel(m) => match driver.switch_model(m.clone()).await {
                    Ok(()) => notice(format!("model: {m}")),
                    Err(e) => notice(format!("model switch failed: {e}")),
                },
                Command::NewSession => match driver.new_session().await {
                    Ok(()) => notice(format!("session: {}", driver.session_id())),
                    Err(e) => notice(format!("new session failed: {e}")),
                },
                Command::Compact => match driver.compact().await {
                    Ok(report) => notice(report),
                    Err(e) => notice(format!("compact failed: {e}")),
                },
                Command::Fork => match driver.fork().await {
                    Ok(id) => notice(format!("session: {id}")),
                    Err(e) => notice(format!("fork failed: {e}")),
                },
                Command::Resume(id) => match driver.resume(id.clone()).await {
                    Ok(()) => notice(format!("session: {id}")),
                    Err(e) => notice(format!("resume failed: {e}")),
                },
                Command::Set { key, value } => match driver.set(&key, &value).await {
                    Ok(()) => {
                        let _ = ev_tx.send(UiEvent::Setting { key, value });
                    }
                    Err(e) => notice(format!("{key}: change failed: {e}")),
                },
                Command::Shutdown => break,
            }
        }
        let _ = driver.shutdown().await;
    });
    Service {
        commands: cmd_tx,
        events: ev_rx,
        cancel,
        task,
    }
}
