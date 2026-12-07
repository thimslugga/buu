//! Project instructions that the harness does not load itself.
//!
//! The harness gives the model the `AGENTS.md` of the working directory with each
//! user turn. A crate inside a repository also depends on the rules at the
//! repository root, so this module loads the `AGENTS.md` files from the root
//! down to the parent of the working directory.
//!
//! It also loads `AGENTS.local.md`, a user's own rules that stay out of version
//! control, from the same directories and from the working directory. Each one
//! comes after the `AGENTS.md` beside it. Everything goes into the system prompt.
//!
//! Nothing above the repository root is read, and a link that leaves the
//! repository is not followed. Outside a git repository only the
//! `AGENTS.local.md` of the working directory is read.
//!
//! The one file from outside the project is the user's own `AGENTS.md` in the
//! buu config directory. It holds rules for every project and comes first.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

const AGENTS_FILE: &str = "AGENTS.md";
const AGENTS_LOCAL_FILE: &str = "AGENTS.local.md";

/// Longest text taken from one file, in chars. The harness uses the same limit
/// for the file of the working directory.
const MAX_CHARS: usize = 16_000;

/// One instruction file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instructions {
    /// Where the file is, as the user would name it (links not resolved).
    pub path: PathBuf,
    pub text: String,
    /// True for the user's file in the config directory, which is for every project.
    pub user: bool,
}

/// The nearest directory at or above `dir` that holds a `.git` entry.
fn git_root(dir: &Path) -> Option<&Path> {
    dir.ancestors().find(|d| d.join(".git").exists())
}

/// The instruction files for `cwd` that the harness does not load: the
/// `AGENTS.md` files of the directories above it, and the `AGENTS.local.md`
/// files of those directories and of `cwd`. The repository root comes first,
/// and a local file follows the `AGENTS.md` beside it. Outside a repository
/// only the local file of `cwd` is taken.
///
/// A file is left out when it is the same file as one already taken or as the
/// `AGENTS.md` of `cwd` (through a link), when it resolves to a place outside
/// the repository, or when it is empty or unreadable.
pub fn load(cwd: &Path) -> Vec<Instructions> {
    load_with_user(cwd, None)
}

/// What [`load`] gives, after the user's file for every project (`user`, the
/// `AGENTS.md` of the config directory) when there is one. That file is left
/// out when a project file or the `AGENTS.md` of `cwd` is the same file.
pub fn load_with_user(cwd: &Path, user: Option<&Path>) -> Vec<Instructions> {
    let cwd = cwd.canonicalize().ok();
    // The harness loads this one. Loading it here too would show it twice.
    let mut seen: HashSet<PathBuf> = cwd
        .iter()
        .filter_map(|d| d.join(AGENTS_FILE).canonicalize().ok())
        .collect();
    let mut out: Vec<Instructions> = user
        .and_then(|path| read(path.to_path_buf(), None, &mut seen))
        .into_iter()
        .collect();
    let Some(cwd) = cwd else {
        return out;
    };
    // Outside a repository, the working directory is the whole project.
    let root = git_root(&cwd).unwrap_or(&cwd);

    // `cwd` and its parents inside the repository, outermost first.
    let mut dirs: Vec<&Path> = cwd
        .ancestors()
        .take_while(|d| d.starts_with(root))
        .collect();
    dirs.reverse();

    for dir in dirs {
        for name in [AGENTS_FILE, AGENTS_LOCAL_FILE] {
            if dir == cwd && name == AGENTS_FILE {
                continue;
            }
            out.extend(read(dir.join(name), Some(root), &mut seen));
        }
    }
    out
}

/// Reads one file. `None` when it is missing, empty, outside `root` or in `seen`.
/// Without a `root` it is the user's file, which may be anywhere.
fn read(path: PathBuf, root: Option<&Path>, seen: &mut HashSet<PathBuf>) -> Option<Instructions> {
    let real = path.canonicalize().ok()?;
    let outside = root.is_some_and(|root| !real.starts_with(root));
    if outside || !real.is_file() || !seen.insert(real.clone()) {
        return None;
    }
    let text = std::fs::read_to_string(&real).ok()?;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let text = if text.chars().count() > MAX_CHARS {
        let cut: String = text.chars().take(MAX_CHARS).collect();
        format!("{cut}\n[truncated: the file is longer than {MAX_CHARS} characters]")
    } else {
        text.to_owned()
    };
    Some(Instructions {
        path,
        text,
        user: root.is_none(),
    })
}

/// The files as one block for the system prompt. `None` when there are none.
pub fn render(files: &[Instructions]) -> Option<String> {
    if files.is_empty() {
        return None;
    }
    let mut out = String::from(
        "Project instructions, the repository root first. The AGENTS.md of the working \
         directory comes with each user message. Where two files disagree, follow the \
         one nearer to the working directory. An AGENTS.local.md holds the user's own \
         rules for its directory. Follow it over the AGENTS.md beside it.",
    );
    if files.iter().any(|f| f.user) {
        out.push_str(
            " The file marked scope=\"user\" holds the user's rules for every project. \
             It comes first. Follow a project file over it.",
        );
    }
    for f in files {
        let scope = if f.user { " scope=\"user\"" } else { "" };
        let _ = write!(
            out,
            "\n\n<AGENTS.md path=\"{}\"{scope}>\n{}\n</AGENTS.md>",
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
        let got = load(&repo.join("crates/app"));
        // Not the file of the working directory, and nothing from above the repository.
        assert_eq!(texts(&got), ["ROOT-RULE", "CRATES-RULE"]);
        assert_eq!(got[0].path, repo.join(AGENTS_FILE));

        // A directory without its own file still gets every file above it.
        let got = load(&repo.join("crates/app/src"));
        assert_eq!(texts(&got), ["ROOT-RULE", "CRATES-RULE", "APP-RULE"]);
    }

    #[test]
    fn local_files_follow_the_file_beside_them_down_to_the_working_directory() {
        let (_tmp, repo) = nested();
        let app = repo.join("crates/app");
        fs::write(repo.join(AGENTS_LOCAL_FILE), "ROOT-LOCAL").unwrap();
        fs::write(app.join(AGENTS_LOCAL_FILE), "APP-LOCAL").unwrap();
        let got = load(&app);
        // The harness loads the AGENTS.md of the working directory, not its local file.
        assert_eq!(
            texts(&got),
            ["ROOT-RULE", "ROOT-LOCAL", "CRATES-RULE", "APP-LOCAL"]
        );
        assert_eq!(got[3].path, app.join(AGENTS_LOCAL_FILE));

        // At the root, the local file is the only one to add.
        assert_eq!(texts(&load(&repo)), ["ROOT-LOCAL"]);
    }

    #[test]
    fn outside_a_repository_only_the_local_file_of_the_directory_loads() {
        let tmp = tempfile::tempdir().unwrap();
        let outer = tmp.path().canonicalize().unwrap();
        let plain = outer.join("plain");
        fs::create_dir(&plain).unwrap();
        fs::write(outer.join(AGENTS_LOCAL_FILE), "ABOVE-LOCAL").unwrap();
        fs::write(plain.join(AGENTS_FILE), "PLAIN-RULE").unwrap();
        fs::write(plain.join(AGENTS_LOCAL_FILE), "PLAIN-LOCAL").unwrap();
        assert_eq!(texts(&load(&plain)), ["PLAIN-LOCAL"]);

        // A local file that links out of the directory is not followed.
        fs::remove_file(plain.join(AGENTS_LOCAL_FILE)).unwrap();
        symlink(outer.join(AGENTS_LOCAL_FILE), plain.join(AGENTS_LOCAL_FILE)).unwrap();
        assert_eq!(load(&plain), []);
    }

    #[test]
    fn the_root_and_places_outside_a_repository_add_nothing() {
        let (tmp, repo) = nested();
        assert_eq!(load(&repo), []);
        let plain = tmp.path().join("plain/sub");
        fs::create_dir_all(&plain).unwrap();
        assert_eq!(
            load(&plain),
            [],
            "no repository: the harness loads the local file"
        );
        assert_eq!(load(&tmp.path().join("missing")), []);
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
        let got = load(&repo.join("crates/app"));
        assert_eq!(texts(&got), ["ROOT-RULE"]);

        // The working directory's file is a link to the root file. The harness
        // loads it as the local file, so it is not loaded again from the root.
        let app = repo.join("crates/app");
        fs::remove_file(app.join(AGENTS_FILE)).unwrap();
        symlink(repo.join(AGENTS_FILE), app.join(AGENTS_FILE)).unwrap();
        assert_eq!(load(&app), []);

        // The working directory is itself reached through a link.
        let alias = repo.join("alias");
        symlink(repo.join("crates/app/src"), &alias).unwrap();
        assert_eq!(texts(&load(&alias)), ["ROOT-RULE"]);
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
        let got = load(&repo.join("crates/app"));
        assert_eq!(texts(&got), ["ROOT-RULE"]);
    }

    #[test]
    fn the_users_file_comes_first_and_is_marked() {
        let (tmp, repo) = nested();
        let app = repo.join("crates/app");
        // Outside the repository, which no project file may be.
        let user = tmp.path().canonicalize().unwrap().join(AGENTS_FILE);
        let got = load_with_user(&app, Some(&user));
        assert_eq!(texts(&got), ["OUTSIDE-RULE", "ROOT-RULE", "CRATES-RULE"]);
        assert_eq!(
            got.iter().map(|f| f.user).collect::<Vec<_>>(),
            [true, false, false]
        );
        let text = render(&got).unwrap();
        assert!(
            text.contains(&format!(
                "<AGENTS.md path=\"{}\" scope=\"user\">\nOUTSIDE-RULE",
                user.display()
            )),
            "{text}"
        );
        assert!(!render(&load(&app)).unwrap().contains("scope="));

        // It still loads where there is no project file, and a missing one adds nothing.
        assert_eq!(texts(&load_with_user(&repo, Some(&user))), ["OUTSIDE-RULE"]);
        assert_eq!(load_with_user(&repo, Some(&tmp.path().join("none.md"))), []);

        // The same file as a project file, or as the one the harness loads: once.
        let root_file = repo.join(AGENTS_FILE);
        assert_eq!(
            texts(&load_with_user(&app, Some(&root_file))),
            ["ROOT-RULE", "CRATES-RULE"]
        );
        assert_eq!(load_with_user(&repo, Some(&root_file)), []);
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
        let got = load(&repo.join("crates/app"));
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
        let text = render(&load(&repo.join("crates/app"))).unwrap();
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
