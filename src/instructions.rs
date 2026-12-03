//! Project instructions from the directories above the working directory.
//!
//! The harness gives the model the `AGENTS.md` of the working directory with each
//! user turn. A crate inside a repository also depends on the rules at the
//! repository root, so this module loads the `AGENTS.md` files from the root
//! down to the parent of the working directory. They go into the system prompt.
//!
//! Nothing above the repository root is read, and a link that leaves the
//! repository is not followed. Outside a git repository there is nothing to add.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const AGENTS_FILE: &str = "AGENTS.md";

/// Longest text taken from one file, in chars. The harness uses the same limit
/// for the file of the working directory.
const MAX_CHARS: usize = 16_000;

/// One instruction file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instructions {
    /// Where the file is, as the user would name it (links not resolved).
    pub path: PathBuf,
    pub text: String,
}

/// The nearest directory at or above `dir` that holds a `.git` entry.
fn git_root(dir: &Path) -> Option<&Path> {
    dir.ancestors().find(|d| d.join(".git").exists())
}

/// The `AGENTS.md` files that apply to `cwd` from the directories above it, the
/// repository root first. Empty when `cwd` is the root or is outside a repository.
///
/// A file is left out when it is the same file as one already taken or as the
/// `AGENTS.md` of `cwd` (through a link), when it resolves to a place outside
/// the repository, or when it is empty or unreadable.
pub fn from_parents(cwd: &Path) -> Vec<Instructions> {
    let Ok(cwd) = cwd.canonicalize() else {
        return Vec::new();
    };
    let Some(root) = git_root(&cwd) else {
        return Vec::new();
    };
    // The harness loads this one. Loading it here too would show it twice.
    let mut seen: HashSet<PathBuf> = cwd.join(AGENTS_FILE).canonicalize().into_iter().collect();

    // Parents of `cwd` inside the repository, outermost first.
    let mut dirs: Vec<&Path> = cwd
        .ancestors()
        .skip(1)
        .take_while(|d| d.starts_with(root))
        .collect();
    dirs.reverse();

    let mut out = Vec::new();
    for dir in dirs {
        let path = dir.join(AGENTS_FILE);
        let Ok(real) = path.canonicalize() else {
            continue;
        };
        if !real.starts_with(root) || !real.is_file() || !seen.insert(real.clone()) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&real) else {
            continue;
        };
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let text = if text.chars().count() > MAX_CHARS {
            let cut: String = text.chars().take(MAX_CHARS).collect();
            format!("{cut}\n[truncated: the file is longer than {MAX_CHARS} characters]")
        } else {
            text.to_owned()
        };
        out.push(Instructions { path, text });
    }
    out
}

/// The files as one block for the system prompt. `None` when there are none.
pub fn render(files: &[Instructions]) -> Option<String> {
    if files.is_empty() {
        return None;
    }
    let mut out = String::from(
        "Project instructions from the directories above the working directory, the \
         repository root first. The AGENTS.md of the working directory comes with each \
         user message. Where two files disagree, follow the one nearer to the working directory.",
    );
    for f in files {
        let _ = write!(
            out,
            "\n\n<AGENTS.md path=\"{}\">\n{}\n</AGENTS.md>",
            f.path.display(),
            f.text
        );
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    /// `outer/AGENTS.md`, and inside it a repository `outer/repo` with rules at the
    /// root, in `crates/` and in `crates/app/`.
    fn nested() -> (tempfile::TempDir, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let outer = tmp.path().canonicalize().unwrap();
        let repo = outer.join("repo");
        let app = repo.join("crates/app");
        fs::create_dir_all(app.join("src")).unwrap();
        fs::create_dir(repo.join(".git")).unwrap();
        fs::write(outer.join(AGENTS_FILE), "OUTSIDE-RULE").unwrap();
        fs::write(repo.join(AGENTS_FILE), "ROOT-RULE\n").unwrap();
        fs::write(repo.join("crates").join(AGENTS_FILE), "CRATES-RULE").unwrap();
        fs::write(app.join(AGENTS_FILE), "APP-RULE").unwrap();
        (tmp, repo)
    }

    fn texts(files: &[Instructions]) -> Vec<&str> {
        files.iter().map(|f| f.text.as_str()).collect()
    }

    #[test]
    fn parents_load_from_the_root_down_and_stop_at_the_root() {
        let (_tmp, repo) = nested();
        let got = from_parents(&repo.join("crates/app"));
        // Not the file of the working directory, and nothing from above the repository.
        assert_eq!(texts(&got), ["ROOT-RULE", "CRATES-RULE"]);
        assert_eq!(got[0].path, repo.join(AGENTS_FILE));

        // A directory without its own file still gets every file above it.
        let got = from_parents(&repo.join("crates/app/src"));
        assert_eq!(texts(&got), ["ROOT-RULE", "CRATES-RULE", "APP-RULE"]);
    }

    #[test]
    fn the_root_and_places_outside_a_repository_add_nothing() {
        let (tmp, repo) = nested();
        assert_eq!(from_parents(&repo), []);
        let plain = tmp.path().join("plain/sub");
        fs::create_dir_all(&plain).unwrap();
        assert_eq!(
            from_parents(&plain),
            [],
            "no repository: the harness loads the local file"
        );
        assert_eq!(from_parents(&tmp.path().join("missing")), []);
    }

    #[test]
    fn a_file_reached_through_a_link_appears_once() {
        let (_tmp, repo) = nested();
        // `crates/AGENTS.md` becomes a link to the root file.
        fs::remove_file(repo.join("crates").join(AGENTS_FILE)).unwrap();
        symlink(
            repo.join(AGENTS_FILE),
            repo.join("crates").join(AGENTS_FILE),
        )
        .unwrap();
        let got = from_parents(&repo.join("crates/app"));
        assert_eq!(texts(&got), ["ROOT-RULE"]);

        // The working directory's file is a link to the root file. The harness
        // loads it as the local file, so it is not loaded again from the root.
        let app = repo.join("crates/app");
        fs::remove_file(app.join(AGENTS_FILE)).unwrap();
        symlink(repo.join(AGENTS_FILE), app.join(AGENTS_FILE)).unwrap();
        assert_eq!(from_parents(&app), []);

        // The working directory is itself reached through a link.
        let alias = repo.join("alias");
        symlink(repo.join("crates/app/src"), &alias).unwrap();
        assert_eq!(texts(&from_parents(&alias)), ["ROOT-RULE"]);
    }

    #[test]
    fn a_link_that_leaves_the_repository_is_not_followed() {
        let (tmp, repo) = nested();
        fs::remove_file(repo.join("crates").join(AGENTS_FILE)).unwrap();
        symlink(
            tmp.path().join(AGENTS_FILE),
            repo.join("crates").join(AGENTS_FILE),
        )
        .unwrap();
        let got = from_parents(&repo.join("crates/app"));
        assert_eq!(texts(&got), ["ROOT-RULE"]);
    }

    #[test]
    fn empty_files_are_skipped_and_long_ones_are_cut() {
        let (_tmp, repo) = nested();
        fs::write(repo.join(AGENTS_FILE), "  \n").unwrap();
        fs::write(
            repo.join("crates").join(AGENTS_FILE),
            "é".repeat(MAX_CHARS + 5),
        )
        .unwrap();
        let got = from_parents(&repo.join("crates/app"));
        assert_eq!(got.len(), 1);
        assert!(
            got[0].text.starts_with('é') && got[0].text.contains("[truncated"),
            "{}",
            &got[0].text[..40]
        );
        assert_eq!(got[0].text.chars().filter(|c| *c == 'é').count(), MAX_CHARS);
    }

    #[test]
    fn render_names_each_file_in_order() {
        assert_eq!(render(&[]), None);
        let (_tmp, repo) = nested();
        let text = render(&from_parents(&repo.join("crates/app"))).unwrap();
        let root = text.find("ROOT-RULE").unwrap();
        let crates = text.find("CRATES-RULE").unwrap();
        assert!(root < crates, "{text}");
        assert!(
            text.contains(&format!(
                "<AGENTS.md path=\"{}\">",
                repo.join(AGENTS_FILE).display()
            )),
            "{text}"
        );
    }
}
