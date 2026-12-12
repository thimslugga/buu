//! MCP and skills against real local fixtures (a stdio MCP server in Python).

// Clippy exempts helper functions from the `unwrap`, `expect` and `panic!` lints only
// in code marked as test code. It no longer sees that from the path in a workspace.
#![cfg(test)]

use std::sync::Arc;

use buu_agent::{AgentDriver, Approval, DriverOptions, UiEvent};
use serde_json::json;
use strands::testing::{MockModel, MockTurn};
use strands::{ContentBlock, ModelSource, ToolUseBlock};
use tokio::sync::mpsc;

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn have_python() -> bool {
    std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_ok()
}

async fn collect(driver: &mut AgentDriver, prompt: &str) -> Vec<UiEvent> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    driver.run(prompt, &tx).await;
    drop(tx);
    let mut v = Vec::new();
    while let Some(e) = rx.recv().await {
        v.push(e);
    }
    v
}

#[tokio::test]
async fn mcp_server_tools_are_listed_and_callable() {
    if !have_python() {
        eprintln!("python3 missing; skipping");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let cfg = dir.path().join("mcp.json");
    std::fs::write(
        &cfg,
        json!({"fake": {"command": "python3", "args": [fixture("mcp_fake.py")]}}).to_string(),
    )
    .unwrap();

    // Turn 1 discovers the tool name from the first request; turn 2 calls it.
    let discover = Arc::new(MockModel::from_turns([MockTurn::text("ok")]));
    let opts = |m: &Arc<MockModel>| DriverOptions {
        model_instance: Some(ModelSource::Model(m.clone())),
        mcp_servers: Some(cfg.clone()),
        approval: Approval::Off,
        ..Default::default()
    };
    let mut d = AgentDriver::new(opts(&discover)).await.unwrap();
    collect(&mut d, "hi").await;
    d.shutdown().await.unwrap();
    // Read the names from the tool specs only. The request also carries the project's
    // AGENTS.md and the system prompt, whose prose can contain any word.
    let req = format!("{:?}", discover.requests());
    let marker = "ToolSpec { name: \"";
    let name = req
        .match_indices(marker)
        .filter_map(|(at, _)| req[at + marker.len()..].split('"').next())
        .find(|n| n.contains("shout"))
        .unwrap_or_else(|| panic!("MCP tool not offered to the model: {req}"))
        .to_owned();

    let model = Arc::new(MockModel::from_turns([
        MockTurn::content([ContentBlock::ToolUse(ToolUseBlock::new(
            &name,
            "t1",
            json!({"text": "abc"}),
        ))]),
        MockTurn::text("done"),
    ]));
    let mut d = AgentDriver::new(opts(&model)).await.unwrap();
    let events = collect(&mut d, "shout abc").await;
    d.shutdown().await.unwrap();
    let out = events.iter().find_map(|e| match e {
        UiEvent::ToolEnd {
            ok: true, output, ..
        } => Some(output.clone()),
        _ => None,
    });
    assert_eq!(out.as_deref(), Some("SHOUT:ABC"), "{events:?}");
}

#[tokio::test]
async fn skills_from_a_directory_reach_the_model() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("ok")]));
    let mut d = AgentDriver::new(DriverOptions {
        model_instance: Some(ModelSource::Model(model.clone())),
        skill_dirs: vec![fixture("skills")],
        approval: Approval::Off,
        ..Default::default()
    })
    .await
    .unwrap();
    collect(&mut d, "hi").await;
    d.shutdown().await.unwrap();
    let req = format!("{:?}", model.requests());
    assert!(req.contains("shout-skill"), "skill name not offered: {req}");
    assert!(
        req.contains("Marker-skill-description-7f3a"),
        "skill description missing"
    );
}
