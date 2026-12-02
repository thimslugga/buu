//! `AgentDriver` wraps the Strands agent and turns its stream into `UiEvent`s.
//!
//! Front ends (print, JSON, TUI, RPC) only see `UiEvent`, so Strands types stay
//! behind this module.

use std::path::PathBuf;
use std::sync::Arc;

use futures::StreamExt;
use serde::Serialize;
use strands::vended_interventions::hitl::{
    HumanInTheLoop, HumanInTheLoopAsk, HumanInTheLoopConfig,
};
use strands::vended_plugins::skills::SkillSource;
use strands::{AgentStreamEvent, ModelSource, SystemPrompt, ToolResultStatus};
use strands_harness::{
    BuiltinToolName, HarnessAgentOptions, InterventionValue, McpServersOption, SessionOption,
    SkillsOption, create_harness,
};
use tokio::sync::{Notify, mpsc, oneshot};

use crate::extension::Extension;

/// Short, pi-style system prompt. `AGENTS.md` and the environment block are
/// added by the harness's `environment` plugin before each user turn.
pub const SYSTEM_PROMPT: &str = "\
You are an expert coding assistant working in the user's project directory.
Tools: read (view files), write (create or overwrite files), edit (exact text \
replacement in a file), shell (run commands).
Rules:
- File tools take absolute paths. Resolve relative paths against the working directory below.
- Read a file before you edit it.
- Prefer edit over write for existing files.
- Be concise. Show file paths plainly.
- Run the project's tests or build after a change when it is cheap to do so.";

/// Tools that never need approval.
const READ_ONLY_TOOLS: &[&str] = &["read"];

/// An event a front end renders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEvent {
    /// A chunk of assistant text.
    Text { text: String },
    /// A tool call started.
    ToolStart {
        id: String,
        name: String,
        input: String,
    },
    /// A tool call finished.
    ToolEnd {
        id: String,
        name: String,
        ok: bool,
        output: String,
    },
    /// The run ended; `stop_reason` is the model's stop reason.
    Done { stop_reason: String },
    /// The run was cancelled by the caller.
    Cancelled,
    /// The run failed.
    Error { message: String },
    /// A note from the harness itself (session switched, command result). Not terminal.
    Notice { message: String },
}

impl UiEvent {
    /// True for the events that end a run.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Done { .. } | Self::Cancelled | Self::Error { .. }
        )
    }
}

/// A request for the user to approve a tool call.
#[derive(Debug)]
pub struct ApprovalRequest {
    /// Human-readable description of the call.
    pub prompt: String,
    /// Send `true` to allow, `false` to deny.
    pub reply: oneshot::Sender<bool>,
}

/// How tool calls are approved.
#[derive(Clone, Default)]
pub enum Approval {
    /// Every tool runs without asking.
    Off,
    /// Anything but read-only tools is denied. Safe default for non-interactive use.
    #[default]
    Deny,
    /// Ask through this channel.
    Ask(mpsc::UnboundedSender<ApprovalRequest>),
}

/// Options for building a driver.
#[derive(Clone, Default)]
pub struct DriverOptions {
    /// `provider/name` model string. `None` uses the harness default.
    pub model: Option<String>,
    /// A ready model, used instead of `model` (tests use a scripted one).
    pub model_instance: Option<ModelSource>,
    /// Persist sessions to disk.
    pub sessions: bool,
    /// Session id to create or resume. Generated when `None`.
    pub session_id: Option<String>,
    /// Directory holding session state. Defaults to `./.agent/sessions`.
    pub session_dir: Option<PathBuf>,
    /// JSON file listing MCP servers.
    pub mcp_servers: Option<PathBuf>,
    /// Extra skill directories.
    pub skill_dirs: Vec<PathBuf>,
    /// Extra system prompt text.
    pub instructions: Option<String>,
    /// Approval policy.
    pub approval: Approval,
    /// Compiled-in extensions.
    pub extensions: Vec<Arc<dyn Extension>>,
}

/// Owns the agent and runs prompts against it.
pub struct AgentDriver {
    agent: strands::Agent,
    cancel: Arc<Notify>,
    opts: DriverOptions,
    session_id: String,
}

/// A fresh 8-hex session id.
pub fn new_session_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    format!("{:08x}", h.finish() as u32)
}

impl AgentDriver {
    /// Builds an agent with pi's four tools and no long-term memory.
    pub async fn new(mut opts: DriverOptions) -> strands::Result<Self> {
        let session_id = opts.session_id.clone().unwrap_or_else(new_session_id);
        opts.session_id = Some(session_id.clone());
        let agent = build_agent(&opts, &session_id).await?;
        Ok(Self {
            agent,
            cancel: Arc::new(Notify::new()),
            opts,
            session_id,
        })
    }

    /// The id of the current session.
    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// A handle that cancels the current run when `notify_one` is called.
    pub fn cancel_handle(&self) -> Arc<Notify> {
        self.cancel.clone()
    }

    /// Rebuilds the agent on another model. The session, and so the
    /// conversation, carries over when sessions are on.
    pub async fn switch_model(&mut self, model: String) -> strands::Result<()> {
        self.rebuild(|o| {
            o.model = Some(model);
            o.model_instance = None;
        })
        .await
    }

    /// Starts a new empty session.
    pub async fn new_session(&mut self) -> strands::Result<()> {
        self.rebuild(|o| o.session_id = Some(new_session_id()))
            .await
    }

    /// Replaces the conversation history with a model-written summary, to free
    /// context. Returns a one-line report. The summary is saved with the session
    /// on the next turn.
    pub async fn compact(&mut self) -> strands::Result<String> {
        let messages = self.agent.messages().to_vec();
        if messages.len() < 4 {
            return Ok("nothing to compact yet".into());
        }
        let model = self.agent.model().clone();
        let result = model
            .summarize(messages.clone(), strands::SummarizeOptions::default())
            .await?;
        let Some(block) = result.content.into_iter().next() else {
            return Err(strands::Error::other("the model wrote no summary"));
        };
        *self.agent.messages_mut() = vec![strands::Message::new(strands::Role::User, vec![block])];
        Ok(format!(
            "compacted {} messages into a summary",
            messages.len()
        ))
    }

    /// Branches the current session: copies its saved state to a new id and
    /// continues there. The original session is left as it was.
    pub async fn fork(&mut self) -> strands::Result<String> {
        if !self.opts.sessions {
            return Err(strands::Error::other("sessions are off; nothing to fork"));
        }
        let root = self
            .opts
            .session_dir
            .clone()
            .unwrap_or_else(crate::sessions::default_dir);
        let from = root.join(&self.session_id);
        let new_id = new_session_id();
        if from.is_dir() {
            let to = root.join(&new_id);
            copy_dir(&from, &to).map_err(strands::Error::other)?;
            crate::sessions::write_parent(&to, &self.session_id).map_err(strands::Error::other)?;
        }
        self.resume(new_id.clone()).await?;
        Ok(new_id)
    }

    /// Switches to an existing session.
    pub async fn resume(&mut self, id: String) -> strands::Result<()> {
        self.rebuild(|o| o.session_id = Some(id)).await
    }

    async fn rebuild(&mut self, edit: impl FnOnce(&mut DriverOptions)) -> strands::Result<()> {
        let mut opts = self.opts.clone();
        edit(&mut opts);
        let id = opts.session_id.clone().unwrap_or_else(new_session_id);
        opts.session_id = Some(id.clone());
        let agent = build_agent(&opts, &id).await?;
        let old = std::mem::replace(&mut self.agent, agent);
        let mut old = old;
        old.shutdown().await?;
        self.opts = opts;
        self.session_id = id;
        Ok(())
    }

    /// Runs one prompt, sending events to `tx`. Always ends with one terminal
    /// event (`Done`, `Cancelled` or `Error`).
    pub async fn run(&mut self, prompt: &str, tx: &mpsc::UnboundedSender<UiEvent>) {
        let cancel = self.cancel.clone();
        // A cancel sent while idle leaves a stored permit; drop it so it
        // cannot cancel this run.
        let _ = futures::FutureExt::now_or_never(cancel.notified());
        let terminal = {
            let mut stream = self.agent.stream(prompt);
            loop {
                tokio::select! {
                    () = cancel.notified() => break UiEvent::Cancelled,
                    next = stream.next() => match next {
                        None => break UiEvent::Done { stop_reason: "end".into() },
                        Some(Err(e)) => break UiEvent::Error { message: e.to_string() },
                        Some(Ok(ev)) => {
                            if let AgentStreamEvent::AgentResult(r) = &ev {
                                break UiEvent::Done { stop_reason: format!("{:?}", r.stop_reason()) };
                            }
                            if let Some(ui) = map_event(&ev) {
                                let _ = tx.send(ui);
                            }
                        }
                    },
                }
            }
        };
        let _ = tx.send(terminal);
    }

    /// Flushes state and stops background work.
    pub async fn shutdown(mut self) -> strands::Result<()> {
        self.agent.shutdown().await
    }
}

async fn build_agent(opts: &DriverOptions, session_id: &str) -> strands::Result<strands::Agent> {
    let cwd = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let mut prompt = format!("{SYSTEM_PROMPT}\n\nWorking directory: {cwd}");
    if let Some(extra) = &opts.instructions {
        prompt.push_str("\n\n");
        prompt.push_str(extra);
    }

    let model: Option<ModelSource> = opts
        .model_instance
        .clone()
        .or_else(|| opts.model.clone().map(ModelSource::from));
    let session = if opts.sessions {
        let cfg = strands_harness::SessionConfig::builder()
            .id(session_id)
            .maybe_dir(opts.session_dir.clone())
            .build();
        SessionOption::On(cfg)
    } else {
        SessionOption::Off
    };
    let skills = if opts.skill_dirs.is_empty() {
        SkillsOption::Default
    } else {
        SkillsOption::Sources(
            opts.skill_dirs
                .iter()
                .map(|p| SkillSource::Path(p.display().to_string()))
                .collect(),
        )
    };
    let tools = [
        BuiltinToolName::Shell,
        BuiltinToolName::Read,
        BuiltinToolName::Write,
        BuiltinToolName::Edit,
    ];
    let ext_tools: Vec<_> = opts.extensions.iter().flat_map(|e| e.tools()).collect();
    let ext_plugins: Vec<_> = opts.extensions.iter().flat_map(|e| e.plugins()).collect();

    let b = HarnessAgentOptions::builder()
        .system_prompt(SystemPrompt::Text(prompt))
        .builtin_tools(tools)
        .memory(false)
        .session(session)
        .skills(skills)
        .printer(false)
        .tools(ext_tools)
        .plugins(ext_plugins)
        .maybe_mcp_servers(opts.mcp_servers.clone().map(McpServersOption::Path))
        .maybe_interventions(intervention(&opts.approval))
        .maybe_model(model);
    create_harness(b.build()).await
}

fn intervention(approval: &Approval) -> Option<strands_harness::InterventionsOption> {
    let ask = match approval {
        Approval::Off => return None,
        Approval::Deny => {
            HumanInTheLoopAsk::callback(|_prompt| async { Ok(Some(serde_json::json!("no"))) })
        }
        Approval::Ask(tx) => {
            let tx = tx.clone();
            HumanInTheLoopAsk::callback(move |prompt| {
                let tx = tx.clone();
                async move {
                    let (reply, rx) = oneshot::channel();
                    let answer = if tx.send(ApprovalRequest { prompt, reply }).is_ok() {
                        rx.await.unwrap_or(false)
                    } else {
                        false
                    };
                    Ok(Some(serde_json::json!(if answer { "yes" } else { "no" })))
                }
            })
        }
    };
    let cfg = HumanInTheLoopConfig::builder()
        .allowed_tools(READ_ONLY_TOOLS.iter().map(|s| (*s).to_owned()).collect())
        .ask(ask)
        .build();
    Some(InterventionValue::from(HumanInTheLoop::new(cfg)).into())
}

fn map_event(ev: &AgentStreamEvent) -> Option<UiEvent> {
    match ev {
        AgentStreamEvent::ModelStreamUpdate(u) => {
            u.text_delta().map(|t| UiEvent::Text { text: t.to_owned() })
        }
        AgentStreamEvent::BeforeToolCall(c) => Some(UiEvent::ToolStart {
            id: c.tool_use.tool_use_id.clone(),
            name: c.tool_use.name.clone(),
            input: display_input(&c.tool_use),
        }),
        AgentStreamEvent::AfterToolCall(c) => Some(UiEvent::ToolEnd {
            id: c.tool_use.tool_use_id.clone(),
            name: c.tool_use.name.clone(),
            ok: matches!(c.result.status, ToolResultStatus::Success) && c.error.is_none(),
            output: preview(&c.result.content),
        }),
        _ => None,
    }
}

/// Longest tool output kept for display, in chars.
const MAX_OUTPUT_CHARS: usize = 4000;

/// Text of a tool result, truncated. Non-text content becomes a short label.
fn preview(content: &[strands::ToolResultContent]) -> String {
    use strands::ToolResultContent as C;
    let mut out = String::new();
    for part in content {
        if !out.is_empty() {
            out.push('\n');
        }
        match part {
            C::Text(t) => out.push_str(&t.text),
            C::Json(j) => out.push_str(&j.json.to_string()),
            C::Image(_) => out.push_str("[image]"),
            C::Video(_) => out.push_str("[video]"),
            C::Document(_) => out.push_str("[document]"),
            _ => out.push_str("[other content]"),
        }
    }
    if out.chars().count() > MAX_OUTPUT_CHARS {
        out = out.chars().take(MAX_OUTPUT_CHARS).collect();
        out.push('…');
    }
    out
}

fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let dest = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &dest)?;
        } else {
            std::fs::copy(entry.path(), dest)?;
        }
    }
    Ok(())
}

/// The tool input as JSON text for display. A sandboxed shell command is shown
/// as the user's original command, not the `bwrap` line around it.
fn display_input(tu: &strands::ToolUse) -> String {
    let mut input = tu.input.clone();
    if tu.name == "shell"
        && let Some(orig) = input
            .get("command")
            .and_then(|c| c.as_str())
            .and_then(crate::sandbox::unwrap_for_display)
    {
        input["command"] = serde_json::Value::String(orig);
    }
    input.to_string()
}
