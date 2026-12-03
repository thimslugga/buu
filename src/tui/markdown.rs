//! Renders the Markdown of an assistant message as styled, wrapped lines.
//!
//! This covers what models write most: headings, lists, quotes, GitHub callouts,
//! fenced code, rules, and inline code, bold, italic and links. Anything else is
//! shown as written. An open code fence renders as code, so a reply looks right
//! while it streams.

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use super::highlight::{Highlighter, Tok};
use super::text::{push, untab, wrap_hard, wrap_words};
use super::theme::Theme;

/// The colour of a code token.
pub fn tok_color(tok: Tok, t: &Theme) -> Color {
    match tok {
        Tok::Plain => t.text,
        Tok::Keyword => t.keyword,
        Tok::Str => t.string,
        Tok::Comment => t.comment,
        Tok::Number => t.number,
        Tok::Type => t.ty,
        Tok::Func => t.func,
    }
}

/// One line of code as spans. Without a highlighter the line takes the code colour.
pub fn code_spans(line: &str, hl: Option<&mut Highlighter>, t: &Theme) -> Vec<Span<'static>> {
    let line = untab(line);
    match hl {
        Some(h) => h
            .line(&line)
            .into_iter()
            .map(|(tok, s)| Span::styled(s, Style::new().fg(tok_color(tok, t))))
            .collect(),
        None => vec![Span::styled(line, Style::new().fg(t.code))],
    }
}

/// An open code fence.
struct Fence {
    marker: char,
    len: usize,
    hl: Option<Highlighter>,
}

/// The fence marker and its length, when `trimmed` opens or closes a fence.
fn fence_of(trimmed: &str) -> Option<(char, usize)> {
    let marker = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let len = trimmed.chars().take_while(|c| *c == marker).count();
    (len >= 3).then_some((marker, len))
}

/// The label and colour of a GitHub callout such as `[!NOTE]`.
fn callout(content: &str, t: &Theme) -> Option<(&'static str, Color)> {
    let kind = content.trim().strip_prefix("[!")?.strip_suffix(']')?;
    Some(match kind.to_ascii_uppercase().as_str() {
        "NOTE" => ("Note", t.accent),
        "TIP" => ("Tip", t.ok),
        "IMPORTANT" => ("Important", t.special),
        "WARNING" => ("Warning", t.warn),
        "CAUTION" => ("Caution", t.err),
        _ => return None,
    })
}

/// Splits a list item into its marker and its text.
fn list_item(trimmed: &str) -> Option<(String, &str)> {
    for bullet in ["- ", "* ", "+ "] {
        if let Some(rest) = trimmed.strip_prefix(bullet) {
            return Some(match rest.get(..4) {
                Some("[ ] ") => ("☐ ".to_owned(), &rest[4..]),
                Some("[x] " | "[X] ") => ("☑ ".to_owned(), &rest[4..]),
                _ => ("• ".to_owned(), rest),
            });
        }
    }
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    if (1..=9).contains(&digits) {
        let rest = &trimmed[digits..];
        if let Some(text) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some((format!("{}. ", &trimmed[..digits]), text));
        }
    }
    None
}

fn is_rule(trimmed: &str) -> bool {
    let mut chars = trimmed.chars().filter(|c| !c.is_whitespace());
    let Some(first) = chars.next().filter(|c| matches!(c, '-' | '*' | '_')) else {
        return false;
    };
    let mut n = 1;
    for c in chars {
        if c != first {
            return false;
        }
        n += 1;
    }
    n >= 3
}

/// Renders `text` at `width` columns.
pub fn render(text: &str, width: usize, t: &Theme) -> Vec<Line<'static>> {
    let base = Style::new().fg(t.text);
    let dim = Style::new().fg(t.dim);
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut fence: Option<Fence> = None;
    // The colour of the quote or callout that the previous line belonged to.
    let mut quote: Option<Color> = None;

    for line in text.split('\n') {
        let trimmed = line.trim_start();
        let indent = (line.len() - trimmed.len()).min(8);
        let pad = " ".repeat(indent);

        if let Some(f) = &mut fence {
            if fence_of(trimmed).is_some_and(|(m, n)| m == f.marker && n >= f.len)
                && trimmed.trim_end().chars().all(|c| c == f.marker)
            {
                fence = None;
                continue;
            }
            let spans = code_spans(line, f.hl.as_mut(), t);
            let gutter = [Span::styled("  ", base)];
            out.extend(wrap_hard(&spans, width, &gutter, &gutter));
            continue;
        }
        if let Some((marker, len)) = fence_of(trimmed) {
            let lang = trimmed[len..]
                .trim()
                .split(|c: char| c.is_whitespace() || matches!(c, ',' | '{'))
                .next()
                .unwrap_or("");
            fence = Some(Fence {
                marker,
                len,
                hl: Highlighter::for_token(lang),
            });
            quote = None;
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix('>') {
            let content = rest.strip_prefix(' ').unwrap_or(rest);
            if let Some((label, color)) = callout(content, t) {
                quote = Some(color);
                out.push(Line::from(vec![
                    Span::styled("▎ ", Style::new().fg(color)),
                    Span::styled(label, Style::new().fg(color).add_modifier(Modifier::BOLD)),
                ]));
                continue;
            }
            let color = *quote.get_or_insert(t.dim);
            let bar = [Span::styled("▎ ", Style::new().fg(color))];
            out.extend(wrap_words(&inline(content, base, t), width, &bar, &bar));
            continue;
        }
        quote = None;

        if trimmed.is_empty() {
            out.push(Line::default());
        } else if let Some(text) = heading(trimmed) {
            let style = Style::new().fg(t.accent).add_modifier(Modifier::BOLD);
            out.extend(wrap_words(&inline(text, style, t), width, &[], &[]));
        } else if is_rule(trimmed) {
            out.push(Line::styled("─".repeat(width.min(48)), dim));
        } else if let Some((marker, text)) = list_item(trimmed) {
            let cont = [Span::styled(
                format!("{pad}{}", " ".repeat(marker.chars().count())),
                base,
            )];
            let first = [
                Span::styled(pad, base),
                Span::styled(marker, Style::new().fg(t.accent)),
            ];
            out.extend(wrap_words(&inline(text, base, t), width, &first, &cont));
        } else {
            let prefix = [Span::styled(pad, base)];
            out.extend(wrap_words(
                &inline(trimmed, base, t),
                width,
                &prefix,
                &prefix,
            ));
        }
    }
    out
}

/// The text of an ATX heading (`## Title`).
fn heading(trimmed: &str) -> Option<&str> {
    let level = trimmed.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }
    trimmed[level..]
        .strip_prefix(' ')
        .map(|s| s.trim_end_matches('#').trim())
}

/// True when `needle` occurs in `chars` at or after `from`.
fn find(chars: &[char], from: usize, needle: &[char]) -> Option<usize> {
    (from..chars.len().saturating_sub(needle.len() - 1)).find(|&i| chars[i..].starts_with(needle))
}

/// The Markdown link `[label](url)` that starts at `chars[at]`: its label, its
/// URL, and the index after it.
fn link_at(chars: &[char], at: usize) -> Option<(String, String, usize)> {
    let close = find(chars, at + 1, &[']', '('])?;
    let end = find(chars, close + 2, &[')'])?;
    if close == at + 1 {
        return None;
    }
    let text_of = |range: &[char]| range.iter().collect::<String>();
    Some((
        text_of(&chars[at + 1..close]),
        text_of(&chars[close + 2..end]),
        end + 1,
    ))
}

/// Where the bare `http` or `https` URL that starts at `chars[at]` ends. `None`
/// when no URL starts there. Punctuation that closes a sentence is left out.
fn url_end(chars: &[char], at: usize) -> Option<usize> {
    let starts_word = at == 0 || !chars[at - 1].is_alphanumeric();
    let rest = &chars[at..];
    let is_url = rest.starts_with(&['h', 't', 't', 'p', ':', '/', '/'])
        || rest.starts_with(&['h', 't', 't', 'p', 's', ':', '/', '/']);
    if !starts_word || !is_url {
        return None;
    }
    let mut end = at;
    while end < chars.len()
        && !chars[end].is_whitespace()
        && !matches!(chars[end], '<' | '>' | '"' | '`')
    {
        end += 1;
    }
    while end > at
        && matches!(
            chars[end - 1],
            '.' | ',' | ';' | ':' | ')' | ']' | '*' | '!' | '?'
        )
    {
        end -= 1;
    }
    Some(end)
}

/// Parses inline Markdown into styled spans on top of `base`.
fn inline(text: &str, base: Style, t: &Theme) -> Vec<Span<'static>> {
    let chars: Vec<char> = text.chars().collect();
    let mut out: Vec<Span<'static>> = Vec::new();
    let mut buf = String::new();
    let (mut bold, mut italic) = (false, false);
    let style = |bold: bool, italic: bool| {
        let mut st = base;
        if bold {
            st = st.add_modifier(Modifier::BOLD);
        }
        if italic {
            st = st.add_modifier(Modifier::ITALIC);
        }
        st
    };
    let link = Style::new().fg(t.link).add_modifier(Modifier::UNDERLINED);
    let text_of = |range: &[char]| range.iter().collect::<String>();

    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        let next = chars.get(i + 1).copied();
        match ch {
            '\\' if next.is_some_and(|n| n.is_ascii_punctuation()) => {
                buf.extend(next);
                i += 2;
            }
            '`' => {
                let n = chars[i..].iter().take_while(|c| **c == '`').count();
                let ticks = vec!['`'; n];
                if let Some(end) = find(&chars, i + n, &ticks) {
                    push(&mut out, &std::mem::take(&mut buf), style(bold, italic));
                    let code = text_of(&chars[i + n..end]);
                    push(&mut out, code.trim(), Style::new().fg(t.code));
                    i = end + n;
                } else {
                    buf.extend(&ticks);
                    i += n;
                }
            }
            '*' if next == Some('*') => {
                let opens = !bold
                    && chars.get(i + 2).is_some_and(|c| !c.is_whitespace())
                    && find(&chars, i + 2, &['*', '*']).is_some();
                if bold || opens {
                    push(&mut out, &std::mem::take(&mut buf), style(bold, italic));
                    bold = !bold;
                } else {
                    buf.push_str("**");
                }
                i += 2;
            }
            '*' => {
                let opens = !italic
                    && next.is_some_and(|c| !c.is_whitespace())
                    && find(&chars, i + 1, &['*']).is_some();
                if italic || opens {
                    push(&mut out, &std::mem::take(&mut buf), style(bold, italic));
                    italic = !italic;
                } else {
                    buf.push('*');
                }
                i += 1;
            }
            '[' => {
                if let Some((label, url, after)) = link_at(&chars, i) {
                    push(&mut out, &std::mem::take(&mut buf), style(bold, italic));
                    push(&mut out, &label, link);
                    if url != label && !url.is_empty() {
                        push(&mut out, &format!(" ({url})"), Style::new().fg(t.dim));
                    }
                    i = after;
                } else {
                    buf.push('[');
                    i += 1;
                }
            }
            'h' => {
                if let Some(end) = url_end(&chars, i) {
                    push(&mut out, &std::mem::take(&mut buf), style(bold, italic));
                    push(&mut out, &text_of(&chars[i..end]), link);
                    i = end;
                } else {
                    buf.push(ch);
                    i += 1;
                }
            }
            _ => {
                buf.push(ch);
                i += 1;
            }
        }
    }
    push(&mut out, &buf, style(bold, italic));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str, width: usize) -> Vec<String> {
        render(text, width, &Theme::default())
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    fn span<'a>(lines: &'a [Line<'static>], text: &str) -> &'a Span<'static> {
        lines
            .iter()
            .flat_map(|l| &l.spans)
            .find(|s| s.content.contains(text))
            .unwrap_or_else(|| panic!("no span holds {text:?}"))
    }

    #[test]
    fn inline_marks_are_removed_and_styled() {
        let t = Theme::default();
        let lines = render("a **bold** and *slanted* and `code` end", 80, &t);
        assert_eq!(
            rows("a **bold** and *slanted* and `code` end", 80),
            ["a bold and slanted and code end"]
        );
        assert!(
            span(&lines, "bold")
                .style
                .add_modifier
                .contains(Modifier::BOLD)
        );
        assert!(
            span(&lines, "slanted")
                .style
                .add_modifier
                .contains(Modifier::ITALIC)
        );
        assert_eq!(span(&lines, "code").style.fg, Some(t.code));
    }

    #[test]
    fn unmatched_marks_stay_as_written() {
        assert_eq!(
            rows("2 * 3 and a ** b and `open", 80),
            ["2 * 3 and a ** b and `open"]
        );
        assert_eq!(rows("snake_case_name stays", 80), ["snake_case_name stays"]);
    }

    #[test]
    fn links_keep_their_target() {
        let t = Theme::default();
        let lines = render(
            "see [the docs](https://example.com/a) or https://example.com/b.",
            80,
            &t,
        );
        assert_eq!(
            rows(
                "see [the docs](https://example.com/a) or https://example.com/b.",
                80
            ),
            ["see the docs (https://example.com/a) or https://example.com/b."]
        );
        assert!(
            span(&lines, "the docs")
                .style
                .add_modifier
                .contains(Modifier::UNDERLINED)
        );
        assert!(
            span(&lines, "example.com/b")
                .style
                .add_modifier
                .contains(Modifier::UNDERLINED)
        );
    }

    #[test]
    fn headings_lists_and_rules() {
        assert_eq!(
            rows("## Plan\n- one\n  - nested\n1. first\n- [x] done\n---", 40),
            [
                "Plan",
                "• one",
                "  • nested",
                "1. first",
                "☑ done",
                &"─".repeat(40)
            ]
        );
    }

    #[test]
    fn list_items_wrap_with_a_hanging_indent() {
        assert_eq!(rows("- alpha beta gamma", 12), ["• alpha beta", "  gamma"]);
    }

    #[test]
    fn callouts_get_a_label_and_a_bar() {
        let t = Theme::default();
        let lines = render("> [!WARNING]\n> Large files.\n\n> plain quote", 40, &t);
        let got = rows("> [!WARNING]\n> Large files.\n\n> plain quote", 40);
        assert_eq!(got, ["▎ Warning", "▎ Large files.", "", "▎ plain quote"]);
        assert_eq!(lines[1].spans[0].style.fg, Some(t.warn));
        assert_eq!(lines[3].spans[0].style.fg, Some(t.dim));
    }

    #[test]
    fn fenced_code_is_highlighted_and_keeps_its_spacing() {
        let t = Theme::default();
        let text = "```rust\nfn  main() {}\n```\nafter **x**";
        let lines = render(text, 40, &t);
        assert_eq!(rows(text, 40), ["  fn  main() {}", "after x"]);
        assert_eq!(span(&lines, "fn").style.fg, Some(t.keyword));
    }

    #[test]
    fn an_open_fence_renders_as_code() {
        assert_eq!(rows("```\n**not bold**", 40), ["  **not bold**"]);
    }
}
