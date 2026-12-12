//! A list overlay: header rows and entry rows in a box, with a cursor, a filter and a
//! scroll. It does not know what the entries are. `picker` fills it for `/models`.

use std::cell::Cell;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Padding, Paragraph};

use crate::theme::Theme;
use crate::{num, text};

/// One row of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    /// A title over a group of entries. The cursor skips it.
    Header(String),
    Entry {
        /// What the entry shows, and what Enter returns.
        id: String,
        /// Dim text on the right.
        note: String,
        /// Marks the entry that is in use.
        mark: bool,
        /// The cursor skips an entry that is not enabled.
        enabled: bool,
    },
}

/// What a key press in the overlay leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    None,
    Close,
    /// The `id` of the entry that the user selected.
    Select(String),
}

pub struct Overlay {
    title: &'static str,
    rows: Vec<Row>,
    filter: String,
    /// The `id` of the entry under the cursor.
    cursor: Option<String>,
    /// First row and list height of the last draw, for the scroll and the page keys.
    top: Cell<usize>,
    page: Cell<usize>,
}

/// Widest box, borders included.
const MAX_W: u16 = 76;
const HINT: &str = "↑↓ move · enter select · esc close";

impl Overlay {
    /// The cursor starts on the entry `start`, or on the first one it can be on.
    pub fn new(title: &'static str, rows: Vec<Row>, start: &str) -> Self {
        let mut overlay = Self {
            title,
            rows,
            filter: String::new(),
            cursor: Some(start.to_owned()),
            top: Cell::new(0),
            page: Cell::new(10),
        };
        overlay.fix_cursor();
        overlay
    }

    /// Replaces the rows. The cursor stays on its entry when the new rows have it.
    pub fn set_rows(&mut self, rows: Vec<Row>) {
        self.rows = rows;
        self.fix_cursor();
    }

    /// The `id` of the entry under the cursor.
    pub fn cursor(&self) -> Option<&str> {
        self.cursor.as_deref()
    }

    /// A header always shows. An entry shows when its text has the filter, in any case.
    fn shown(&self, row: &Row) -> bool {
        match row {
            Row::Header(_) => true,
            Row::Entry { id, note, .. } => {
                let filter = self.filter.to_lowercase();
                id.to_lowercase().contains(&filter) || note.to_lowercase().contains(&filter)
            }
        }
    }

    /// The entries the cursor can be on, in order.
    fn choices(&self) -> Vec<&str> {
        self.rows
            .iter()
            .filter(|row| self.shown(row))
            .filter_map(|row| match row {
                Row::Entry {
                    id, enabled: true, ..
                } => Some(id.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Moves a cursor that is on no choice to the first choice.
    fn fix_cursor(&mut self) {
        let choices = self.choices();
        if !self.cursor().is_some_and(|c| choices.contains(&c)) {
            self.cursor = choices.first().map(|c| (*c).to_owned());
        }
    }

    fn step(&mut self, by: isize) {
        let choices = self.choices();
        let at = self
            .cursor()
            .and_then(|c| choices.iter().position(|x| *x == c));
        if let Some(at) = at {
            let to = at.saturating_add_signed(by).min(choices.len() - 1);
            self.cursor = Some(choices[to].to_owned());
        }
    }

    pub fn on_key(&mut self, key: KeyEvent) -> Outcome {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let page = isize::try_from(self.page.get()).unwrap_or(1);
        match key.code {
            KeyCode::Esc => return Outcome::Close,
            KeyCode::Char('c') if ctrl => return Outcome::Close,
            KeyCode::Enter => return self.cursor.clone().map_or(Outcome::None, Outcome::Select),
            KeyCode::Up => self.step(-1),
            KeyCode::Down => self.step(1),
            KeyCode::PageUp => self.step(-page),
            KeyCode::PageDown => self.step(page),
            KeyCode::Backspace => {
                self.filter.pop();
                self.fix_cursor();
            }
            KeyCode::Char(c) if !ctrl => {
                self.filter.push(c);
                self.fix_cursor();
            }
            _ => {}
        }
        Outcome::None
    }

    /// Draws the box in the middle of `area`. A list taller than the box scrolls with
    /// the cursor.
    pub fn draw(&self, f: &mut Frame, area: Rect, t: &Theme) {
        let rows: Vec<&Row> = self.rows.iter().filter(|row| self.shown(row)).collect();
        // The borders, the filter line and the hint line take four rows.
        let w = area.width.min(MAX_W);
        let h = area.height.min(num::cells(rows.len() + 4));
        if w < 6 || h < 3 {
            return;
        }
        let frame = Rect {
            x: area.x + (area.width - w) / 2,
            y: area.y + (area.height - h) / 2,
            width: w,
            height: h,
        };
        let block = Block::bordered()
            .border_style(Style::new().fg(t.accent))
            .padding(Padding::horizontal(1))
            .title_top(format!(" {} ", self.title));
        let inner = block.inner(frame);
        f.render_widget(Clear, frame);
        f.render_widget(block, frame);
        let [filter, list, hint] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(inner);
        let width = usize::from(inner.width);
        let height = usize::from(list.height);
        self.page.set(height.max(1));

        let at = rows.iter().position(
            |row| matches!(row, Row::Entry { id, .. } if Some(id.as_str()) == self.cursor()),
        );
        let mut top = self.top.get().min(rows.len().saturating_sub(height));
        if let Some(at) = at {
            // The header over the cursor stays in view when there is room.
            let first = match at.checked_sub(1) {
                Some(above) if matches!(rows[above], Row::Header(_)) => above,
                _ => at,
            };
            top = top.min(first);
            if at >= top + height {
                top = (at + 1).saturating_sub(height);
            }
        }
        self.top.set(top);
        let lines: Vec<Line> = rows
            .iter()
            .skip(top)
            .take(height)
            .map(|row| self.line(row, width, t))
            .collect();
        f.render_widget(Paragraph::new(lines), list);

        let typed = text::clip(&self.filter, width.saturating_sub(3));
        let end = num::cells(2 + text::width(&typed));
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled("> ", Style::new().fg(t.accent)),
                Span::styled(typed, Style::new().fg(t.text)),
            ])),
            filter,
        );
        f.render_widget(
            Paragraph::new(Line::styled(
                text::clip(HINT, width),
                Style::new().fg(t.dim),
            )),
            hint,
        );
        if filter.height > 0 {
            f.set_cursor_position(Position::new(filter.x + end, filter.y));
        }
    }

    fn line(&self, row: &Row, width: usize, t: &Theme) -> Line<'static> {
        let dim = Style::new().fg(t.dim);
        match row {
            Row::Header(title) => Line::styled(
                text::clip(title, width),
                Style::new().fg(t.text).add_modifier(Modifier::BOLD),
            ),
            Row::Entry {
                id,
                note,
                mark,
                enabled,
            } => {
                let (main, side) = if self.cursor() == Some(id) {
                    let on = Style::new().fg(t.accent).add_modifier(Modifier::REVERSED);
                    (on, on)
                } else if *enabled {
                    (Style::new().fg(t.text), dim)
                } else {
                    (dim, dim)
                };
                let lead = if *mark { "● " } else { "  " };
                let left = text::clip(&format!("{lead}{id}"), width);
                let used = text::width(&left);
                let note = text::clip(note, width.saturating_sub(used + 2));
                let gap = width.saturating_sub(used + text::width(&note));
                Line::from(vec![
                    Span::styled(left, main),
                    Span::styled(" ".repeat(gap), main),
                    Span::styled(note, side),
                ])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyEventKind, KeyEventState};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        }
    }

    fn entry(id: &str, enabled: bool) -> Row {
        Row::Entry {
            id: id.into(),
            note: String::new(),
            mark: false,
            enabled,
        }
    }

    fn sample() -> Vec<Row> {
        vec![
            Row::Header("one".into()),
            entry("a/opus", true),
            entry("a/haiku", true),
            Row::Header("two".into()),
            entry("b/locked", false),
            Row::Header("three".into()),
            entry("c/Opus-big", true),
        ]
    }

    #[test]
    fn the_cursor_starts_on_the_named_entry_or_the_first_choice() {
        assert_eq!(
            Overlay::new("t", sample(), "a/haiku").cursor(),
            Some("a/haiku")
        );
        assert_eq!(Overlay::new("t", sample(), "nope").cursor(), Some("a/opus"));
        assert_eq!(
            Overlay::new("t", sample(), "b/locked").cursor(),
            Some("a/opus")
        );
        assert_eq!(Overlay::new("t", vec![], "x").cursor(), None);
    }

    #[test]
    fn the_cursor_skips_headers_and_locked_entries_and_stops_at_the_ends() {
        let mut o = Overlay::new("t", sample(), "a/opus");
        o.on_key(key(KeyCode::Up));
        assert_eq!(o.cursor(), Some("a/opus"));
        o.on_key(key(KeyCode::Down));
        o.on_key(key(KeyCode::Down));
        assert_eq!(o.cursor(), Some("c/Opus-big"));
        o.on_key(key(KeyCode::Down));
        assert_eq!(o.cursor(), Some("c/Opus-big"));
        o.on_key(key(KeyCode::PageUp));
        assert_eq!(o.cursor(), Some("a/opus"));
    }

    #[test]
    fn the_filter_matches_in_any_case_and_backspace_widens_it() {
        let mut o = Overlay::new("t", sample(), "a/haiku");
        for c in "OPUS".chars() {
            o.on_key(key(KeyCode::Char(c)));
        }
        assert_eq!(o.choices(), ["a/opus", "c/Opus-big"]);
        // The cursor was on an entry that the filter hides.
        assert_eq!(o.cursor(), Some("a/opus"));
        o.on_key(key(KeyCode::Char('-')));
        assert_eq!(o.choices(), ["c/Opus-big"]);
        o.on_key(key(KeyCode::Char('x')));
        assert_eq!(o.cursor(), None);
        assert_eq!(o.on_key(key(KeyCode::Enter)), Outcome::None);
        o.on_key(key(KeyCode::Backspace));
        assert_eq!(
            o.on_key(key(KeyCode::Enter)),
            Outcome::Select("c/Opus-big".into())
        );
    }

    #[test]
    fn new_rows_keep_the_cursor_on_its_entry() {
        let mut o = Overlay::new("t", sample(), "a/haiku");
        o.set_rows(vec![entry("z/new", true), entry("a/haiku", true)]);
        assert_eq!(o.cursor(), Some("a/haiku"));
        o.set_rows(vec![entry("z/new", true)]);
        assert_eq!(o.cursor(), Some("z/new"));
    }

    #[test]
    fn esc_and_ctrl_c_close() {
        let mut o = Overlay::new("t", sample(), "a/opus");
        assert_eq!(o.on_key(key(KeyCode::Esc)), Outcome::Close);
        let ctrl_c = KeyEvent {
            modifiers: KeyModifiers::CONTROL,
            ..key(KeyCode::Char('c'))
        };
        assert_eq!(o.on_key(ctrl_c), Outcome::Close);
    }
}
