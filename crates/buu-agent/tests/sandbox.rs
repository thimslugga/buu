//! Runs real bubblewrap through the agent. Skipped when bwrap is missing or
//! cannot create a sandbox in this environment.

// Clippy exempts helper functions from the `unwrap`, `expect` and `panic!` lints only
// in code marked as test code. It no longer sees that from the path in a workspace.
#![cfg(test)]

use std::path::Path;
use std::sync::Arc;

use buu_agent::protect::Protect;
use buu_agent::sandbox::{SandboxExtension, ShellSandbox, find_bwrap};
use buu_agent::{AgentDriver, Approval, DriverOptions, UiEvent};
use serde_json::json;
use strands::testing::{MockModel, MockTurn};
use strands::{ContentBlock, ModelSource, ToolUseBlock};
use tokio::sync::mpsc;

fn shell_turn(id: &str, command: &str) -> MockTurn {
    MockTurn::content([ContentBlock::ToolUse(ToolUseBlock::new(
        "shell",
        id,
        json!({"command": command}),
    ))])
}

/// The path of a `bwrap` that can start a sandbox, or `None` to skip the test. With
/// `BUU_REQUIRE_BWRAP` set, as in CI, a missing one fails the test: a skip there would
/// leave the sandbox with no test at all.
fn bwrap_works() -> Option<String> {
    let found = find_bwrap().filter(|b| {
        std::process::Command::new(b)
            .args(["--ro-bind", "/", "/", "true"])
            .status()
            .is_ok_and(|s| s.success())
    });
    assert!(
        found.is_some() || std::env::var_os("BUU_REQUIRE_BWRAP").is_none(),
        "BUU_REQUIRE_BWRAP is set, but bwrap is missing or cannot start a sandbox"
    );
    found
}

async fn run_shell(
    sb: ShellSandbox,
    protect: Option<Protect>,
    commands: &[&str],
) -> Vec<(bool, String)> {
    let mut turns: Vec<MockTurn> = commands
        .iter()
        .enumerate()
        .map(|(i, c)| shell_turn(&format!("t{i}"), c))
        .collect();
    turns.push(MockTurn::text("done"));
    let model = Arc::new(MockModel::from_turns(turns));
    let mut driver = AgentDriver::new(DriverOptions {
        model_instance: Some(ModelSource::Model(model)),
        approval: Approval::Off,
        extensions: vec![Arc::new(SandboxExtension(sb, protect))],
        ..Default::default()
    })
    .await
    .unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    driver.run("go", &tx).await;
    drop(tx);
    let mut out = Vec::new();
    while let Some(e) = rx.recv().await {
        if let UiEvent::ToolEnd { ok, output, .. } = e {
            out.push((ok, output));
        }
    }
    driver.shutdown().await.unwrap();
    out
}

#[tokio::test]
async fn shell_is_confined_to_the_project_and_hides_protected_paths() {
    let Some(bwrap) = bwrap_works() else {
        eprintln!("bwrap unavailable; skipping");
        return;
    };
    // Under target/, not /tmp: the sandbox gives /tmp a private tmpfs, which
    // would make the parent directory writable inside it.
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let proj = tempfile::tempdir_in(base).unwrap();
    let outside = tempfile::tempdir().unwrap();
    let proj_p: &Path = proj.path();
    std::fs::write(proj_p.join(".env"), "TOKEN=hunter2").unwrap();
    std::fs::create_dir(proj_p.join("secrets")).unwrap();
    std::fs::write(proj_p.join("secrets/key"), "PRIVATE-KEY-MATERIAL").unwrap();
    let outside_file = outside.path().join("escaped.txt");

    let pid = std::process::id();

    let entries = vec![".env".to_owned(), "secrets".to_owned()];
    let protect = Protect::new(entries.clone(), proj_p.to_path_buf(), None);
    let sb = ShellSandbox::new(bwrap, proj_p.to_path_buf(), vec![], &protect, &entries);

    let results = run_shell(
        sb,
        None, // sandbox alone: this half tests the masks, not `protect`
        &[
            "echo inside > made.txt && echo wrote",
            &format!("echo x > {} && echo ESCAPED", outside_file.display()),
            "cat secrets/key; ls secrets; echo end",
            "cd .. && echo x > sibling.txt && echo ESCAPED2",
            // The process of this test is outside the sandbox. Its `/proc` entry would
            // give the real filesystem, with `.env` as it is on disk.
            &format!(
                "kill -0 {pid} 2>/dev/null && echo SEES-HOST; cat /proc/{pid}/root{}/.env; echo end",
                proj_p.display()
            ),
        ],
    )
    .await;

    // 1. Writing inside the project works.
    assert_eq!(
        std::fs::read_to_string(proj_p.join("made.txt"))
            .unwrap()
            .trim(),
        "inside"
    );
    // 2. Writing elsewhere fails.
    assert!(
        !outside_file.exists(),
        "sandbox let the shell write outside the project"
    );
    assert!(!results[1].1.contains("ESCAPED"), "{results:?}");
    // 3. Protected content is not readable, and the real files are untouched.
    let hidden = &results[2].1;
    assert!(
        !hidden.contains("hunter2") && !hidden.contains("PRIVATE-KEY-MATERIAL"),
        "secret leaked: {hidden}"
    );
    assert!(hidden.contains("end"), "{hidden}");
    assert_eq!(
        std::fs::read_to_string(proj_p.join(".env")).unwrap(),
        "TOKEN=hunter2"
    );
    // 3b. With protect and the sandbox both on, a command that names a protected
    // file is refused before it runs, and an ordinary command still works with
    // the masks in place. (Regression: the wrapped command used to trip protect.)
    let both = run_shell_named(proj_p, &["cat .env", "echo fine"]).await;
    assert!(!both[0].0 && both[0].1.contains("protected"), "{both:?}");
    assert!(
        both[1].0 && both[1].1.contains("fine"),
        "ordinary command blocked: {both:?}"
    );
    // 4. `cd ..` does not give write access to the parent.
    assert!(!results[3].1.contains("ESCAPED2"), "{results:?}");
    assert!(!proj_p.parent().unwrap().join("sibling.txt").exists());
    // 5. A process outside the sandbox is not visible, and its `/proc` entry is no way
    // around the masks. A small process id can be one of the sandbox itself.
    let host = &results[4].1;
    assert!(host.contains("end"), "{host}");
    assert!(!host.contains("hunter2"), "secret leaked: {host}");
    assert!(pid < 100 || !host.contains("SEES-HOST"), "{host}");
}

async fn run_shell_named(proj: &Path, commands: &[&str]) -> Vec<(bool, String)> {
    let entries = vec![".env".to_owned(), "secrets".to_owned()];
    let protect = Protect::new(entries.clone(), proj.to_path_buf(), None);
    let sb = ShellSandbox::new(
        find_bwrap().unwrap(),
        proj.to_path_buf(),
        vec![],
        &protect,
        &entries,
    );
    run_shell(sb, Some(protect), commands).await
}

#[tokio::test]
async fn offline_sandbox_has_no_network_interfaces() {
    let Some(bwrap) = bwrap_works() else {
        eprintln!("bwrap unavailable; skipping");
        return;
    };
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let proj = tempfile::tempdir_in(base).unwrap();
    let protect = Protect::new(vec![], proj.path().to_path_buf(), None);
    // Interfaces listed by the kernel: every line after the 2 header lines.
    let cmd = "tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' ' | sort | tr '\\n' ','";
    let online = ShellSandbox::new(
        bwrap.clone(),
        proj.path().to_path_buf(),
        vec![],
        &protect,
        &[],
    );
    let offline = online.clone().offline(true);
    let off = run_shell(offline, None, &[cmd]).await;
    assert_eq!(off[0].1, "lo,", "{off:?}");
    // Online has at least the host's interfaces (loopback is always there).
    let on = run_shell(online, None, &[cmd]).await;
    assert!(on[0].1.contains("lo,"), "{on:?}");
}
