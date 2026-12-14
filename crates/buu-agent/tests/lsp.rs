//! The language server extension against a fake server in Python, with a scripted model.

// Clippy exempts helper functions from the `unwrap`, `expect` and `panic!` lints only
// in code marked as test code. It no longer sees that from the path in a workspace.
#![cfg(test)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use buu_agent::lsp::LspExtension;
use buu_agent::protect::Protect;
use buu_agent::{AgentDriver, Approval, DriverOptions, Extension, UiEvent};
use buu_config::config::LspServer;
use serde_json::json;
use strands::testing::{MockModel, MockTurn};
use strands::{ContentBlock, ModelSource, ToolUseBlock};
use tokio::sync::mpsc;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lsp_fake.py")
}

fn have_python() -> bool {
    std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok()
}

fn servers(mode: &str) -> BTreeMap<String, LspServer> {
    BTreeMap::from([(
        "fake".to_owned(),
        LspServer {
            command: "python3".into(),
            args: vec![fixture().display().to_string(), mode.into()],
            language: "python".into(),
            extensions: vec!["py".into()],
        },
    )])
}

fn tool_turn(id: &str, name: &str, input: serde_json::Value) -> MockTurn {
    MockTurn::content([ContentBlock::ToolUse(ToolUseBlock::new(name, id, input))])
}

fn driver_options(model: &Arc<MockModel>, ext: LspExtension) -> DriverOptions {
    DriverOptions {
        model_instance: Some(ModelSource::Model(model.clone())),
        sessions: false,
        approval: Approval::Deny,
        extensions: vec![Arc::new(ext) as Arc<dyn Extension>],
        ..Default::default()
    }
}

async fn run(driver: &mut AgentDriver, prompt: &str) -> Vec<UiEvent> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    driver.run(prompt, &tx).await;
    drop(tx);
    let mut events = Vec::new();
    while let Some(e) = rx.recv().await {
        events.push(e);
    }
    events
}

/// A project with `a.py` that an `edit` changes. The model then says `done`.
async fn edit_project(
    mode: &str,
    protect: Vec<String>,
    file: &str,
) -> (Arc<MockModel>, Vec<UiEvent>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(file);
    std::fs::write(&path, "foo = 1\n").unwrap();
    let model = Arc::new(MockModel::from_turns([
        tool_turn(
            "t1",
            "edit",
            json!({"path": path, "old_str": "foo", "new_str": "bar"}),
        ),
        MockTurn::text("done"),
    ]));
    let root = dir.path().to_path_buf();
    let guard = Protect::new(protect, root.clone(), None);
    let ext = LspExtension::new(servers(mode), root, guard, None).unwrap();
    let mut opts = driver_options(&model, ext);
    opts.approval = Approval::Off;
    let mut driver = AgentDriver::new(opts).await.unwrap();
    let events = run(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    (model, events, dir)
}

fn seen(model: &MockModel) -> String {
    format!("{:?}", model.requests())
}

#[tokio::test]
async fn the_result_of_an_edit_has_the_diagnostics_block() {
    if !have_python() {
        eprintln!("python3 missing; skipping");
        return;
    }
    let (model, events, dir) = edit_project("error", vec![], "a.py").await;
    let text = seen(&model);
    assert!(text.contains("Diagnostics (fake):"), "{text}");
    assert!(text.contains("a.py:1:1 error E1 bad name"), "{text}");
    // The edit itself worked.
    assert_eq!(
        std::fs::read_to_string(dir.path().join("a.py")).unwrap(),
        "bar = 1\n"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, UiEvent::Lsp { servers } if servers == &["fake"]))
    );
}

#[tokio::test]
async fn a_clean_file_and_a_file_of_another_language_keep_the_result_as_it_was() {
    if !have_python() {
        return;
    }
    let (model, ..) = edit_project("clean", vec![], "a.py").await;
    assert!(!seen(&model).contains("Diagnostics"));
    let (model, ..) = edit_project("error", vec![], "notes.txt").await;
    assert!(!seen(&model).contains("Diagnostics"));
}

#[tokio::test]
async fn a_protected_path_is_not_sent_to_the_server() {
    if !have_python() {
        return;
    }
    let (model, events, _dir) = edit_project("error", vec!["a.py".into()], "a.py").await;
    assert!(!seen(&model).contains("Diagnostics"));
    assert!(
        !events.iter().any(|e| matches!(e, UiEvent::Lsp { .. })),
        "the server did not start"
    );
}

#[tokio::test]
async fn a_server_that_exits_gives_one_notice_and_the_edit_still_works() {
    if !have_python() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.py");
    std::fs::write(&path, "foo = 1\n").unwrap();
    let edit = |id: &str, old: &str, new: &str| {
        tool_turn(
            id,
            "edit",
            json!({"path": path, "old_str": old, "new_str": new}),
        )
    };
    let model = Arc::new(MockModel::from_turns([
        edit("t1", "foo", "bar"),
        edit("t2", "bar", "baz"),
        MockTurn::text("done"),
    ]));
    let ext = LspExtension::new(
        servers("die"),
        dir.path().to_path_buf(),
        Protect::default(),
        None,
    )
    .unwrap();
    let mut opts = driver_options(&model, ext);
    opts.approval = Approval::Off;
    let mut driver = AgentDriver::new(opts).await.unwrap();
    let events = run(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    let notices = events
        .iter()
        .filter(|e| matches!(e, UiEvent::Notice { message } if message.starts_with("lsp:")))
        .count();
    assert_eq!(notices, 1, "{events:?}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "baz = 1\n");
    assert!(!seen(&model).contains("Diagnostics"));
}

#[tokio::test]
async fn the_diagnostics_tool_gives_the_stored_list_and_needs_no_approval() {
    if !have_python() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.py");
    std::fs::write(&path, "foo = 1\n").unwrap();
    let model = Arc::new(MockModel::from_turns([
        tool_turn("t1", "write", json!({"path": path, "content": "foo = 2\n"})),
        tool_turn("t2", "lsp_diagnostics", json!({"path": path})),
        MockTurn::text("done"),
    ]));
    let ext = LspExtension::new(
        servers("error"),
        dir.path().to_path_buf(),
        Protect::default(),
        None,
    )
    .unwrap();
    let mut opts = driver_options(&model, ext);
    // `write` needs an approval and nobody can answer: the call is denied. The tool
    // that gives the diagnostics must still run.
    opts.approval = Approval::Deny;
    let mut driver = AgentDriver::new(opts).await.unwrap();
    let events = run(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    let call = events.iter().find_map(|e| match e {
        UiEvent::ToolEnd { name, ok, .. } if name == "lsp_diagnostics" => Some(*ok),
        _ => None,
    });
    assert_eq!(call, Some(true), "{events:?}");
}
