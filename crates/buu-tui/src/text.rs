//! Text layout: display widths, clipping and wrapping of styled spans.

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Display width of `s` in terminal columns.
pub fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// `s` cut to `max` columns. A cut string ends in `…`.
pub fn clip(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_owned();
    }
    let mut out = String::new();
    let mut w = 0;
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if w + cw + 1 > max {
            break;
        }
        out.push(c);
        w += cw;
    }
    if max > 0 {
        out.push('…');
    }
    out
}

/// `s` cut to `max` columns, keeping the end. A cut string starts with `…`.
pub fn clip_start(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_owned();
    }
    let mut tail: Vec<char> = Vec::new();
    let mut w = 0;
    for c in s.chars().rev() {
        let cw = c.width().unwrap_or(0);
        if w + cw + 1 > max {
            break;
        }
        tail.push(c);
        w += cw;
    }
    tail.push('…');
    tail.iter().rev().collect()
}

/// Tabs become four spaces: a terminal cell cannot hold a tab.
pub fn untab(s: &str) -> String {
    s.replace('\t', "    ")
}

/// Appends `text` to `spans`, joining it to the last span when the style matches.
pub fn push(spans: &mut Vec<Span<'static>>, text: &str, style: Style) {
    if text.is_empty() {
        return;
    }
    match spans.last_mut() {
        Some(last) if last.style == style => last.content.to_mut().push_str(text),
        _ => spans.push(Span::styled(text.to_owned(), style)),
    }
}

fn spans_width(spans: &[Span<'static>]) -> usize {
    spans.iter().map(|s| width(&s.content)).sum()
}

/// Spans cut to `max` columns, ending in `…` when cut.
pub fn clip_spans(spans: Vec<Span<'static>>, max: usize) -> Vec<Span<'static>> {
    if spans_width(&spans) <= max {
        return spans;
    }
    let mut out = Vec::new();
    let mut left = max.saturating_sub(1);
    for s in spans {
        let w = width(&s.content);
        if w <= left {
            left -= w;
            out.push(s);
            continue;
        }
        let mut part = String::new();
        for c in s.content.chars() {
            let cw = c.width().unwrap_or(0);
            if cw > left {
                break;
            }
            part.push(c);
            left -= cw;
        }
        part.push('…');
        out.push(Span::styled(part, s.style));
        return out;
    }
    out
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

/// Builds wrapped lines. The first line starts with `first`, the others with `cont`.
struct Wrapper<'a> {
    width: usize,
    cont: &'a [Span<'static>],
    cont_w: usize,
    lines: Vec<Line<'static>>,
    cur: Vec<Span<'static>>,
    cur_w: usize,
    /// The current line holds more than its prefix.
    filled: bool,
}

impl<'a> Wrapper<'a> {
    fn new(width: usize, first: &[Span<'static>], cont: &'a [Span<'static>]) -> Self {
        let first_w = spans_width(first);
        let cont_w = spans_width(cont);
        Self {
            // Leave room for a few characters when the prefix is as wide as the area.
            width: width.max(first_w.max(cont_w) + 4),
            cont,
            cont_w,
            lines: Vec::new(),
            cur: first.to_vec(),
            cur_w: first_w,
            filled: false,
        }
    }

    fn newline(&mut self) {
        let done = std::mem::replace(&mut self.cur, self.cont.to_vec());
        self.lines.push(Line::from(done));
        self.cur_w = self.cont_w;
        self.filled = false;
    }

    /// Adds one character, starting a new line when it does not fit.
    fn put(&mut self, c: char, style: Style) {
        let cw = c.width().unwrap_or(0);
        if self.cur_w + cw > self.width && self.filled {
            self.newline();
        }
        let mut buf = [0u8; 4];
        push(&mut self.cur, c.encode_utf8(&mut buf), style);
        self.cur_w += cw;
        self.filled = true;
    }

    fn finish(mut self) -> Vec<Line<'static>> {
        self.lines.push(Line::from(self.cur));
        self.lines
    }
}

/// Wraps `spans` at character boundaries. Use it for code, where spaces matter.
pub fn wrap_hard(
    spans: &[Span<'static>],
    width: usize,
    first: &[Span<'static>],
    cont: &[Span<'static>],
) -> Vec<Line<'static>> {
    let mut w = Wrapper::new(width, first, cont);
    for s in spans {
        for c in s.content.chars() {
            w.put(c, s.style);
        }
    }
    w.finish()
}

/// Wraps `spans` at spaces. A word wider than a line is cut where the line ends.
pub fn wrap_words(
    spans: &[Span<'static>],
    width: usize,
    first: &[Span<'static>],
    cont: &[Span<'static>],
) -> Vec<Line<'static>> {
    let mut w = Wrapper::new(width, first, cont);
    let mut word: Vec<(char, Style)> = Vec::new();
    let mut word_w = 0;
    let mut gap: Vec<(char, Style)> = Vec::new();

    let place = |w: &mut Wrapper,
                 word: &mut Vec<(char, Style)>,
                 word_w: &mut usize,
                 gap: &mut Vec<(char, Style)>| {
        if word.is_empty() {
            return;
        }
        if w.filled && w.cur_w + gap.len() + *word_w > w.width {
            w.newline();
        } else if w.filled {
            for (c, st) in gap.iter() {
                w.put(*c, *st);
            }
        }
        gap.clear();
        for (c, st) in word.drain(..) {
            w.put(c, st);
        }
        *word_w = 0;
    };

    for s in spans {
        for c in s.content.chars() {
            if c == ' ' {
                place(&mut w, &mut word, &mut word_w, &mut gap);
                gap.push((c, s.style));
            } else {
                word.push((c, s.style));
                word_w += c.width().unwrap_or(0);
            }
        }
    }
    place(&mut w, &mut word, &mut word_w, &mut gap);
    w.finish()
}

#[cfg(test)]
mod tests {

    #[test]
    fn clip_start_keeps_the_end_of_a_path() {
        assert_eq!(clip_start("src/ui/mod.rs", 20), "src/ui/mod.rs");
        assert_eq!(clip_start("crates/buu-tui/src/num.rs", 12), "…/src/num.rs");
        assert_eq!(clip_start("abc", 0), "…");
    }

    use super::*;

    fn rows(lines: &[Line<'static>]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn wrap_respects_width_and_wide_chars() {
        assert_eq!(wrap("abcdef", 4), ["abcd", "ef"]);
        assert_eq!(wrap("日本語", 4), ["日本", "語"]);
        assert_eq!(wrap("", 4), [""]);
        assert_eq!(wrap("a\nb", 4), ["a", "b"]);
    }

    #[test]
    fn words_wrap_at_spaces_with_prefixes() {
        let spans = [Span::raw("one two three four")];
        let got = wrap_words(&spans, 11, &[Span::raw("- ")], &[Span::raw("  ")]);
        assert_eq!(rows(&got), ["- one two", "  three", "  four"]);
    }

    #[test]
    fn a_long_word_is_cut_at_the_line_end() {
        let spans = [Span::raw("ab cdefghijkl")];
        assert_eq!(
            rows(&wrap_words(&spans, 6, &[], &[])),
            ["ab", "cdefgh", "ijkl"]
        );
    }

    #[test]
    fn a_word_keeps_its_styles_across_spans() {
        let bold = Style::new().add_modifier(ratatui::style::Modifier::BOLD);
        let spans = [Span::raw("aa b"), Span::styled("old", bold)];
        let got = wrap_words(&spans, 5, &[], &[]);
        assert_eq!(rows(&got), ["aa", "bold"]);
        assert_eq!(got[1].spans.len(), 2);
    }

    #[test]
    fn clip_marks_the_cut() {
        assert_eq!(clip("abcdef", 4), "abc…");
        assert_eq!(clip("abc", 4), "abc");
        let cut = clip_spans(vec![Span::raw("abc"), Span::raw("def")], 5);
        assert_eq!(rows(&[Line::from(cut)]), ["abcd…"]);
    }

    #[test]
    fn hard_wrap_keeps_spaces() {
        let got = wrap_hard(&[Span::raw("a  b c")], 4, &[], &[]);
        assert_eq!(rows(&got), ["a  b", " c"]);
    }
}
