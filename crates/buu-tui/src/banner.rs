//! The banner at the start of a session: the mascot in color, with the version, the model
//! and the project beside it.
//!
//! The picture is `banner.ans`, text with 24-bit color codes. This command made it from
//! `docs/images/buu.png` after the beige background was made transparent:
//!
//! ```text
//! chafa --format=symbols --symbols=half --colors=full --size=32x16 --stretch \
//!       --dither=none --animate=off mask.png > crates/buu-tui/src/banner.ans
//! ```

use std::cell::Cell;
use std::sync::OnceLock;

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use crate::text::{clip, width};
use crate::theme::Theme;

const PICTURE: &str = include_str!("banner.ans");

/// Columns of the picture.
pub const PICTURE_W: usize = 32;
/// Rows of the picture.
pub const PICTURE_H: usize = 16;
/// Blank columns between the picture and the text.
const GAP: usize = 3;
/// The smallest area that has the picture: columns and rows.
const FULL_AREA: (u16, u16) = (72, 18);
/// The smallest area that has the letters.
const LETTERS_AREA: (u16, u16) = (40, 12);

/// The word `buu` in the standard font of `figlet`.
const LETTERS: [&str; 5] = [
    " _",
    "| |__  _   _ _   _",
    "| '_ \\| | | | | | |",
    "| |_) | |_| | |_| |",
    "|_.__/ \\__,_|\\__,_|",
];

/// What the banner says. The UI takes it when the banner is made, and it does not follow
/// a later change of the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BannerInfo {
    pub version: String,
    pub model: String,
    pub project: String,
    pub branch: Option<String>,
    /// The agent profile, if the session has one.
    pub agent: Option<String>,
}

/// How much of the banner fits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// The picture, with the text on its right.
    Picture,
    /// The word `buu` in letters, with the text on its right.
    Letters,
    /// One line: `buu 0.1.0`.
    Line,
}

/// The form for an area of `cols` by `rows` cells. The picture needs 24-bit color: the
/// `default` theme uses the 16 colors of the terminal.
pub fn form_for(cols: u16, rows: u16, truecolor: bool) -> Form {
    if truecolor && cols >= FULL_AREA.0 && rows >= FULL_AREA.1 {
        Form::Picture
    } else if cols >= LETTERS_AREA.0 && rows >= LETTERS_AREA.1 {
        Form::Letters
    } else {
        Form::Line
    }
}

/// What the UI knows about the banner.
#[derive(Debug, Default)]
pub struct BannerState {
    /// A new session starts with a banner.
    pub enabled: bool,
    /// The terminal shows 24-bit color.
    pub truecolor: bool,
    pub version: String,
    /// The size of the area of the last draw, for the form.
    pub area: Cell<(u16, u16)>,
}

impl BannerState {
    /// The form for the size of the last draw. The input box takes the last rows.
    pub fn form(&self) -> Form {
        let (cols, rows) = self.area.get();
        form_for(cols, rows.saturating_sub(INPUT_ROWS), self.truecolor)
    }
}

/// Rows below the conversation that the form does not count.
const INPUT_ROWS: u16 = 3;

/// True when the environment says that the terminal shows 24-bit color.
pub fn truecolor_from_env() -> bool {
    std::env::var("COLORTERM").is_ok_and(|v| matches!(v.as_str(), "truecolor" | "24bit"))
}

/// The rows of the banner for `form`, at most `max_width` cells wide.
pub fn lines(info: &BannerInfo, form: Form, max_width: usize, theme: &Theme) -> Vec<Line<'static>> {
    let title = Style::new().fg(theme.accent).add_modifier(Modifier::BOLD);
    let name = format!("buu {}", info.version);
    if form == Form::Line {
        return vec![Line::styled(clip(&name, max_width), title)];
    }
    let text = text_rows(info, &name, theme);
    let (art, art_w): (Vec<Vec<Span<'static>>>, usize) = if form == Form::Picture {
        (picture().to_vec(), PICTURE_W)
    } else {
        let accent = Style::new().fg(theme.accent);
        let rows = LETTERS
            .iter()
            .map(|l| vec![Span::styled((*l).to_owned(), accent)])
            .collect();
        (rows, LETTERS.iter().map(|l| width(l)).max().unwrap_or(0))
    };
    let rows = art.len().max(text.len());
    // The text is centered on the height of the art.
    let top = rows.saturating_sub(text.len()) / 2;
    (0..rows)
        .map(|r| {
            let mut spans = art.get(r).cloned().unwrap_or_default();
            let used: usize = spans.iter().map(|s| width(&s.content)).sum();
            spans.push(Span::raw(" ".repeat(art_w.saturating_sub(used) + GAP)));
            if let Some(t) = r.checked_sub(top).and_then(|i| text.get(i)) {
                let room = max_width.saturating_sub(art_w + GAP);
                spans.extend(clip_spans(t, room));
            }
            Line::from(spans)
        })
        .collect()
}

fn clip_spans(spans: &[Span<'static>], max: usize) -> Vec<Span<'static>> {
    crate::text::clip_spans(spans.to_vec(), max)
}

/// The text beside the art: the name, then one row for each fact, then the hint.
fn text_rows(info: &BannerInfo, name: &str, theme: &Theme) -> Vec<Vec<Span<'static>>> {
    let dim = Style::new().fg(theme.dim);
    let text = Style::new().fg(theme.text);
    let fact = |label: &str, value: String| {
        vec![
            Span::styled(format!("{label:<9}"), dim),
            Span::styled(value, text),
        ]
    };
    let project = match &info.branch {
        Some(branch) => format!("{} ({branch})", info.project),
        None => info.project.clone(),
    };
    let mut rows = vec![
        vec![Span::styled(
            name.to_owned(),
            Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
        )],
        vec![],
        fact("model", info.model.clone()),
        fact("project", project),
    ];
    if let Some(agent) = &info.agent {
        rows.push(fact("agent", agent.clone()));
    }
    rows.push(vec![]);
    rows.push(vec![Span::styled(
        "/help lists the commands. Ctrl-D quits.".to_owned(),
        dim,
    )]);
    rows
}

/// The picture, parsed once.
fn picture() -> &'static [Vec<Span<'static>>] {
    static ROWS: OnceLock<Vec<Vec<Span<'static>>>> = OnceLock::new();
    ROWS.get_or_init(|| parse_ansi(PICTURE))
}

/// Reads text with SGR color codes into rows of styled spans. It understands `0`, `7`, `27`,
/// `39`, `49` and the 24-bit forms `38;2;R;G;B` and `48;2;R;G;B`, and it skips any other code.
pub fn parse_ansi(text: &str) -> Vec<Vec<Span<'static>>> {
    text.lines()
        .map(parse_line)
        .filter(|r| !r.is_empty())
        .collect()
}

fn parse_line(line: &str) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let (mut style, mut run) = (Style::default(), String::new());
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\x1b' {
            run.push(ch);
            continue;
        }
        // `ESC [`, the parameters, and one final byte.
        if chars.next_if_eq(&'[').is_none() {
            continue;
        }
        let mut params = String::new();
        let mut last = ' ';
        for c in chars.by_ref() {
            if ('@'..='~').contains(&c) {
                last = c;
                break;
            }
            params.push(c);
        }
        if last == 'm' {
            if !run.is_empty() {
                spans.push(Span::styled(std::mem::take(&mut run), style));
            }
            apply_sgr(&params, &mut style);
        }
    }
    if !run.is_empty() {
        spans.push(Span::styled(run, style));
    }
    spans
}

fn apply_sgr(params: &str, style: &mut Style) {
    let codes: Vec<u8> = params.split(';').filter_map(|p| p.parse().ok()).collect();
    let mut i = 0;
    while i < codes.len() {
        match (codes[i], codes.get(i + 1)) {
            (0, _) => *style = Style::default(),
            (7, _) => *style = style.add_modifier(Modifier::REVERSED),
            (27, _) => *style = style.remove_modifier(Modifier::REVERSED),
            (39, _) => style.fg = None,
            (49, _) => style.bg = None,
            (38 | 48, Some(2)) if i + 4 < codes.len() => {
                let color = Color::Rgb(codes[i + 2], codes[i + 3], codes[i + 4]);
                if codes[i] == 38 {
                    style.fg = Some(color);
                } else {
                    style.bg = Some(color);
                }
                i += 4;
            }
            _ => {}
        }
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> BannerInfo {
        BannerInfo {
            version: "0.1.0".into(),
            model: "anthropic/claude-opus-5-5".into(),
            project: "buu".into(),
            branch: Some("main".into()),
            agent: Some("planner".into()),
        }
    }

    fn plain(lines: &[Line<'_>]) -> String {
        lines
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn line_width(line: &Line<'_>) -> usize {
        line.spans.iter().map(|s| width(&s.content)).sum()
    }

    fn has_rgb(lines: &[Line<'_>]) -> bool {
        lines
            .iter()
            .flat_map(|l| &l.spans)
            .any(|s| matches!(s.style.fg, Some(Color::Rgb(..))))
    }

    #[test]
    fn the_picture_is_sixteen_rows_of_thirty_two_cells_in_24_bit_color() {
        let rows = picture();
        assert_eq!(rows.len(), PICTURE_H);
        for row in rows {
            let cells: usize = row.iter().map(|s| width(&s.content)).sum();
            assert_eq!(cells, PICTURE_W);
        }
        assert!(
            rows.iter()
                .flatten()
                .any(|s| matches!(s.style.fg, Some(Color::Rgb(..))))
        );
        // The text of the picture has no code that the parser left in.
        assert!(rows.iter().flatten().all(|s| !s.content.contains('\u{1b}')));
    }

    #[test]
    fn color_codes_are_read_and_other_codes_are_skipped() {
        let rows = parse_ansi("\u{1b}[?25l\u{1b}[38;2;1;2;3;48;2;4;5;6mab\u{1b}[0m c\u{1b}[39md\n");
        let spans = &rows[0];
        assert_eq!(spans[0].content, "ab");
        assert_eq!(spans[0].style.fg, Some(Color::Rgb(1, 2, 3)));
        assert_eq!(spans[0].style.bg, Some(Color::Rgb(4, 5, 6)));
        assert_eq!(spans[1].content, " c");
        assert_eq!(spans[1].style, Style::default());
        assert_eq!(spans[2].content, "d");
    }

    #[test]
    fn reverse_video_is_read_and_cleared_by_27_and_by_0() {
        let rows = parse_ansi("\u{1b}[7m\u{1b}[38;2;1;2;3mab\u{1b}[27mc\u{1b}[7md\u{1b}[0me\n");
        let spans = &rows[0];
        assert_eq!(spans[0].content, "ab");
        assert!(spans[0].style.add_modifier.contains(Modifier::REVERSED));
        assert_eq!(spans[0].style.fg, Some(Color::Rgb(1, 2, 3)));
        assert_eq!(spans[1].content, "c");
        assert!(!spans[1].style.add_modifier.contains(Modifier::REVERSED));
        assert!(spans[2].style.add_modifier.contains(Modifier::REVERSED));
        assert_eq!(spans[3].content, "e");
        assert_eq!(spans[3].style, Style::default());
    }

    #[test]
    fn every_reverse_video_code_of_the_picture_reaches_a_cell() {
        let reversed: usize = picture()
            .iter()
            .flatten()
            .filter(|s| s.style.add_modifier.contains(Modifier::REVERSED))
            .count();
        let codes = PICTURE.matches("\u{1b}[7m").count();
        assert!(codes > 0);
        assert!(
            reversed >= codes,
            "{reversed} reversed spans for {codes} codes"
        );
    }

    #[test]
    fn the_form_follows_the_size_and_the_color() {
        assert_eq!(form_for(80, 20, true), Form::Picture);
        assert_eq!(form_for(80, 20, false), Form::Letters);
        assert_eq!(form_for(71, 20, true), Form::Letters);
        assert_eq!(form_for(80, 17, true), Form::Letters);
        assert_eq!(form_for(60, 14, true), Form::Letters);
        assert_eq!(form_for(39, 14, true), Form::Line);
        assert_eq!(form_for(60, 11, true), Form::Line);
        assert_eq!(form_for(30, 5, true), Form::Line);
    }

    #[test]
    fn the_picture_form_has_the_picture_and_the_facts() {
        let lines = lines(&info(), Form::Picture, 80, &Theme::default());
        assert_eq!(lines.len(), PICTURE_H);
        assert!(has_rgb(&lines));
        let text = plain(&lines);
        for want in [
            "buu 0.1.0",
            "model    anthropic/claude-opus-5-5",
            "project  buu (main)",
            "agent    planner",
            "/help lists the commands. Ctrl-D quits.",
        ] {
            assert!(text.contains(want), "{want}\n{text}");
        }
    }

    #[test]
    fn the_letters_form_has_the_five_rows_of_letters_and_no_picture() {
        let lines = lines(&info(), Form::Letters, 60, &Theme::default());
        let text = plain(&lines);
        assert!(text.contains("|_.__/ \\__,_|\\__,_|"), "{text}");
        assert!(!has_rgb(&lines));
        assert!(lines.len() <= 8, "{} rows", lines.len());
    }

    #[test]
    fn the_line_form_is_one_line() {
        let lines = lines(&info(), Form::Line, 30, &Theme::default());
        assert_eq!(plain(&lines), "buu 0.1.0");
    }

    #[test]
    fn no_form_is_wider_than_its_width() {
        // Each form is wider than its smallest area only when the form choice allows it.
        for (form, widths) in [
            (Form::Picture, vec![72, 80, 120]),
            (Form::Letters, vec![40, 60, 120]),
            (Form::Line, vec![1, 5, 9, 40]),
        ] {
            for max in widths {
                for line in lines(&info(), form, max, &Theme::default()) {
                    assert!(line_width(&line) <= max, "{form:?} at {max}");
                }
            }
        }
    }

    #[test]
    fn without_a_profile_or_a_branch_those_parts_are_left_out() {
        let bare = BannerInfo {
            agent: None,
            branch: None,
            ..info()
        };
        let text = plain(&lines(&bare, Form::Picture, 80, &Theme::default()));
        assert!(!text.contains("agent"));
        assert!(text.contains("project  buu") && !text.contains('('));
    }
}
