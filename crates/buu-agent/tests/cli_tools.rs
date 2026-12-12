//! Command-line tools run as real programs.

// Clippy exempts helper functions from the `unwrap`, `expect` and `panic!` lints only
// in code marked as test code. It no longer sees that from the path in a workspace.
#![cfg(test)]

use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use buu_agent::{AgentDriver, Approval, DriverOptions, UiEvent, cli_tools};
use serde_json::json;
use strands::testing::{MockModel, MockTurn};
use strands::{ContentBlock, ModelSource, ToolUseBlock};
use tokio::sync::mpsc;

fn call(id: &str, name: &str, input: serde_json::Value) -> MockTurn {
    MockTurn::content([ContentBlock::ToolUse(ToolUseBlock::new(name, id, input))])
}

#[tokio::test]
async fn cli_tools_run_as_programs_and_report_failures() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("echo_json.sh");
    std::fs::write(&script, "#!/bin/sh\nprintf 'GOT:'; cat\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let failing = dir.path().join("fail.sh");
    std::fs::write(&failing, "#!/bin/sh\necho 'bad thing' >&2\nexit 3\n").unwrap();
    std::fs::set_permissions(&failing, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(
        dir.path().join("echo_json.toml"),
        "name = 'echo_json'\ndescription = 'Echo the input.'\ncommand = './echo_json.sh'\n\
         [input_schema]\ntype = 'object'\nrequired = ['text']\n[input_schema.properties.text]\ntype = 'string'\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("fail.toml"),
        "name = 'fail'\ndescription = 'Always fails.'\ncommand = './fail.sh'\n",
    )
    .unwrap();

    let (ext, warnings) = cli_tools::extension_from(dir.path());
    assert!(warnings.is_empty(), "{warnings:?}");
    let ext = ext.expect("tools loaded");
    assert_eq!(ext.name(), "cli-tools");

    let model = Arc::new(MockModel::from_turns([
        call("t1", "echo_json", json!({"text": "abc"})),
        call("t2", "fail", json!({})),
        MockTurn::text("done"),
    ]));
    let mut driver = AgentDriver::new(DriverOptions {
        model_instance: Some(ModelSource::Model(model.clone())),
        approval: Approval::Off,
        extensions: vec![ext],
        ..Default::default()
    })
    .await
    .unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    driver.run("go", &tx).await;
    drop(tx);
    let mut ends = Vec::new();
    while let Some(e) = rx.recv().await {
        if let UiEvent::ToolEnd { ok, output, .. } = e {
            ends.push((ok, output));
        }
    }
    driver.shutdown().await.unwrap();

    assert!(
        ends[0].0 && ends[0].1.contains(r#"GOT:{"text":"abc"}"#),
        "{ends:?}"
    );
    assert!(!ends[1].0 && ends[1].1.contains("bad thing"), "{ends:?}");
}
