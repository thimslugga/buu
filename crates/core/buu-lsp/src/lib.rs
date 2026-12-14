//! A small Language Server Protocol client. It starts a language server, sends it the
//! text of the files that change and collects its diagnostics. It has no Strands type.

mod client;
mod frame;

pub use client::{Client, Diagnostic, Severity};
pub use frame::{read_message, write_message};

use std::fmt::Write as _;
use std::path::Path;

/// Lines of diagnostics that `format_diagnostics` keeps.
pub const MAX_LINES: usize = 20;

/// The errors and the warnings of one file as text for the model, errors first, at most
/// `MAX_LINES` lines and a line that counts the rest. `None` when there is none to show.
pub fn format_diagnostics(server: &str, path: &Path, diagnostics: &[Diagnostic]) -> Option<String> {
    let mut shown: Vec<&Diagnostic> = diagnostics
        .iter()
        .filter(|d| matches!(d.severity, Severity::Error | Severity::Warning))
        .collect();
    if shown.is_empty() {
        return None;
    }
    shown.sort_by_key(|d| (d.severity, d.line, d.column));
    let mut out = format!("Diagnostics ({server}):");
    for d in shown.iter().take(MAX_LINES) {
        let code = d
            .code
            .as_deref()
            .map(|c| format!(" {c}"))
            .unwrap_or_default();
        let message = d.message.lines().next().unwrap_or("");
        let _ = write!(
            out,
            "\n{}:{}:{} {}{code} {message}",
            path.display(),
            d.line + 1,
            d.column + 1,
            d.severity.label()
        );
    }
    if shown.len() > MAX_LINES {
        let _ = write!(out, "\n... and {} more", shown.len() - MAX_LINES);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(severity: Severity, line: u32, message: &str) -> Diagnostic {
        Diagnostic {
            line,
            column: 4,
            severity,
            code: Some("F821".into()),
            message: message.into(),
        }
    }

    #[test]
    fn thirty_diagnostics_give_twenty_lines_errors_first_and_a_count() {
        let mut all: Vec<Diagnostic> = (0..15).map(|n| d(Severity::Warning, n, "w")).collect();
        all.extend((0..15).map(|n| d(Severity::Error, 100 + n, "e")));
        let text = format_diagnostics("ruff", Path::new("a.py"), &all).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Diagnostics (ruff):");
        assert_eq!(lines.len(), 1 + MAX_LINES + 1);
        assert_eq!(lines[1], "a.py:101:5 error F821 e");
        assert!(lines[15].contains("error") && lines[16].contains("warning"));
        assert_eq!(lines[21], "... and 10 more");
    }

    #[test]
    fn hints_and_information_are_left_out_and_a_clean_file_has_no_text() {
        let all = [d(Severity::Hint, 0, "h"), d(Severity::Information, 1, "i")];
        assert_eq!(format_diagnostics("x", Path::new("a.py"), &all), None);
        assert_eq!(format_diagnostics("x", Path::new("a.py"), &[]), None);
    }

    #[test]
    fn a_multi_line_message_shows_its_first_line() {
        let all = [d(Severity::Error, 0, "first\nsecond")];
        let text = format_diagnostics("x", Path::new("a.py"), &all).unwrap();
        assert!(text.ends_with("error F821 first"), "{text}");
    }
}
