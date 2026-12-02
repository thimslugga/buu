//! Interactive terminal UI.
//!
//! `App` holds all state and is driven by `UiEvent`s and key events, so it can
//! be tested without a terminal. `run` wires it to crossterm and a `Service`.

use std::path::PathBuf;

use crossterm::event::{Event, EventStream, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use futures::StreamExt;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block as UiBlock, Borders, Paragraph};
use tokio::sync::mpsc;
use unicode_width::UnicodeWidthChar;

use crate::commands::{self, Action};
use crate::driver::{ApprovalRequest, UiEvent};
use crate::service::{Command, Service};
use crate::sessions;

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
        state: ToolState,
        output: String,
    },
    Notice(String),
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
}

pub struct App {
    pub items: Vec<Item>,
    pub input: String,
    /// Cursor as a char index into `input`.
    pub cursor: usize,
    history: Vec<String>,
    hist_pos: Option<usize>,
    /// Prompts sent and not yet finished (running plus queued).
    pub inflight: usize,
    /// Lines scrolled up from the bottom.
    pub scroll: usize,
    pub model: String,
    pub session: String,
    /// Prompt of the approval being asked, if any.
    pub approval: Option<String>,
    pub quit: bool,
}

impl App {
    pub fn new(model: String, session: String) -> Self {
        Self {
            items: Vec::new(),
            input: String::new(),
            cursor: 0,
            history: Vec::new(),
            hist_pos: None,
            inflight: 0,
            scroll: 0,
            model,
            session,
            approval: None,
            quit: false,
        }
    }

    pub fn running(&self) -> bool {
        self.inflight > 0
    }

    /// Records a prompt the user sent.
    pub fn push_user(&mut self, text: String) {
        self.items.push(Item::User(text));
        self.inflight += 1;
        self.scroll = 0;
    }

    pub fn notice(&mut self, text: impl Into<String>) {
        self.items.push(Item::Notice(text.into()));
    }

    pub fn apply_event(&mut self, ev: UiEvent) {
        match ev {
            UiEvent::Text { text } => match self.items.last_mut() {
                Some(Item::Assistant(s)) => s.push_str(&text),
                _ => self.items.push(Item::Assistant(text)),
            },
            UiEvent::ToolStart { id, name, input } => {
                let summary = summarize_input(&input);
                self.items.push(Item::Tool {
                    id,
                    name,
                    summary,
                    state: ToolState::Running,
                    output: String::new(),
                });
            }
            UiEvent::ToolEnd {
                id,
                ok,
                output: out,
                ..
            } => {
                for it in self.items.iter_mut().rev() {
                    if let Item::Tool {
                        id: i,
                        state,
                        output,
                        ..
                    } = it
                        && *i == id
                    {
                        *state = if ok { ToolState::Ok } else { ToolState::Failed };
                        *output = out;
                        break;
                    }
                }
            }
            UiEvent::Done { .. } => self.inflight = self.inflight.saturating_sub(1),
            UiEvent::Cancelled => {
                self.inflight = 0;
                self.items.push(Item::Notice("cancelled".into()));
            }
            UiEvent::Error { message } => {
                self.inflight = self.inflight.saturating_sub(1);
                self.items.push(Item::Error(message));
            }
            UiEvent::Notice { message } => {
                if let Some(m) = message.strip_prefix("model: ") {
                    self.model = m.to_owned();
                } else if let Some(s) = message.strip_prefix("session: ") {
                    self.session = s.to_owned();
                }
                self.items.push(Item::Notice(message));
            }
        }
    }

    pub fn on_key(&mut self, key: KeyEvent) -> KeyOutcome {
        if key.kind != KeyEventKind::Press {
            return KeyOutcome::None;
        }
        if self.approval.is_some() {
            return match key.code {
                KeyCode::Char('y' | 'Y') | KeyCode::Enter => KeyOutcome::Approve(true),
                KeyCode::Char('n' | 'N') | KeyCode::Esc => KeyOutcome::Approve(false),
                _ => KeyOutcome::None,
            };
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c') if ctrl => {
                if self.running() {
                    KeyOutcome::Cancel
                } else if self.input.is_empty() {
                    KeyOutcome::Quit
                } else {
                    self.set_input(String::new());
                    KeyOutcome::None
                }
            }
            KeyCode::Char('d') if ctrl && self.input.is_empty() => KeyOutcome::Quit,
            KeyCode::Esc if self.running() => KeyOutcome::Cancel,
            KeyCode::Char('j') if ctrl => {
                self.insert('\n');
                KeyOutcome::None
            }
            KeyCode::Enter => {
                let text = self.input.trim().to_owned();
                if text.is_empty() {
                    return KeyOutcome::None;
                }
                self.history.push(text.clone());
                self.hist_pos = None;
                self.set_input(String::new());
                KeyOutcome::Submit(text)
            }
            KeyCode::Char(c) if !ctrl => {
                self.insert(c);
                KeyOutcome::None
            }
            KeyCode::Backspace => {
                if self.cursor > 0 {
                    let at = self.byte_at(self.cursor - 1);
                    self.input.remove(at);
                    self.cursor -= 1;
                }
                KeyOutcome::None
            }
            KeyCode::Delete => {
                if self.cursor < self.input.chars().count() {
                    let at = self.byte_at(self.cursor);
                    self.input.remove(at);
                }
                KeyOutcome::None
            }
            KeyCode::Left => {
                self.cursor = self.cursor.saturating_sub(1);
                KeyOutcome::None
            }
            KeyCode::Right => {
                self.cursor = (self.cursor + 1).min(self.input.chars().count());
                KeyOutcome::None
            }
            KeyCode::Home => {
                self.cursor = 0;
                KeyOutcome::None
            }
            KeyCode::End => {
                self.cursor = self.input.chars().count();
                KeyOutcome::None
            }
            KeyCode::Up => {
                self.history_step(true);
                KeyOutcome::None
            }
            KeyCode::Down => {
                self.history_step(false);
                KeyOutcome::None
            }
            KeyCode::PageUp => {
                self.scroll += 10;
                KeyOutcome::None
            }
            KeyCode::PageDown => {
                self.scroll = self.scroll.saturating_sub(10);
                KeyOutcome::None
            }
            _ => KeyOutcome::None,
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
        let pos = match (self.hist_pos, older) {
            (None, true) => self.history.len() - 1,
            (Some(0), true) => 0,
            (Some(p), true) => p - 1,
            (Some(p), false) if p + 1 < self.history.len() => p + 1,
            (None, false) => return,
            (Some(_), false) => {
                self.hist_pos = None;
                self.set_input(String::new());
                return;
            }
        };
        self.hist_pos = Some(pos);
        self.set_input(self.history[pos].clone());
    }
}

/// A one-line description of a tool input: the command or the path.
fn summarize_input(raw: &str) -> String {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
        return raw.chars().take(80).collect();
    };
    for key in ["command", "path"] {
        if let Some(s) = v.get(key).and_then(|s| s.as_str()) {
            return s.lines().next().unwrap_or("").chars().take(100).collect();
        }
    }
    raw.chars().take(80).collect()
}

/// Hard-wraps `text` to `width` display columns. Always returns at least one row.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut rows = Vec::new();
    for line in text.split('\n') {
        let mut row = String::new();
        let mut w = 0;
        for c in line.chars() {
            let cw = c.width().unwrap_or(0);
            if w + cw > width {
                rows.push(std::mem::take(&mut row));
                w = 0;
            }
            row.push(c);
            w += cw;
        }
        rows.push(row);
    }
    rows
}

/// Lines of tool output shown under a tool call.
const TOOL_OUTPUT_LINES: usize = 6;

/// The display rows of the conversation, styled, at `width`.
fn conversation_rows(items: &[Item], width: usize) -> Vec<Line<'static>> {
    let mut out: Vec<Line<'static>> = Vec::new();
    for it in items {
        match it {
            Item::User(t) => {
                for r in wrap(&format!("> {t}"), width) {
                    out.push(Line::styled(
                        r,
                        Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD),
                    ));
                }
            }
            Item::Assistant(t) => {
                let mut in_code = false;
                for line in t.split('\n') {
                    let fence = line.trim_start().starts_with("```");
                    if fence {
                        in_code = !in_code;
                    }
                    let style = if fence || in_code {
                        Style::new().fg(Color::Yellow)
                    } else if line.starts_with('#') {
                        Style::new().add_modifier(Modifier::BOLD)
                    } else {
                        Style::new()
                    };
                    for r in wrap(line, width) {
                        out.push(Line::styled(r, style));
                    }
                }
            }
            Item::Tool {
                name,
                summary,
                state,
                output,
                ..
            } => {
                let (mark, color) = match state {
                    ToolState::Running => ("…", Color::DarkGray),
                    ToolState::Ok => ("✓", Color::Green),
                    ToolState::Failed => ("✗", Color::Red),
                };
                let text = format!("{mark} {name} {summary}");
                for r in wrap(&text, width) {
                    out.push(Line::styled(r, Style::new().fg(color)));
                }
                // Output preview: a few lines, indented and dim.
                let lines: Vec<&str> = output.lines().collect();
                for l in lines.iter().take(TOOL_OUTPUT_LINES) {
                    for r in wrap(&format!("  {l}"), width) {
                        out.push(Line::styled(r, Style::new().fg(Color::DarkGray)));
                    }
                }
                if lines.len() > TOOL_OUTPUT_LINES {
                    let more = format!("  … {} more lines", lines.len() - TOOL_OUTPUT_LINES);
                    out.push(Line::styled(more, Style::new().fg(Color::DarkGray)));
                }
            }
            Item::Notice(t) => {
                for r in wrap(t, width) {
                    out.push(Line::styled(
                        r,
                        Style::new()
                            .fg(Color::DarkGray)
                            .add_modifier(Modifier::ITALIC),
                    ));
                }
            }
            Item::Error(t) => {
                for r in wrap(&format!("error: {t}"), width) {
                    out.push(Line::styled(r, Style::new().fg(Color::Red)));
                }
            }
        }
    }
    out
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

pub fn draw(f: &mut Frame, app: &App) {
    let area = f.area();
    let inner_w = usize::from(area.width.saturating_sub(2)).max(1);
    let (input_rows, cur) = input_layout(&app.input, app.cursor, inner_w);
    // The approval box is sized to its prompt (up to 10 rows) so the user can
    // see which tool and input they are approving; the input box caps at 6.
    let approval_rows = app.approval.as_ref().map(|p| wrap(p, inner_w));
    let box_rows = match &approval_rows {
        Some(r) => r.len().min(10),
        None => input_rows.len().min(6),
    };
    let input_h = (box_rows + 2) as u16;
    let [conv, input, status] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(input_h),
        Constraint::Length(1),
    ])
    .areas(area);

    // Conversation: show the last `height` rows, shifted up by `scroll`.
    let rows = conversation_rows(&app.items, usize::from(conv.width).max(1));
    let h = usize::from(conv.height);
    let max_scroll = rows.len().saturating_sub(h);
    let scroll = app.scroll.min(max_scroll);
    let end = rows.len() - scroll;
    let start = end.saturating_sub(h);
    f.render_widget(Paragraph::new(rows[start..end].to_vec()), conv);

    // Input or approval prompt.
    let (title, body): (&str, Vec<Line>) = match &app.approval {
        Some(p) => (
            " approve? [y]es / [n]o ",
            wrap(p, inner_w).into_iter().map(Line::from).collect(),
        ),
        None => (
            " message ",
            input_rows.iter().cloned().map(Line::from).collect(),
        ),
    };
    let visible = usize::from(input.height.saturating_sub(2));
    // Typed text follows the cursor (show the tail); an approval prompt is read
    // from the top.
    let skip = if app.approval.is_some() {
        0
    } else {
        body.len().saturating_sub(visible)
    };
    let block = UiBlock::default().borders(Borders::ALL).title(title);
    f.render_widget(Paragraph::new(body[skip..].to_vec()).block(block), input);
    if app.approval.is_none() {
        let row = cur.0.saturating_sub(skip);
        f.set_cursor_position(Position::new(
            input.x + 1 + cur.1 as u16,
            (input.y + 1 + row as u16).min(input.y + input.height.saturating_sub(2)),
        ));
    }

    let state = match app.inflight {
        0 => "idle".to_owned(),
        1 => "running".to_owned(),
        n => format!("running +{} queued", n - 1),
    };
    let line = Line::from(vec![
        Span::styled(
            format!(" {} ", app.model),
            Style::new().fg(Color::Black).bg(Color::Cyan),
        ),
        Span::raw(format!(
            " session {} · {state} · Esc cancels · /help",
            app.session
        )),
    ]);
    f.render_widget(Paragraph::new(line), Rect { ..status });
}

struct TerminalGuard;

impl TerminalGuard {
    fn enter() -> std::io::Result<Self> {
        crossterm::terminal::enable_raw_mode()?;
        crossterm::execute!(std::io::stdout(), crossterm::terminal::EnterAlternateScreen)?;
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = crossterm::execute!(std::io::stdout(), crossterm::terminal::LeaveAlternateScreen);
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

/// Runs the interactive UI until the user quits.
pub async fn run(
    mut svc: Service,
    mut approvals: mpsc::UnboundedReceiver<ApprovalRequest>,
    model: String,
    session: String,
    initial_prompt: Option<String>,
    prompts_dir: Option<PathBuf>,
    session_root: PathBuf,
) -> std::io::Result<()> {
    let _guard = TerminalGuard::enter()?;
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = crossterm::execute!(std::io::stdout(), crossterm::terminal::LeaveAlternateScreen);
        let _ = crossterm::terminal::disable_raw_mode();
        prev(info);
    }));
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(std::io::stdout()))?;
    let mut app = App::new(model, session);
    let mut keys = EventStream::new();
    let mut pending_reply: Option<tokio::sync::oneshot::Sender<bool>> = None;

    if let Some(p) = initial_prompt {
        app.push_user(p.clone());
        let _ = svc.commands.send(Command::Prompt(p));
    }

    while !app.quit {
        terminal.draw(|f| draw(f, &app))?;
        tokio::select! {
            Some(Ok(ev)) = keys.next() => {
                let Event::Key(key) = ev else { continue };
                match app.on_key(key) {
                    KeyOutcome::None => {}
                    KeyOutcome::Quit => app.quit = true,
                    KeyOutcome::Cancel => svc.cancel.notify_one(),
                    KeyOutcome::Approve(yes) => {
                        app.approval = None;
                        if let Some(r) = pending_reply.take() { let _ = r.send(yes); }
                    }
                    KeyOutcome::Submit(line) => match commands::parse(&line, prompts_dir.as_deref()) {
                        Action::Prompt(p) => {
                            app.push_user(p.clone());
                            let _ = svc.commands.send(Command::Prompt(p));
                        }
                        Action::Quit => app.quit = true,
                        Action::Compact => {
                            let _ = svc.commands.send(Command::Compact);
                        }
                        Action::Fork => {
                            let _ = svc.commands.send(Command::Fork);
                        }
                        Action::NewSession => { let _ = svc.commands.send(Command::NewSession); }
                        Action::SwitchModel(m) => { let _ = svc.commands.send(Command::SwitchModel(m)); }
                        Action::Resume(id) => { let _ = svc.commands.send(Command::Resume(id)); }
                        Action::ListSessions => {
                            let list = sessions::list(&session_root);
                            if list.is_empty() {
                                app.notice("no saved sessions");
                            } else {
                                app.notice(format!("sessions:\n{}", sessions::tree(&list).join("\n")));
                            }
                        }
                        Action::Help => app.notice(commands::HELP),
                        Action::Message(m) => app.notice(m),
                    },
                }
            }
            Some(ev) = svc.events.recv() => app.apply_event(ev),
            Some(req) = approvals.recv(), if app.approval.is_none() => {
                pending_reply = Some(req.reply);
                app.approval = Some(req.prompt);
            }
        }
    }
    svc.cancel.notify_one();
    let _ = svc.commands.send(Command::Shutdown);
    let _ = svc.task.await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(app.input.is_empty());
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
    fn ctrl_c_cancels_then_clears_then_quits() {
        let mut app = App::new("m".into(), "s".into());
        app.push_user("work".into());
        assert_eq!(app.on_key(ctrl('c')), KeyOutcome::Cancel);
        app.apply_event(UiEvent::Cancelled);
        type_str(&mut app, "x");
        assert_eq!(app.on_key(ctrl('c')), KeyOutcome::None);
        assert!(app.input.is_empty());
        assert_eq!(app.on_key(ctrl('c')), KeyOutcome::Quit);
    }

    #[test]
    fn events_build_the_conversation() {
        let mut app = App::new("m".into(), "s".into());
        app.push_user("hi".into());
        app.apply_event(UiEvent::Text { text: "Hel".into() });
        app.apply_event(UiEvent::Text { text: "lo".into() });
        app.apply_event(UiEvent::ToolStart {
            id: "1".into(),
            name: "shell".into(),
            input: r#"{"command":"ls"}"#.into(),
        });
        app.apply_event(UiEvent::ToolEnd {
            id: "1".into(),
            name: "shell".into(),
            ok: true,
            output: "a\nb".into(),
        });
        app.apply_event(UiEvent::Done {
            stop_reason: "EndTurn".into(),
        });
        assert_eq!(app.items[1], Item::Assistant("Hello".into()));
        assert!(
            matches!(&app.items[2], Item::Tool { summary, state: ToolState::Ok, .. } if summary == "ls")
        );
        assert!(!app.running());
        assert!(matches!(&app.items[2], Item::Tool { output, .. } if output == "a\nb"));
    }

    #[test]
    fn tool_output_is_previewed_and_truncated() {
        let mut app = App::new("m".into(), "s".into());
        app.apply_event(UiEvent::ToolStart {
            id: "1".into(),
            name: "shell".into(),
            input: "{}".into(),
        });
        let out = (0..10)
            .map(|i| format!("row{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        app.apply_event(UiEvent::ToolEnd {
            id: "1".into(),
            name: "shell".into(),
            ok: true,
            output: out,
        });
        let s = screen(&app, 40, 14);
        assert!(s.contains("row0") && s.contains("row5"), "{s}");
        assert!(!s.contains("row6"), "{s}");
        assert!(s.contains("4 more lines"), "{s}");
    }

    #[test]
    fn approval_keys() {
        let mut app = App::new("m".into(), "s".into());
        app.approval = Some("run ls?".into());
        assert_eq!(app.on_key(key(KeyCode::Char('x'))), KeyOutcome::None);
        assert_eq!(
            app.on_key(key(KeyCode::Char('y'))),
            KeyOutcome::Approve(true)
        );
        assert_eq!(app.on_key(key(KeyCode::Esc)), KeyOutcome::Approve(false));
    }

    #[test]
    fn renders_conversation_input_and_status() {
        let mut app = App::new("anthropic/x".into(), "abcd1234".into());
        app.push_user("hi there".into());
        app.apply_event(UiEvent::Text {
            text: "hello back".into(),
        });
        type_str(&mut app, "next");
        let s = screen(&app, 50, 10);
        assert!(s.contains("> hi there"), "{s}");
        assert!(s.contains("hello back"), "{s}");
        assert!(s.contains("next"), "{s}");
        assert!(s.contains("anthropic/x"), "{s}");
        assert!(s.contains("session abcd1234"), "{s}");
        assert!(s.contains("running"), "{s}");
    }

    #[test]
    fn approval_box_shows_the_whole_prompt() {
        let mut app = App::new("m".into(), "s".into());
        app.approval = Some("Approve \"edit\"?\n  Input: {\"path\":\"/a/b.rs\"}".into());
        let s = screen(&app, 80, 24);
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
    fn long_conversation_shows_the_tail_and_scrolls() {
        let mut app = App::new("m".into(), "s".into());
        for i in 0..40 {
            app.apply_event(UiEvent::Notice {
                message: format!("line {i}"),
            });
        }
        assert!(screen(&app, 40, 10).contains("line 39"));
        app.scroll = 1000;
        let s = screen(&app, 40, 10);
        assert!(s.contains("line 0"), "{s}");
        assert!(!s.contains("line 39"), "{s}");
    }

    #[test]
    fn wrap_respects_width_and_wide_chars() {
        assert_eq!(wrap("abcdef", 4), ["abcd", "ef"]);
        assert_eq!(wrap("日本語", 4), ["日本", "語"]);
        assert_eq!(wrap("", 4), [""]);
        assert_eq!(wrap("a\nb", 4), ["a", "b"]);
    }
}

#[cfg(test)]
mod layout_dump {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    /// Prints a realistic screen. Run: cargo test layout_dump -- --nocapture --ignored
    #[test]
    #[ignore = "visual inspection aid"]
    fn print_screen() {
        let mut app = App::new("anthropic/claude-opus-5-5".into(), "a418a51d".into());
        app.push_user("fix the failing test in src/lib.rs".into());
        app.apply_event(UiEvent::Text { text: "I'll look at the test first.\n\n## Plan\n1. read the file\n2. fix `add`\n\n```rust\npub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n```\n".into() });
        app.apply_event(UiEvent::ToolStart {
            id: "1".into(),
            name: "shell".into(),
            input: r#"{"command":"cargo test"}"#.into(),
        });
        app.apply_event(UiEvent::ToolEnd { id: "1".into(), name: "shell".into(), ok: false, output: "running 1 test\ntest adds ... FAILED\n\nfailures:\n  left: -1\n  right: 5\n\ntest result: FAILED\nextra line".into() });
        app.apply_event(UiEvent::ToolStart {
            id: "2".into(),
            name: "edit".into(),
            input: r#"{"path":"/work/src/lib.rs"}"#.into(),
        });
        app.approval = Some("Approve \"edit\"?\n  Input: {\"path\":\"/work/src/lib.rs\",\"old_str\":\"a - b\",\"new_str\":\"a + b\"}".into());
        for (w, h) in [(80u16, 24u16), (50, 16)] {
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
