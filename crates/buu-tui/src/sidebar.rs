//! The sidebar: session state, context use, token speed, cache hits, the model's
//! to-do list, and the MCP servers and skills in use.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Padding, Paragraph};

use super::num::{self, ratio};
use super::text::{clip, width};
use super::theme::Theme;
use super::{App, Stats};
use buu_agent::driver::{Todo, TodoStatus};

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

/// The goal of `/goal`: its condition and the turn count. Nothing without a goal.
fn goal_rows(app: &App, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let Some(goal) = &app.goal else {
        return Vec::new();
    };
    let title = Style::new().fg(t.accent).add_modifier(Modifier::BOLD);
    let mut rows = vec![
        Line::default(),
        Line::styled("Goal", title),
        Line::styled(clip(&goal.condition, w), Style::new().fg(t.text)),
        Line::styled(
            clip(&format!("turn {} of {}", goal.turns, goal.limit), w),
            Style::new().fg(t.dim),
        ),
    ];
    if let Some(reason) = &goal.reason {
        rows.push(Line::styled(clip(reason, w), Style::new().fg(t.dim)));
    }
    rows
}

/// A bar `w` columns wide, filled to `fraction`.
fn bar(fraction: f64, w: usize, t: &Theme) -> Line<'static> {
    let filled = num::round(fraction.clamp(0.0, 1.0) * num::float(w)).min(w);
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
            let level = if peak > 0.0 {
                num::round(v / peak * 7.0)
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
        let avg = s.speeds.iter().sum::<f64>() / num::float(s.speeds.len());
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

/// The model's to-do list under a title that counts the finished items, in at most
/// `max` rows below the title. A list too long for that leaves out finished items
/// from its start, then the items at its end, and says how many of each.
fn todo_rows(todos: &[Todo], max: usize, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let dim = Style::new().fg(t.dim);
    let done = todos
        .iter()
        .filter(|todo| todo.status == TodoStatus::Completed)
        .count();
    let mut rows = vec![Line::from(vec![
        Span::styled(
            "TODO",
            Style::new().fg(t.accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" · {done}/{}", todos.len()), dim),
    ])];

    let skipped = if todos.len() > max {
        let leading_done = todos
            .iter()
            .take_while(|todo| todo.status == TodoStatus::Completed)
            .count();
        // One row goes to the line that counts them.
        leading_done.min(todos.len() + 1 - max)
    } else {
        0
    };
    let rest = &todos[skipped..];
    let room = max.saturating_sub(usize::from(skipped > 0));
    let shown = if rest.len() > room {
        room.saturating_sub(1)
    } else {
        rest.len()
    };
    if skipped > 0 {
        rows.push(Line::styled(format!("  ✓ {skipped} done"), dim));
    }
    for todo in &rest[..shown] {
        let (mark, mark_style, label, style) = match todo.status {
            TodoStatus::Completed => ("✓ ", Style::new().fg(t.ok), &todo.content, dim),
            TodoStatus::InProgress => {
                // What is happening now, when the model gave that wording.
                let label = if todo.active_form.is_empty() {
                    &todo.content
                } else {
                    &todo.active_form
                };
                let bold = Style::new().fg(t.text).add_modifier(Modifier::BOLD);
                ("▸ ", Style::new().fg(t.accent), label, bold)
            }
            TodoStatus::Pending => ("○ ", dim, &todo.content, Style::new().fg(t.text)),
        };
        rows.push(Line::from(vec![
            Span::styled(mark, mark_style),
            Span::styled(clip(label, w.saturating_sub(2)), style),
        ]));
    }
    if shown < rest.len() {
        rows.push(Line::styled(
            format!("  … {} more", rest.len() - shown),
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
    rows.extend(goal_rows(app, w, t));

    // The lists share the rows that are left, above the hint on the last row.
    let ponytail: Vec<String> = if app.ponytail == "off" {
        Vec::new()
    } else {
        vec![app.ponytail.clone()]
    };
    let lists: Vec<(&str, &[String])> = [
        ("Ponytail", &ponytail[..]),
        ("MCP", &app.mcp[..]),
        ("LSP", &app.lsp[..]),
        ("Skills", &app.skills[..]),
    ]
    .into_iter()
    .filter(|(_, names)| !names.is_empty())
    .collect();
    let mut free = usize::from(inner.height).saturating_sub(rows.len() + 2);

    // The to-do list comes first. Beside other lists it takes at most half the rows.
    let budget = if lists.is_empty() { free } else { free / 2 };
    // A blank row and the title come before the items.
    let max = budget.saturating_sub(2).min(app.todos.len());
    if max >= 2 || (max == 1 && app.todos.len() == 1) {
        let todo = todo_rows(&app.todos, max, w, t);
        free = free.saturating_sub(todo.len() + 1);
        rows.push(Line::default());
        rows.extend(todo);
    }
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

    fn todo(content: &str, status: TodoStatus) -> Todo {
        Todo {
            content: content.into(),
            active_form: format!("Doing {content}"),
            status,
        }
    }

    /// The rows as text, without the title.
    fn todo_text(todos: &[Todo], max: usize) -> Vec<String> {
        todo_rows(todos, max, 30, &Theme::default())
            .iter()
            .skip(1)
            .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn a_long_todo_list_keeps_the_item_in_progress_in_view() {
        use TodoStatus::{Completed, InProgress, Pending};
        let todos = [
            todo("a", Completed),
            todo("b", Completed),
            todo("c", Completed),
            todo("d", InProgress),
            todo("e", Pending),
            todo("f", Pending),
        ];
        // Everything fits.
        assert_eq!(
            todo_text(&todos, 6),
            ["✓ a", "✓ b", "✓ c", "▸ Doing d", "○ e", "○ f"]
        );
        // Finished items at the start go first.
        assert_eq!(
            todo_text(&todos, 4),
            ["  ✓ 3 done", "▸ Doing d", "○ e", "○ f"]
        );
        // Then the end of the list.
        assert_eq!(
            todo_text(&todos, 3),
            ["  ✓ 3 done", "▸ Doing d", "  … 2 more"]
        );
        // Nothing finished to leave out: only the end goes.
        assert_eq!(todo_text(&todos[3..], 2), ["▸ Doing d", "  … 2 more"]);
        for max in 2..=6 {
            assert!(todo_text(&todos, max).len() <= max, "max={max}");
        }
    }

    #[test]
    fn narrow_terminals_have_no_sidebar() {
        assert_eq!(width_for(80), 0);
        assert_eq!(width_for(100), 36);
        assert_eq!(width_for(200), 44);
    }
}
