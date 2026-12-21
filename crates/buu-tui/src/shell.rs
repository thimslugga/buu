//! The terminal panel: a shell in a pseudo-terminal, drawn in the lower part of the
//! conversation. The shell belongs to the user. It runs with the rights of the user and
//! outside the sandbox, the approvals and the `protect` list.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Clear};
use tokio::sync::Notify;

use crate::termkey::{self, Binding};
use crate::theme::Theme;

/// A terminal with fewer rows than this gives the whole conversation area to the panel.
const SMALL_SCREEN: u16 = 24;

/// The panel and the shell behind it.
pub struct Shell {
    /// False when the configuration turns the feature off.
    pub enabled: bool,
    pub binding: Binding,
    /// The text of the binding, for the hint.
    pub label: String,
    /// The program that `toggle` starts.
    pub program: (String, Vec<String>),
    /// The directory of the shell.
    pub cwd: PathBuf,
    term: Option<buu_term::Terminal>,
    open: bool,
    /// Output came while the panel was hidden.
    pub unread: bool,
    /// Wakes the event loop when the shell prints.
    pub wake: Arc<Notify>,
    /// The size of the screen area at the last draw: rows and columns.
    want: Cell<(u16, u16)>,
}

impl Default for Shell {
    fn default() -> Self {
        let program = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "sh".into());
        Self {
            enabled: true,
            binding: Binding {
                code: KeyCode::Char('t'),
                modifiers: KeyModifiers::CONTROL,
            },
            label: "ctrl-t".into(),
            program: (program, Vec::new()),
            cwd: PathBuf::new(),
            term: None,
            open: false,
            unread: false,
            wake: Arc::new(Notify::new()),
            want: Cell::new((24, 80)),
        }
    }
}

/// Splits the conversation area: what stays for the conversation, and the panel.
pub fn split(conv: Rect, screen_rows: u16) -> (Rect, Rect) {
    if screen_rows < SMALL_SCREEN {
        return (Rect { height: 0, ..conv }, conv);
    }
    let panel_h = (conv.height / 10 * 6).max(3).min(conv.height);
    let top = Rect {
        height: conv.height - panel_h,
        ..conv
    };
    let panel = Rect {
        y: conv.y + top.height,
        height: panel_h,
        ..conv
    };
    (top, panel)
}

impl Shell {
    /// Sets the key and the directory. `key` is the text of `binding`, and `None` turns the
    /// panel off.
    pub fn configure(&mut self, binding: Option<Binding>, key: Option<&str>, cwd: &Path) {
        self.enabled = binding.is_some();
        if let (Some(binding), Some(key)) = (binding, key) {
            self.binding = binding;
            self.label = key.trim().to_lowercase();
        }
        cwd.clone_into(&mut self.cwd);
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Shows the panel, or hides it. The first show starts the shell, and so does a show
    /// after the shell ended.
    ///
    /// # Errors
    ///
    /// Returns the reason when the shell cannot start.
    pub fn toggle(&mut self) -> Result<(), String> {
        if self.open {
            self.open = false;
            return Ok(());
        }
        if self.term.is_none() {
            let (rows, cols) = self.want.get();
            let wake = self.wake.clone();
            let args: Vec<&str> = self.program.1.iter().map(String::as_str).collect();
            let term = buu_term::Terminal::spawn(
                &self.program.0,
                &args,
                &self.cwd,
                (rows, cols),
                move || wake.notify_one(),
            )
            .map_err(|e| format!("terminal: {e}"))?;
            self.term = Some(term);
        }
        self.open = true;
        self.unread = false;
        Ok(())
    }

    /// After a draw: gives the shell the size of the panel, and keeps the unread mark
    /// and the end of the shell. Returns a notice when the shell has ended.
    pub fn sync(&mut self) -> Option<String> {
        let term = self.term.as_mut()?;
        let (rows, cols) = self.want.get();
        let size = term.screen(|s| {
            let (r, c) = s.size();
            (r.get(), c.get())
        });
        if size != (rows, cols) {
            let _ = term.resize(rows, cols);
        }
        if term.take_unread() && !self.open {
            self.unread = true;
        }
        if term.exited() {
            self.term = None;
            self.open = false;
            return Some("terminal: the shell ended".into());
        }
        None
    }

    /// A key while the panel is open. The toggle key hides the panel, Shift-PageUp and
    /// Shift-PageDown scroll, and any other key goes to the shell.
    pub fn key(&mut self, key: KeyEvent) {
        if self.binding.matches(&key) {
            self.open = false;
            return;
        }
        let Some(term) = self.term.as_mut() else {
            return;
        };
        let page = isize::try_from(self.want.get().0.saturating_sub(1)).map_or(1, |p| p.max(1));
        if key.modifiers == KeyModifiers::SHIFT {
            match key.code {
                KeyCode::PageUp => return term.scroll(page),
                KeyCode::PageDown => return term.scroll(-page),
                _ => {}
            }
        }
        let app_cursor = term.screen(vt100::Screen::application_cursor);
        if let Some(bytes) = termkey::encode(key, app_cursor) {
            // A key that came while the view was scrolled back shows the live screen.
            term.scroll(isize::MIN);
            let _ = term.write(&bytes);
        }
    }

    /// Pasted text, as a bracketed paste when the shell asked for that.
    pub fn paste(&mut self, text: &str) {
        let Some(term) = self.term.as_mut() else {
            return;
        };
        let bracketed = term.screen(vt100::Screen::bracketed_paste);
        let data = if bracketed {
            format!("\x1b[200~{text}\x1b[201~")
        } else {
            text.replace("\r\n", "\r").replace('\n', "\r")
        };
        let _ = term.write(data.as_bytes());
    }

    /// Draws the panel in `area` and puts the cursor of the shell on the screen.
    pub fn draw(&self, f: &mut Frame, area: Rect, t: &Theme) {
        let Some(term) = &self.term else { return };
        let title = format!(" terminal · {} hides · shift-pgup scrolls ", self.label);
        let block = Block::bordered()
            .border_style(Style::new().fg(t.accent))
            .title_top(title);
        let inner = block.inner(area);
        f.render_widget(Clear, area);
        f.render_widget(block, area);
        self.want.set((inner.height.max(1), inner.width.max(1)));
        let cursor = term.screen(|s| {
            let buf = f.buffer_mut();
            for row in 0..inner.height {
                for col in 0..inner.width {
                    let Some(cell) = s.cell(row, col) else {
                        continue;
                    };
                    if cell.is_wide_continuation() {
                        continue;
                    }
                    let target = &mut buf[(inner.x + col, inner.y + row)];
                    let text = cell.contents();
                    target.set_symbol(if text.is_empty() { " " } else { text });
                    target.set_style(cell_style(cell));
                }
            }
            (s.scrollback() == 0 && !s.hide_cursor()).then(|| s.cursor_position())
        });
        if let Some((row, col)) = cursor
            && row < inner.height
            && col < inner.width
        {
            f.set_cursor_position(Position::new(inner.x + col, inner.y + row));
        }
    }
}

fn color(c: vt100::Color) -> Color {
    match c {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(n) => Color::Indexed(n),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

fn cell_style(cell: &vt100::Cell) -> Style {
    let mut style = Style::new()
        .fg(color(cell.fgcolor()))
        .bg(color(cell.bgcolor()));
    for (on, modifier) in [
        (cell.bold(), Modifier::BOLD),
        (cell.dim(), Modifier::DIM),
        (cell.italic(), Modifier::ITALIC),
        (cell.underline(), Modifier::UNDERLINED),
        (cell.inverse(), Modifier::REVERSED),
    ] {
        if on {
            style = style.add_modifier(modifier);
        }
    }
    style
}
