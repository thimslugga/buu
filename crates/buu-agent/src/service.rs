//! Runs the driver on its own task so a front end can queue prompts, cancel,
//! and switch model or session without blocking on a run.

use std::collections::VecDeque;
use std::sync::Arc;

use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;

use crate::aside::Aside;
use crate::driver::{AgentDriver, DriverOptions, UiEvent};

/// What a front end shows about an agent profile that was just applied.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AgentInfo {
    /// The profile, or `None` for the config file alone.
    pub name: Option<String>,
    pub description: Option<String>,
    pub model: Option<String>,
    pub theme: Option<String>,
    pub sidebar: bool,
    pub mcp: Vec<String>,
    pub skills: Vec<String>,
    /// The rows of `/config` for the new profile.
    pub settings: Vec<buu_config::settings::Setting>,
}

/// New driver options and what to show for them.
pub struct Loaded {
    pub opts: DriverOptions,
    pub info: AgentInfo,
}

/// Loads a profile again from disk. `None` is the config file alone.
pub type Loader = Arc<dyn Fn(Option<&str>) -> Result<Loaded, String> + Send + Sync>;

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
    /// Send the conversation so far as `UiEvent::History`.
    History,
    /// Switch to an agent profile, or to none. See `spawn_with`.
    SwitchAgent(Option<String>),
    /// Write the conversation to a new Markdown file at this path.
    Export(std::path::PathBuf),
    /// Change a setting of the running agent. See `AgentDriver::set`.
    Set { key: String, value: String },
    /// Set the goal and start the work, or remove the goal with `None`.
    Goal(Option<String>),
    /// Set the ponytail level of the session.
    Ponytail(crate::ponytail::Level),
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
    /// Side questions. They run beside the agent, so one works during a run.
    pub aside: Aside,
    /// Finishes after `Command::Shutdown`.
    pub task: JoinHandle<()>,
}

/// Spawns the agent task. `SwitchAgent` is refused.
pub fn spawn(driver: AgentDriver) -> Service {
    start(driver, None)
}

/// Spawns the agent task with a `loader`, so that `SwitchAgent` works.
pub fn spawn_with(driver: AgentDriver, loader: Loader) -> Service {
    start(driver, Some(loader))
}

/// The most automatic turns that `/goal` takes after one prompt of the user.
pub const GOAL_MAX_TURNS: usize = 10;

/// The condition that the user set with `/goal`.
struct Goal {
    condition: String,
    /// Automatic prompts since the last prompt of the user.
    turns: usize,
    reason: Option<String>,
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunEnd {
    Done,
    Cancelled,
    Error,
}

/// The task that owns the driver and carries out the commands in order.
struct Worker {
    driver: AgentDriver,
    loader: Option<Loader>,
    commands: mpsc::UnboundedReceiver<Command>,
    events: mpsc::UnboundedSender<UiEvent>,
    cancel: Arc<Notify>,
    /// Commands taken from the channel that wait for their turn.
    pending: VecDeque<Command>,
    goal: Option<Goal>,
    /// The ponytail level that the front end knows. A front end starts at `off`.
    shown: crate::ponytail::Level,
}

fn start(driver: AgentDriver, loader: Option<Loader>) -> Service {
    let (cmd_tx, commands) = mpsc::unbounded_channel::<Command>();
    let (events, ev_rx) = mpsc::unbounded_channel::<UiEvent>();
    let cancel = driver.cancel_handle();
    let snapshot = driver.aside_snapshot();
    let aside = Aside::new(snapshot, &events);
    let worker = Worker {
        driver,
        loader,
        commands,
        events,
        cancel: cancel.clone(),
        pending: VecDeque::new(),
        goal: None,
        shown: crate::ponytail::Level::Off,
    };
    Service {
        commands: cmd_tx,
        events: ev_rx,
        cancel,
        aside,
        task: tokio::spawn(worker.run()),
    }
}

impl Worker {
    async fn run(mut self) {
        self.search_notice();
        self.show_ponytail();
        self.driver.refresh_aside();
        loop {
            let cmd = if let Some(c) = self.pending.pop_front() {
                c
            } else {
                // Idle. A command goes first: a cancel that is here with a prompt is for
                // that prompt. A cancel alone has nothing to stop, and it must not stay
                // for a prompt that comes later.
                tokio::select! {
                    biased;
                    cmd = self.commands.recv() => {
                        let Some(c) = cmd else { break };
                        c
                    }
                    () = self.cancel.notified() => continue,
                }
            };
            if cmd == Command::Shutdown {
                break;
            }
            self.handle(cmd).await;
            if let Some(message) = self.driver.take_history_notice() {
                self.notice(message);
            }
            self.show_ponytail();
            self.driver.refresh_aside();
        }
        let _ = self.driver.shutdown().await;
    }

    /// Tells the front end the ponytail level when it is not the one it knows.
    fn show_ponytail(&mut self) {
        let level = self.driver.ponytail();
        if self.shown != level {
            self.shown = level;
            self.send(UiEvent::Ponytail {
                level: level.as_str().to_owned(),
            });
        }
    }

    fn send(&self, event: UiEvent) {
        let _ = self.events.send(event);
    }

    /// Tells the user why `web_search` is off, when `builtin_tools` lists it.
    fn search_notice(&self) {
        if let Some(message) = self.driver.web_search_notice() {
            self.notice(message);
        }
    }

    fn notice(&self, message: String) {
        self.send(UiEvent::Notice { message });
    }

    async fn handle(&mut self, cmd: Command) {
        match cmd {
            Command::Prompt(p) => {
                if let Some(goal) = self.goal.as_mut() {
                    // A prompt of the user starts the count again.
                    goal.turns = 0;
                    self.send_goal();
                }
                if self.run_prompt(&p).await == RunEnd::Done {
                    self.pursue_goal().await;
                }
            }
            Command::Goal(condition) => self.set_goal(condition).await,
            Command::SwitchModel(m) => match self.driver.switch_model(m.clone()).await {
                Ok(()) => {
                    self.notice(format!("model: {m}"));
                    self.search_notice();
                }
                Err(e) => self.notice(format!("model switch failed: {e}")),
            },
            Command::NewSession => match self.driver.new_session().await {
                Ok(()) => {
                    self.clear_goal();
                    self.notice(format!("session: {}", self.driver.session_id()));
                }
                Err(e) => self.notice(format!("new session failed: {e}")),
            },
            Command::Export(path) => {
                let text = export(&mut self.driver, &path).await;
                self.notice(text);
            }
            Command::Compact => match self.driver.compact().await {
                Ok(report) => self.notice(report),
                Err(e) => self.notice(format!("compact failed: {e}")),
            },
            Command::History => match self.driver.history().await {
                Ok(items) => self.send(UiEvent::History {
                    session: self.driver.session_id().to_owned(),
                    items,
                }),
                Err(e) => self.notice(format!("history failed: {e}")),
            },
            Command::Fork => match self.driver.fork().await {
                Ok(id) => self.notice(format!("session: {id}")),
                Err(e) => self.notice(format!("fork failed: {e}")),
            },
            Command::Resume(id) => match self.driver.resume(id.clone()).await {
                Ok(()) => {
                    self.clear_goal();
                    self.notice(format!("session: {id}"));
                }
                Err(e) => self.notice(format!("resume failed: {e}")),
            },
            Command::SwitchAgent(name) => self.switch_agent(name).await,
            Command::Set { key, value } => match self.driver.set(&key, &value).await {
                Ok(()) => self.send(UiEvent::Setting { key, value }),
                Err(e) => self.notice(format!("{key}: change failed: {e}")),
            },
            Command::Ponytail(level) => match self.driver.set_ponytail(level) {
                Ok(()) => self.notice(format!("Ponytail mode set to {level}.")),
                Err(e) => self.notice(format!("ponytail: change failed: {e}")),
            },
            Command::Shutdown => {}
        }
    }

    async fn switch_agent(&mut self, name: Option<String>) {
        let result = match &self.loader {
            Some(load) => load(name.as_deref()),
            None => Err("this mode cannot switch the agent".to_owned()),
        };
        match result {
            Ok(Loaded { opts, info }) => match self.driver.replace_options(opts).await {
                Ok(()) => {
                    self.send(UiEvent::AgentSwitched { info });
                    self.search_notice();
                }
                Err(e) => self.notice(format!("agent switch failed: {e}")),
            },
            Err(e) => self.notice(format!("agent switch failed: {e}")),
        }
    }

    /// Runs one prompt and forwards its events. A cancel drops the queued prompts, as
    /// in pi, and other commands stay. A cancel that came while the prompt waited in the
    /// queue, behind another command, cancels it at once.
    async fn run_prompt(&mut self, prompt: &str) -> RunEnd {
        let (inner_tx, mut inner_rx) = mpsc::unbounded_channel();
        let forward = {
            let events = self.events.clone();
            tokio::spawn(async move {
                let mut end = RunEnd::Done;
                while let Some(e) = inner_rx.recv().await {
                    match e {
                        UiEvent::Cancelled => end = RunEnd::Cancelled,
                        UiEvent::Error { .. } => end = RunEnd::Error,
                        _ => {}
                    }
                    let _ = events.send(e);
                }
                end
            })
        };
        self.driver.run_queued(prompt, &inner_tx).await;
        drop(inner_tx);
        let end = forward.await.unwrap_or(RunEnd::Error);
        if end == RunEnd::Cancelled {
            self.take_queued();
            self.pending.retain(|c| !matches!(c, Command::Prompt(_)));
        }
        end
    }

    /// Moves the commands that wait in the channel to `pending`.
    fn take_queued(&mut self) {
        while let Ok(c) = self.commands.try_recv() {
            self.pending.push_back(c);
        }
    }

    fn send_goal(&self) {
        self.send_goal_state(false);
    }

    /// `checking` tells the front end that the check runs, so that it offers a cancel.
    fn send_goal_state(&self, checking: bool) {
        self.send(match &self.goal {
            Some(g) => UiEvent::Goal {
                condition: Some(g.condition.clone()),
                turns: g.turns,
                limit: GOAL_MAX_TURNS,
                reason: g.reason.clone(),
                checking,
            },
            None => UiEvent::Goal {
                condition: None,
                turns: 0,
                limit: GOAL_MAX_TURNS,
                reason: None,
                checking: false,
            },
        });
    }

    fn clear_goal(&mut self) {
        if self.goal.take().is_some() {
            self.send_goal();
        }
    }

    /// `Goal(Some(condition))` sets the goal and starts the work. `Goal(None)` removes it.
    async fn set_goal(&mut self, condition: Option<String>) {
        let Some(condition) = condition else {
            self.clear_goal();
            return;
        };
        let text = format!("Goal: {condition}. Work until it is met.");
        self.goal = Some(Goal {
            condition,
            turns: 0,
            reason: None,
        });
        self.send_goal();
        self.send(UiEvent::AutoPrompt {
            label: "goal".into(),
            text: text.clone(),
        });
        if self.run_prompt(&text).await == RunEnd::Done {
            self.pursue_goal().await;
        }
    }

    /// After a run: asks if the goal is met, and sends the agent back to work when it is
    /// not, up to the limit. A prompt of the user in the queue goes first.
    async fn pursue_goal(&mut self) {
        loop {
            self.take_queued();
            if self.goal.is_none() || self.pending.iter().any(|c| matches!(c, Command::Prompt(_))) {
                return;
            }
            let Some(verdict) = self.judge().await else {
                return;
            };
            let Some(goal) = self.goal.as_mut() else {
                return;
            };
            if verdict.met {
                let reason = verdict.reason;
                self.goal = None;
                self.send_goal();
                self.notice(format!("goal met: {reason}"));
                return;
            }
            goal.reason = Some(verdict.reason.clone());
            if goal.turns >= GOAL_MAX_TURNS {
                self.send_goal();
                self.notice(format!(
                    "goal not met after {GOAL_MAX_TURNS} turns: {}",
                    verdict.reason
                ));
                return;
            }
            goal.turns += 1;
            let text = format!(
                "The goal is not met yet: {}\nGoal: {}\nContinue.",
                verdict.reason, goal.condition
            );
            self.send_goal();
            self.send(UiEvent::AutoPrompt {
                label: "goal".into(),
                text: text.clone(),
            });
            if self.run_prompt(&text).await != RunEnd::Done {
                return;
            }
        }
    }

    /// The verdict on the goal. `None` after a notice when the check cannot go on.
    async fn judge(&mut self) -> Option<crate::driver::Verdict> {
        let condition = self.goal.as_ref()?.condition.clone();
        self.send_goal_state(true);
        let answer = tokio::select! {
            () = self.cancel.notified() => Err("cancelled".to_owned()),
            answer = self.driver.judge(&condition) => answer.map_err(|e| format!("failed: {e}")),
        };
        match answer {
            // The caller sends the goal with the verdict in it.
            Ok(verdict) => Some(verdict),
            Err(end) => {
                self.send_goal();
                self.notice(format!("goal check {end}"));
                None
            }
        }
    }
}

/// Writes the conversation of `driver` to a new file at `path`. The text is for a notice.
async fn export(driver: &mut AgentDriver, path: &std::path::Path) -> String {
    let items = match driver.history().await {
        Ok(items) if items.is_empty() => return "nothing to export".to_owned(),
        Ok(items) => items,
        Err(e) => return format!("export failed: {e}"),
    };
    let project = std::env::current_dir()
        .ok()
        .and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let meta = crate::export::ExportMeta {
        session: driver.session_id().to_owned(),
        project,
        model: driver.model_name(),
        exported: crate::export::utc_text(now),
    };
    let (text, count) = crate::export::markdown(&items, &meta);
    match crate::export::write_new(path, &text) {
        Ok(()) => format!("exported {count} messages to {}", path.display()),
        Err(e) => e,
    }
}
