//! Project instructions in a nested crate, end to end with a scripted model.
//!
//! This file holds one test, because the test changes the working directory of
//! its process: the harness reads the local `AGENTS.md` from there.

// Clippy exempts helper functions from the `unwrap`, `expect` and `panic!` lints only
// in code marked as test code. It no longer sees that from the path in a workspace.
#![cfg(test)]

use std::fs;
use std::path::Path;
use std::sync::Arc;

use buu_agent::{AgentDriver, Approval, DriverOptions};
use buu_config::instructions;
use strands::ModelSource;
use strands::testing::{MockModel, MockTurn};
use tokio::sync::mpsc;

#[tokio::test]
async fn root_rules_come_before_crate_rules_and_outside_rules_stay_out() {
    // Under target/, away from the AGENTS.md of this repository's own tree.
    let base = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let tmp = tempfile::tempdir_in(base).unwrap();
    let repo = tmp.path().join("repo");
    let app = repo.join("crates/app");
    fs::create_dir_all(&app).unwrap();
    fs::create_dir(repo.join(".git")).unwrap();
    fs::write(tmp.path().join("AGENTS.md"), "OUTSIDE-RULE").unwrap();
    fs::write(repo.join("AGENTS.md"), "ROOT-RULE").unwrap();
    fs::write(app.join("AGENTS.md"), "CRATE-RULE").unwrap();
    fs::write(app.join("AGENTS.local.md"), "LOCAL-RULE").unwrap();
    // The user's file for every project, as in `~/.config/buu`.
    let user = tmp.path().join("config/AGENTS.md");
    fs::create_dir(tmp.path().join("config")).unwrap();
    fs::write(&user, "USER-RULE").unwrap();
    // A second way to the root file: it must not show the rules twice.
    std::os::unix::fs::symlink(repo.join("AGENTS.md"), repo.join("crates/AGENTS.md")).unwrap();
    std::env::set_current_dir(&app).unwrap();

    let model = Arc::new(MockModel::from_turns([MockTurn::text("ok")]));
    let mut driver = AgentDriver::new(DriverOptions {
        model_instance: Some(ModelSource::Model(model.clone())),
        sessions: false,
        approval: Approval::Off,
        parent_instructions: instructions::render(&instructions::load_with_user(&app, Some(&user))),
        ..Default::default()
    })
    .await
    .unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    driver.run("hello", &tx).await;
    drop(tx);
    while rx.recv().await.is_some() {}
    driver.shutdown().await.unwrap();

    let request = model.requests().last().unwrap().clone();
    // The root rules are in the system prompt. The harness puts the crate rules
    // into the user turn, which follows it.
    let system = format!("{:?}", request.system_prompt);
    let turn = format!("{:?}", request.messages);
    assert!(system.contains("ROOT-RULE"), "{system}");
    assert!(turn.contains("CRATE-RULE"), "{turn}");
    assert!(
        !system.contains("CRATE-RULE"),
        "the crate rules are loaded twice: {system}"
    );
    let all = format!("{system}{turn}");
    assert!(system.contains("LOCAL-RULE"), "{system}");
    let user_at = system.find("USER-RULE");
    assert!(
        user_at.is_some() && user_at < system.find("ROOT-RULE"),
        "the user's rules come first: {system}"
    );
    for rule in ["USER-RULE", "ROOT-RULE", "CRATE-RULE", "LOCAL-RULE"] {
        assert_eq!(
            all.matches(rule).count(),
            1,
            "{rule} must appear once:\n{all}"
        );
    }
    assert!(!all.contains("OUTSIDE-RULE"), "{all}");
}
