//! The panel of a side question (`/btw`): the question, and the answer when it arrives.
//! The text is not part of the conversation. Esc closes the panel.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Padding, Paragraph};

use crate::theme::Theme;
use crate::{num, text};

const MAX_W: u16 = 80;
const HINT: &str = "Esc closes";

/// A side question and what the panel shows for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Aside {
    Thinking { question: String },
    Answer { question: String, text: String },
    Failed { question: String, error: String },
}

impl Aside {
    pub fn question(&self) -> &str {
        match self {
            Self::Thinking { question }
            | Self::Answer { question, .. }
            | Self::Failed { question, .. } => question,
        }
    }

    /// Draws the panel in the middle of `area`. An answer taller than the panel is cut
    /// at the last row, with an ellipsis.
    pub fn draw(&self, f: &mut Frame, area: Rect, t: &Theme) {
        let w = area.width.min(MAX_W);
        if w < 12 || area.height < 5 {
            return;
        }
        let inner_w = usize::from(w.saturating_sub(4)).max(1);
        let mut rows: Vec<Line> = text::wrap(self.question(), inner_w)
            .into_iter()
            .map(|r| Line::styled(r, Style::new().fg(t.dim).add_modifier(Modifier::BOLD)))
            .collect();
        rows.push(Line::raw(""));
        let (body, style) = match self {
            Self::Thinking { .. } => ("thinking".to_owned(), Style::new().fg(t.dim)),
            Self::Answer { text, .. } => (text.clone(), Style::new().fg(t.text)),
            Self::Failed { error, .. } => (error.clone(), Style::new().fg(t.err)),
        };
        rows.extend(
            text::wrap(&body, inner_w)
                .into_iter()
                .map(|r| Line::styled(r, style)),
        );
        // The borders and the hint line take three rows.
        let room = usize::from(area.height.saturating_sub(3));
        if rows.len() > room {
            rows.truncate(room.saturating_sub(1));
            rows.push(Line::styled("...", Style::new().fg(t.dim)));
        }
        rows.push(Line::styled(HINT, Style::new().fg(t.dim)));
        let h = num::cells(rows.len() + 2);
        let frame = Rect {
            x: area.x + (area.width - w) / 2,
            y: area.y + (area.height - h) / 2,
            width: w,
            height: h,
        };
        let block = Block::bordered()
            .border_style(Style::new().fg(t.accent))
            .padding(Padding::horizontal(1))
            .title_top(" btw ");
        f.render_widget(Clear, frame);
        f.render_widget(Paragraph::new(rows).block(block), frame);
    }
}
