//! Interactive terminal UI.
//!
//! `App` holds all state and is driven by `UiEvent`s and key events, so it can
//! be tested without a terminal. `run` wires it to crossterm and a `Service`.
//!
//! The submodules do the drawing: `transcript` (messages, tool calls, diffs),
//! `markdown`, `highlight`, `sidebar`, `theme` and `text` (wrapping). `overlay` is
//! a list in a box over the conversation, and `picker` fills it for `/models`.

// Numbers convert through `num::ratio` and `num::cells`.
#![deny(clippy::as_conversions)]

pub mod agents;
pub mod banner;
pub mod commands;
pub mod complete;
pub mod highlight;
pub mod markdown;
pub mod num;
pub mod overlay;
pub mod panel;
pub mod picker;
pub mod settings;
pub mod shell;
pub mod sidebar;
pub mod termkey;
pub mod text;
pub mod theme;
pub mod transcript;

use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossterm::event::{Event, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use futures::StreamExt;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block as UiBlock, Clear, Paragraph};
use tokio::sync::mpsc;
use unicode_width::UnicodeWidthChar;

use crate::commands::Action;
use crate::overlay::{Outcome, Overlay};
use buu_agent::driver::{ApprovalRequest, Todo, UiEvent};
use buu_agent::models::{self, ProviderModels};
use buu_agent::service::{Command, Service};
use buu_config::sessions;
use buu_config::settings::Setting;

pub use text::wrap;
pub use theme::Theme;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolState {
    Running,
    Ok,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    User(String),
    Assistant(String),
    Tool {
        id: String,
        name: String,
        summary: String,
        /// The file the call works on, when its input names one.
        path: Option<String>,
        state: ToolState,
        output: String,
        /// Unified diff of the change a `write` or `edit` made.
        diff: Option<String>,
        started: Instant,
        /// How long the call took, once it has ended.
        elapsed: Option<Duration>,
        /// Calls made inside this one, each an `Item::Tool`: the calls of the helper
        /// agent that a `subagent` call started, or of the program that a
        /// `programmatic_tool_caller` call ran.
        children: Vec<Item>,
    },
    Notice(String),
    /// The banner at the start of a session.
    Banner(Box<banner::BannerInfo>),
    /// A prompt that buu sent, not the user. `label` says why, such as `goal`.
    Auto {
        label: String,
        text: String,
    },
    Error(String),
}

/// What the event loop should do after a key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyOutcome {
    None,
    Submit(String),
    Cancel,
    Quit,
    Approve(bool),
    /// The user selected this model in the picker.
    SwitchModel(String),
    /// The user chose an agent profile in the `/agent` list. `None` is no profile.
    SwitchAgent(Option<String>),
    /// The user chose a value in the `/config` list.
    Change {
        key: String,
        value: String,
    },
}

/// The goal of `/goal` for the sidebar and for `/goal` with no argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoalView {
    pub condition: String,
    pub turns: usize,
    pub limit: usize,
    /// The reason of the last check.
    pub reason: Option<String>,
    /// The check runs now.
    pub checking: bool,
}

/// Token counts of the session, for the sidebar.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stats {
    /// Finished runs.
    pub turns: usize,
    /// Tokens in the context after the last model call.
    pub context: u64,
    /// The model's context window, when known.
    pub window: Option<u64>,
    /// Output speed of the recent model calls, in tokens a second.
    pub speeds: Vec<f64>,
    /// Totals over the session.
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
}

/// Model calls whose speed the sidebar keeps.
const SPEED_HISTORY: usize = 64;

impl Stats {
    /// Records the speed of a model call, in tokens per second.
    fn push_speed(&mut self, output: u64, ms: u64) {
        if ms > 0 && output > 0 {
            self.speeds.push(num::ratio(output, ms) * 1000.0);
            if self.speeds.len() > SPEED_HISTORY {
                self.speeds.remove(0);
            }
        }
    }
}

/// Rendered rows of the conversation. Rendering highlights code, so the rows of a
/// block are kept until one of its items changes.
#[derive(Default)]
struct RowCache {
    /// Width, theme and expansion the rows were made for.
    key: Option<(usize, &'static str, bool, banner::Form)>,
    blocks: Vec<CachedBlock>,
}

/// The rows of one block. It ends before `items[end]`.
struct CachedBlock {
    end: usize,
    kind: BlockKind,
    rows: Vec<Line<'static>>,
}

/// A run of tool calls is cached in parts, so that a call that runs does not make the
/// rows of the calls before it again on each tick.
#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Message,
    /// The rows above a run of tool calls. The block ends before the first call.
    RunHead,
    /// One call of a run.
    Call,
}

pub struct App {
    pub items: Vec<Item>,
    pub input: String,
    /// Cursor as a char index into `input`.
    pub cursor: usize,
    history: Vec<String>,
    /// While the user steps through the history: the entry shown, and the text that
    /// was in the input box before the first step.
    browsing: Option<(usize, String)>,
    /// Prompts sent and not yet finished (running plus queued).
    pub inflight: usize,
    /// Lines scrolled up from the bottom.
    pub scroll: usize,
    pub model: String,
    pub session: String,
    /// The approval being asked, if any.
    pub approval: Option<Asked>,
    pub quit: bool,
    pub theme: Theme,
    pub show_sidebar: bool,
    /// Show whole diffs and tool output.
    pub expanded: bool,
    /// Animation frame counter. The event loop advances it while a run is active.
    pub frame: usize,
    pub stats: Stats,
    /// Names of the MCP servers and the skills, for the sidebar.
    pub mcp: Vec<String>,
    pub skills: Vec<String>,
    /// The language servers that run, for the sidebar.
    pub lsp: Vec<String>,
    /// The ponytail level of the session. The sidebar shows it unless it is `off`.
    pub ponytail: String,
    /// The model's to-do list, for the sidebar.
    pub todos: Vec<Todo>,
    /// Name of the working directory, and its git branch.
    pub project: String,
    pub branch: Option<String>,
    /// The models that `/models` lists. It keeps the last live answer between opens.
    pub catalog: Vec<ProviderModels>,
    /// The `/models` picker, when it is open.
    pub picker: Option<Overlay>,
    /// The side question of `/btw`, when its panel is open.
    pub aside: Option<panel::Aside>,
    /// The terminal panel and its shell.
    pub shell: shell::Shell,
    /// The banner, and what decides its form.
    pub banner: banner::BannerState,
    /// The goal of `/goal`, as the last event of the agent told it.
    pub goal: Option<GoalView>,
    /// The directories of command files.
    pub commands: Vec<(commands::CommandSource, PathBuf)>,
    /// The popup of file paths after `@`, and the paths behind it.
    pub complete: complete::State,
    /// The `/config` list and the settings behind it.
    pub config: settings::ConfigState,
    /// The task of the last live lookup of the models.
    lookup: Option<tokio::task::JoinHandle<()>>,
    /// When the oldest unfinished prompt was sent.
    run_started: Option<Instant>,
    cache: RefCell<RowCache>,
    /// Lowest index of an item that changed since the rows were last made.
    dirty_from: Cell<usize>,
    /// Scroll limit and page size of the last draw, for the scroll keys.
    max_scroll: Cell<usize>,
    page: Cell<usize>,
    /// The row count of the last draw, and the rows that came while `scroll` was not 0.
    /// The draw adds the drift to `scroll`, and a scroll key takes it into `scroll`.
    last_total: Cell<usize>,
    drift: Cell<usize>,
}

impl App {
    pub fn new(model: String, session: String) -> Self {
        Self {
            items: Vec::new(),
            input: String::new(),
            cursor: 0,
            history: Vec::new(),
            browsing: None,
            inflight: 0,
            scroll: 0,
            model,
            session,
            approval: None,
            quit: false,
            theme: Theme::default(),
            show_sidebar: true,
            expanded: false,
            frame: 0,
            stats: Stats::default(),
            mcp: Vec::new(),
            skills: Vec::new(),
            lsp: Vec::new(),
            ponytail: "off".into(),
            aside: None,
            shell: shell::Shell::default(),
            todos: Vec::new(),
            project: String::new(),
            branch: None,
            catalog: Vec::new(),
            picker: None,
            banner: banner::BannerState::default(),
            goal: None,
            commands: Vec::new(),
            complete: complete::State::default(),
            config: settings::ConfigState::default(),
            lookup: None,
            run_started: None,
            cache: RefCell::new(RowCache::default()),
            dirty_from: Cell::new(0),
            max_scroll: Cell::new(usize::MAX),
            page: Cell::new(10),
            last_total: Cell::new(0),
            drift: Cell::new(0),
        }
    }

    pub fn running(&self) -> bool {
        self.inflight > 0
    }

    /// The agent checks the goal between two runs. A cancel key stops the check.
    fn checking_goal(&self) -> bool {
        self.goal.as_ref().is_some_and(|g| g.checking)
    }

    /// Marks `items[idx]` as changed, so that its rows are made again.
    fn touch(&self, idx: usize) {
        self.dirty_from.set(self.dirty_from.get().min(idx));
    }

    fn push_item(&mut self, item: Item) {
        let is_tool = |it: &Item| matches!(it, Item::Tool { .. });
        // A call that joins a run changes the tree mark of the call before it.
        let joins = is_tool(&item) && self.items.last().is_some_and(is_tool);
        self.items.push(item);
        self.touch(self.items.len() - 1 - usize::from(joins));
    }

    /// The project is the working directory, and its git branch.
    fn set_project(&mut self, cwd: &Path) {
        self.project = cwd
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.branch = git_branch(cwd);
    }

    /// Sets the banner up, and shows it when it is on. Call it after the project is set.
    fn start_banner(&mut self, enabled: bool, version: String) {
        self.banner.enabled = enabled;
        self.banner.version = version;
        self.banner.truecolor = banner::truecolor_from_env();
        if enabled {
            self.push_banner();
        }
    }

    /// Puts the banner at the end of the conversation: at the start, and after `/new`.
    pub fn push_banner(&mut self) {
        let info = banner::BannerInfo {
            version: self.banner.version.clone(),
            model: self.model.clone(),
            project: self.project.clone(),
            branch: self.branch.clone(),
            agent: self.config.agent.clone(),
        };
        self.push_item(Item::Banner(Box::new(info)));
    }

    /// Shows the terminal panel, or hides it. A notice says why when it cannot.
    pub fn toggle_terminal(&mut self) {
        if !self.shell.enabled {
            self.notice("terminal is off: set `terminal = false` to true in the configuration");
            return;
        }
        if let Err(e) = self.shell.toggle() {
            self.notice(e);
        }
    }

    /// After a draw: the panel size reaches the shell, and the end of the shell shows.
    pub fn sync_terminal(&mut self) {
        if let Some(notice) = self.shell.sync() {
            self.notice(notice);
        }
    }

    /// Pasted text goes to the shell while the panel is open, and to the input box
    /// otherwise, at the cursor. It is text and never a key: a line break in it does not
    /// send the prompt, and it answers no approval. An overlay drops it.
    pub fn paste(&mut self, text: &str) {
        if self.approval.is_some() {
            return;
        }
        if self.shell.is_open() {
            self.shell.paste(text);
            return;
        }
        if self.picker.is_some() || self.config.overlay.is_some() || self.config.agents.is_some() {
            return;
        }
        let clean: String = text
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\t', "    ")
            .chars()
            .filter(|c| *c == '\n' || !c.is_control())
            .collect();
        let at = self.byte_at(self.cursor);
        self.input.insert_str(at, &clean);
        self.cursor += clean.chars().count();
        self.browsing = None;
        self.refresh_completion();
    }

    /// Opens the panel of a side question, in place of the one that is open.
    pub fn start_aside(&mut self, question: String) {
        self.aside = Some(panel::Aside::Thinking { question });
    }

    /// The answer to a side question. An answer for a question that is no longer in the
    /// panel is dropped, as is one for a panel that the user closed.
    fn finish_aside(&mut self, question: &str, answer: Result<String, String>) {
        if self.aside.as_ref().map(panel::Aside::question) != Some(question) {
            return;
        }
        let question = question.to_owned();
        self.aside = Some(match answer {
            Ok(text) => panel::Aside::Answer { question, text },
            Err(error) => panel::Aside::Failed { question, error },
        });
    }

    /// `/goal` with no argument: the goal, the turn count and the last reason.
    pub fn show_goal(&mut self) {
        let text = match &self.goal {
            None => "no goal. /goal <condition> sets one".to_owned(),
            Some(g) => {
                let reason = g
                    .reason
                    .as_deref()
                    .map_or(String::new(), |r| format!("\nlast check: {r}"));
                format!(
                    "goal: {} (turn {} of {}){reason}",
                    g.condition, g.turns, g.limit
                )
            }
        };
        self.notice(text);
    }

    pub fn push_user(&mut self, text: String) {
        self.push_item(Item::User(text));
        self.inflight += 1;
        self.run_started.get_or_insert_with(Instant::now);
        self.scroll = 0;
    }

    pub fn notice(&mut self, text: impl Into<String>) {
        self.push_item(Item::Notice(text.into()));
    }

    /// One prompt ended. `all` is true when the queued ones were dropped too.
    fn finish_run(&mut self, all: bool) {
        self.inflight = if all {
            0
        } else {
            self.inflight.saturating_sub(1)
        };
        self.run_started = (self.inflight > 0).then(Instant::now);
    }

    /// The run is over: a call still marked as running will get no result.
    fn stop_running_calls(&mut self, why: &str) {
        fn stop(items: &mut [Item], why: &str) -> bool {
            let mut any = false;
            for it in items {
                if let Item::Tool {
                    state,
                    output,
                    started,
                    elapsed,
                    children,
                    ..
                } = it
                {
                    any |= stop(children, why);
                    if *state == ToolState::Running {
                        *state = ToolState::Failed;
                        why.clone_into(output);
                        *elapsed = Some(started.elapsed());
                        any = true;
                    }
                }
            }
            any
        }
        // Every item: a prompt that waits in the queue is already below the calls of the
        // run that ended, so the last prompt does not mark where that run starts.
        let first = self
            .items
            .iter_mut()
            .enumerate()
            .filter_map(|(i, it)| stop(std::slice::from_mut(it), why).then_some(i))
            .min();
        if let Some(first) = first {
            self.touch(first);
        }
    }

    /// Opens the `/models` picker with the catalog as it is now.
    pub fn open_picker(&mut self) {
        let rows = picker::rows(&self.catalog, &self.model);
        self.picker = Some(Overlay::new(picker::TITLE, rows, &self.model));
    }

    /// A lookup answered: an open picker shows the new models.
    pub fn set_catalog(&mut self, catalog: Vec<ProviderModels>) {
        self.catalog = catalog;
        let rows = picker::rows(&self.catalog, &self.model);
        if let Some(p) = &mut self.picker {
            p.set_rows(rows);
        }
    }

    /// Sets the theme called `name`, or lists the themes.
    pub fn set_theme(&mut self, name: Option<&str>) {
        match name.map(|n| (n, Theme::by_name(n))) {
            Some((_, Some(theme))) => {
                self.theme = theme;
                self.notice(format!("theme: {}", theme.name));
            }
            Some((n, None)) => {
                self.notice(format!(
                    "unknown theme: {n}\nthemes: {}",
                    theme::NAMES.join(", ")
                ));
            }
            None => self.notice(format!(
                "theme: {}\nthemes: {}",
                self.theme.name,
                theme::NAMES.join(", ")
            )),
        }
    }

    pub fn apply_event(&mut self, ev: UiEvent) {
        match ev {
            UiEvent::Text { text } => match self.items.last_mut() {
                Some(Item::Assistant(s)) => {
                    s.push_str(&text);
                    self.touch(self.items.len() - 1);
                }
                _ => self.push_item(Item::Assistant(text)),
            },
            UiEvent::ToolStart {
                id,
                name,
                input,
                parent,
            } => self.start_call(id, name, &input, parent),
            UiEvent::ToolEnd {
                id,
                ok,
                output,
                diff,
                ..
            } => self.end_call(&id, ok, output, diff),
            UiEvent::Usage {
                input,
                output,
                cache_read,
                cache_write,
                total,
                context_window,
                ms,
            } => {
                let s = &mut self.stats;
                s.context = total;
                s.window = context_window.or(s.window);
                s.input += input;
                s.output += output;
                s.cache_read += cache_read;
                s.cache_write += cache_write;
                s.push_speed(output, ms);
            }
            UiEvent::Done { .. } => {
                self.stats.turns += 1;
                self.stop_running_calls("did not finish");
                self.finish_run(false);
            }
            UiEvent::Cancelled => {
                self.stop_running_calls("cancelled");
                self.finish_run(true);
                self.push_item(Item::Notice("cancelled".into()));
            }
            UiEvent::Error { message } => {
                self.stop_running_calls("interrupted");
                self.finish_run(false);
                self.push_item(Item::Error(message));
            }
            UiEvent::Todos { items } => self.todos = items,
            UiEvent::Setting { key, value } => self.setting_applied(&key, &value),
            UiEvent::Lsp { servers } => self.lsp = servers,
            UiEvent::Ponytail { level } => self.ponytail = level,
            UiEvent::Goal {
                condition,
                turns,
                limit,
                reason,
                checking,
            } => {
                self.goal = condition.map(|condition| GoalView {
                    condition,
                    turns,
                    limit,
                    reason,
                    checking,
                });
            }
            UiEvent::Aside { question, text } => self.finish_aside(&question, Ok(text)),
            UiEvent::AsideFailed { question, error } => {
                self.finish_aside(&question, Err(error));
            }
            UiEvent::AutoPrompt { label, text } => {
                self.push_item(Item::Auto { label, text });
                self.inflight += 1;
                self.run_started.get_or_insert_with(Instant::now);
                self.scroll = 0;
            }
            UiEvent::AgentSwitched { info } => self.agent_switched(info),
            // Only RPC asks for it.
            UiEvent::History { .. } => {}
            UiEvent::Notice { message } => {
                if let Some(m) = message.strip_prefix("model: ") {
                    m.clone_into(&mut self.model);
                } else if let Some(s) = message.strip_prefix("session: ") {
                    s.clone_into(&mut self.session);
                    // Another conversation: its context starts again.
                    self.stats = Stats::default();
                    self.todos.clear();
                }
                self.push_item(Item::Notice(message));
            }
        }
    }

    /// A tool call started. A call made inside another goes under it. Without
    /// its outer call (which should not happen) it still shows, at the top level.
    fn start_call(&mut self, id: String, name: String, input: &str, parent: Option<String>) {
        let (summary, path) = buu_agent::export::summarize_input(input);
        let call = Item::Tool {
            id,
            name,
            summary,
            path,
            state: ToolState::Running,
            output: String::new(),
            diff: None,
            started: Instant::now(),
            elapsed: None,
            children: Vec::new(),
        };
        match parent.and_then(|p| find_call(&mut self.items, &p)) {
            Some((idx, Item::Tool { children, .. })) => {
                children.push(call);
                self.touch(idx);
            }
            _ => self.push_item(call),
        }
    }

    /// The tool call `id` ended, wherever it is nested.
    fn end_call(&mut self, id: &str, ok: bool, out: String, d: Option<String>) {
        if let Some((
            idx,
            Item::Tool {
                state,
                output,
                diff,
                started,
                elapsed,
                ..
            },
        )) = find_call(&mut self.items, id)
        {
            *state = if ok { ToolState::Ok } else { ToolState::Failed };
            *output = out;
            *diff = d;
            *elapsed = Some(started.elapsed());
            self.touch(idx);
        }
    }

    pub fn on_key(&mut self, key: KeyEvent) -> KeyOutcome {
        if key.kind != KeyEventKind::Press {
            return KeyOutcome::None;
        }
        if let Some(asked) = &self.approval {
            return match key.code {
                // Only `y` approves, and only after a moment: Enter and a `y` can be the
                // end of what the user typed as the prompt appeared. A refusal is safe.
                KeyCode::Char('y' | 'Y') if asked.shown.elapsed() >= APPROVAL_GRACE => {
                    KeyOutcome::Approve(true)
                }
                KeyCode::Char('n' | 'N') | KeyCode::Esc => KeyOutcome::Approve(false),
                KeyCode::Down => asked.scroll_by(1, true),
                KeyCode::Up => asked.scroll_by(1, false),
                KeyCode::PageDown => asked.scroll_by(APPROVAL_PAGE, true),
                KeyCode::PageUp => asked.scroll_by(APPROVAL_PAGE, false),
                _ => KeyOutcome::None,
            };
        }
        // A shown shell takes each key. The toggle key hides it.
        if self.shell.is_open() {
            self.shell.key(key);
            return KeyOutcome::None;
        }
        if self.shell.enabled && self.shell.binding.matches(&key) {
            self.toggle_terminal();
            return KeyOutcome::None;
        }
        // The picker takes the keys after an approval, so Esc closes it and a run goes on.
        if let Some(p) = &mut self.picker {
            return match p.on_key(key) {
                Outcome::None => KeyOutcome::None,
                Outcome::Close => {
                    self.picker = None;
                    self.config.model_from_config = false;
                    KeyOutcome::None
                }
                Outcome::Select(model) => {
                    self.picker = None;
                    if std::mem::take(&mut self.config.model_from_config) {
                        KeyOutcome::Change {
                            key: "model".into(),
                            value: model,
                        }
                    } else {
                        KeyOutcome::SwitchModel(model)
                    }
                }
            };
        }
        if let Some(outcome) = self.agents_key(key) {
            return outcome;
        }
        if let Some(outcome) = self.completion_key(key) {
            return outcome;
        }
        let outcome = self.edit_key(key);
        self.refresh_completion();
        outcome
    }

    /// A key for the input box and the conversation.
    fn edit_key(&mut self, key: KeyEvent) -> KeyOutcome {
        if let Some(outcome) = self.config_key(key) {
            return outcome;
        }
        if self.aside.is_some() && key.code == KeyCode::Esc {
            self.aside = None;
            return KeyOutcome::None;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c') if ctrl => {
                if self.running() || self.checking_goal() {
                    KeyOutcome::Cancel
                } else if self.input.is_empty() {
                    KeyOutcome::Quit
                } else {
                    self.set_input(String::new());
                    KeyOutcome::None
                }
            }
            KeyCode::Char('d') if ctrl && self.input.is_empty() => KeyOutcome::Quit,
            KeyCode::Esc if self.running() || self.checking_goal() => KeyOutcome::Cancel,
            KeyCode::Char('j') if ctrl => {
                self.insert('\n');
                KeyOutcome::None
            }
            KeyCode::Char('o') if ctrl => {
                self.expanded = !self.expanded;
                KeyOutcome::None
            }
            KeyCode::Enter => {
                let text = self.input.trim().to_owned();
                if text.is_empty() {
                    return KeyOutcome::None;
                }
                self.history.push(text.clone());
                self.browsing = None;
                self.set_input(String::new());
                KeyOutcome::Submit(text)
            }
            KeyCode::Char(c) if !ctrl => {
                self.insert(c);
                KeyOutcome::None
            }
            code => {
                self.move_key(code, ctrl);
                KeyOutcome::None
            }
        }
    }

    /// The keys that edit the input, move its cursor, step through the history
    /// or scroll the conversation.
    fn move_key(&mut self, code: KeyCode, ctrl: bool) {
        match code {
            KeyCode::Backspace => {
                if self.cursor > 0 {
                    let at = self.byte_at(self.cursor - 1);
                    self.input.remove(at);
                    self.cursor -= 1;
                }
            }
            KeyCode::Delete => {
                if self.cursor < self.input.chars().count() {
                    let at = self.byte_at(self.cursor);
                    self.input.remove(at);
                }
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.input.chars().count()),
            KeyCode::Home => self.cursor = 0,
            // Jump to the latest message. A plain End does so when there is no text to move in.
            KeyCode::End if ctrl || self.input.is_empty() => self.scroll = 0,
            KeyCode::End => self.cursor = self.input.chars().count(),
            KeyCode::Up => self.history_step(true),
            KeyCode::Down => self.history_step(false),
            KeyCode::PageUp => {
                let limit = self.max_scroll.get();
                self.scroll = self
                    .scroll
                    .saturating_add(self.drift.take())
                    .min(limit)
                    .saturating_add(self.page.get())
                    .min(limit);
            }
            KeyCode::PageDown => {
                let limit = self.max_scroll.get();
                self.scroll = self
                    .scroll
                    .saturating_add(self.drift.take())
                    .min(limit)
                    .saturating_sub(self.page.get());
            }
            _ => {}
        }
    }

    fn byte_at(&self, char_idx: usize) -> usize {
        self.input
            .char_indices()
            .nth(char_idx)
            .map_or(self.input.len(), |(b, _)| b)
    }

    fn insert(&mut self, c: char) {
        let at = self.byte_at(self.cursor);
        self.input.insert(at, c);
        self.cursor += 1;
    }

    fn set_input(&mut self, s: String) {
        self.cursor = s.chars().count();
        self.input = s;
    }

    fn history_step(&mut self, older: bool) {
        if self.history.is_empty() {
            return;
        }
        let last = self.history.len() - 1;
        let (pos, draft) = match (self.browsing.take(), older) {
            // The first step keeps what the user typed, for the way back.
            (None, true) => (last, std::mem::take(&mut self.input)),
            (None, false) => return,
            (Some((pos, draft)), true) => (pos.saturating_sub(1), draft),
            (Some((pos, draft)), false) if pos < last => (pos + 1, draft),
            // A step past the newest entry: back to the text from before.
            (Some((_, draft)), false) => {
                self.set_input(draft);
                return;
            }
        };
        self.set_input(self.history[pos].clone());
        self.browsing = Some((pos, draft));
    }

    /// Brings the cached rows up to date for `width` columns. Returns the row count.
    fn refresh_rows(&self, width: usize) -> usize {
        let mut cache = self.cache.borrow_mut();
        let form = self.banner.form();
        let key = (width, self.theme.name, self.expanded, form);
        if cache.key != Some(key) {
            cache.key = Some(key);
            cache.blocks.clear();
        }
        let dirty = self.dirty_from.replace(usize::MAX);
        // The head of a run goes with its first call: the items may be new ones.
        while cache
            .blocks
            .last()
            .is_some_and(|b| b.end > dirty || (b.end == dirty && b.kind == BlockKind::RunHead))
        {
            cache.blocks.pop();
        }
        let cx = transcript::Ctx {
            width,
            theme: &self.theme,
            expanded: self.expanded,
            frame: self.frame,
            form,
        };
        let items = &self.items;
        let is_tool = |i: &usize| matches!(items.get(*i), Some(Item::Tool { .. }));
        let mut start = cache.blocks.last().map_or(0, |b| b.end);
        while start < items.len() {
            if !is_tool(&start) {
                let prev = start.checked_sub(1).map(|p| &items[p]);
                cache.blocks.push(CachedBlock {
                    end: start + 1,
                    kind: BlockKind::Message,
                    rows: transcript::block_rows(&items[start..=start], prev, &cx),
                });
                start += 1;
                continue;
            }
            let first = (0..start).rev().find(|i| !is_tool(i)).map_or(0, |i| i + 1);
            let end = (start..items.len())
                .find(|i| !is_tool(i))
                .unwrap_or(items.len());
            let run = &items[first..end];
            let prev = first.checked_sub(1).map(|p| &items[p]);
            let head = transcript::run_head_rows(run, prev, &cx);
            // The head counts the calls and their states, so it is made again with any
            // call of its run. The calls before `start` stay.
            let kept = cache
                .blocks
                .iter_mut()
                .rev()
                .take(start - first + 1)
                .find(|b| b.kind == BlockKind::RunHead && b.end == first);
            if let Some(block) = kept {
                block.rows = head;
            } else {
                while cache.blocks.last().is_some_and(|b| b.end > first) {
                    cache.blocks.pop();
                }
                cache.blocks.push(CachedBlock {
                    end: first,
                    kind: BlockKind::RunHead,
                    rows: head,
                });
                start = first;
            }
            for (k, call) in run.iter().enumerate().skip(start - first) {
                // A running call shows its elapsed time: make its rows again next time.
                if matches!(
                    call,
                    Item::Tool {
                        state: ToolState::Running,
                        ..
                    }
                ) {
                    self.touch(first + k);
                }
                cache.blocks.push(CachedBlock {
                    end: first + k + 1,
                    kind: BlockKind::Call,
                    rows: transcript::run_call_rows(run, k, &cx),
                });
            }
            start = end;
        }
        cache.blocks.iter().map(|b| b.rows.len()).sum()
    }

    /// Rows `from..to` of the conversation, as last refreshed.
    fn rows(&self, from: usize, to: usize) -> Vec<Line<'static>> {
        let cache = self.cache.borrow();
        let mut out = Vec::with_capacity(to.saturating_sub(from));
        let mut at = 0;
        for b in &cache.blocks {
            let next = at + b.rows.len();
            if next > from && at < to {
                let lo = from.saturating_sub(at);
                let hi = (to - at).min(b.rows.len());
                out.extend(b.rows[lo..hi].iter().cloned());
            }
            at = next;
            if at >= to {
                break;
            }
        }
        out
    }
}

/// The tool call `id`, wherever it is nested, and the index of the top-level
/// item that holds it. The newest calls are searched first.
fn find_call<'a>(items: &'a mut [Item], id: &str) -> Option<(usize, &'a mut Item)> {
    fn within<'a>(it: &'a mut Item, id: &str) -> Option<&'a mut Item> {
        let Item::Tool { id: own, .. } = it else {
            return None;
        };
        if own == id {
            return Some(it);
        }
        let Item::Tool { children, .. } = it else {
            return None;
        };
        children.iter_mut().rev().find_map(|c| within(c, id))
    }
    items
        .iter_mut()
        .enumerate()
        .rev()
        .find_map(|(idx, it)| within(it, id).map(|found| (idx, found)))
}

/// The branch checked out in the repository that holds `dir`. A detached HEAD
/// gives the start of its commit id.
pub fn git_branch(dir: &Path) -> Option<String> {
    let dot_git = dir
        .ancestors()
        .map(|d| d.join(".git"))
        .find(|p| p.exists())?;
    let git_dir = if dot_git.is_dir() {
        dot_git
    } else {
        // A worktree or submodule: `.git` is a file that points to the directory.
        let text = std::fs::read_to_string(&dot_git).ok()?;
        let target = PathBuf::from(text.strip_prefix("gitdir:")?.trim());
        if target.is_absolute() {
            target
        } else {
            dot_git.parent()?.join(target)
        }
    };
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    Some(match head.strip_prefix("ref: refs/heads/") {
        Some(branch) => branch.to_owned(),
        None => head.chars().take(7).collect(),
    })
}

/// Rows of the input box and the cursor's (row, col) within them.
fn input_layout(input: &str, cursor: usize, width: usize) -> (Vec<String>, (usize, usize)) {
    let width = width.max(1);
    let mut rows = vec![String::new()];
    let (mut row, mut col) = (0usize, 0usize);
    let mut pos = (0usize, 0usize);
    for (i, c) in input.chars().enumerate() {
        if i == cursor {
            pos = (row, col);
        }
        if c == '\n' {
            rows.push(String::new());
            row += 1;
            col = 0;
            continue;
        }
        let cw = c.width().unwrap_or(0);
        if col + cw > width {
            rows.push(String::new());
            row += 1;
            col = 0;
        }
        rows[row].push(c);
        col += cw;
    }
    if cursor >= input.chars().count() {
        pos = (row, col);
    }
    (rows, pos)
}

/// Columns the `› ` mark takes in front of the input text.
const PROMPT_W: u16 = 2;

pub fn draw(f: &mut Frame, app: &App) {
    let t = &app.theme;
    let area = f.area();
    let side_w = if app.show_sidebar {
        sidebar::width_for(area.width)
    } else {
        0
    };
    let [main, side] =
        Layout::horizontal([Constraint::Min(1), Constraint::Length(side_w)]).areas(area);
    if side_w > 0 {
        sidebar::draw(f, side, app);
    }

    let inner_w = usize::from(main.width.saturating_sub(2)).max(1);
    let text_w = inner_w.saturating_sub(usize::from(PROMPT_W)).max(1);
    let (input_rows, cur) = input_layout(&app.input, app.cursor, text_w);
    // The approval box is sized to its prompt, up to the height of the screen, so the
    // user can see which tool and input they are approving; the input box caps at 6.
    // A longer prompt scrolls, and its last row says that rows are left out.
    let approval_cap = usize::from(main.height).saturating_sub(3).max(1);
    let approval_rows = app.approval.as_ref().map(|asked| {
        let rows = wrap(&asked.prompt, inner_w);
        let (rows, scroll) = approval_window(&rows, approval_cap, asked.scroll.get());
        asked.scroll.set(scroll);
        rows
    });
    let box_rows = match &approval_rows {
        Some(r) => r.len(),
        None => input_rows.len().min(6),
    };
    let [conv, input] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(num::cells(box_rows + 2)),
    ])
    .areas(main);

    app.banner.area.set((main.width, area.height));
    if app.shell.is_open() {
        let (top, panel) = shell::split(conv, area.height);
        if top.height > 0 {
            draw_conversation(f, top, app);
        }
        app.shell.draw(f, panel, t);
    } else {
        draw_conversation(f, conv, app);
    }

    // The composer: input or approval prompt, in a frame that names the project
    // and the model.
    let text = Style::new().fg(t.text);
    let body: Vec<Line> = match &approval_rows {
        Some(rows) => rows
            .iter()
            .cloned()
            .map(|r| Line::styled(r, text))
            .collect(),
        None => input_rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mark = if i == 0 { "› " } else { "  " };
                Line::from(vec![
                    Span::styled(mark, Style::new().fg(t.accent)),
                    Span::styled(r.clone(), text),
                ])
            })
            .collect(),
    };
    let visible = usize::from(input.height.saturating_sub(2));
    // The rows of a long input end at the row of the cursor, so the cursor is always in
    // view: the last rows while the user types at the end, and the first rows after a
    // move to the start. An approval prompt is cut to its box before this point.
    let skip = if app.approval.is_some() {
        0
    } else {
        (cur.0 + 1).saturating_sub(visible)
    };
    f.render_widget(
        Paragraph::new(body[skip..].to_vec()).block(composer_frame(app, main.width, side_w > 0)),
        input,
    );
    if app.approval.is_none() && !app.shell.is_open() {
        let row = cur.0.saturating_sub(skip);
        f.set_cursor_position(Position::new(
            input.x + 1 + PROMPT_W + num::cells(cur.1),
            (input.y + 1 + num::cells(row)).min(input.y + input.height.saturating_sub(2)),
        ));
    }
    // Over the conversation only: an approval prompt in the composer stays in view.
    complete::draw(f, conv, app, t);
    if let Some(o) = &app.config.agents {
        o.draw(f, conv, t);
    }
    if let Some(o) = &app.config.overlay {
        o.draw(f, conv, t);
    }
    if let Some((_, o)) = &app.config.choice {
        o.draw(f, conv, t);
    }
    if let Some(p) = &app.picker {
        p.draw(f, conv, t);
    }
    if let Some(a) = &app.aside {
        a.draw(f, conv, t);
    }
}

/// The conversation: the last rows that fit, shifted up by `scroll`.
fn draw_conversation(f: &mut Frame, conv: Rect, app: &App) {
    let t = &app.theme;
    if app.items.is_empty() {
        let lines = vec![
            Line::styled(
                "buu",
                Style::new().fg(t.accent).add_modifier(Modifier::BOLD),
            ),
            Line::styled(
                "Type a message, or /help for the commands.",
                Style::new().fg(t.dim),
            ),
        ];
        f.render_widget(Paragraph::new(lines), conv);
        return;
    }
    let total = app.refresh_rows(usize::from(conv.width).max(1));
    let h = usize::from(conv.height);
    let max_scroll = total.saturating_sub(h);
    app.max_scroll.set(max_scroll);
    app.page.set(h.saturating_sub(2).max(1));
    // `scroll` counts from the end, so rows that arrive would move a view that is
    // scrolled back. The drift holds the view on its rows until the next scroll key.
    let grown = total.saturating_sub(app.last_total.replace(total));
    app.drift.set(if app.scroll > 0 {
        app.drift.get().saturating_add(grown)
    } else {
        0
    });
    let scroll = app.scroll.saturating_add(app.drift.get()).min(max_scroll);
    let end = total - scroll;
    f.render_widget(Paragraph::new(app.rows(end.saturating_sub(h), end)), conv);

    if scroll > 0 && conv.height > 1 {
        let hint = format!(" ↓ {scroll} more lines · Ctrl+End ");
        let w = num::cells(text::width(&hint)).min(conv.width);
        let at = Rect {
            x: conv.x + (conv.width - w) / 2,
            y: conv.y + conv.height - 1,
            width: w,
            height: 1,
        };
        f.render_widget(Clear, at);
        let style = Style::new().fg(t.accent).add_modifier(Modifier::REVERSED);
        f.render_widget(Paragraph::new(Line::styled(hint, style)), at);
    }
}

/// How long an approval ignores a "yes" after it appears. The user can be in the middle of
/// a word, and a `y` typed for the input box must not approve a call that nobody read.
const APPROVAL_GRACE: Duration = Duration::from_millis(600);

/// Rows that `PageUp` and `PageDown` move a long approval prompt.
const APPROVAL_PAGE: usize = 5;

/// A tool call that waits for the answer of the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// What the call is: the tool and its input.
    pub prompt: String,
    /// The first row shown, for a prompt longer than its box. The draw keeps it in range.
    scroll: Cell<usize>,
    /// When the prompt appeared. A "yes" counts only after `APPROVAL_GRACE`.
    shown: Instant,
}

impl<T: Into<String>> From<T> for Asked {
    fn from(prompt: T) -> Self {
        Self {
            prompt: prompt.into(),
            scroll: Cell::new(0),
            shown: Instant::now(),
        }
    }
}

impl Asked {
    /// The same approval, as if it appeared long enough ago for a "yes" to count.
    #[cfg(test)]
    fn settled(mut self) -> Self {
        self.shown = self.shown.checked_sub(APPROVAL_GRACE).unwrap_or(self.shown);
        self
    }

    fn scroll_by(&self, rows: usize, down: bool) -> KeyOutcome {
        let at = self.scroll.get();
        self.scroll.set(if down {
            at.saturating_add(rows)
        } else {
            at.saturating_sub(rows)
        });
        KeyOutcome::None
    }
}

/// The rows of an approval prompt that fit in `visible` rows, from the row `scroll`, and
/// the scroll in range. A prompt that does not fit ends with a row that says so, so that a
/// call is never approved with a part of it out of view and unmarked.
fn approval_window(rows: &[String], visible: usize, scroll: usize) -> (Vec<String>, usize) {
    if rows.len() <= visible {
        return (rows.to_vec(), 0);
    }
    let body = visible.saturating_sub(1);
    let scroll = scroll.min(rows.len() - body);
    let below = rows.len() - scroll - body;
    let mut shown = rows[scroll..scroll + body].to_vec();
    shown.push(if below > 0 {
        format!("… {below} more rows: Down or PageDown")
    } else {
        "… end of the prompt: Up or PageUp".to_owned()
    });
    (shown, scroll)
}

/// The border of the composer. The top edge shows what is going on. The bottom
/// edge names the project and branch on the left, and the model on the right.
fn composer_frame(app: &App, width: u16, sidebar: bool) -> UiBlock<'static> {
    let t = &app.theme;
    let dim = Style::new().fg(t.dim);
    let mut block = UiBlock::bordered().border_style(Style::new().fg(t.border));

    if app.approval.is_some() {
        let warn = Style::new().fg(t.warn).add_modifier(Modifier::BOLD);
        block = block
            .border_style(Style::new().fg(t.warn))
            .title_top(Line::styled(" approve? [y]es / [n]o ", warn));
    } else if app.running() {
        let spin = transcript::SPINNER[app.frame % transcript::SPINNER.len()];
        let took = app.run_started.map_or(Duration::ZERO, |s| s.elapsed());
        let mut label = format!(" working {}s", took.as_secs());
        if app.inflight > 1 {
            let _ = write!(label, " · {} queued", app.inflight - 1);
        }
        label.push_str(" · esc to cancel ");
        block = block.title_top(Line::from(vec![
            Span::styled(format!(" {spin}"), Style::new().fg(t.accent)),
            Span::styled(label, dim),
        ]));
    } else if app.checking_goal() {
        block = block.title_top(Line::styled(" checking the goal · esc to cancel ", dim));
    }

    let mut left = vec![Span::styled(
        format!(" {}", app.project),
        Style::new().fg(t.accent),
    )];
    match &app.branch {
        Some(b) => left.push(Span::styled(format!(" / {b} "), dim)),
        None => left.push(Span::raw(" ")),
    }
    let mut right = format!(" {} · {}", app.model, app.session);
    // The hint is at the right of the top edge. The working label is at the left.
    if app.shell.enabled && width >= 60 {
        let mark = if app.shell.unread { " *" } else { "" };
        let hint = format!(" {} terminal{mark} ", app.shell.label);
        block = block.title_top(Line::styled(hint, dim).right_aligned());
    }
    // The sidebar shows the context use. Without it, the frame does.
    if let (false, Some(win)) = (sidebar, app.stats.window.filter(|w| *w > 0)) {
        let _ = write!(
            right,
            " · {:.0}%",
            num::ratio(app.stats.context, win) * 100.0
        );
    }
    right.push(' ');
    let room = usize::from(width.saturating_sub(4));
    let left_w: usize = left.iter().map(|s| text::width(&s.content)).sum();
    if app.project.is_empty() {
        block = block.title_bottom(Line::styled(text::clip(&right, room), dim).right_aligned());
    } else if left_w + text::width(&right) + 2 <= room {
        block = block
            .title_bottom(Line::from(left).left_aligned())
            .title_bottom(Line::styled(right, dim).right_aligned());
    } else {
        block = block.title_bottom(Line::from(text::clip_spans(left, room)).left_aligned());
    }
    block
}

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> std::io::Result<Self> {
        crossterm::terminal::enable_raw_mode()?;
        // From here a failure drops the guard, which turns raw mode off again.
        let guard = Self;
        // Bracketed paste for the whole session: without it a pasted line break is the
        // Enter key, and each pasted line is sent as a prompt.
        crossterm::execute!(
            std::io::stdout(),
            crossterm::terminal::EnterAlternateScreen,
            crossterm::event::EnableBracketedPaste
        )?;
        Ok(guard)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = crossterm::execute!(
            std::io::stdout(),
            crossterm::event::DisableBracketedPaste,
            crossterm::terminal::LeaveAlternateScreen
        );
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

/// What `run` needs besides the agent.
pub struct Options {
    pub model: String,
    pub session: String,
    pub initial_prompt: Option<String>,
    /// The directories of command files, the first with the highest priority.
    pub command_dirs: Vec<(commands::CommandSource, PathBuf)>,
    pub session_root: PathBuf,
    pub theme: Theme,
    pub sidebar: bool,
    /// Names of the MCP servers and the skills, for the sidebar.
    pub mcp: Vec<String>,
    pub skills: Vec<String>,
    /// Notes to show when the UI starts.
    pub notices: Vec<String>,
    /// The rows of `/config`, the file that a change is saved to, and whether
    /// sessions are off.
    pub settings: Vec<Setting>,
    pub config_path: Option<PathBuf>,
    pub ephemeral_session: bool,
    /// The agent profile that the session started with.
    pub agent: Option<String>,
    /// The paths that `@` does not list.
    pub protect: buu_agent::protect::Protect,
    /// Start a session with the banner.
    pub banner: bool,
    /// The key of the terminal panel, such as `ctrl-t`. `None` turns the panel off.
    pub terminal: Option<String>,
    /// The version that the banner shows.
    pub version: String,
}

/// Carries out what a submitted line asks for. `lookup` takes the answer of a model
/// lookup, which runs on its own task because the service is busy during a run.
fn act(
    app: &mut App,
    svc: &Service,
    action: Action,
    session_root: &Path,
    lookup: &mpsc::UnboundedSender<Vec<ProviderModels>>,
) {
    let send = |command: Command| {
        let _ = svc.commands.send(command);
    };
    match action {
        Action::Prompt(p) => {
            if app.deactivates(&p) {
                send(Command::Ponytail(buu_agent::ponytail::Level::Off));
            }
            app.push_user(p.clone());
            send(Command::Prompt(p));
        }
        Action::Quit => app.quit = true,
        Action::Compact => {
            app.notice("compacting: the model is writing a summary of the older turns");
            send(Command::Compact);
        }
        Action::Fork => send(Command::Fork),
        Action::NewSession if app.banner.enabled => {
            app.push_banner();
            send(Command::NewSession);
        }
        Action::NewSession => send(Command::NewSession),
        Action::SwitchModel(m) => send(Command::SwitchModel(m)),
        Action::Models => {
            app.open_picker();
            // One lookup at a time.
            if app
                .lookup
                .as_ref()
                .is_none_or(tokio::task::JoinHandle::is_finished)
            {
                let lookup = lookup.clone();
                app.lookup = Some(tokio::spawn(async move {
                    let env = models::Env::from_process();
                    let _ = lookup.send(models::list(&env).await);
                }));
            }
        }
        Action::Resume(id) => send(Command::Resume(id)),
        Action::ListSessions => {
            let list = sessions::list(session_root);
            if list.is_empty() {
                app.notice("no saved sessions");
            } else {
                app.notice(format!("sessions:\n{}", sessions::tree(&list).join("\n")));
            }
        }
        Action::Theme(name) => app.set_theme(name.as_deref()),
        Action::Terminal => app.toggle_terminal(),
        Action::Aside(question) => {
            app.start_aside(question.clone());
            svc.aside.ask(question);
        }
        Action::Goal(goal) => match goal {
            commands::GoalAction::Set(condition) => send(Command::Goal(Some(condition))),
            commands::GoalAction::Clear => send(Command::Goal(None)),
            commands::GoalAction::Show => app.show_goal(),
        },
        Action::Export(path) => send(Command::Export(export_path(&app.session, path.as_deref()))),
        Action::Agent(None) => app.open_agents(),
        Action::Agent(Some(name)) => send(App::switch_agent(&name)),
        Action::Config { key: None, .. } => app.open_config(),
        Action::Config {
            key: Some(key),
            value: None,
        } => app.describe_key(&key),
        Action::Config {
            key: Some(key),
            value: Some(value),
        } => {
            if let Some(command) = app.change(&key, &value) {
                send(command);
            }
        }
        Action::Effort(None) => app.open_effort(),
        Action::Effort(Some(level)) => {
            if let Some(command) = app.change("model_effort", &level) {
                send(command);
            }
        }
        Action::Ponytail(action) => {
            if let Some(command) = app.ponytail_command(action) {
                send(command);
            }
        }
        Action::Sidebar => app.show_sidebar = !app.show_sidebar,
        Action::Help => {
            let text = commands::help(&app.commands);
            app.notice(text);
        }
        Action::Message(m) => app.notice(m),
    }
}

/// The file that `/export` writes: the given path, with `~/` for the home directory, or
/// `buu-<session id>.md` in the working directory.
pub fn export_path(session: &str, given: Option<&str>) -> PathBuf {
    match given {
        None => PathBuf::from(format!("buu-{session}.md")),
        Some(p) => match (p.strip_prefix("~/"), std::env::var_os("HOME")) {
            (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
            _ => PathBuf::from(p),
        },
    }
}

/// Sends the command that a choice in a list stands for.
fn forward(app: &mut App, svc: &Service, choice: KeyOutcome) {
    let command = match choice {
        KeyOutcome::SwitchModel(m) => Some(Command::SwitchModel(m)),
        KeyOutcome::SwitchAgent(a) => Some(Command::SwitchAgent(a)),
        KeyOutcome::Change { key, value } => app.change(&key, &value),
        _ => None,
    };
    if let Some(command) = command {
        let _ = svc.commands.send(command);
    }
}

/// The app that `opts` describes, with the prompt to send first, the directory of the
/// saved sessions and the paths that `@` does not list.
fn new_app(
    opts: Options,
    binding: Option<termkey::Binding>,
    cwd: &Path,
) -> (App, Option<String>, PathBuf, buu_agent::protect::Protect) {
    let Options {
        model,
        session,
        initial_prompt,
        command_dirs,
        session_root,
        theme,
        sidebar,
        mcp,
        skills,
        notices,
        settings,
        config_path,
        ephemeral_session,
        agent,
        protect,
        banner,
        version,
        terminal: terminal_key,
    } = opts;
    let mut app = App::new(model, session);
    app.theme = theme;
    app.show_sidebar = sidebar;
    app.mcp = mcp;
    app.skills = skills;
    app.commands = command_dirs;
    app.config = settings::ConfigState::new(settings, config_path, ephemeral_session, agent);
    app.set_project(cwd);
    app.shell.configure(binding, terminal_key.as_deref(), cwd);
    app.catalog = models::builtin(&models::Env::from_process());
    app.start_banner(banner, version);
    for note in notices {
        app.notice(note);
    }
    (app, initial_prompt, session_root, protect)
}

/// Carries out what a key press asked for.
fn on_outcome(
    app: &mut App,
    svc: &Service,
    outcome: KeyOutcome,
    pending_reply: &mut Option<tokio::sync::oneshot::Sender<bool>>,
    session_root: &Path,
    lookup: &mpsc::UnboundedSender<Vec<ProviderModels>>,
) {
    match outcome {
        KeyOutcome::None => {}
        KeyOutcome::Quit => app.quit = true,
        KeyOutcome::Cancel => svc.cancel.notify_one(),
        KeyOutcome::Approve(yes) => {
            app.approval = None;
            if let Some(r) = pending_reply.take() {
                let _ = r.send(yes);
            }
        }
        KeyOutcome::Submit(line) => {
            let action = commands::parse(&line, &app.commands);
            act(app, svc, action, session_root, lookup);
        }
        choice => forward(app, svc, choice),
    }
}

/// The most events that go into one draw.
const EVENTS_PER_DRAW: usize = 256;

/// Runs the interactive UI until the user quits.
///
/// # Errors
///
/// Returns an I/O error when the terminal cannot be set up or drawn to.
pub async fn run(
    mut svc: Service,
    approvals: mpsc::UnboundedReceiver<ApprovalRequest>,
    opts: Options,
) -> std::io::Result<()> {
    let binding = opts
        .terminal
        .as_deref()
        .map(termkey::Binding::parse)
        .transpose()
        .map_err(|e| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("terminal_key: {e}"),
            )
        })?;
    let guard = TerminalGuard::enter()?;
    // A panic on any thread gives the terminal back, for the message. The UI must
    // stop then: a task that panicked is gone, and a draw would bring the screen back
    // over the message.
    let crashed = std::sync::Arc::new(tokio::sync::Notify::new());
    let alarm = crashed.clone();
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = crossterm::execute!(
            std::io::stdout(),
            crossterm::event::DisableBracketedPaste,
            crossterm::terminal::LeaveAlternateScreen
        );
        let _ = crossterm::terminal::disable_raw_mode();
        prev(info);
        alarm.notify_one();
    }));
    let result = event_loop(&mut svc, approvals, opts, binding, &crashed).await;
    // The terminal comes back first. The agent can take seconds to stop.
    drop(guard);
    stop(svc).await;
    result
}

/// How long a quit waits for the agent task before it stops the task.
const QUIT_WAIT: Duration = Duration::from_secs(3);

/// Cancels the run and stops the agent task.
async fn stop(svc: Service) {
    svc.cancel.notify_one();
    let _ = svc.commands.send(Command::Shutdown);
    wait_or_abort(svc.task, QUIT_WAIT).await;
}

/// Waits for `task` for at most `limit`, then aborts it. A quit always returns.
async fn wait_or_abort(mut task: tokio::task::JoinHandle<()>, limit: Duration) {
    if tokio::time::timeout(limit, &mut task).await.is_err() {
        task.abort();
    }
}

/// Draws the UI and applies the keys and the events until the user quits.
async fn event_loop(
    svc: &mut Service,
    mut approvals: mpsc::UnboundedReceiver<ApprovalRequest>,
    opts: Options,
    binding: Option<termkey::Binding>,
    crashed: &tokio::sync::Notify,
) -> std::io::Result<()> {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(std::io::stdout()))?;
    let cwd = std::env::current_dir().unwrap_or_default();
    let (mut app, initial_prompt, session_root, protect) = new_app(opts, binding, &cwd);
    let wake = app.shell.wake.clone();
    let (lookup_tx, mut lookup_rx) = mpsc::unbounded_channel();
    let (index_tx, mut index_rx) = mpsc::unbounded_channel();
    let mut keys = EventStream::new();
    let mut pending_reply: Option<tokio::sync::oneshot::Sender<bool>> = None;
    // Drives the working animation and the elapsed times. It fires only during a run.
    let mut tick = tokio::time::interval(Duration::from_millis(120));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    if let Some(p) = initial_prompt {
        app.push_user(p.clone());
        let _ = svc.commands.send(Command::Prompt(p));
    }

    while !app.quit {
        if app.complete.take_wanted() {
            let (dir, protect, tx) = (cwd.clone(), protect.clone(), index_tx.clone());
            tokio::task::spawn_blocking(move || {
                let _ = tx.send(complete::scan(&dir, &protect));
            });
        }
        terminal.draw(|f| draw(f, &app))?;
        app.sync_terminal();
        tokio::select! {
            () = crashed.notified() => {
                return Err(std::io::Error::other("a task of buu panicked"));
            }
            Some(Ok(ev)) = keys.next() => {
                if let Event::Paste(text) = &ev {
                    app.paste(text);
                    continue;
                }
                let Event::Key(key) = ev else { continue };
                let outcome = app.on_key(key);
                on_outcome(&mut app, svc, outcome, &mut pending_reply, &session_root, &lookup_tx);
            }
            Some(mut ev) = svc.events.recv() => {
                // The events that wait go in before the next draw. A draw renders the
                // whole message that grows, so a draw for each piece of text falls behind
                // a fast stream. The limit keeps the keys and the screen alive.
                for left in (0..EVENTS_PER_DRAW).rev() {
                    // A run may have switched the branch.
                    if ev.is_terminal() {
                        app.branch = git_branch(&cwd);
                    }
                    app.apply_event(ev);
                    if left == 0 {
                        break;
                    }
                    let Ok(next) = svc.events.try_recv() else { break };
                    ev = next;
                }
            }
            Some(catalog) = lookup_rx.recv() => app.set_catalog(catalog),
            Some(files) = index_rx.recv() => app.set_index(files),
            Some(req) = approvals.recv(), if app.approval.is_none() => {
                pending_reply = Some(req.reply);
                app.approval = Some(req.prompt.into());
            }
            () = wake.notified() => {}
            _ = tick.tick(), if app.running() => app.frame = app.frame.wrapping_add(1),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancel_key_stops_a_goal_check_and_does_not_quit() {
        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        let goal = |checking| UiEvent::Goal {
            condition: Some("all tests pass".into()),
            turns: 1,
            limit: 10,
            reason: None,
            checking,
        };
        let mut app = App::new("m".into(), "s".into());
        app.apply_event(goal(true));
        assert!(!app.running());
        assert_eq!(app.on_key(key(KeyCode::Esc)), KeyOutcome::Cancel);
        assert_eq!(app.on_key(ctrl_c), KeyOutcome::Cancel);
        let s = screen(&app, 60, 10);
        assert!(s.contains("checking the goal · esc to cancel"), "{s}");

        app.apply_event(goal(false));
        assert_eq!(app.on_key(key(KeyCode::Esc)), KeyOutcome::None);
        assert_eq!(app.on_key(ctrl_c), KeyOutcome::Quit);
    }

    #[tokio::test]
    async fn a_quit_does_not_wait_for_a_task_that_never_ends() {
        let task = tokio::spawn(std::future::pending::<()>());
        let aborted = task.abort_handle();
        let done = tokio::time::timeout(
            Duration::from_secs(5),
            wait_or_abort(task, Duration::from_millis(20)),
        )
        .await;
        assert!(done.is_ok(), "the wait has a limit");
        tokio::task::yield_now().await;
        assert!(aborted.is_finished(), "the task is stopped");
    }
    use buu_agent::driver::TodoStatus;
    use crossterm::event::KeyEventState;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        }
    }
    fn ctrl(c: char) -> KeyEvent {
        KeyEvent {
            modifiers: KeyModifiers::CONTROL,
            ..key(KeyCode::Char(c))
        }
    }
    fn type_str(app: &mut App, s: &str) {
        for c in s.chars() {
            app.on_key(key(KeyCode::Char(c)));
        }
    }
    fn screen(app: &App, w: u16, h: u16) -> String {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        let buf = t.backend().buffer().clone();
        (0..h)
            .map(|y| {
                (0..w)
                    .map(|x| buf[(x, y)].symbol().to_owned())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    fn tool(
        app: &mut App,
        id: &str,
        name: &str,
        input: &str,
        ok: bool,
        output: &str,
        diff: Option<&str>,
    ) {
        app.apply_event(UiEvent::ToolStart {
            id: id.into(),
            name: name.into(),
            input: input.into(),
            parent: None,
        });
        app.apply_event(UiEvent::ToolEnd {
            id: id.into(),
            name: name.into(),
            ok,
            output: output.into(),
            diff: diff.map(str::to_owned),
            parent: None,
        });
    }
    fn usage(output: u64, total: u64, cache_read: u64, ms: u64) -> UiEvent {
        UiEvent::Usage {
            input: total - output - cache_read,
            output,
            cache_read,
            cache_write: 0,
            total,
            context_window: Some(200_000),
            ms,
        }
    }

    /// An app with the built-in models, where only these variables are set.
    fn app_with_models(model: &str, vars: &[&str]) -> App {
        let env = models::Env {
            vars: vars
                .iter()
                .map(|k| ((*k).to_owned(), "x".to_owned()))
                .collect(),
            home: None,
            auth: None,
        };
        let mut app = App::new(model.into(), "s".into());
        app.catalog = models::builtin(&env);
        app
    }

    #[test]
    fn the_picker_selects_a_model() {
        let mut app = app_with_models("m", &["ANTHROPIC_API_KEY"]);
        app.open_picker();
        app.on_key(key(KeyCode::Down));
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            KeyOutcome::SwitchModel("anthropic/claude-opus-5-5".into())
        );
        assert!(app.picker.is_none());
        assert_eq!(app.input, "", "the picker took the keys");
    }

    #[test]
    fn the_picker_skips_a_provider_without_credentials() {
        let mut app = app_with_models(
            "anthropic/claude-haiku-5-5",
            &["ANTHROPIC_API_KEY", "AWS_PROFILE"],
        );
        app.open_picker();
        // The cursor starts on the current model, the last one of its provider.
        app.on_key(key(KeyCode::Down));
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            KeyOutcome::SwitchModel("bedrock/global.anthropic.claude-fable-5-2".into())
        );
    }

    #[test]
    fn the_picker_shows_the_providers_and_marks_the_current_model() {
        let mut app = app_with_models("anthropic/claude-opus-5-5", &["ANTHROPIC_API_KEY"]);
        app.open_picker();
        let s = screen(&app, 80, 40);
        assert!(s.contains("┌ models "), "{s}");
        assert!(s.contains("anthropic · built-in"), "{s}");
        assert!(s.contains("openai · set OPENAI_API_KEY"), "{s}");
        assert!(
            s.contains("bedrock · set AWS_PROFILE or AWS_ACCESS_KEY_ID"),
            "{s}"
        );
        assert!(s.contains("bedrock-mantle · set AWS_PROFILE"), "{s}");
        assert!(s.contains("● anthropic/claude-opus-5-5"), "{s}");
        assert_eq!(s.matches('●').count(), 1, "{s}");

        type_str(&mut app, "opus");
        let s = screen(&app, 80, 40);
        assert!(s.contains("> opus"), "{s}");
        assert!(s.contains("anthropic/claude-opus-5-5"), "{s}");
        assert!(!s.contains("haiku") && !s.contains("gpt-"), "{s}");

        // The box fits a small terminal, and the list scrolls to the cursor.
        let s = screen(&app, 30, 8);
        assert!(s.contains("models") && s.contains("> opus"), "{s}");
    }

    #[test]
    fn esc_closes_the_picker_and_the_run_goes_on() {
        let mut app = app_with_models("m", &["ANTHROPIC_API_KEY"]);
        app.push_user("work".into());
        app.open_picker();
        assert_eq!(app.on_key(key(KeyCode::Esc)), KeyOutcome::None);
        assert!(app.picker.is_none() && app.running());
        app.open_picker();
        assert_eq!(app.on_key(ctrl('c')), KeyOutcome::None);
        assert!(app.picker.is_none() && app.running());
        assert_eq!(app.on_key(key(KeyCode::Esc)), KeyOutcome::Cancel);
    }

    #[test]
    fn an_approval_takes_the_keys_before_the_picker() {
        let mut app = app_with_models("m", &["ANTHROPIC_API_KEY"]);
        app.open_picker();
        app.approval = Some(Asked::from("run `ls`?").settled());
        assert_eq!(
            app.on_key(key(KeyCode::Char('y'))),
            KeyOutcome::Approve(true)
        );
        assert!(app.picker.is_some());
        let s = screen(&app, 80, 30);
        assert!(s.contains("approve?") && s.contains("run `ls`?"), "{s}");
    }

    #[test]
    fn a_live_answer_replaces_the_models_under_an_open_picker() {
        let mut app = app_with_models("m", &["ANTHROPIC_API_KEY"]);
        app.open_picker();
        app.on_key(key(KeyCode::Down));
        let mut live = app.catalog.clone();
        live[0].source = models::Source::Live;
        live[0].models = ["claude-new-9", "claude-opus-5-5"]
            .iter()
            .map(|name| models::ModelEntry {
                id: format!("anthropic/{name}"),
                label: Some(format!("Label of {name}")),
            })
            .collect();
        live[1].source = models::Source::LiveFailed("timeout".into());
        live[1].missing = None;
        app.set_catalog(live);
        let s = screen(&app, 80, 40);
        assert!(s.contains("anthropic · live"), "{s}");
        assert!(s.contains("Label of claude-new-9"), "{s}");
        assert!(s.contains("openai · built-in (timeout)"), "{s}");
        // The cursor is still on the model it was on.
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            KeyOutcome::SwitchModel("anthropic/claude-opus-5-5".into())
        );
        // The next open starts from the live answer.
        app.open_picker();
        assert!(screen(&app, 80, 40).contains("anthropic · live"));
    }

    #[test]
    fn typing_editing_and_submit() {
        let mut app = App::new("m".into(), "s".into());
        type_str(&mut app, "helo");
        app.on_key(key(KeyCode::Left));
        app.on_key(key(KeyCode::Char('l')));
        assert_eq!(app.input, "hello");
        app.on_key(key(KeyCode::Backspace));
        assert_eq!(app.input, "helo");
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            KeyOutcome::Submit("helo".into())
        );
        assert_eq!(app.input, "");
        app.on_key(key(KeyCode::Up));
        assert_eq!(app.input, "helo");
    }

    #[test]
    fn multibyte_input_edits_safely() {
        let mut app = App::new("m".into(), "s".into());
        type_str(&mut app, "é日");
        app.on_key(key(KeyCode::Backspace));
        assert_eq!(app.input, "é");
        app.on_key(key(KeyCode::Home));
        app.on_key(key(KeyCode::Delete));
        assert_eq!(app.input, "");
    }

    #[test]
    fn the_sidebar_shows_the_goal_and_the_count_and_an_auto_prompt_has_its_label() {
        let mut app = App::new("m".into(), "s".into());
        app.apply_event(UiEvent::Goal {
            condition: Some("all tests pass".into()),
            turns: 3,
            limit: 10,
            reason: Some("2 tests fail".into()),
            checking: false,
        });
        app.apply_event(UiEvent::AutoPrompt {
            label: "goal".into(),
            text: "The goal is not met yet".into(),
        });
        assert_eq!(app.inflight, 1, "an automatic run counts as a run");
        let shown = screen(&app, 120, 40);
        for want in [
            "Goal",
            "all tests pass",
            "turn 3 of 10",
            "2 tests fail",
            "goal › The goal is not met yet",
        ] {
            assert!(shown.contains(want), "{want}\n{shown}");
        }
        app.show_goal();
        assert!(matches!(
            app.items.last(),
            Some(Item::Notice(n)) if n.contains("turn 3 of 10") && n.contains("last check: 2 tests fail")
        ));
        app.apply_event(UiEvent::Goal {
            condition: None,
            turns: 0,
            limit: 10,
            reason: None,
            checking: false,
        });
        assert_eq!(app.goal, None);
        app.show_goal();
        assert!(matches!(app.items.last(), Some(Item::Notice(n)) if n.starts_with("no goal")));
    }

    fn shell_app(program: &str, args: &[&str]) -> App {
        let mut app = App::new("m".into(), "s".into());
        app.shell.program = (
            program.into(),
            args.iter().map(|a| (*a).to_owned()).collect(),
        );
        app.shell.cwd = std::env::current_dir().unwrap_or_default();
        app
    }

    /// Draws until `cond` holds for the screen, for at most five seconds.
    fn draw_until(app: &mut App, cond: impl Fn(&str) -> bool) -> String {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let shown = screen(app, 100, 30);
            app.sync_terminal();
            if cond(&shown) || Instant::now() > end {
                return shown;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn the_terminal_key_shows_the_shell_and_hides_it_again() {
        let mut app = shell_app("sh", &["-c", "printf hello; sleep 5"]);
        app.push_user("work".into());
        assert_eq!(app.on_key(ctrl('t')), KeyOutcome::None);
        assert!(app.shell.is_open());
        let shown = draw_until(&mut app, |s| s.contains("hello"));
        assert!(
            shown.contains("hello") && shown.contains("terminal"),
            "{shown}"
        );
        assert!(
            shown.contains("work"),
            "the conversation stays above: {shown}"
        );
        assert_eq!(app.on_key(ctrl('t')), KeyOutcome::None);
        assert!(!app.shell.is_open());
        assert!(!screen(&app, 100, 30).contains("hello"));
    }

    #[test]
    fn a_shown_shell_takes_the_keys_except_the_toggle() {
        let mut app = shell_app("cat", &[]);
        app.on_key(ctrl('t'));
        screen(&app, 100, 30);
        app.sync_terminal();
        type_str(&mut app, "typed");
        app.on_key(key(KeyCode::Enter));
        let shown = draw_until(&mut app, |s| s.matches("typed").count() >= 2);
        assert_eq!(app.input, "", "the input box got no key");
        assert!(shown.matches("typed").count() >= 2, "{shown}");
        // Ctrl-C goes to the shell, which ends cat, and Esc does not cancel a run.
        app.push_user("work".into());
        assert_eq!(app.on_key(key(KeyCode::Esc)), KeyOutcome::None);
        assert_eq!(app.on_key(ctrl('c')), KeyOutcome::None);
    }

    #[test]
    fn a_shell_that_ends_closes_the_panel_and_the_next_show_starts_a_new_one() {
        let mut app = shell_app("sh", &["-c", "exit 0"]);
        app.on_key(ctrl('t'));
        let end = Instant::now() + Duration::from_secs(5);
        while app.shell.is_open() && Instant::now() < end {
            screen(&app, 100, 30);
            app.sync_terminal();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!app.shell.is_open());
        assert!(
            matches!(app.items.last(), Some(Item::Notice(n)) if n == "terminal: the shell ended"),
            "{:?}",
            app.items.last()
        );
        app.shell.program = (
            "sh".into(),
            vec!["-c".into(), "printf again; sleep 5".into()],
        );
        app.on_key(ctrl('t'));
        let shown = draw_until(&mut app, |s| s.contains("again"));
        assert!(shown.contains("again"), "{shown}");
    }

    #[test]
    fn output_while_the_panel_is_hidden_sets_the_mark_in_the_hint() {
        let mut app = shell_app("sh", &["-c", "sleep 0.3; printf late; sleep 5"]);
        app.on_key(ctrl('t'));
        screen(&app, 100, 30);
        app.sync_terminal();
        app.on_key(ctrl('t'));
        assert!(!app.shell.unread);
        let end = Instant::now() + Duration::from_secs(5);
        while !app.shell.unread && Instant::now() < end {
            app.sync_terminal();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(app.shell.unread);
        assert!(screen(&app, 100, 30).contains("ctrl-t terminal *"));
        app.on_key(ctrl('t'));
        assert!(!app.shell.unread);
    }

    #[test]
    fn the_hint_names_the_key_and_a_disabled_terminal_says_so() {
        let mut app = App::new("m".into(), "s".into());
        assert!(screen(&app, 100, 30).contains("ctrl-t terminal"));
        app.shell.enabled = false;
        assert!(!screen(&app, 100, 30).contains("terminal"));
        // The key is the toggle only while the feature is on.
        assert_eq!(app.on_key(ctrl('t')), KeyOutcome::None);
        assert!(!app.shell.is_open());
        app.toggle_terminal();
        assert!(
            matches!(app.items.last(), Some(Item::Notice(n)) if n.contains("terminal = false"))
        );
    }

    #[test]
    fn a_shell_that_cannot_start_gives_a_notice() {
        let mut app = shell_app("/no/such/shell", &[]);
        app.toggle_terminal();
        assert!(!app.shell.is_open());
        assert!(matches!(app.items.last(), Some(Item::Notice(n)) if n.starts_with("terminal:")));
    }

    #[test]
    fn the_panel_takes_sixty_percent_or_the_whole_area_on_a_small_screen() {
        let conv = ratatui::layout::Rect::new(0, 0, 80, 40);
        let (top, panel) = shell::split(conv, 50);
        assert_eq!((top.height, panel.height), (16, 24));
        assert_eq!(panel.y, 16);
        let conv = ratatui::layout::Rect::new(0, 0, 80, 18);
        let (top, panel) = shell::split(conv, 23);
        assert_eq!((top.height, panel.height), (0, 18));
    }

    #[test]
    fn a_paste_is_text_in_the_input_box_and_never_a_key() {
        let mut app = App::new("m".into(), "s".into());
        for c in "ab".chars() {
            app.on_key(key(KeyCode::Char(c)));
        }
        app.on_key(key(KeyCode::Left));
        app.paste("one\r\ntwo\rthree\n/quit\x1b[31m\tx");
        assert_eq!(app.input, "aone\ntwo\nthree\n/quit[31m    xb");
        assert_eq!(app.cursor, app.input.chars().count() - 1);
        assert!(app.items.is_empty(), "a pasted line was sent");

        // A paste does not answer an approval, and an overlay drops it.
        let mut app = App::new("m".into(), "s".into());
        app.approval = Some("run ls?".into());
        app.paste("y\n");
        assert!(app.approval.is_some() && app.input.is_empty());
        let mut app = app_with_models("m", &["ANTHROPIC_API_KEY"]);
        app.open_picker();
        app.paste("text");
        assert_eq!(app.input, "");
    }

    #[test]
    fn paste_goes_to_the_shell_as_lines() {
        let mut app = shell_app("cat", &[]);
        app.on_key(ctrl('t'));
        screen(&app, 100, 30);
        app.sync_terminal();
        app.paste("pasted\n");
        let shown = draw_until(&mut app, |s| s.matches("pasted").count() >= 2);
        assert!(shown.matches("pasted").count() >= 2, "{shown}");
    }

    #[test]
    fn a_side_question_shows_in_a_panel_that_esc_closes() {
        let mut app = App::new("m".into(), "s".into());
        app.push_user("work".into());
        app.start_aside("what is -m?".into());
        let shown = screen(&app, 100, 30);
        assert!(
            shown.contains("what is -m?") && shown.contains("thinking"),
            "{shown}"
        );
        app.apply_event(UiEvent::Aside {
            question: "what is -m?".into(),
            text: "A flag that sets the mode.".into(),
        });
        let shown = screen(&app, 100, 30);
        assert!(shown.contains("A flag that sets the mode."), "{shown}");
        assert!(!shown.contains("thinking"), "{shown}");
        assert_eq!(app.on_key(key(KeyCode::Esc)), KeyOutcome::None);
        assert!(!screen(&app, 100, 30).contains("A flag that sets the mode."));
        assert_eq!(app.items.len(), 1, "the answer is not in the conversation");
    }

    #[test]
    fn a_failed_side_question_shows_the_error_in_the_panel() {
        let mut app = App::new("m".into(), "s".into());
        app.start_aside("why?".into());
        app.apply_event(UiEvent::AsideFailed {
            question: "why?".into(),
            error: "the answer failed (provider down)".into(),
        });
        let shown = screen(&app, 100, 30);
        assert!(shown.contains("provider down"), "{shown}");
        assert_eq!(app.items.len(), 0);
    }

    #[test]
    fn esc_closes_the_panel_before_it_cancels_a_run() {
        let mut app = App::new("m".into(), "s".into());
        app.push_user("work".into());
        app.start_aside("q".into());
        assert_eq!(app.on_key(key(KeyCode::Esc)), KeyOutcome::None);
        assert_eq!(app.on_key(key(KeyCode::Esc)), KeyOutcome::Cancel);
    }

    #[test]
    fn a_second_side_question_replaces_the_panel_and_a_late_answer_is_dropped() {
        let mut app = App::new("m".into(), "s".into());
        app.start_aside("first".into());
        app.start_aside("second".into());
        app.apply_event(UiEvent::Aside {
            question: "first".into(),
            text: "old answer".into(),
        });
        let shown = screen(&app, 100, 30);
        assert!(!shown.contains("old answer"), "{shown}");
        assert!(
            shown.contains("second") && shown.contains("thinking"),
            "{shown}"
        );
    }

    fn banner_app(enabled: bool) -> App {
        let mut app = App::new("anthropic/claude-opus-5-5".into(), "s".into());
        app.project = "buu".into();
        app.banner.enabled = enabled;
        app.banner.truecolor = true;
        app.banner.version = "0.1.0".into();
        if enabled {
            app.push_banner();
        }
        app
    }

    #[test]
    fn a_new_session_draws_the_banner_at_the_top_of_the_conversation() {
        let app = banner_app(true);
        // The sidebar takes the right side at this width, and the conversation keeps 90.
        let shown = screen(&app, 130, 30);
        let rows: Vec<&str> = shown.lines().collect();
        assert!(
            rows[0].contains("▄") || rows[1].contains("▄") || rows[2].contains("▄"),
            "{shown}"
        );
        for want in [
            "buu 0.1.0",
            "model",
            "anthropic/claude-opus-5-5",
            "/help lists the commands",
        ] {
            assert!(shown.contains(want), "{want}\n{shown}");
        }
        assert!(
            !shown.contains("Type a message"),
            "the banner replaces the placeholder"
        );
    }

    #[test]
    fn with_the_banner_off_the_screen_is_the_same_as_before() {
        let shown = screen(&banner_app(false), 100, 30);
        assert!(shown.contains("Type a message, or /help for the commands."));
        assert!(!shown.contains("buu 0.1.0"));
    }

    #[test]
    fn after_the_first_prompt_the_banner_is_above_it() {
        let mut app = banner_app(true);
        app.push_user("fix the bug".into());
        let shown = screen(&app, 130, 40);
        let banner = shown.find("buu 0.1.0").unwrap();
        let prompt = shown.find("fix the bug").unwrap();
        assert!(banner < prompt, "{shown}");
    }

    #[test]
    fn a_small_terminal_gets_the_letters_or_one_line() {
        let app = banner_app(true);
        let letters = screen(&app, 60, 20);
        assert!(letters.contains("|_.__/ \\__,_|\\__,_|"), "{letters}");
        assert!(!letters.contains('▄'));
        let line = screen(&app, 30, 10);
        assert!(
            line.contains("buu 0.1.0") && !line.contains("|_.__/"),
            "{line}"
        );
    }

    #[test]
    fn without_true_color_the_picture_gives_way_to_the_letters() {
        let mut app = banner_app(true);
        app.banner.truecolor = false;
        let shown = screen(&app, 130, 30);
        assert!(shown.contains("|_.__/") && !shown.contains('▄'), "{shown}");
    }

    #[test]
    fn the_export_path_defaults_to_the_session_id() {
        assert_eq!(
            export_path("a418a51d", None),
            PathBuf::from("buu-a418a51d.md")
        );
        assert_eq!(
            export_path("x", Some("notes/run.md")),
            PathBuf::from("notes/run.md")
        );
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default();
        assert_eq!(export_path("x", Some("~/run.md")), home.join("run.md"));
    }

    #[test]
    fn ctrl_c_cancels_then_clears_then_quits() {
        let mut app = App::new("m".into(), "s".into());
        app.push_user("work".into());
        assert_eq!(app.on_key(ctrl('c')), KeyOutcome::Cancel);
        app.apply_event(UiEvent::Cancelled);
        type_str(&mut app, "x");
        assert_eq!(app.on_key(ctrl('c')), KeyOutcome::None);
        assert_eq!(app.input, "");
        assert_eq!(app.on_key(ctrl('c')), KeyOutcome::Quit);
    }

    #[test]
    fn events_build_the_conversation() {
        let mut app = App::new("m".into(), "s".into());
        app.push_user("hi".into());
        app.apply_event(UiEvent::Text { text: "Hel".into() });
        app.apply_event(UiEvent::Text { text: "lo".into() });
        tool(
            &mut app,
            "1",
            "shell",
            r#"{"command":"ls"}"#,
            true,
            "a\nb",
            None,
        );
        app.apply_event(UiEvent::Done {
            stop_reason: "EndTurn".into(),
        });
        assert_eq!(app.items[1], Item::Assistant("Hello".into()));
        assert!(
            matches!(&app.items[2], Item::Tool { summary, state: ToolState::Ok, .. } if summary == "ls")
        );
        assert!(!app.running());
        assert!(
            matches!(&app.items[2], Item::Tool { output, elapsed: Some(_), .. } if output == "a\nb")
        );
        assert_eq!(app.stats.turns, 1);
    }

    #[test]
    fn a_single_tool_call_shows_its_size_and_expands_to_its_output() {
        let mut app = App::new("m".into(), "s".into());
        let out = (0..50)
            .map(|i| format!("row{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        tool(
            &mut app,
            "1",
            "shell",
            r#"{"command":"seq 50"}"#,
            true,
            &out,
            None,
        );
        let s = screen(&app, 60, 50);
        assert!(s.contains("✓ shell (seq 50)"), "{s}");
        assert!(s.contains("└ 50 lines · "), "{s}");
        assert!(!s.contains("row0"), "output shown while collapsed:\n{s}");
        assert!(
            !s.contains("tool calls"),
            "one call needs no group header:\n{s}"
        );

        app.on_key(ctrl('o'));
        let s = screen(&app, 60, 50);
        // A long output shows its start and its end.
        assert!(s.contains("row0") && s.contains("row23"), "{s}");
        assert!(!s.contains("row24") && !s.contains("row33"), "{s}");
        assert!(s.contains("… 10 more lines …"), "{s}");
        assert!(s.contains("row34") && s.contains("row49"), "{s}");
    }

    #[test]
    fn a_failure_can_be_read_without_running_the_command_again() {
        // The error is on line seven. The old six-line preview stopped short of it.
        let mut app = App::new("m".into(), "s".into());
        let out = "l1\nl2\nl3\nl4\nl5\nl6\nerror[E0308]: mismatched types\nl8";
        tool(
            &mut app,
            "1",
            "shell",
            r#"{"command":"cargo build"}"#,
            false,
            out,
            None,
        );
        app.on_key(ctrl('o'));
        let s = screen(&app, 70, 20);
        assert!(s.contains("error[E0308]: mismatched types"), "{s}");

        // The error ends a long output. It shows under the call, collapsed or not.
        let mut app = App::new("m".into(), "s".into());
        let mut out = (0..300).fold(String::new(), |mut s, i| {
            let _ = writeln!(s, "row{i}");
            s
        });
        out.push_str("test result: FAILED. 1 failed");
        tool(
            &mut app,
            "1",
            "shell",
            r#"{"command":"cargo test"}"#,
            false,
            &out,
            None,
        );
        let s = screen(&app, 70, 12);
        assert!(s.contains("└ test result: FAILED. 1 failed · "), "{s}");
        app.on_key(ctrl('o'));
        let s = screen(&app, 70, 60);
        assert!(s.contains("row0") && s.contains("row299"), "{s}");
        assert!(s.contains("… 261 more lines …"), "{s}");
    }

    #[test]
    fn consecutive_tool_calls_form_a_group() {
        let mut app = App::new("m".into(), "s".into());
        tool(
            &mut app,
            "1",
            "shell",
            r#"{"command":"ls"}"#,
            true,
            "a\nb\nc",
            None,
        );
        tool(
            &mut app,
            "2",
            "read",
            r#"{"path":"/w/a.rs"}"#,
            true,
            "x",
            None,
        );
        tool(
            &mut app,
            "3",
            "read",
            r#"{"path":"/w/gone"}"#,
            false,
            "ENOENT: no such file",
            None,
        );
        let s = screen(&app, 70, 16);
        assert!(
            s.contains("✗ Done (3 tool calls · 1 failed) ctrl+o to expand"),
            "{s}"
        );
        assert!(s.contains("├─ ✓ shell (ls)"), "{s}");
        assert!(s.contains("│  └ 3 lines · "), "{s}");
        assert!(s.contains("├─ ✓ read (/w/a.rs)"), "{s}");
        assert!(s.contains("│  └ 1 line · "), "{s}");
        assert!(s.contains("└─ ✗ read (/w/gone)"), "{s}");
        assert!(s.contains("   └ ENOENT: no such file · "), "{s}");

        // Text between two calls ends the group.
        app.apply_event(UiEvent::Text {
            text: "next".into(),
        });
        tool(
            &mut app,
            "4",
            "shell",
            r#"{"command":"pwd"}"#,
            true,
            "/w",
            None,
        );
        let s = screen(&app, 70, 24);
        assert!(s.contains("(3 tool calls"), "{s}");
        assert!(s.contains("\n✓ shell (pwd)"), "{s}");
    }

    #[test]
    fn a_running_group_says_so() {
        let mut app = App::new("m".into(), "s".into());
        tool(
            &mut app,
            "1",
            "shell",
            r#"{"command":"ls"}"#,
            true,
            "a",
            None,
        );
        app.apply_event(UiEvent::ToolStart {
            id: "2".into(),
            name: "shell".into(),
            input: r#"{"command":"sleep 9"}"#.into(),
            parent: None,
        });
        let s = screen(&app, 70, 12);
        assert!(s.contains("Running (2 tool calls)"), "{s}");
        assert!(s.contains("└ running "), "{s}");
        // The call ends: the cached rows of the group are made again.
        app.apply_event(UiEvent::ToolEnd {
            id: "2".into(),
            name: "shell".into(),
            ok: true,
            output: String::new(),
            diff: None,
            parent: None,
        });
        let s = screen(&app, 70, 12);
        assert!(s.contains("✓ Done (2 tool calls)"), "{s}");
        assert!(s.contains("└ no output · "), "{s}");
    }

    #[test]
    fn an_edit_shows_its_counts_and_a_diff_preview() {
        let mut app = App::new("m".into(), "s".into());
        let mut diff = String::from("@@ -1,2 +1,30 @@\n fn a() {}\n-old\n");
        for i in 0..29 {
            let _ = writeln!(diff, "+new{i}");
        }
        tool(
            &mut app,
            "1",
            "edit",
            r#"{"path":"/w/a.rs"}"#,
            true,
            "ok",
            Some(&diff),
        );
        let s = screen(&app, 70, 50);
        assert!(s.contains("✓ edit (/w/a.rs)"), "{s}");
        assert!(s.contains("└ +29 -1 · "), "{s}");
        assert!(s.contains("   1   fn a() {}"), "{s}");
        assert!(s.contains("   2 - old"), "{s}");
        assert!(s.contains("  15 + new13"), "{s}");
        assert!(!s.contains("new14"), "{s}");
        assert!(s.contains("… 15 more lines · ctrl+o to expand"), "{s}");

        app.on_key(ctrl('o'));
        let s = screen(&app, 70, 50);
        assert!(s.contains("  30 + new28"), "{s}");
    }

    /// The text of every row of the conversation, at 60 columns.
    fn row_text(app: &App) -> Vec<String> {
        let total = app.refresh_rows(60);
        app.rows(0, total)
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn a_running_call_leaves_the_rows_of_the_calls_before_it() {
        let mut app = App::new("m".into(), "s".into());
        app.push_user("go".into());
        for id in ["a", "b"] {
            start(&mut app, id, "shell", "{}", None);
            finish(&mut app, id, true, "out");
        }
        start(&mut app, "c", "shell", "{}", None);
        row_text(&app);
        assert_eq!(
            app.dirty_from.get(),
            3,
            "the next draw makes only the rows of the running call"
        );
    }

    /// A running call shows its elapsed time, which can change between two draws. A start
    /// in the future holds it at zero.
    fn hold_elapsed_at_zero(items: &mut [Item]) {
        for item in items {
            if let Item::Tool {
                started, children, ..
            } = item
            {
                *started = Instant::now() + Duration::from_secs(3600);
                hold_elapsed_at_zero(children);
            }
        }
    }

    #[test]
    fn rows_made_step_by_step_are_the_rows_made_at_once() {
        let mut app = App::new("m".into(), "s".into());
        let steps: [fn(&mut App); 9] = [
            |a| a.push_user("go".into()),
            |a| start(a, "a", "shell", "{}", None),
            |a| start(a, "b", "shell", "{}", None),
            |a| finish(a, "a", true, "one"),
            |a| start(a, "c", "shell", "{}", Some("b")),
            |a| finish(a, "b", false, "boom"),
            |a| start(a, "d", "shell", "{}", None),
            |a| a.push_item(Item::Assistant("done".into())),
            |a| start(a, "e", "shell", "{}", None),
        ];
        for (k, step) in steps.iter().enumerate() {
            step(&mut app);
            hold_elapsed_at_zero(&mut app.items);
            let stepped = row_text(&app);
            app.cache.borrow_mut().key = None;
            assert_eq!(stepped, row_text(&app), "after step {k}");
        }
    }

    fn start(app: &mut App, id: &str, name: &str, input: &str, parent: Option<&str>) {
        app.apply_event(UiEvent::ToolStart {
            id: id.into(),
            name: name.into(),
            input: input.into(),
            parent: parent.map(str::to_owned),
        });
    }
    fn finish(app: &mut App, id: &str, ok: bool, output: &str) {
        app.apply_event(UiEvent::ToolEnd {
            id: id.into(),
            name: String::new(),
            ok,
            output: output.into(),
            diff: None,
            parent: None,
        });
    }

    #[test]
    fn a_helper_agents_calls_nest_under_the_subagent_call() {
        let mut app = App::new("m".into(), "s".into());
        app.push_user("delegate".into());
        start(
            &mut app,
            "p1",
            "subagent",
            r#"{"task":"count the files"}"#,
            None,
        );
        // The main agent goes on while the helper works in the background.
        app.apply_event(UiEvent::Text {
            text: "the helper is on it".into(),
        });
        for i in 0..5 {
            let id = format!("c{i}");
            start(
                &mut app,
                &id,
                "shell",
                &format!(r#"{{"command":"step {i}"}}"#),
                Some("p1"),
            );
            if i < 4 {
                finish(&mut app, &id, true, "ok");
            }
        }
        // The helper's calls are inside the subagent item, not after the text.
        assert_eq!(app.items.len(), 3);
        assert!(matches!(&app.items[1], Item::Tool { children, .. } if children.len() == 5));

        let s = screen(&app, 70, 20);
        assert!(s.contains("subagent (count the files)"), "{s}");
        assert!(
            s.contains("└ running ") && s.contains(" · 5 tool calls"),
            "{s}"
        );
        // Collapsed: the latest three calls, and a count of the rest.
        assert!(s.contains("  … 2 earlier calls · ctrl+o to expand"), "{s}");
        assert!(
            !s.contains("step 1") && s.contains("├─ ✓ shell (step 2)"),
            "{s}"
        );
        assert!(s.contains("  │  └ 1 line · "), "{s}");
        assert!(
            s.contains("shell (step 4)") && s.contains("     └ running "),
            "{s}"
        );
        let subagent = s.find("subagent (").unwrap();
        assert!(subagent < s.find("step 4").unwrap(), "{s}");
        assert!(
            s.find("step 4").unwrap() < s.find("the helper is on it").unwrap(),
            "{s}"
        );

        finish(&mut app, "c4", true, "ok");
        finish(&mut app, "p1", true, "there are three files");
        app.on_key(ctrl('o'));
        let s = screen(&app, 70, 30);
        assert!(s.contains("✓ subagent (count the files)"), "{s}");
        assert!(
            s.contains("└ 1 line · ") && s.contains(" · 5 tool calls"),
            "{s}"
        );
        assert!(
            s.contains("├─ ✓ shell (step 0)") && s.contains("└─ ✓ shell (step 4)"),
            "{s}"
        );
        assert!(
            s.contains("  there are three files"),
            "the helper's answer:\n{s}"
        );
    }

    #[test]
    fn calls_nest_to_any_depth_and_an_unknown_parent_shows_at_the_top() {
        let mut app = App::new("m".into(), "s".into());
        start(&mut app, "p1", "subagent", r#"{"task":"outer"}"#, None);
        start(
            &mut app,
            "m1",
            "programmatic_tool_caller",
            r#"{"code":"await shell()\nprint(1)"}"#,
            Some("p1"),
        );
        start(
            &mut app,
            "m1:call:0",
            "shell",
            r#"{"command":"ls"}"#,
            Some("m1"),
        );
        finish(&mut app, "m1:call:0", false, "exit code 2");
        let s = screen(&app, 70, 12);
        assert!(
            s.contains("  └─ ⠋ programmatic_tool_caller (await shell())"),
            "{s}"
        );
        assert!(s.contains("\n       └─ ✗ shell (ls)"), "{s}");
        assert!(s.contains("\n          └ exit code 2 · "), "{s}");

        start(&mut app, "x1", "read", r#"{"path":"/a"}"#, Some("gone"));
        assert_eq!(app.items.len(), 2);
    }

    #[test]
    fn a_cancelled_run_leaves_no_call_running() {
        let mut app = App::new("m".into(), "s".into());
        app.push_user("go".into());
        start(&mut app, "p1", "subagent", r#"{"task":"t"}"#, None);
        start(
            &mut app,
            "c1",
            "shell",
            r#"{"command":"sleep 99"}"#,
            Some("p1"),
        );
        app.apply_event(UiEvent::Cancelled);
        let s = screen(&app, 70, 12);
        assert!(
            s.contains("✗ subagent (t)") && s.contains("✗ shell (sleep 99)"),
            "{s}"
        );
        assert!(
            s.contains("└ cancelled · ") && !s.contains("running"),
            "{s}"
        );
    }

    #[test]
    fn a_cancel_stops_a_call_that_runs_above_a_queued_prompt() {
        let mut app = App::new("m".into(), "s".into());
        app.push_user("first".into());
        app.apply_event(UiEvent::ToolStart {
            id: "t1".into(),
            name: "shell".into(),
            input: r#"{"command":"sleep 99"}"#.into(),
            parent: None,
        });
        // The prompt that waits is below the call of the run that is cancelled.
        app.push_user("second".into());
        app.apply_event(UiEvent::Cancelled);
        let states: Vec<_> = app
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Tool { state, output, .. } => {
                    Some((*state == ToolState::Failed, output.as_str()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(states, [(true, "cancelled")]);
    }

    #[test]
    fn a_step_into_the_history_keeps_the_text_that_was_typed() {
        let mut app = App::new("m".into(), "s".into());
        for prompt in ["one", "two"] {
            for c in prompt.chars() {
                app.on_key(key(KeyCode::Char(c)));
            }
            app.on_key(key(KeyCode::Enter));
        }
        for c in "a draft".chars() {
            app.on_key(key(KeyCode::Char(c)));
        }
        app.on_key(key(KeyCode::Up));
        assert_eq!(app.input, "two");
        app.on_key(key(KeyCode::Up));
        app.on_key(key(KeyCode::Up));
        assert_eq!(app.input, "one");
        app.on_key(key(KeyCode::Down));
        app.on_key(key(KeyCode::Down));
        assert_eq!(app.input, "a draft");
        assert_eq!(app.cursor, 7);
        // Down with no step before it changes nothing.
        app.on_key(key(KeyCode::Down));
        assert_eq!(app.input, "a draft");
    }

    #[test]
    fn a_long_input_shows_the_rows_around_the_cursor() {
        let mut app = App::new("m".into(), "s".into());
        app.paste("l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8");
        // The cursor is at the end: the last rows show.
        let s = screen(&app, 80, 24);
        assert!(s.contains("l8") && !s.contains("l1"), "{s}");
        // At the start, the first rows show, with the cursor on the first one.
        app.cursor = 0;
        let s = screen(&app, 80, 24);
        assert!(s.contains("› l1") && !s.contains("l8"), "{s}");
    }

    #[test]
    fn approval_keys() {
        let mut app = App::new("m".into(), "s".into());
        app.approval = Some(Asked::from("run ls?").settled());
        assert_eq!(app.on_key(key(KeyCode::Char('x'))), KeyOutcome::None);
        // Enter ends a prompt that the user types, so it is no answer.
        assert_eq!(app.on_key(key(KeyCode::Enter)), KeyOutcome::None);
        assert_eq!(
            app.on_key(key(KeyCode::Char('y'))),
            KeyOutcome::Approve(true)
        );
        assert_eq!(app.on_key(key(KeyCode::Esc)), KeyOutcome::Approve(false));
    }

    #[test]
    fn a_key_typed_as_the_approval_appears_does_not_approve_it() {
        let mut app = App::new("m".into(), "s".into());
        app.approval = Some("run ls?".into());
        assert_eq!(app.on_key(key(KeyCode::Char('y'))), KeyOutcome::None);
        assert!(app.approval.is_some());
        // A refusal is safe at once.
        assert_eq!(
            app.on_key(key(KeyCode::Char('n'))),
            KeyOutcome::Approve(false)
        );
    }

    #[test]
    fn renders_conversation_and_composer() {
        let mut app = App::new("anthropic/x".into(), "abcd1234".into());
        app.project = "buu".into();
        app.branch = Some("main".into());
        app.push_user("hi there".into());
        app.apply_event(UiEvent::Text {
            text: "hello **back**".into(),
        });
        type_str(&mut app, "next");
        let s = screen(&app, 60, 10);
        assert!(s.contains("› hi there"), "{s}");
        assert!(s.contains("hello back"), "{s}");
        assert!(s.contains("│› next"), "{s}");
        assert!(s.contains("working 0s · esc to cancel"), "{s}");
        // The bottom edge of the frame: project and branch, then model and session.
        let last = s.lines().last().unwrap();
        assert!(last.starts_with("└ buu / main ─"), "{last}");
        assert!(last.ends_with("─ anthropic/x · abcd1234 ┘"), "{last}");
    }

    #[test]
    fn a_narrow_composer_keeps_the_project_and_drops_the_model() {
        let mut app = App::new("anthropic/claude-opus-5-5".into(), "abcd1234".into());
        app.project = "buu".into();
        app.branch = Some("main".into());
        let last = screen(&app, 30, 8).lines().last().unwrap().to_owned();
        assert!(last.starts_with("└ buu / main ─"), "{last}");
        assert!(!last.contains("anthropic"), "{last}");
    }

    #[test]
    fn approval_box_shows_the_whole_prompt() {
        let mut app = App::new("m".into(), "s".into());
        app.approval = Some("Approve \"edit\"?\n  Input: {\"path\":\"/a/b.rs\"}".into());
        let s = screen(&app, 80, 24);
        assert!(s.contains("approve? [y]es / [n]o"), "{s}");
        assert!(s.contains("Approve \"edit\"?"), "tool name hidden:\n{s}");
        assert!(s.contains("/a/b.rs"), "input hidden:\n{s}");
        // Narrow terminal: the start of the prompt is still visible.
        let s = screen(&app, 30, 24);
        assert!(
            s.contains("Approve \"edit\"?"),
            "tool name hidden when narrow:\n{s}"
        );
    }

    #[test]
    fn a_long_approval_prompt_says_that_rows_are_left_out_and_scrolls() {
        let rows: Vec<String> = (1..=30).map(|i| format!("row {i}")).collect();
        let (shown, scroll) = approval_window(&rows, 10, 0);
        assert_eq!(shown.len(), 10);
        assert_eq!(shown[8], "row 9");
        assert!(shown[9].contains("21 more rows"), "{shown:?}");
        assert_eq!(scroll, 0);
        // A scroll past the end stops where the last row shows.
        let (shown, scroll) = approval_window(&rows, 10, 99);
        assert_eq!((shown[8].as_str(), scroll), ("row 30", 21));
        assert!(shown[9].contains("end of the prompt"), "{shown:?}");
        // A prompt that fits has no marker.
        assert_eq!(approval_window(&rows[..3], 10, 5), (rows[..3].to_vec(), 0));

        let mut app = App::new("m".into(), "s".into());
        let command = format!("echo ok; {}rm -rf ~", "true; ".repeat(400));
        app.approval = Some(format!("Approve \"shell\"?\n  Input: {command}").into());
        let s = screen(&app, 80, 24);
        assert!(s.contains("Approve \"shell\"?"), "{s}");
        assert!(s.contains("more rows"), "the cut is not marked:\n{s}");
        assert!(!s.contains("rm -rf"), "{s}");
        for _ in 0..20 {
            assert_eq!(app.on_key(key(KeyCode::PageDown)), KeyOutcome::None);
            screen(&app, 80, 24);
        }
        let s = screen(&app, 80, 24);
        assert!(s.contains("rm -rf ~"), "the end is not reachable:\n{s}");
        assert_eq!(app.on_key(key(KeyCode::PageUp)), KeyOutcome::None);
        assert!(!screen(&app, 80, 24).contains("end of the prompt"));
    }

    #[test]
    fn long_conversation_shows_the_tail_and_scrolls() {
        let mut app = App::new("m".into(), "s".into());
        for i in 0..40 {
            app.apply_event(UiEvent::Notice {
                message: format!("line {i}"),
            });
        }
        let s = screen(&app, 40, 10);
        assert!(s.contains("line 39"), "{s}");
        assert!(!s.contains("more lines"), "{s}");
        app.scroll = 1000;
        let s = screen(&app, 40, 10);
        assert!(s.contains("line 0"), "{s}");
        assert!(!s.contains("line 39"), "{s}");
    }

    #[test]
    fn a_scrolled_view_stays_on_its_rows_while_output_arrives() {
        fn shown(app: &App) -> Vec<String> {
            screen(app, 40, 10)
                .lines()
                // The last row has the hint over it, with a count that changes.
                .filter(|l| l.contains("line ") && !l.contains("more lines"))
                .map(|l| l.trim().to_owned())
                .collect()
        }
        let note = |app: &mut App, i: usize| {
            app.apply_event(UiEvent::Notice {
                message: format!("line {i}"),
            });
        };
        let mut app = App::new("m".into(), "s".into());
        (0..40).for_each(|i| note(&mut app, i));
        screen(&app, 40, 10);
        app.on_key(key(KeyCode::PageUp));
        let before = shown(&app);
        assert!(!before.is_empty() && !before.iter().any(|l| l.contains("line 39")));
        (40..45).for_each(|i| note(&mut app, i));
        assert_eq!(shown(&app), before, "the view moved with the new rows");
        // The page keys start from the rows in view.
        for _ in 0..20 {
            app.on_key(key(KeyCode::PageDown));
            screen(&app, 40, 10);
        }
        assert!(shown(&app).iter().any(|l| l.contains("line 44")));
        // At the end, new rows show as they come.
        note(&mut app, 45);
        assert!(shown(&app).iter().any(|l| l.contains("line 45")));
    }

    #[test]
    fn scrolling_up_offers_a_jump_to_the_latest_message() {
        let mut app = App::new("m".into(), "s".into());
        for i in 0..40 {
            app.apply_event(UiEvent::Notice {
                message: format!("line {i}"),
            });
        }
        // 10 rows, 3 of them the composer: 7 show the conversation, a page is 5.
        screen(&app, 40, 10);
        app.on_key(key(KeyCode::PageUp));
        assert_eq!(app.scroll, 5);
        let s = screen(&app, 40, 10);
        assert!(s.contains("↓ 5 more lines · Ctrl+End"), "{s}");
        assert!(!s.contains("line 39"), "{s}");

        // Paging stops at the top, so one page down leaves it at once.
        for _ in 0..20 {
            app.on_key(key(KeyCode::PageUp));
        }
        assert_eq!(app.scroll, 33);
        app.on_key(key(KeyCode::PageDown));
        assert_eq!(app.scroll, 28);

        app.on_key(KeyEvent {
            modifiers: KeyModifiers::CONTROL,
            ..key(KeyCode::End)
        });
        assert_eq!(app.scroll, 0);
        let s = screen(&app, 40, 10);
        assert!(s.contains("line 39") && !s.contains("more lines"), "{s}");
    }

    #[test]
    fn end_moves_the_cursor_when_there_is_text() {
        let mut app = App::new("m".into(), "s".into());
        app.scroll = 4;
        type_str(&mut app, "abc");
        app.on_key(key(KeyCode::Home));
        app.on_key(key(KeyCode::End));
        assert_eq!((app.cursor, app.scroll), (3, 4));
    }

    #[test]
    fn the_sidebar_shows_the_ponytail_level_unless_it_is_off() {
        let mut app = App::new("anthropic/x".into(), "abcd1234".into());
        app.apply_event(UiEvent::Ponytail {
            level: "ultra".into(),
        });
        let s = screen(&app, 120, 30);
        assert!(s.contains("Ponytail") && s.contains("ultra"), "{s}");
        app.apply_event(UiEvent::Ponytail {
            level: "off".into(),
        });
        let s = screen(&app, 120, 30);
        assert!(!s.contains("Ponytail"), "{s}");
    }

    #[test]
    fn usage_feeds_the_sidebar() {
        let mut app = App::new("anthropic/x".into(), "abcd1234".into());
        app.mcp = vec!["linear".into()];
        app.skills = vec!["rust".into(), "shell".into()];
        app.push_user("hi".into());
        app.apply_event(usage(100, 20_000, 15_000, 2000));
        app.apply_event(usage(300, 30_000, 20_000, 3000));
        assert_eq!(app.stats.speeds, [50.0, 100.0]);
        let s = screen(&app, 120, 30);
        assert!(s.contains("● Working"), "{s}");
        assert!(s.contains("15%  30.0k/200k"), "{s}");
        assert!(s.contains("100.0 tok/s"), "{s}");
        assert!(s.contains("avg 75.0 · peak 100 · out 400"), "{s}");
        // 35k of the 49.6k input tokens came from the cache.
        assert!(s.contains("70.6% hit"), "{s}");
        assert!(s.contains("read 35.0k  write 0  new 14.6k"), "{s}");
        assert!(s.contains("MCP · 1") && s.contains("○ linear"), "{s}");
        assert!(s.contains("Skills · 2") && s.contains("○ shell"), "{s}");

        // A narrow terminal has no sidebar. The frame shows the context use.
        let s = screen(&app, 70, 30);
        assert!(!s.contains("CONTEXT"), "{s}");
        assert!(s.contains("abcd1234 · 15%"), "{s}");

        app.show_sidebar = false;
        assert!(!screen(&app, 120, 30).contains("CONTEXT"));
    }

    fn todo(content: &str, active_form: &str, status: TodoStatus) -> Todo {
        Todo {
            content: content.into(),
            active_form: active_form.into(),
            status,
        }
    }

    #[test]
    fn the_sidebar_shows_the_todo_list_until_the_session_changes() {
        let mut app = App::new("m".into(), "s".into());
        assert!(!screen(&app, 120, 30).contains("TODO"));
        app.apply_event(UiEvent::Todos {
            items: vec![
                todo("Read the code", "Reading the code", TodoStatus::Completed),
                todo("Run the tests", "Running the tests", TodoStatus::InProgress),
                todo("Write the docs", "Writing the docs", TodoStatus::Pending),
            ],
        });
        let s = screen(&app, 120, 30);
        assert!(s.contains("TODO · 1/3"), "{s}");
        assert!(s.contains("✓ Read the code"), "{s}");
        // The item in progress shows what is happening, the others what to do.
        assert!(s.contains("▸ Running the tests"), "{s}");
        assert!(s.contains("○ Write the docs"), "{s}");

        // A narrow terminal has no sidebar, and so no list.
        assert!(!screen(&app, 80, 30).contains("TODO"));

        // An empty list is the model clearing it.
        app.apply_event(UiEvent::Todos { items: Vec::new() });
        assert!(!screen(&app, 120, 30).contains("TODO"));

        app.apply_event(UiEvent::Todos {
            items: vec![todo("Old task", "Doing the old task", TodoStatus::Pending)],
        });
        app.apply_event(UiEvent::Notice {
            message: "session: ffff0000".into(),
        });
        assert_eq!(app.todos, []);
    }

    #[test]
    fn a_new_session_resets_the_token_counts() {
        let mut app = App::new("m".into(), "s".into());
        app.apply_event(usage(100, 20_000, 0, 1000));
        app.apply_event(UiEvent::Notice {
            message: "session: ffff0000".into(),
        });
        assert_eq!(app.stats, Stats::default());
        assert_eq!(app.session, "ffff0000");
    }

    #[test]
    fn themes_switch_by_name() {
        let mut app = App::new("m".into(), "s".into());
        app.push_user("hi".into());
        let user_color = |app: &App| {
            let mut t = Terminal::new(TestBackend::new(40, 8)).unwrap();
            t.draw(|f| draw(f, app)).unwrap();
            t.backend().buffer()[(0, 0)].fg
        };
        assert_eq!(user_color(&app), Theme::default().user);
        app.set_theme(Some("tokyo-night"));
        assert_eq!(app.theme.name, "tokyo-night");
        assert_eq!(user_color(&app), app.theme.user);

        app.set_theme(Some("nope"));
        assert_eq!(app.theme.name, "tokyo-night");
        assert!(
            matches!(app.items.last(), Some(Item::Notice(m)) if m.contains("unknown theme: nope"))
        );
        app.set_theme(None);
        assert!(
            matches!(app.items.last(), Some(Item::Notice(m)) if m.contains("catppuccin-mocha"))
        );
    }

    #[test]
    fn streamed_text_updates_the_cached_rows() {
        let mut app = App::new("m".into(), "s".into());
        app.apply_event(UiEvent::Text { text: "one".into() });
        assert!(screen(&app, 40, 8).contains("one"));
        app.apply_event(UiEvent::Text {
            text: " two".into(),
        });
        assert!(screen(&app, 40, 8).contains("one two"));
        // A new width lays the rows out again.
        assert!(screen(&app, 5, 8).contains("one  \ntwo"));
    }

    #[test]
    fn git_branch_reads_head() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(git_branch(d.path()), None);
        std::fs::create_dir_all(d.path().join(".git")).unwrap();
        std::fs::write(d.path().join(".git/HEAD"), "ref: refs/heads/feat/x\n").unwrap();
        let sub = d.path().join("a/b");
        std::fs::create_dir_all(&sub).unwrap();
        assert_eq!(git_branch(&sub).as_deref(), Some("feat/x"));
        std::fs::write(d.path().join(".git/HEAD"), "0123456789abcdef\n").unwrap();
        assert_eq!(git_branch(&sub).as_deref(), Some("0123456"));
        // A worktree: `.git` is a file.
        let wt = d.path().join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        std::fs::create_dir_all(d.path().join("real")).unwrap();
        std::fs::write(d.path().join("real/HEAD"), "ref: refs/heads/side\n").unwrap();
        std::fs::write(wt.join(".git"), "gitdir: ../real\n").unwrap();
        assert_eq!(git_branch(&wt).as_deref(), Some("side"));
    }
}

#[cfg(test)]
mod layout_dump {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    /// Prints a realistic screen. Run: `cargo test layout_dump -- --nocapture --ignored`
    #[test]
    #[ignore = "visual inspection aid"]
    fn print_screen() {
        let mut app = App::new("anthropic/claude-opus-5-5".into(), "a418a51d".into());
        app.project = "buu".into();
        app.branch = Some("main".into());
        app.mcp = vec!["linear".into(), "context7".into()];
        app.skills = vec![
            "rust-skills".into(),
            "shell-script-pro".into(),
            "git-workflow".into(),
        ];
        app.push_user("fix the failing test in src/lib.rs".into());
        app.apply_event(UiEvent::Text { text: "I'll look at the test first, then read `src/lib.rs` and fix **add**.\n\n## Plan\n1. read the file\n2. fix `add`\n\n> [!NOTE]\n> The docs live at [the site](https://example.com/docs).\n\n```rust\npub fn add(a: i32, b: i32) -> i32 {\n    a + b // sum\n}\n```\n".into() });
        let end =
            |app: &mut App, id: &str, name: &str, ok: bool, output: &str, diff: Option<&str>| {
                app.apply_event(UiEvent::ToolEnd {
                    id: id.into(),
                    name: name.into(),
                    ok,
                    output: output.into(),
                    diff: diff.map(str::to_owned),
                    parent: None,
                });
            };
        app.apply_event(UiEvent::ToolStart {
            id: "1".into(),
            name: "shell".into(),
            input: r#"{"command":"cargo test"}"#.into(),
            parent: None,
        });
        end(
            &mut app,
            "1",
            "shell",
            false,
            "running 1 test\ntest adds ... FAILED\n\nfailures:\n  left: -1\n  right: 5\n\ntest result: FAILED\nextra line",
            None,
        );
        app.apply_event(UiEvent::ToolStart {
            id: "2".into(),
            name: "edit".into(),
            input: r#"{"path":"/work/src/lib.rs"}"#.into(),
            parent: None,
        });
        end(
            &mut app,
            "2",
            "edit",
            true,
            "ok",
            Some(
                "@@ -1,5 +1,5 @@\n /// Adds two numbers.\n pub fn add(a: i32, b: i32) -> i32 {\n-    a - b\n+    a + b // \"sum\"\n }\n \n",
            ),
        );
        app.apply_event(UiEvent::ToolStart {
            id: "3".into(),
            name: "shell".into(),
            input: r#"{"command":"cargo test"}"#.into(),
            parent: None,
        });
        app.apply_event(UiEvent::Usage {
            input: 2400,
            output: 310,
            cache_read: 24_000,
            cache_write: 900,
            total: 27_610,
            context_window: Some(200_000),
            ms: 4100,
        });
        app.apply_event(UiEvent::Usage {
            input: 900,
            output: 520,
            cache_read: 27_000,
            cache_write: 300,
            total: 28_720,
            context_window: Some(200_000),
            ms: 5200,
        });
        if let Ok(name) = std::env::var("BUU_THEME") {
            app.set_theme(Some(&name));
        }
        for (w, h) in [(120u16, 40u16), (80, 30), (50, 16)] {
            let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
            t.draw(|f| draw(f, &app)).unwrap();
            let buf = t.backend().buffer().clone();
            println!("--- {w}x{h}");
            for y in 0..h {
                let row: String = (0..w).map(|x| buf[(x, y)].symbol().to_owned()).collect();
                println!("|{row}|");
            }
        }
    }
}
