//! Completion of file paths after `@` in the input box: the list of paths, the ranking,
//! and the popup that shows the matches.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use buu_agent::protect::Protect;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Padding, Paragraph};

use crate::commands::{self, CommandInfo};
use crate::theme::Theme;
use crate::{App, KeyOutcome, num, text};

/// The most paths that a list keeps.
pub const MAX_PATHS: usize = 20_000;
/// The most rows that the popup shows.
const ROWS: usize = 8;
/// Directories that the walk outside a repository does not enter.
const SKIPPED: &[&str] = &["target", "node_modules"];
/// How deep the walk outside a repository goes.
const DEPTH: usize = 4;

/// The start of the word at the cursor and its query, when the word starts with `@` at
/// the start of the text or after white space. `cursor` is a character index. The
/// start is the character index of the `@`. A path in quotes, `@"my notes/p`, can
/// have spaces. A closed quote ends the word.
pub fn token_at(input: &str, cursor: usize, trigger: char) -> Option<(usize, String)> {
    let chars: Vec<char> = input.chars().collect();
    let cursor = cursor.min(chars.len());
    let before = &chars[..cursor];
    let at_word_start = |i: usize| i == 0 || chars[i - 1].is_whitespace();
    // A quoted word: the last `@"` before the cursor, with no other quote after it.
    let quoted = (0..cursor.saturating_sub(1))
        .rev()
        .find(|&i| chars[i] == trigger && chars[i + 1] == '"' && at_word_start(i));
    if let Some(i) = quoted
        && !before[i + 2..].contains(&'"')
    {
        return Some((i, before[i + 2..].iter().collect()));
    }
    let start = before
        .iter()
        .rposition(|c| c.is_whitespace())
        .map_or(0, |i| i + 1);
    (before.get(start) == Some(&trigger) && !before[start..].contains(&'"'))
        .then(|| (start, before[start + 1..].iter().collect()))
}

/// The paths of a project and the directories between them.
#[derive(Debug, Default)]
pub struct Index {
    paths: Vec<String>,
    lower: Vec<String>,
}

impl Index {
    /// Takes the files. Each directory above a file becomes a path that ends in `/`.
    pub fn new(files: Vec<String>) -> Self {
        let mut dirs = BTreeSet::new();
        for file in &files {
            for (i, _) in file.match_indices('/') {
                dirs.insert(file[..=i].to_owned());
            }
        }
        let mut paths: Vec<String> = dirs.into_iter().chain(files).collect();
        paths.sort_unstable();
        let lower = paths.iter().map(|p| p.to_lowercase()).collect();
        Self { paths, lower }
    }

    pub fn len(&self) -> usize {
        self.paths.len()
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    /// The paths that contain `query`, in any case, best first, at most `limit`, and
    /// the number of all matches. A match in the last name of a path comes before a match
    /// in a directory name, and a shorter path comes first. The path that is the
    /// query is left out.
    pub fn rank(&self, query: &str, limit: usize) -> (Vec<&str>, usize) {
        let q = query.to_lowercase();
        let mut hits: Vec<(bool, usize, usize)> = self
            .lower
            .iter()
            .enumerate()
            .filter(|(_, p)| p.contains(&q) && **p != q)
            .map(|(i, p)| {
                let name = p.trim_end_matches('/').rsplit('/').next().unwrap_or(p);
                (!name.contains(&q), p.len(), i)
            })
            .collect();
        let total = hits.len();
        if hits.len() > limit {
            hits.select_nth_unstable(limit);
            hits.truncate(limit);
        }
        hits.sort_unstable();
        (
            hits.into_iter()
                .map(|(_, _, i)| self.paths[i].as_str())
                .collect(),
            total,
        )
    }
}

/// The paths in the output of `git ls-files -z`.
pub fn parse_git(output: &[u8]) -> Vec<String> {
    output
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect()
}

/// The files of the project at `dir`, without the paths that `protect` covers: the
/// files that git tracks and the new files that it does not ignore, or, outside a
/// repository, the files to a depth of four.
pub fn scan(dir: &Path, protect: &Protect) -> Vec<String> {
    let git = std::process::Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(dir)
        .output();
    let mut files = match git {
        Ok(out) if out.status.success() => parse_git(&out.stdout),
        _ => {
            let mut files = Vec::new();
            walk(dir, "", 0, &mut files);
            files
        }
    };
    files.retain(|p| !protect.is_protected(&dir.join(p).to_string_lossy()));
    files.truncate(MAX_PATHS);
    files
}

fn walk(root: &Path, rel: &str, depth: usize, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(root.join(rel)) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = if rel.is_empty() {
            name.clone()
        } else {
            format!("{rel}/{name}")
        };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if depth < DEPTH && !name.starts_with('.') && !SKIPPED.contains(&name.as_str()) {
                walk(root, &path, depth + 1, out);
            }
        } else if kind.is_file() && out.len() < MAX_PATHS {
            out.push(path);
        }
    }
}

/// The commands that contain `query` in the name, best first, at most `limit`, and the
/// count of all matches. A name that starts with the query comes first.
pub fn rank_commands<'a>(
    list: &'a [CommandInfo],
    query: &str,
    limit: usize,
) -> (Vec<&'a CommandInfo>, usize) {
    let q = query.to_lowercase();
    let mut hits: Vec<(bool, usize)> = list
        .iter()
        .enumerate()
        .filter(|(_, c)| c.name.to_lowercase().contains(&q))
        .map(|(i, c)| (!c.name.to_lowercase().starts_with(&q), i))
        .collect();
    hits.sort_unstable();
    let total = hits.len();
    hits.truncate(limit);
    (hits.into_iter().map(|(_, i)| &list[i]).collect(), total)
}

/// What the popup completes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A project path after `@`.
    Path,
    /// A command name after `/`.
    Command,
}

/// The open popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Popup {
    pub kind: Kind,
    /// Character index of the `@` or the `/`.
    pub start: usize,
    /// What a row puts in the text: a path, or a command name.
    pub matches: Vec<String>,
    /// What a row shows.
    pub labels: Vec<String>,
    pub selected: usize,
    pub total: usize,
}

/// What the input box knows about completion.
#[derive(Debug, Default)]
pub struct State {
    pub popup: Option<Popup>,
    /// The paths of the project, as of the last scan.
    pub index: Option<Arc<Index>>,
    /// The commands, read again each time the popup opens.
    pub commands: Vec<CommandInfo>,
    /// A scan is wanted, and the event loop starts it.
    pub wanted: bool,
    scanning: bool,
    /// The `@` that Esc closed. The popup stays closed until that word ends.
    dismissed: Option<usize>,
}

impl State {
    /// True once, when the event loop should start a scan.
    pub fn take_wanted(&mut self) -> bool {
        let want = std::mem::take(&mut self.wanted) && !self.scanning;
        self.scanning |= want;
        want
    }
}

/// A row of the command popup: the name with its hint, then the description.
fn command_label(c: &CommandInfo) -> String {
    let head = if c.hint.is_empty() {
        format!("/{}", c.name)
    } else {
        format!("/{} {}", c.name, c.hint)
    };
    format!("{head:<24} {}", c.description)
}

/// What goes into the prompt for a path. A path with a space gets quotes.
fn insertion(kind: Kind, path: &str) -> String {
    if kind == Kind::Command {
        return format!("/{path} ");
    }
    match (path.contains(' '), path.ends_with('/')) {
        (false, false) => format!("@{path} "),
        (false, true) => format!("@{path}"),
        (true, false) => format!("@\"{path}\" "),
        (true, true) => format!("@\"{path}"),
    }
}

impl App {
    /// Opens, updates or closes the popup for the word at the cursor.
    pub(crate) fn refresh_completion(&mut self) {
        let path = token_at(&self.input, self.cursor, '@').map(|t| (Kind::Path, t));
        // A command name is the first word of the input.
        let command = token_at(&self.input, self.cursor, '/')
            .filter(|(start, _)| *start == 0)
            .map(|t| (Kind::Command, t));
        let Some((kind, (start, query))) = path.or(command) else {
            self.complete.popup = None;
            self.complete.dismissed = None;
            return;
        };
        if self.complete.dismissed == Some(start) {
            return;
        }
        let opening = self.complete.popup.is_none();
        let (matches, labels, total) = match kind {
            Kind::Path => {
                self.complete.wanted |= opening;
                match &self.complete.index {
                    Some(index) => {
                        let (m, total) = index.rank(&query, ROWS);
                        let m: Vec<String> = m.into_iter().map(str::to_owned).collect();
                        (m.clone(), m, total)
                    }
                    None => (Vec::new(), Vec::new(), 0),
                }
            }
            Kind::Command => {
                if opening {
                    self.complete.commands = commands::list(&self.commands);
                }
                let (found, total) = rank_commands(&self.complete.commands, &query, ROWS);
                let names = found.iter().map(|c| c.name.clone()).collect();
                let labels = found.iter().map(|c| command_label(c)).collect();
                (names, labels, total)
            }
        };
        let keep = self
            .complete
            .popup
            .as_ref()
            .filter(|p| p.start == start)
            .map_or(0, |p| p.selected);
        self.complete.popup = Some(Popup {
            kind,
            start,
            selected: keep.min(matches.len().saturating_sub(1)),
            matches,
            labels,
            total,
        });
    }

    /// A scan finished.
    pub fn set_index(&mut self, files: Vec<String>) {
        self.complete.scanning = false;
        self.complete.index = Some(Arc::new(Index::new(files)));
        self.refresh_completion();
    }

    /// Takes a key while the popup is open. `None` when it is not, or when the key is
    /// not one of the popup.
    pub(crate) fn completion_key(&mut self, key: KeyEvent) -> Option<KeyOutcome> {
        let popup = self.complete.popup.as_mut()?;
        match key.code {
            KeyCode::Esc => {
                self.complete.dismissed = Some(popup.start);
                self.complete.popup = None;
            }
            KeyCode::Up => popup.selected = popup.selected.saturating_sub(1),
            KeyCode::Down => {
                popup.selected = (popup.selected + 1).min(popup.matches.len().saturating_sub(1));
            }
            // Enter sends a command line as it is. Tab completes the name.
            KeyCode::Tab | KeyCode::Enter
                if !popup.matches.is_empty()
                    && (key.code == KeyCode::Tab || popup.kind == Kind::Path) =>
            {
                let (start, path) = (popup.start, popup.matches[popup.selected].clone());
                let with = insertion(popup.kind, &path);
                self.replace_word(start, &with);
            }
            _ => return None,
        }
        Some(KeyOutcome::None)
    }

    /// Replaces the text from character `start` to the cursor.
    fn replace_word(&mut self, start: usize, with: &str) {
        let chars: Vec<char> = self.input.chars().collect();
        let end = self.cursor.min(chars.len());
        let mut text: String = chars[..start].iter().collect();
        text.push_str(with);
        text.extend(&chars[end..]);
        self.input = text;
        self.cursor = start + with.chars().count();
        // A directory keeps the popup open, and a file closes it.
        self.refresh_completion();
    }
}

/// Draws the popup above the input box, at the bottom of `conv`.
pub fn draw(f: &mut Frame, conv: Rect, app: &App, t: &Theme) {
    let Some(popup) = &app.complete.popup else {
        return;
    };
    let rows = popup.matches.len().max(1);
    let h = num::cells(rows + 2).min(conv.height);
    let w = conv.width.min(72);
    if h < 3 || w < 12 {
        return;
    }
    let area = Rect {
        x: conv.x,
        y: conv.y + conv.height - h,
        width: w,
        height: h,
    };
    let title = if popup.matches.is_empty() {
        match popup.kind {
            Kind::Path => " files ".to_owned(),
            Kind::Command => " commands ".to_owned(),
        }
    } else {
        format!(" {} of {} ", popup.matches.len(), popup.total)
    };
    let block = Block::bordered()
        .border_style(Style::new().fg(t.dim))
        .padding(Padding::horizontal(1))
        .title_top(title);
    let inner = block.inner(area);
    let width = usize::from(inner.width);
    let lines: Vec<Line> = if popup.matches.is_empty() {
        let note = if popup.kind == Kind::Path && app.complete.index.is_none() {
            "listing files"
        } else {
            "no match"
        };
        vec![Line::styled(note, Style::new().fg(t.dim))]
    } else {
        popup
            .labels
            .iter()
            .enumerate()
            .map(|(i, label)| {
                // A long path keeps its end, where the name is.
                let shown = match popup.kind {
                    Kind::Path => text::clip_start(label, width),
                    Kind::Command => text::clip(label, width),
                };
                if i == popup.selected {
                    Line::styled(
                        shown,
                        Style::new().fg(t.accent).add_modifier(Modifier::REVERSED),
                    )
                } else {
                    Line::styled(shown, Style::new().fg(t.text))
                }
            })
            .collect()
    };
    f.render_widget(Clear, area);
    f.render_widget(Paragraph::new(lines).block(block), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{draw, num};
    use crossterm::event::{KeyEventKind, KeyEventState, KeyModifiers};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        }
    }

    fn type_str(app: &mut App, s: &str) {
        for c in s.chars() {
            app.on_key(key(KeyCode::Char(c)));
        }
    }

    fn files(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn app(list: &[&str]) -> App {
        let mut app = App::new("m".into(), "s".into());
        app.set_index(files(list));
        app
    }

    fn screen(app: &App) -> String {
        let (w, h) = (90, 24);
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        let buf = t.backend().buffer().clone();
        (0..h)
            .map(|y| {
                (0..w)
                    .map(|x| buf[(x, y)].symbol().to_owned())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn the_word_starts_with_an_at_sign_at_the_start_or_after_a_space() {
        assert_eq!(token_at("@src", 4, '@'), Some((0, "src".into())));
        assert_eq!(token_at("fix @src/m", 10, '@'), Some((4, "src/m".into())));
        assert_eq!(token_at("a@b.com", 7, '@'), None);
        assert_eq!(
            token_at("@src rest", 9, '@'),
            None,
            "the cursor is outside the word"
        );
        assert_eq!(token_at("@src rest", 4, '@'), Some((0, "src".into())));
        assert_eq!(token_at("naïve @é", 8, '@'), Some((6, "é".into())));
        assert_eq!(token_at("@", 1, '@'), Some((0, String::new())));
    }

    #[test]
    fn a_quoted_word_can_have_spaces_and_a_closed_quote_ends_it() {
        assert_eq!(token_at("@\"my no", 7, '@'), Some((0, "my no".into())));
        assert_eq!(token_at("@\"my notes/p.md\" x", 18, '@'), None);
        assert_eq!(token_at("see @\"a b", 9, '@'), Some((4, "a b".into())));
    }

    #[test]
    fn a_match_in_the_name_comes_before_one_in_a_directory_and_shorter_comes_first() {
        let index = Index::new(files(&[
            "num/readme.md",
            "src/numbers.rs",
            "src/deep/dir/num.rs",
            "src/other.rs",
            "Num.txt",
        ]));
        let (found, total) = index.rank("NUM", 10);
        assert_eq!(
            found,
            [
                "num/",
                "Num.txt",
                "src/numbers.rs",
                "src/deep/dir/num.rs",
                "num/readme.md"
            ]
        );
        assert_eq!(total, 5);
        assert_eq!(index.rank("num", 2).0.len(), 2);
        assert_eq!(index.rank("num", 2).1, 5);
        assert_eq!(index.rank("zzz", 5).0, Vec::<&str>::new());
    }

    #[test]
    fn the_index_adds_the_directories_and_leaves_out_the_query_itself() {
        let index = Index::new(files(&["a/b/c.rs", "a/d.rs"]));
        assert_eq!(index.len(), 4);
        let (inside, _) = index.rank("a/", 10);
        assert_eq!(inside, ["a/b/", "a/d.rs", "a/b/c.rs"]);
        let (inside, _) = index.rank("a/b/", 10);
        assert_eq!(inside, ["a/b/c.rs"], "the directory is not its own match");
    }

    #[test]
    fn git_output_splits_at_the_zero_bytes() {
        assert_eq!(
            parse_git(b"a/b.rs\0c d.rs\0\xc3\xa9.rs\0"),
            ["a/b.rs", "c d.rs", "é.rs"]
        );
        assert_eq!(parse_git(b""), Vec::<String>::new());
    }

    #[test]
    fn the_walk_skips_hidden_and_build_directories_and_deep_ones() {
        let dir = tempfile::tempdir().unwrap();
        for p in [
            "keep.txt",
            ".git/config",
            "target/x.o",
            "node_modules/m.js",
            "a/b/c/d/ok.txt",
            "a/b/c/d/e/too-deep.txt",
            ".hidden/h.txt",
        ] {
            let path = dir.path().join(p);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        let mut found = scan(dir.path(), &Protect::default());
        found.sort();
        assert_eq!(found, ["a/b/c/d/ok.txt", "keep.txt"]);
    }

    #[test]
    fn a_protected_path_is_not_listed() {
        let dir = tempfile::tempdir().unwrap();
        for p in [".env", "src/.env", "src/main.rs", "secrets/key.pem"] {
            let path = dir.path().join(p);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        let protect = Protect::new(
            vec![".env".into(), "secrets".into()],
            dir.path().to_path_buf(),
            None,
        );
        // The walk lists hidden files, so the filter is what leaves them out.
        let mut found = scan(dir.path(), &protect);
        found.sort();
        assert_eq!(found, ["src/main.rs"]);
    }

    #[test]
    fn typing_an_at_sign_opens_the_popup_with_the_matches() {
        let mut app = app(&["src/num.rs", "src/text.rs", "README.md"]);
        type_str(&mut app, "see @nu");
        let popup = app.complete.popup.as_ref().unwrap();
        assert_eq!(popup.matches, ["src/num.rs"]);
        assert!(screen(&app).contains("src/num.rs"));
        assert!(screen(&app).contains("1 of 1"));
        assert!(app.complete.wanted, "opening asks for a new scan");
    }

    #[test]
    fn tab_puts_the_path_in_and_closes_the_popup() {
        let mut app = app(&["src/num.rs", "src/text.rs"]);
        type_str(&mut app, "see @nu");
        assert_eq!(app.on_key(key(KeyCode::Tab)), KeyOutcome::None);
        assert_eq!(app.input, "see @src/num.rs ");
        assert_eq!(app.cursor, 16);
        assert!(app.complete.popup.is_none());
        type_str(&mut app, "now");
        assert!(app.complete.popup.is_none());
    }

    #[test]
    fn enter_with_the_popup_open_does_not_send_the_prompt() {
        let mut app = app(&["src/num.rs"]);
        type_str(&mut app, "@nu");
        assert_eq!(app.on_key(key(KeyCode::Enter)), KeyOutcome::None);
        assert_eq!(app.input, "@src/num.rs ");
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            KeyOutcome::Submit("@src/num.rs".into())
        );
    }

    #[test]
    fn a_directory_keeps_the_popup_open_with_its_content() {
        let mut app = app(&["src/num.rs", "src/ui/x.rs", "README.md"]);
        type_str(&mut app, "@ui");
        assert_eq!(app.complete.popup.as_ref().unwrap().matches[0], "src/ui/");
        app.on_key(key(KeyCode::Tab));
        assert_eq!(app.input, "@src/ui/");
        let popup = app.complete.popup.as_ref().unwrap();
        assert_eq!(popup.matches, ["src/ui/x.rs"]);
    }

    #[test]
    fn esc_closes_the_popup_and_keeps_the_text_until_the_word_ends() {
        let mut app = app(&["src/num.rs"]);
        type_str(&mut app, "@nu");
        app.on_key(key(KeyCode::Esc));
        assert!(app.complete.popup.is_none());
        assert_eq!(app.input, "@nu");
        type_str(&mut app, "m");
        assert!(
            app.complete.popup.is_none(),
            "it stays closed for this word"
        );
        type_str(&mut app, " @n");
        assert!(app.complete.popup.is_some());
    }

    #[test]
    fn up_and_down_move_the_selection() {
        let mut app = app(&["a1.rs", "a2.rs", "a3.rs"]);
        type_str(&mut app, "@a");
        app.on_key(key(KeyCode::Down));
        app.on_key(key(KeyCode::Down));
        app.on_key(key(KeyCode::Down));
        assert_eq!(app.complete.popup.as_ref().unwrap().selected, 2);
        app.on_key(key(KeyCode::Up));
        app.on_key(key(KeyCode::Tab));
        assert_eq!(app.input, "@a2.rs ");
    }

    #[test]
    fn a_path_with_a_space_goes_in_with_quotes() {
        let mut app = app(&["my notes/plan.md"]);
        type_str(&mut app, "@plan");
        app.on_key(key(KeyCode::Tab));
        assert_eq!(app.input, "@\"my notes/plan.md\" ");
        let mut app = crate::complete::tests::app(&["my notes/plan.md"]);
        type_str(&mut app, "@notes");
        app.on_key(key(KeyCode::Tab));
        assert_eq!(app.input, "@\"my notes/");
        assert!(app.complete.popup.is_some());
    }

    #[test]
    fn without_the_popup_the_keys_work_as_before() {
        let mut app = app(&["a.rs"]);
        type_str(&mut app, "hello");
        assert!(app.complete.popup.is_none());
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            KeyOutcome::Submit("hello".into())
        );
        type_str(&mut app, "a@b.com");
        assert!(app.complete.popup.is_none());
    }

    #[test]
    fn before_the_scan_ends_the_popup_says_so_and_then_fills() {
        let mut app = App::new("m".into(), "s".into());
        type_str(&mut app, "@a");
        assert!(screen(&app).contains("listing files"));
        assert!(app.complete.take_wanted());
        assert!(!app.complete.take_wanted(), "one scan at a time");
        app.set_index(files(&["a.rs"]));
        assert_eq!(app.complete.popup.as_ref().unwrap().matches, ["a.rs"]);
    }

    #[test]
    fn a_small_terminal_still_draws_the_popup_above_the_input_box() {
        let mut app = app(&["a1.rs", "a2.rs", "a3.rs", "a4.rs"]);
        type_str(&mut app, "@a");
        let (w, h) = (60, 9);
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| draw(f, &app)).unwrap();
        let rows: Vec<String> = (0..h)
            .map(|y| {
                (0..w)
                    .map(|x| t.backend().buffer()[(x, y)].symbol().to_owned())
                    .collect()
            })
            .collect();
        let popup_row = rows.iter().position(|r| r.contains("a1.rs")).unwrap();
        let input_row = rows.iter().position(|r| r.contains("› @a")).unwrap();
        assert!(popup_row < input_row, "{rows:#?}");
        let _ = num::cells(1);
    }

    fn with_commands() -> (App, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("review.md"),
            "---\ndescription: Review the staged changes\nargument-hint: [focus]\n---\nx",
        )
        .unwrap();
        let mut app = App::new("m".into(), "s".into());
        app.commands = vec![(commands::CommandSource::Project, dir.path().to_path_buf())];
        (app, dir)
    }

    #[test]
    fn a_slash_opens_the_popup_with_the_commands_that_match() {
        let (mut app, _dir) = with_commands();
        type_str(&mut app, "/re");
        let popup = app.complete.popup.as_ref().unwrap();
        assert_eq!(popup.kind, Kind::Command);
        assert_eq!(popup.matches, ["resume", "review"]);
        let shown = screen(&app);
        assert!(shown.contains("/review [focus]") && shown.contains("Review the staged changes"));
        assert!(!app.complete.wanted, "a command list needs no file scan");
    }

    #[test]
    fn tab_completes_the_name_and_enter_sends_the_line_as_typed() {
        let (mut app, _dir) = with_commands();
        type_str(&mut app, "/rev");
        assert_eq!(app.on_key(key(KeyCode::Tab)), KeyOutcome::None);
        assert_eq!(app.input, "/review ");
        assert!(
            app.complete.popup.is_none(),
            "the popup closes after the space"
        );
        app.input.clear();
        app.cursor = 0;
        type_str(&mut app, "/rev");
        assert_eq!(
            app.on_key(key(KeyCode::Enter)),
            KeyOutcome::Submit("/rev".into())
        );
    }

    #[test]
    fn a_slash_after_the_first_word_does_not_open_the_popup() {
        let (mut app, _dir) = with_commands();
        type_str(&mut app, "see /re");
        assert!(app.complete.popup.is_none());
    }

    #[test]
    fn a_file_added_after_the_start_shows_in_the_next_popup() {
        let (mut app, dir) = with_commands();
        type_str(&mut app, "/");
        assert!(
            !app.complete
                .popup
                .as_ref()
                .unwrap()
                .matches
                .contains(&"later".into())
        );
        app.on_key(key(KeyCode::Esc));
        app.input.clear();
        app.cursor = 0;
        app.refresh_completion();
        std::fs::write(dir.path().join("later.md"), "x").unwrap();
        type_str(&mut app, "/la");
        assert_eq!(app.complete.popup.as_ref().unwrap().matches, ["later"]);
    }
}
