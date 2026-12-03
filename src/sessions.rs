//! Listing saved sessions under `.agent/sessions`.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// One saved session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: String,
    pub modified: SystemTime,
    /// The session this one was forked from, if any.
    pub parent: Option<String>,
}

/// File inside a session directory that names its parent.
pub const PARENT_FILE: &str = ".buu-parent";

/// Records `parent` as the parent of the session stored in `dir`.
///
/// # Errors
///
/// Returns the I/O error when the file cannot be written.
pub fn write_parent(dir: &Path, parent: &str) -> std::io::Result<()> {
    std::fs::write(dir.join(PARENT_FILE), parent)
}

/// The default session root for the current directory.
pub fn default_dir() -> PathBuf {
    PathBuf::from(".agent").join("sessions")
}

/// Lists sessions, newest first. A missing directory gives an empty list.
pub fn list(dir: &Path) -> Vec<SessionInfo> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<SessionInfo> = rd
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let id = e.file_name().into_string().ok()?;
            let modified = e.metadata().ok()?.modified().ok()?;
            let parent = std::fs::read_to_string(e.path().join(PARENT_FILE))
                .ok()
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty());
            Some(SessionInfo {
                id,
                modified,
                parent,
            })
        })
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.id.cmp(&b.id)));
    out
}

/// Sessions as an indented forest: each root, then its forks beneath it.
/// A fork whose parent is missing is shown as a root.
pub fn tree(sessions: &[SessionInfo]) -> Vec<String> {
    fn walk(out: &mut Vec<String>, all: &[SessionInfo], id: &str, depth: usize) {
        out.push(format!("{}{id}", "  ".repeat(depth)));
        for child in all.iter().filter(|s| s.parent.as_deref() == Some(id)) {
            walk(out, all, &child.id, depth + 1);
        }
    }
    let mut out = Vec::new();
    for root in sessions.iter().filter(|s| {
        s.parent
            .as_ref()
            .is_none_or(|p| !sessions.iter().any(|x| &x.id == p))
    }) {
        walk(&mut out, sessions, &root.id, 0);
    }
    out
}

/// The most recently modified session.
pub fn latest(dir: &Path) -> Option<SessionInfo> {
    list(dir).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_newest_first_and_ignores_files() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("aaaa0001")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::create_dir(d.path().join("bbbb0002")).unwrap();
        std::fs::write(d.path().join("stray.txt"), "x").unwrap();
        let ids: Vec<_> = list(d.path()).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["bbbb0002", "aaaa0001"]);
        assert_eq!(latest(d.path()).unwrap().id, "bbbb0002");
    }

    #[test]
    fn tree_nests_forks_under_parents() {
        let d = tempfile::tempdir().unwrap();
        for id in ["aaaa0001", "bbbb0002", "cccc0003", "dddd0004"] {
            std::fs::create_dir(d.path().join(id)).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        write_parent(&d.path().join("bbbb0002"), "aaaa0001").unwrap();
        write_parent(&d.path().join("cccc0003"), "bbbb0002").unwrap();
        write_parent(&d.path().join("dddd0004"), "gone0000").unwrap(); // orphan
        let t = tree(&list(d.path()));
        assert!(t.contains(&"aaaa0001".to_owned()));
        let a = t.iter().position(|l| l == "aaaa0001").unwrap();
        assert_eq!(t[a + 1], "  bbbb0002");
        assert_eq!(t[a + 2], "    cccc0003");
        assert!(
            t.contains(&"dddd0004".to_owned()),
            "orphan shown as a root: {t:?}"
        );
    }

    #[test]
    fn missing_dir_is_empty() {
        assert_eq!(list(Path::new("/nonexistent/x")), Vec::<SessionInfo>::new());
        assert!(latest(Path::new("/nonexistent/x")).is_none());
    }
}
