//! Dogwood policies (`.dw`) on the tool calls, with scripted models.

#![cfg(test)]

use std::path::{Path, PathBuf};
use std::sync::Arc;

use buu_agent::service::Command;
use buu_agent::{AgentDriver, Approval, DriverOptions, UiEvent};
use serde_json::{Value, json};
use strands::testing::{MockModel, MockTurn};
use strands::{
    BaseModelConfig, BoxStream, ContentBlock, Model, ModelRequest, ModelSource, ModelStreamEvent,
    ToolUseBlock,
};
use tokio::sync::mpsc;

fn sample(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../contrib/policies")
        .join(name)
}

/// One model turn that makes these calls: id, tool and input.
fn calls(calls: &[(&str, &str, Value)]) -> MockTurn {
    MockTurn::content(
        calls
            .iter()
            .map(|(id, name, input)| {
                ContentBlock::ToolUse(ToolUseBlock::new(*name, *id, input.clone()))
            })
            .collect::<Vec<_>>(),
    )
}

fn opts(model: MockModel, policy: PathBuf) -> DriverOptions {
    DriverOptions {
        model_instance: Some(ModelSource::Model(Arc::new(model))),
        approval: Approval::Off,
        policy: Some(policy),
        monty: true,
        subagent: true,
        todos: true,
        ..Default::default()
    }
}

/// Runs the script under the policy. Returns the id and the success of each call.
async fn run(policy: PathBuf, mut turns: Vec<MockTurn>) -> Vec<(String, bool)> {
    turns.push(MockTurn::text("done"));
    let mut driver = AgentDriver::new(opts(MockModel::from_turns(turns), policy))
        .await
        .unwrap();
    let ends = drive(&mut driver).await;
    driver.shutdown().await.unwrap();
    ends
}

/// Runs one prompt. Returns the id and the success of each call.
async fn drive(driver: &mut AgentDriver) -> Vec<(String, bool)> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    driver.run("go", &tx).await;
    drop(tx);
    let mut ends = Vec::new();
    while let Some(event) = rx.recv().await {
        if let UiEvent::ToolEnd { id, ok, .. } = event {
            ends.push((id, ok));
        }
    }
    ends.sort();
    ends
}

fn ends(expected: &[(&str, bool)]) -> Vec<(String, bool)> {
    expected
        .iter()
        .map(|(id, ok)| ((*id).to_owned(), *ok))
        .collect()
}

/// The shell budget sample with another limit, and with Monty permitted.
fn budget(dir: &Path, limit: &str) -> PathBuf {
    let text = std::fs::read_to_string(sample("shell-budget.dw"))
        .unwrap()
        .replace("> 20", &format!("> {limit}"))
        .replace(
            "Action::\"read\",",
            "Action::\"read\", Action::\"programmatic_tool_caller\",",
        );
    let path = dir.join("budget.dw");
    std::fs::write(&path, text).unwrap();
    path
}

async fn start_error(options: DriverOptions) -> Option<String> {
    AgentDriver::new(options).await.err().map(|e| e.to_string())
}

fn idle() -> MockModel {
    MockModel::from_turns([MockTurn::text("unused")])
}

#[tokio::test]
async fn the_sample_policies_load() {
    for name in [
        "read-before-edit.dw",
        "shell-budget.dw",
        "test-before-commit.dw",
    ] {
        assert_eq!(start_error(opts(idle(), sample(name))).await, None);
    }
}

#[tokio::test]
async fn an_edit_needs_an_earlier_read_of_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    std::fs::write(&file, "one").unwrap();
    let edit = json!({"path": file, "old_str": "one", "new_str": "two"});
    let got = run(
        sample("read-before-edit.dw"),
        vec![
            calls(&[("1", "edit", edit.clone())]),
            calls(&[("2", "read", json!({"path": file}))]),
            calls(&[("3", "edit", edit)]),
        ],
    )
    .await;
    assert_eq!(got, ends(&[("1", false), ("2", true), ("3", true)]));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "two");
}

#[tokio::test]
async fn a_call_from_monty_counts_in_the_history() {
    let dir = tempfile::tempdir().unwrap();
    let code = json!({"code": "print(await shell(command='echo a'))"});
    let got = run(
        budget(dir.path(), "1"),
        vec![
            calls(&[("1", "programmatic_tool_caller", code)]),
            calls(&[("2", "shell", json!({"command": "echo b"}))]),
        ],
    )
    .await;
    assert_eq!(got, ends(&[("1", true), ("1:call:0", true), ("2", false)]));
}

#[tokio::test]
async fn parallel_calls_stay_in_the_budget() {
    let dir = tempfile::tempdir().unwrap();
    let echo = || json!({"command": "echo a"});
    let got = run(
        budget(dir.path(), "2"),
        vec![calls(&[
            ("1", "shell", echo()),
            ("2", "shell", echo()),
            ("3", "shell", echo()),
            ("4", "shell", echo()),
        ])],
    )
    .await;
    assert_eq!(got.iter().filter(|(_, ok)| *ok).count(), 2, "{got:?}");
}

#[tokio::test]
async fn an_mcp_tool_is_in_the_schema() {
    if std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let server = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/mcp_fake.py");
    let config = dir.path().join("mcp.json");
    std::fs::write(
        &config,
        json!({"fake": {"command": "python3", "args": [server]}}).to_string(),
    )
    .unwrap();
    let policy = dir.path().join("mcp.dw");
    std::fs::write(
        &policy,
        "permit(principal, action == Action::\"fake_shout\", resource);",
    )
    .unwrap();
    let mut options = opts(idle(), policy.clone());
    assert!(
        start_error(options.clone()).await.is_some(),
        "no such tool without the server"
    );
    options.mcp_servers = Some(config);
    assert_eq!(start_error(options).await, None);
}

#[tokio::test]
async fn a_wrong_tool_name_or_a_missing_file_stops_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let policy = dir.path().join("typo.dw");
    let missing = start_error(opts(idle(), policy.clone())).await.unwrap();
    assert!(missing.contains("typo.dw"), "{missing}");
    std::fs::write(
        &policy,
        "permit(principal, action == Action::\"reed\", resource);",
    )
    .unwrap();
    let typo = start_error(opts(idle(), policy)).await.unwrap();
    assert!(
        typo.contains("typo.dw") && typo.contains("unrecognized action"),
        "{typo}"
    );
}

/// At most one shell command an hour. Every other call is permitted.
const ONE_SHELL: &str = r#"
permit(principal, action, resource);
forbid(principal, action == Action::"shell", resource)
when temporal {
    formerly within 1h Action::"shell"::response{}
};
"#;

/// A driver with saved sessions under `dir`. Every turn of the model is one shell call
/// or the text that ends a run, in turn.
async fn one_shell_driver(dir: &Path) -> AgentDriver {
    let policy = dir.join("one-shell.dw");
    std::fs::write(&policy, ONE_SHELL).unwrap();
    let turns = (0..8).flat_map(|n| {
        [
            calls(&[(
                format!("s{n}").as_str(),
                "shell",
                json!({"command": "echo a"}),
            )]),
            MockTurn::text("done"),
        ]
    });
    let options = DriverOptions {
        sessions: true,
        session_dir: Some(dir.join("sessions")),
        ..opts(MockModel::from_turns(turns), policy)
    };
    AgentDriver::new(options).await.unwrap()
}

/// Runs one prompt. True when its shell call ran.
async fn shell_runs(driver: &mut AgentDriver) -> bool {
    let (tx, mut rx) = mpsc::unbounded_channel();
    driver.run("go", &tx).await;
    drop(tx);
    let mut ran = None;
    while let Some(event) = rx.recv().await {
        if let UiEvent::ToolEnd { ok, .. } = event {
            ran = Some(ok);
        }
    }
    ran.expect("a shell call ended")
}

#[tokio::test]
async fn a_rebuild_with_the_same_policy_and_tools_keeps_the_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut driver = one_shell_driver(dir.path()).await;
    assert!(shell_runs(&mut driver).await);
    assert!(!shell_runs(&mut driver).await);
    driver.set("model_effort", "high").await.unwrap();
    assert!(!shell_runs(&mut driver).await, "after a settings change");
    driver.fork().await.unwrap();
    assert!(!shell_runs(&mut driver).await, "after a fork");
    driver.shutdown().await.unwrap();
}

#[tokio::test]
async fn another_session_starts_with_an_empty_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut driver = one_shell_driver(dir.path()).await;
    let first = driver.session_id().to_owned();
    assert!(shell_runs(&mut driver).await);
    driver.new_session().await.unwrap();
    assert!(shell_runs(&mut driver).await, "after a new session");
    assert!(driver.resume("missing0".into()).await.is_err());
    assert!(!shell_runs(&mut driver).await, "after a failed resume");
    driver.resume(first).await.unwrap();
    assert!(shell_runs(&mut driver).await, "after a resume");
    driver.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_change_of_the_policy_or_the_tools_clears_the_history_with_a_notice() {
    let dir = tempfile::tempdir().unwrap();
    let driver = one_shell_driver(dir.path()).await;
    let policy = dir.path().join("one-shell.dw");
    let mut service = buu_agent::service::spawn(driver);
    let send = |c| service.commands.send(c).unwrap();
    let set = |key: &str, value: &str| Command::Set {
        key: key.into(),
        value: value.into(),
    };
    let prompt = || Command::Prompt("go".into());
    send(prompt());
    send(set("todos", "false"));
    send(prompt());
    send(prompt());
    send(Command::Shutdown);
    let (mut ran, mut notices) = (Vec::new(), Vec::new());
    while let Some(event) = service.events.recv().await {
        match event {
            UiEvent::ToolEnd { ok, .. } => ran.push(ok),
            UiEvent::Notice { message } => notices.push(message),
            _ => {}
        }
    }
    assert_eq!(ran, [true, true, false]);
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0].contains("history of calls"), "{notices:?}");

    let mut driver = one_shell_driver(dir.path()).await;
    assert!(shell_runs(&mut driver).await);
    std::fs::write(&policy, format!("{ONE_SHELL}// edited\n")).unwrap();
    driver.set("model_effort", "high").await.unwrap();
    assert!(shell_runs(&mut driver).await, "after an edit of the policy");
    std::fs::write(&policy, "permit(").unwrap();
    assert!(driver.set("model_effort", "low").await.is_err());
    assert!(!shell_runs(&mut driver).await, "the old policy still holds");
    driver.shutdown().await.unwrap();
}

/// Gives the helper agent its own script: its first message has the task.
struct TwoScripts {
    main: MockModel,
    helper: MockModel,
}

const TASK: &str = "HELPER-TASK: run a command";

impl Model for TwoScripts {
    fn stream(
        &self,
        request: ModelRequest,
    ) -> BoxStream<'static, strands::Result<ModelStreamEvent>> {
        if format!("{:?}", request.messages.first()).contains("HELPER-TASK") {
            self.helper.stream(request)
        } else {
            self.main.stream(request)
        }
    }
    fn get_config(&self) -> BaseModelConfig {
        self.main.get_config()
    }
    fn update_config(&self, config: BaseModelConfig) -> strands::Result<()> {
        self.main.update_config(config)
    }
}

/// The helper runs beside the main agent, so the call of the main agent comes first here.
#[tokio::test]
async fn a_helper_agent_shares_the_history() {
    let dir = tempfile::tempdir().unwrap();
    let policy = dir.path().join("one-shell.dw");
    std::fs::write(&policy, ONE_SHELL).unwrap();
    let echo = || json!({"command": "echo a"});
    let model = TwoScripts {
        main: MockModel::from_turns([
            calls(&[("1", "shell", echo())]),
            calls(&[("2", "subagent", json!({"task": TASK}))]),
            MockTurn::text("done"),
            MockTurn::text("done"),
        ]),
        helper: MockModel::from_turns([
            calls(&[("h1", "shell", echo())]),
            MockTurn::text("helper done"),
        ]),
    };
    let options = DriverOptions {
        model_instance: Some(ModelSource::Model(Arc::new(model))),
        ..opts(idle(), policy)
    };
    let mut driver = AgentDriver::new(options).await.unwrap();
    let got = drive(&mut driver).await;
    driver.shutdown().await.unwrap();
    assert_eq!(got, ends(&[("1", true), ("2", true), ("h1", false)]));
}

/// A background call counts when it ends. Until then, another call can run.
#[tokio::test]
async fn a_background_call_counts_when_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let policy = dir.path().join("one-shell.dw");
    std::fs::write(&policy, ONE_SHELL).unwrap();
    let slow = || {
        calls(&[(
            "1",
            "shell",
            json!({"command": "sleep 1", "_background_execution": true}),
        )])
    };
    let echo = || calls(&[("2", "shell", json!({"command": "echo a"}))]);
    let done = || MockTurn::text("done");

    let during = run(policy.clone(), vec![slow(), echo(), done(), done()]).await;
    assert_eq!(during, ends(&[("1", true), ("2", true)]));

    // The run waits for the background call, and its end starts another turn.
    let after = run(policy, vec![slow(), done(), echo(), done()]).await;
    assert_eq!(after, ends(&[("1", true), ("2", false)]));
}
