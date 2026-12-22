//! Turns conversation items into styled rows: messages, grouped tool calls and diffs.

use std::fmt::Write as _;
use std::time::Duration;

use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::highlight::Highlighter;
use super::markdown::{self, code_spans};
use super::text::{clip, clip_spans, untab, width, wrap, wrap_words};
use super::theme::Theme;
use super::{Item, ToolState};

/// Diff lines shown under a tool call until the user expands it.
pub const DIFF_PREVIEW_LINES: usize = 16;

/// Output lines shown under an expanded tool call. A longer output shows its
/// first `OUTPUT_HEAD` lines and its last `OUTPUT_TAIL` lines.
const OUTPUT_HEAD: usize = 24;
const OUTPUT_TAIL: usize = 16;

/// Frames of the working animation.
pub const SPINNER: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// What a block needs besides its items.
pub struct Ctx<'a> {
    pub width: usize,
    pub theme: &'a Theme,
    /// Show whole diffs and tool output.
    pub expanded: bool,
    /// Animation frame counter.
    pub frame: usize,
    /// How much of the banner fits.
    pub form: super::banner::Form,
}

/// A duration as `165ms`, `3.2s` or `2m 05s`.
pub fn fmt_duration(d: Duration) -> String {
    let ms = d.as_millis();
    if ms < 1000 {
        format!("{ms}ms")
    } else if ms < 60_000 {
        format!("{:.1}s", d.as_secs_f64())
    } else {
        format!("{}m {:02}s", ms / 60_000, ms % 60_000 / 1000)
    }
}

/// Lines added and removed by a unified diff.
pub fn diff_counts(diff: &str) -> (usize, usize) {
    let mut counts = (0, 0);
    // The diff has no file header, so a line that starts with `+++` or `---` is content.
    for l in diff.lines() {
        if l.starts_with('+') {
            counts.0 += 1;
        } else if l.starts_with('-') {
            counts.1 += 1;
        }
    }
    counts
}

/// The start lines of a hunk header: `@@ -3,7 +3,8 @@` gives `(3, 3)`.
fn hunk_start(header: &str) -> Option<(usize, usize)> {
    let mut parts = header.split_whitespace().skip(1);
    let num = |s: &str| s[1..].split(',').next()?.parse::<usize>().ok();
    Some((num(parts.next()?)?, num(parts.next()?)?))
}

/// Renders up to `limit` lines of a unified diff, `width` columns wide. Returns the
/// rows and the number of diff lines left out.
pub fn diff_rows(
    diff: &str,
    path: Option<&str>,
    width: usize,
    limit: usize,
    t: &Theme,
) -> (Vec<Line<'static>>, usize) {
    let mut hl = path.and_then(Highlighter::for_path);
    let dim = Style::new().fg(t.dim);
    let mut rows = Vec::new();
    let (mut old_no, mut new_no) = (1, 1);
    let mut shown = 0;
    let mut hidden = 0;
    for l in diff.lines() {
        if l.starts_with("@@") {
            if let Some((o, n)) = hunk_start(l) {
                (old_no, new_no) = (o, n);
            }
            if shown > 0 && shown < limit {
                rows.push(Line::styled("     ⋯", dim));
            }
            // A hunk starts at an unknown point of the file: drop the parser state.
            hl = path.and_then(Highlighter::for_path);
            continue;
        }
        let (sign, body) = match l.chars().next() {
            Some(c @ ('+' | '-' | ' ')) => (c, &l[1..]),
            _ => continue,
        };
        let no = if sign == '-' { old_no } else { new_no };
        if sign != '+' {
            old_no += 1;
        }
        if sign != '-' {
            new_no += 1;
        }
        if shown >= limit {
            hidden += 1;
            continue;
        }
        shown += 1;
        let (bg, mark) = match sign {
            '+' => (t.add_bg, Style::new().fg(t.ok)),
            '-' => (t.del_bg, Style::new().fg(t.err)),
            _ => (ratatui::style::Color::Reset, dim),
        };
        let mut spans = vec![
            Span::styled(format!("{no:>4} "), dim),
            Span::styled(format!("{sign} "), mark.bg(bg)),
        ];
        let code_w = width.saturating_sub(7);
        let code = clip_spans(code_spans(body, hl.as_mut(), t), code_w);
        let used: usize = code.iter().map(width_of).sum();
        spans.extend(code.into_iter().map(|s| {
            // Without a tint, the sign's colour marks the changed line.
            let style = if bg == ratatui::style::Color::Reset && sign != ' ' {
                s.style.fg(mark.fg.unwrap_or(t.text))
            } else {
                s.style.bg(bg)
            };
            Span::styled(s.content, style)
        }));
        // Fill the row so that the tint forms a band.
        spans.push(Span::styled(
            " ".repeat(code_w.saturating_sub(used)),
            Style::new().bg(bg),
        ));
        rows.push(Line::from(spans));
    }
    (rows, hidden)
}

fn width_of(s: &Span<'static>) -> usize {
    width(&s.content)
}

/// Adds `prefix` in front of every row.
fn indent(rows: Vec<Line<'static>>, prefix: &Span<'static>) -> impl Iterator<Item = Line<'static>> {
    rows.into_iter().map(move |mut l| {
        l.spans.insert(0, prefix.clone());
        l
    })
}

/// Calls shown under a `subagent` or `programmatic_tool_caller` call until the
/// user expands it: the latest ones.
pub const NESTED_PREVIEW: usize = 3;

/// The line under a tool call: what it did, how long it took, and how many
/// calls it made itself.
fn stat_spans(it: &Item, cont: &str, t: &Theme) -> Vec<Span<'static>> {
    let Item::Tool {
        state,
        output,
        diff,
        started,
        elapsed,
        children,
        ..
    } = it
    else {
        return Vec::new();
    };
    let dim = Style::new().fg(t.dim);
    let took = elapsed.unwrap_or_else(|| started.elapsed());
    let mut stat = vec![Span::styled(format!("{cont}└ "), dim)];
    let lines = output.lines().count();
    match (state, diff) {
        (ToolState::Running, _) => {
            stat.push(Span::styled(format!("running {}", fmt_duration(took)), dim));
        }
        (ToolState::Failed, _) => {
            // The last line of a failure tends to say what went wrong.
            let why = output
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("failed");
            stat.push(Span::styled(untab(why.trim()), Style::new().fg(t.err)));
            stat.push(Span::styled(format!(" · {}", fmt_duration(took)), dim));
        }
        (ToolState::Ok, Some(d)) => {
            let (add, del) = diff_counts(d);
            stat.push(Span::styled(format!("+{add}"), Style::new().fg(t.ok)));
            stat.push(Span::styled(format!(" -{del}"), Style::new().fg(t.err)));
            stat.push(Span::styled(format!(" · {}", fmt_duration(took)), dim));
        }
        (ToolState::Ok, None) => {
            let what = match lines {
                0 => "no output".to_owned(),
                1 => "1 line".to_owned(),
                n => format!("{n} lines"),
            };
            stat.push(Span::styled(
                format!("{what} · {}", fmt_duration(took)),
                dim,
            ));
        }
    }
    match children.len() {
        0 => {}
        1 => stat.push(Span::styled(" · 1 tool call", dim)),
        n => stat.push(Span::styled(format!(" · {n} tool calls"), dim)),
    }
    stat
}

/// The rows of one tool call and of the calls made inside it. `branch` starts
/// the first row and `cont` starts every other row.
fn call_rows(it: &Item, branch: &str, cont: &str, cx: &Ctx, out: &mut Vec<Line<'static>>) {
    let Item::Tool {
        name,
        summary,
        path,
        state,
        output,
        diff,
        children,
        ..
    } = it
    else {
        return;
    };
    let t = cx.theme;
    let dim = Style::new().fg(t.dim);
    let bold = Style::new().fg(t.text).add_modifier(Modifier::BOLD);
    let (mark, color) = match state {
        ToolState::Running => (SPINNER[cx.frame % SPINNER.len()], t.accent),
        ToolState::Ok => ("✓", t.ok),
        ToolState::Failed => ("✗", t.err),
    };
    let mut head = vec![
        Span::styled(branch.to_owned(), dim),
        Span::styled(format!("{mark} "), Style::new().fg(color)),
        Span::styled(name.clone(), bold),
    ];
    if !summary.is_empty() {
        head.push(Span::styled(format!(" ({})", untab(summary)), dim));
    }
    out.push(Line::from(clip_spans(head, cx.width)));

    let lines = output.lines().count();
    let stat = stat_spans(it, cont, t);
    out.push(Line::from(clip_spans(stat, cx.width)));

    let pad = Span::styled(format!("{cont}  "), dim);
    let inner = cx.width.saturating_sub(width(&pad.content)).max(8);

    // The calls made inside this one, as a tree. Collapsed, only the latest show.
    let skip = if cx.expanded {
        0
    } else {
        children.len().saturating_sub(NESTED_PREVIEW)
    };
    if skip > 0 {
        let more = format!("… {skip} earlier calls · ctrl+o to expand");
        out.push(Line::from(vec![
            pad.clone(),
            Span::styled(clip(&more, inner), dim),
        ]));
    }
    for (k, child) in children.iter().enumerate().skip(skip) {
        let (b, c) = if k + 1 == children.len() {
            ("└─ ", "   ")
        } else {
            ("├─ ", "│  ")
        };
        call_rows(
            child,
            &format!("{}{b}", pad.content),
            &format!("{}{c}", pad.content),
            cx,
            out,
        );
    }

    if let Some(d) = diff {
        let limit = if cx.expanded {
            usize::MAX
        } else {
            DIFF_PREVIEW_LINES
        };
        let (rows, hidden) = diff_rows(d, path.as_deref(), inner, limit, t);
        out.extend(indent(rows, &pad));
        if hidden > 0 {
            out.push(Line::from(vec![
                pad.clone(),
                Span::styled(
                    format!("     … {hidden} more lines · ctrl+o to expand"),
                    dim,
                ),
            ]));
        }
    } else if cx.expanded && *state != ToolState::Running {
        let row =
            |l: &str| Line::from(vec![pad.clone(), Span::styled(clip(&untab(l), inner), dim)]);
        if lines <= OUTPUT_HEAD + OUTPUT_TAIL {
            out.extend(output.lines().map(row));
        } else {
            // The end of the output matters as much as its start: a failed
            // command names its error there.
            let hidden = lines - OUTPUT_HEAD - OUTPUT_TAIL;
            out.extend(output.lines().take(OUTPUT_HEAD).map(row));
            out.push(row(&format!("… {hidden} more lines …")));
            out.extend(output.lines().skip(lines - OUTPUT_TAIL).map(row));
        }
    }
}

/// The summary row of a run of tool calls. A run of one call has none.
fn run_summary(items: &[Item], cx: &Ctx) -> Option<Line<'static>> {
    let t = cx.theme;
    let dim = Style::new().fg(t.dim);
    let bold = Style::new().fg(t.text).add_modifier(Modifier::BOLD);
    let states = || {
        items.iter().filter_map(|it| match it {
            Item::Tool { state, .. } => Some(state),
            _ => None,
        })
    };
    (items.len() > 1).then(|| {
        let running = states().any(|s| *s == ToolState::Running);
        let failed = states().filter(|s| **s == ToolState::Failed).count();
        let (mark, color) = if running {
            (SPINNER[cx.frame % SPINNER.len()], t.accent)
        } else if failed > 0 {
            ("✗", t.err)
        } else {
            ("✓", t.ok)
        };
        let mut detail = format!(" ({} tool calls", items.len());
        if failed > 0 {
            let _ = write!(detail, " · {failed} failed");
        }
        detail.push(')');
        let hint = if cx.expanded {
            " ctrl+o to collapse"
        } else {
            " ctrl+o to expand"
        };
        Line::from(clip_spans(
            vec![
                Span::styled(format!("{mark} "), Style::new().fg(color)),
                Span::styled(if running { "Running" } else { "Done" }, bold),
                Span::styled(detail, Style::new().fg(t.text)),
                Span::styled(hint, dim),
            ],
            cx.width,
        ))
    })
}

/// The rows above the calls of the run `items`: a blank row after `prev`, and the summary
/// of a run of more than one call.
pub fn run_head_rows(items: &[Item], prev: Option<&Item>, cx: &Ctx) -> Vec<Line<'static>> {
    prev.map(|_| Line::default())
        .into_iter()
        .chain(run_summary(items, cx))
        .collect()
}

/// The rows of call `k` of the run `items`. More than one call makes a tree.
pub fn run_call_rows(items: &[Item], k: usize, cx: &Ctx) -> Vec<Line<'static>> {
    let (branch, cont) = match (items.len() > 1, k + 1 == items.len()) {
        (false, _) => ("", ""),
        (true, false) => ("├─ ", "│  "),
        (true, true) => ("└─ ", "   "),
    };
    let mut out = Vec::new();
    if let Some(it) = items.get(k) {
        call_rows(it, branch, cont, cx, &mut out);
    }
    out
}

/// True when the items of a block take no blank line between them and `prev`.
fn joins(prev: &Item, first: &Item) -> bool {
    matches!((prev, first), (Item::Notice(_), Item::Notice(_)))
}

/// The rows of one block: a single message, or a run of tool calls. `prev` is the
/// item before the block. A blank row separates the block from it. The conversation
/// caches a run in parts, with [`run_head_rows`] and [`run_call_rows`].
pub fn block_rows(items: &[Item], prev: Option<&Item>, cx: &Ctx) -> Vec<Line<'static>> {
    let t = cx.theme;
    let mut out = Vec::new();
    let Some(first) = items.first() else {
        return out;
    };
    if prev.is_some_and(|p| !joins(p, first)) {
        out.push(Line::default());
    }
    match first {
        Item::User(text) => {
            let style = Style::new().fg(t.user).add_modifier(Modifier::BOLD);
            let mark = [Span::styled("› ", style)];
            let cont = [Span::styled("  ", style)];
            for (i, line) in text.split('\n').enumerate() {
                let prefix = if i == 0 { &mark } else { &cont };
                out.extend(wrap_words(
                    &[Span::styled(line.to_owned(), style)],
                    cx.width,
                    prefix,
                    &cont,
                ));
            }
        }
        Item::Auto { label, text } => {
            let style = Style::new().fg(t.dim).add_modifier(Modifier::BOLD);
            let prefix = format!("{label} › ");
            let pad = " ".repeat(prefix.chars().count());
            let mark = [Span::styled(prefix, style)];
            let cont = [Span::styled(pad, style)];
            for (i, line) in text.split('\n').enumerate() {
                let prefix = if i == 0 { &mark } else { &cont };
                out.extend(wrap_words(
                    &[Span::styled(line.to_owned(), style)],
                    cx.width,
                    prefix,
                    &cont,
                ));
            }
        }
        Item::Banner(info) => out.extend(super::banner::lines(info, cx.form, cx.width, t)),
        Item::Assistant(text) => out.extend(markdown::render(text.trim_end(), cx.width, t)),
        Item::Tool { .. } => {
            out.extend(run_summary(items, cx));
            out.extend((0..items.len()).flat_map(|k| run_call_rows(items, k, cx)));
        }
        Item::Notice(text) => {
            let style = Style::new().fg(t.dim).add_modifier(Modifier::ITALIC);
            out.extend(
                wrap(text, cx.width)
                    .into_iter()
                    .map(|r| Line::styled(r, style)),
            );
        }
        Item::Error(text) => {
            let style = Style::new().fg(t.err);
            out.extend(
                wrap(&format!("error: {text}"), cx.width)
                    .into_iter()
                    .map(|r| Line::styled(r, style)),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_naturally() {
        assert_eq!(fmt_duration(Duration::from_millis(165)), "165ms");
        assert_eq!(fmt_duration(Duration::from_millis(3240)), "3.2s");
        assert_eq!(fmt_duration(Duration::from_secs(125)), "2m 05s");
    }

    const DIFF: &str =
        "@@ -1,3 +1,3 @@\n fn a() {\n-    1\n+    2\n }\n@@ -10,2 +10,3 @@\n x\n+y\n z\n";

    fn text(rows: &[Line<'static>]) -> Vec<String> {
        rows.iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.as_ref())
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            })
            .collect()
    }

    #[test]
    fn diffs_are_counted_and_numbered() {
        assert_eq!(diff_counts(DIFF), (2, 1));
        let (rows, hidden) = diff_rows(DIFF, Some("a.rs"), 40, usize::MAX, &Theme::default());
        assert_eq!(hidden, 0);
        assert_eq!(
            text(&rows),
            [
                "   1   fn a() {",
                "   2 -     1",
                "   2 +     2",
                "   3   }",
                "     ⋯",
                "  10   x",
                "  11 + y",
                "  12   z"
            ]
        );
    }

    #[test]
    fn a_changed_line_that_starts_with_a_sign_is_content() {
        // A removed `---` of YAML, a removed `-- note` of SQL and an added `++i;`.
        let diff = "@@ -1,3 +1,2 @@\n----\n--- note\n+++i;\n z\n";
        assert_eq!(diff_counts(diff), (1, 2));
        let (rows, _) = diff_rows(diff, None, 40, usize::MAX, &Theme::default());
        assert_eq!(
            text(&rows),
            ["   1 - ---", "   2 - -- note", "   1 + ++i;", "   2   z"]
        );
    }

    #[test]
    fn a_diff_preview_reports_what_it_leaves_out() {
        let (rows, hidden) = diff_rows(DIFF, None, 40, 3, &Theme::default());
        assert_eq!(rows.len(), 3);
        assert_eq!(hidden, 4);
    }

    #[test]
    fn changed_lines_carry_the_theme_tint() {
        let t = Theme::by_name("catppuccin-mocha").unwrap();
        let (rows, _) = diff_rows(DIFF, Some("a.rs"), 40, usize::MAX, &t);
        assert!(
            rows[2]
                .spans
                .iter()
                .skip(1)
                .all(|s| s.style.bg == Some(t.add_bg))
        );
        assert!(
            rows[1]
                .spans
                .iter()
                .skip(1)
                .all(|s| s.style.bg == Some(t.del_bg))
        );
    }
}
