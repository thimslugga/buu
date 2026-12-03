//! The sidebar: session state, context use, token speed, cache hits, and the MCP
//! servers and skills in use.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Padding, Paragraph};

use super::num::ratio;
use super::text::{clip, width};
use super::theme::Theme;
use super::{App, Stats};

/// Columns the sidebar takes of a terminal `total` columns wide. 0 hides it.
pub fn width_for(total: u16) -> u16 {
    if total < 90 {
        return 0;
    }
    (total * 28 / 100).clamp(36, 44)
}

/// A token count as `812`, `27.6k`, `272k` or `1.2M`.
pub fn fmt_tokens(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        1000..100_000 => format!("{:.1}k", ratio(n, 1000)),
        100_000..1_000_000 => format!("{}k", n / 1000),
        _ => format!("{:.1}M", ratio(n, 1_000_000)),
    }
}

/// `left` and `right` on one row, `right` flush with the edge.
fn spread(left: Span<'static>, right: Span<'static>, w: usize) -> Line<'static> {
    let gap = w
        .saturating_sub(width(&left.content) + width(&right.content))
        .max(1);
    Line::from(vec![left, Span::raw(" ".repeat(gap)), right])
}

/// A bar `w` columns wide, filled to `fraction`.
fn bar(fraction: f64, w: usize, t: &Theme) -> Line<'static> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "the fraction is clamped to 0..=1 and `w` is a column count, so the result is in 0..=w"
    )]
    let filled = ((fraction.clamp(0.0, 1.0) * w as f64).round() as usize).min(w);
    let color = if fraction >= 0.9 {
        t.err
    } else if fraction >= 0.7 {
        t.warn
    } else {
        t.accent
    };
    Line::from(vec![
        Span::styled("█".repeat(filled), Style::new().fg(color)),
        Span::styled("░".repeat(w - filled), Style::new().fg(t.border)),
    ])
}

/// The last `w` values as a row of block characters, scaled to the largest.
pub fn sparkline(values: &[f64], w: usize) -> String {
    const LEVELS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let tail = &values[values.len().saturating_sub(w)..];
    let peak = tail.iter().copied().fold(0.0, f64::max);
    tail.iter()
        .map(|v| {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "speeds are positive and at most `peak`, so the level is in 0..=7"
            )]
            let level = if peak > 0.0 {
                (v / peak * 7.0).round() as usize
            } else {
                0
            };
            LEVELS[level.min(7)]
        })
        .collect()
}

fn stats_rows(s: &Stats, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let dim = Style::new().fg(t.dim);
    let text = Style::new().fg(t.text);
    let label = Style::new().fg(t.accent).add_modifier(Modifier::BOLD);
    let mut rows = Vec::new();

    let used = match s.window {
        Some(win) if win > 0 => {
            let frac = ratio(s.context, win);
            rows.push(spread(
                Span::styled("CONTEXT", label),
                Span::styled(
                    format!(
                        "{:.0}%  {}/{}",
                        frac * 100.0,
                        fmt_tokens(s.context),
                        fmt_tokens(win)
                    ),
                    text,
                ),
                w,
            ));
            Some(frac)
        }
        _ => {
            rows.push(spread(
                Span::styled("CONTEXT", label),
                Span::styled(fmt_tokens(s.context), text),
                w,
            ));
            None
        }
    };
    rows.push(match used {
        Some(frac) => bar(frac, w, t),
        None => Line::styled("window size unknown", dim),
    });
    rows.push(Line::default());

    let last = s.speeds.last().copied();
    rows.push(spread(
        Span::styled("SPEED", label),
        Span::styled(
            last.map_or("–".to_owned(), |v| format!("{v:.1} tok/s")),
            text,
        ),
        w,
    ));
    if s.speeds.is_empty() {
        rows.push(Line::styled("no model calls yet", dim));
    } else {
        #[expect(
            clippy::cast_precision_loss,
            reason = "the list holds at most `SPEED_HISTORY` speeds"
        )]
        let avg = s.speeds.iter().sum::<f64>() / s.speeds.len() as f64;
        let peak = s.speeds.iter().copied().fold(0.0, f64::max);
        rows.push(Line::styled(
            sparkline(&s.speeds, w),
            Style::new().fg(t.accent),
        ));
        rows.push(Line::styled(
            clip(
                &format!(
                    "avg {avg:.1} · peak {peak:.0} · out {}",
                    fmt_tokens(s.output)
                ),
                w,
            ),
            dim,
        ));
    }
    rows.push(Line::default());

    let input = s.cache_read + s.cache_write + s.input;
    let hit = if input > 0 {
        format!("{:.1}% hit", ratio(s.cache_read, input) * 100.0)
    } else {
        "–".to_owned()
    };
    rows.push(spread(
        Span::styled("CACHE", label),
        Span::styled(hit, text),
        w,
    ));
    rows.push(Line::styled(
        clip(
            &format!(
                "read {}  write {}  new {}",
                fmt_tokens(s.cache_read),
                fmt_tokens(s.cache_write),
                fmt_tokens(s.input)
            ),
            w,
        ),
        dim,
    ));
    rows
}

/// A titled list of names, at most `max` rows of them.
fn section(title: &str, names: &[String], max: usize, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let dim = Style::new().fg(t.dim);
    let mut rows = vec![Line::from(vec![
        Span::styled(
            title.to_owned(),
            Style::new().fg(t.accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" · {}", names.len()), dim),
    ])];
    let shown = if names.len() > max {
        max.saturating_sub(1)
    } else {
        names.len()
    };
    for n in &names[..shown] {
        rows.push(Line::from(vec![
            Span::styled("○ ", dim),
            Span::styled(clip(n, w.saturating_sub(2)), Style::new().fg(t.text)),
        ]));
    }
    if shown < names.len() {
        rows.push(Line::styled(
            format!("  … {} more", names.len() - shown),
            dim,
        ));
    }
    rows
}

/// Draws the sidebar into `area`.
pub fn draw(f: &mut Frame, area: Rect, app: &App) {
    let t = &app.theme;
    let block = Block::default()
        .borders(Borders::LEFT)
        .border_style(Style::new().fg(t.border))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    let w = usize::from(inner.width);
    let dim = Style::new().fg(t.dim);
    let text = Style::new().fg(t.text);

    let (dot, state, color) = match app.inflight {
        0 => ("○", "Idle".to_owned(), t.dim),
        1 => ("●", "Working".to_owned(), t.ok),
        n => ("●", format!("Working +{}", n - 1), t.ok),
    };
    let turns = match app.stats.turns {
        1 => "1 turn".to_owned(),
        n => format!("{n} turns"),
    };
    let mut rows = vec![
        spread(
            Span::styled(format!("{dot} {state}"), Style::new().fg(color)),
            Span::styled(turns, dim),
            w,
        ),
        spread(
            Span::styled(
                "Session",
                Style::new().fg(t.accent).add_modifier(Modifier::BOLD),
            ),
            Span::styled(app.session.clone(), dim),
            w,
        ),
        Line::styled(clip(&app.model, w), text),
        Line::default(),
    ];
    rows.extend(stats_rows(&app.stats, w, t));

    // The lists share the rows that are left, above the hint on the last row.
    let lists: Vec<(&str, &[String])> = [("MCP", &app.mcp[..]), ("Skills", &app.skills[..])]
        .into_iter()
        .filter(|(_, names)| !names.is_empty())
        .collect();
    let free = usize::from(inner.height).saturating_sub(rows.len() + 2);
    if !lists.is_empty() {
        let each = (free / lists.len()).saturating_sub(2);
        for (title, names) in lists {
            if each == 0 {
                break;
            }
            rows.push(Line::default());
            rows.extend(section(title, names, each, w, t));
        }
    }
    f.render_widget(Paragraph::new(rows).block(block), area);

    if inner.height > 1 {
        let hint = Rect {
            y: inner.y + inner.height - 1,
            height: 1,
            ..inner
        };
        f.render_widget(
            Paragraph::new(Line::styled(clip("/sidebar · /theme · /help", w), dim)),
            hint,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_counts_are_short() {
        assert_eq!(fmt_tokens(812), "812");
        assert_eq!(fmt_tokens(27_600), "27.6k");
        assert_eq!(fmt_tokens(272_000), "272k");
        assert_eq!(fmt_tokens(1_200_000), "1.2M");
    }

    #[test]
    fn sparkline_scales_to_the_peak_and_keeps_the_tail() {
        assert_eq!(sparkline(&[0.0, 50.0, 100.0], 10), "▁▅█");
        assert_eq!(sparkline(&[100.0, 1.0, 100.0], 2), "▁█");
        assert_eq!(sparkline(&[], 4), "");
    }

    #[test]
    fn narrow_terminals_have_no_sidebar() {
        assert_eq!(width_for(80), 0);
        assert_eq!(width_for(100), 36);
        assert_eq!(width_for(200), 44);
    }
}
