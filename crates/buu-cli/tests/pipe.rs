#![cfg(test)]
//! The binary with a reader that goes away, as in `buu --list-sessions | head -1`.

use std::process::{Command, Stdio};

#[test]
fn a_closed_pipe_ends_the_list_of_sessions_without_a_panic() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    for id in ["aaaa1111", "bbbb2222"] {
        std::fs::create_dir_all(dir.path().join(".agent/sessions").join(id)).unwrap();
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_buu"))
        .arg("--list-sessions")
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .env_remove("XDG_CONFIG_HOME")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The reader closes before the program writes its first line.
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert_eq!(out.status.code(), Some(0), "{stderr}");
}
