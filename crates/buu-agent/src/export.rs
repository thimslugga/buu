//! A conversation as a Markdown file that a person can read.

use std::fmt::Write as _;

use crate::driver::{HistoryItem, UiEvent};

/// Lines of the output of a failed call that the file keeps.
const OUTPUT_LINES: usize = 40;

/// What the file says about the session.
pub struct ExportMeta {
    pub session: String,
    pub project: String,
    pub model: String,
    /// The time of the export, as text. The caller gives it, and a test uses a fixed one.
    pub exported: String,
}

/// A one-line description of a tool input (the command, the path, the task or the
/// code), and the path.
pub fn summarize_input(raw: &str) -> (String, Option<String>) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else {
        return (raw.chars().take(80).collect(), None);
    };
    let path = v.get("path").and_then(|s| s.as_str()).map(str::to_owned);
    for key in ["command", "path", "url", "task", "code"] {
        if let Some(s) = v.get(key).and_then(|s| s.as_str()) {
            let line = s.lines().next().unwrap_or("").chars().take(100).collect();
            return (line, path);
        }
    }
    let empty = v.as_object().is_some_and(serde_json::Map::is_empty);
    let text = if empty {
        String::new()
    } else {
        raw.chars().take(80).collect()
    };
    (text, path)
}

/// Writes `text` to a new file at `path`. A file that exists is not touched.
///
/// # Errors
///
/// Returns the text for a notice: that the file exists, or the I/O error.
pub fn write_new(path: &std::path::Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => format!(
                "{} exists: give another path or remove the file",
                path.display()
            ),
            _ => format!("export failed: {}: {e}", path.display()),
        })?;
    file.write_all(text.as_bytes())
        .map_err(|e| format!("export failed: {}: {e}", path.display()))
}

/// `secs` since the Unix epoch as `2026-12-12 10:31 UTC`.
pub fn utc_text(secs: u64) -> String {
    let days = secs / 86_400;
    let minutes = secs % 86_400 / 60;
    // The days since 0000-03-01, in the form of the civil calendar of Howard Hinnant.
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        minutes / 60,
        minutes % 60
    )
}

struct Call {
    id: String,
    name: String,
    summary: String,
    /// `None` until the result arrives.
    ok: Option<bool>,
    output: String,
}

enum Block {
    Text(String),
    Call(Call),
}

/// A fence that the text cannot end: longer than the longest run of backticks in it.
fn fence(text: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    "`".repeat((longest + 1).max(3))
}

fn write_call(out: &mut String, call: &Call) {
    let state = match call.ok {
        Some(true) => "ok",
        Some(false) => "failed",
        None => "no result",
    };
    let summary = if call.summary.is_empty() {
        String::new()
    } else {
        format!(" {}", call.summary)
    };
    let _ = writeln!(out, "- `{}`{summary} ({state})", call.name);
    if call.ok != Some(false) || call.output.trim().is_empty() {
        return;
    }
    let lines: Vec<&str> = call.output.lines().collect();
    let mut shown = lines[..lines.len().min(OUTPUT_LINES)].join("\n");
    if lines.len() > OUTPUT_LINES {
        let _ = write!(shown, "\n... {} more lines", lines.len() - OUTPUT_LINES);
    }
    let fence = fence(&shown);
    out.push_str("\n  <details><summary>output</summary>\n\n");
    let _ = writeln!(out, "  {fence}text");
    for line in shown.lines() {
        let _ = writeln!(out, "  {line}");
    }
    let _ = write!(out, "  {fence}\n\n  </details>\n");
}

fn write_answer(out: &mut String, blocks: &[Block]) {
    if blocks.is_empty() {
        return;
    }
    out.push_str("## buu\n\n");
    let mut in_list = false;
    for block in blocks {
        match block {
            Block::Text(text) => {
                if in_list {
                    out.push('\n');
                    in_list = false;
                }
                out.push_str(text.trim_end());
                out.push_str("\n\n");
            }
            Block::Call(call) => {
                write_call(out, call);
                in_list = true;
            }
        }
    }
    if in_list {
        out.push('\n');
    }
}

/// The Markdown text of a conversation, and the number of messages in it: the prompts
/// and the texts of the answers.
pub fn markdown(items: &[HistoryItem], meta: &ExportMeta) -> (String, usize) {
    let mut out = format!(
        "# buu session {}\n\n- Project: {}\n- Model: {}\n- Exported: {}\n\n",
        meta.session, meta.project, meta.model, meta.exported
    );
    let (mut count, mut answer) = (0, Vec::new());
    for item in items {
        match item {
            HistoryItem::User(text) => {
                write_answer(&mut out, &answer);
                answer.clear();
                let _ = write!(out, "## User\n\n{}\n\n", text.trim_end());
                count += 1;
            }
            HistoryItem::Agent(UiEvent::Text { text }) => {
                answer.push(Block::Text(text.clone()));
                count += 1;
            }
            HistoryItem::Agent(UiEvent::ToolStart {
                id, name, input, ..
            }) => answer.push(Block::Call(Call {
                id: id.clone(),
                name: name.clone(),
                summary: summarize_input(input).0,
                ok: None,
                output: String::new(),
            })),
            HistoryItem::Agent(UiEvent::ToolEnd { id, ok, output, .. }) => {
                let found = answer.iter_mut().find_map(|b| match b {
                    Block::Call(c) if c.id == *id => Some(c),
                    _ => None,
                });
                if let Some(call) = found {
                    call.ok = Some(*ok);
                    call.output.clone_from(output);
                }
            }
            HistoryItem::Agent(_) => {}
        }
    }
    write_answer(&mut out, &answer);
    while out.ends_with("\n\n") {
        out.pop();
    }
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> ExportMeta {
        ExportMeta {
            session: "a418a51d".into(),
            project: "buu".into(),
            model: "anthropic/claude-opus-5-5".into(),
            exported: "2026-12-12 10:31 UTC".into(),
        }
    }

    fn text(t: &str) -> HistoryItem {
        HistoryItem::Agent(UiEvent::Text { text: t.into() })
    }

    fn start(id: &str, name: &str, input: &str) -> HistoryItem {
        HistoryItem::Agent(UiEvent::ToolStart {
            id: id.into(),
            name: name.into(),
            input: input.into(),
            parent: None,
        })
    }

    fn end(id: &str, ok: bool, output: &str) -> HistoryItem {
        HistoryItem::Agent(UiEvent::ToolEnd {
            id: id.into(),
            name: String::new(),
            ok,
            output: output.into(),
            diff: None,
            parent: None,
        })
    }

    #[test]
    fn a_conversation_becomes_the_expected_file() {
        let items = [
            HistoryItem::User("Fix the failing test.".into()),
            text("I read the test first."),
            start("1", "read", r#"{"path":"crates/buu-tui/src/num.rs"}"#),
            start("2", "shell", r#"{"command":"cargo test -p buu-tui"}"#),
            end("1", true, "file text"),
            end("2", false, "test num::tests::ratio_of_zero ... FAILED"),
            text("The test fails because `ratio` divides by zero."),
        ];
        let (file, count) = markdown(&items, &meta());
        assert_eq!(count, 3);
        let want = "\
# buu session a418a51d

- Project: buu
- Model: anthropic/claude-opus-5-5
- Exported: 2026-12-12 10:31 UTC

## User

Fix the failing test.

## buu

I read the test first.

- `read` crates/buu-tui/src/num.rs (ok)
- `shell` cargo test -p buu-tui (failed)

  <details><summary>output</summary>

  ```text
  test num::tests::ratio_of_zero ... FAILED
  ```

  </details>

The test fails because `ratio` divides by zero.
";
        assert_eq!(file, want);
    }

    #[test]
    fn a_fence_in_the_output_gets_a_longer_fence() {
        let items = [
            HistoryItem::User("go".into()),
            start("1", "shell", r#"{"command":"cat x.md"}"#),
            end("1", false, "before\n```rust\ncode\n```\nafter"),
        ];
        let (file, _) = markdown(&items, &meta());
        assert!(file.contains("  ````text\n"), "{file}");
        assert!(file.contains("  ````\n"), "{file}");
    }

    #[test]
    fn a_long_output_is_cut_and_the_rest_is_counted() {
        let long = (1..=100)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let items = [
            start("1", "shell", r#"{"command":"x"}"#),
            end("1", false, &long),
        ];
        let (file, _) = markdown(&items, &meta());
        assert!(
            file.contains("  line 40\n") && !file.contains("line 41"),
            "{file}"
        );
        assert!(file.contains("  ... 60 more lines\n"), "{file}");
    }

    #[test]
    fn an_empty_conversation_has_no_messages_and_the_file_ends_with_one_newline() {
        let (file, count) = markdown(&[], &meta());
        assert_eq!(count, 0);
        assert!(file.ends_with("UTC\n") && !file.ends_with("\n\n"));
        let (file, _) = markdown(&[HistoryItem::User("hi".into())], &meta());
        assert!(file.ends_with("hi\n") && !file.ends_with("\n\n"));
    }

    #[test]
    fn a_new_file_is_written_and_an_old_one_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.md");
        write_new(&path, "first").unwrap();
        let err = write_new(&path, "second").unwrap_err();
        assert!(err.contains("exists"), "{err}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first");
        let err = write_new(&dir.path().join("no/such/out.md"), "x").unwrap_err();
        assert!(err.starts_with("export failed"), "{err}");
    }

    #[test]
    fn a_call_with_no_result_says_so() {
        let (file, _) = markdown(&[start("1", "read", r#"{"path":"a"}"#)], &meta());
        assert!(file.contains("- `read` a (no result)"), "{file}");
    }

    #[test]
    fn the_time_is_formatted_from_the_epoch() {
        assert_eq!(utc_text(0), "1970-01-01 00:00 UTC");
        assert_eq!(utc_text(1_781_260_260), "2026-06-12 10:31 UTC");
        assert_eq!(utc_text(951_782_400), "2000-02-29 00:00 UTC");
    }

    #[test]
    fn a_tool_input_has_a_one_line_summary() {
        assert_eq!(
            summarize_input(r#"{"command":"ls\nmore"}"#),
            ("ls".to_owned(), None)
        );
        assert_eq!(
            summarize_input(r#"{"url":"https://a.b/c","prompt":"p"}"#).0,
            "https://a.b/c"
        );
        assert_eq!(
            summarize_input(r#"{"path":"a/b.rs","x":1}"#),
            ("a/b.rs".to_owned(), Some("a/b.rs".to_owned()))
        );
        assert_eq!(summarize_input("{}"), (String::new(), None));
        assert_eq!(summarize_input("not json").0, "not json");
    }
}
