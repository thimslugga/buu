//! Scripted-model tests: no network, no credentials.

use std::sync::Arc;

use buu::modes::{exit, run_oneshot, serve_rpc};
use buu::service::{self, Command};
use buu::{AgentDriver, Approval, DriverOptions, UiEvent};
use serde_json::json;
use strands::testing::{MockModel, MockTurn};
use strands::{ContentBlock, ModelSource, ToolUseBlock};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

fn tool_turn(id: &str, name: &str, input: serde_json::Value) -> MockTurn {
    MockTurn::content([ContentBlock::ToolUse(ToolUseBlock::new(name, id, input))])
}

fn opts(model: &Arc<MockModel>) -> DriverOptions {
    DriverOptions {
        model_instance: Some(ModelSource::Model(model.clone())),
        sessions: false,
        approval: Approval::Off,
        ..Default::default()
    }
}

fn write_edit_script(path: &str) -> Arc<MockModel> {
    Arc::new(MockModel::from_turns([
        tool_turn(
            "t1",
            "write",
            json!({"path": path, "content": "hello world\n"}),
        ),
        tool_turn(
            "t2",
            "edit",
            json!({"path": path, "old_str": "world", "new_str": "buu"}),
        ),
        MockTurn::text("done"),
    ]))
}

async fn collect(driver: &mut AgentDriver, prompt: &str) -> Vec<UiEvent> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    driver.run(prompt, &tx).await;
    drop(tx);
    let mut events = Vec::new();
    while let Some(e) = rx.recv().await {
        events.push(e);
    }
    events
}

#[tokio::test]
async fn agent_creates_then_edits_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("hello.txt");
    let model = write_edit_script(file.to_str().unwrap());
    let mut driver = AgentDriver::new(opts(&model)).await.unwrap();

    let events = collect(&mut driver, "make hello.txt").await;

    assert_eq!(std::fs::read_to_string(&file).unwrap(), "hello buu\n");
    let tools: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            UiEvent::ToolEnd { name, ok, .. } => Some((name.as_str(), *ok)),
            _ => None,
        })
        .collect();
    assert_eq!(tools, [("write", true), ("edit", true)]);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, UiEvent::Text { text } if text.contains("done")))
    );
    assert!(matches!(events.last(), Some(UiEvent::Done { .. })));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, UiEvent::ToolEnd { output, .. } if !output.is_empty())),
        "tool output missing: {events:?}"
    );
    driver.shutdown().await.unwrap();
}

#[tokio::test]
async fn deny_policy_blocks_writes_but_not_reads() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("secret.txt");
    let model = Arc::new(MockModel::from_turns([
        tool_turn(
            "t1",
            "write",
            json!({"path": file.to_str().unwrap(), "content": "x"}),
        ),
        MockTurn::text("ok"),
    ]));
    let mut o = opts(&model);
    o.approval = Approval::Deny;
    let mut driver = AgentDriver::new(o).await.unwrap();
    let events = collect(&mut driver, "write it").await;
    assert!(!file.exists(), "denied write must not run");
    assert!(
        events
            .iter()
            .any(|e| matches!(e, UiEvent::ToolEnd { ok: false, .. })),
        "{events:?}"
    );
    driver.shutdown().await.unwrap();
}

#[tokio::test]
async fn ask_policy_follows_the_users_answer() {
    for (answer, should_exist) in [(true, true), (false, false)] {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f.txt");
        let model = Arc::new(MockModel::from_turns([
            tool_turn(
                "t1",
                "write",
                json!({"path": file.to_str().unwrap(), "content": "x"}),
            ),
            MockTurn::text("ok"),
        ]));
        let (atx, mut arx) = mpsc::unbounded_channel::<buu::ApprovalRequest>();
        let mut o = opts(&model);
        o.approval = Approval::Ask(atx);
        let mut driver = AgentDriver::new(o).await.unwrap();
        let answerer = tokio::spawn(async move {
            let req = arx.recv().await.expect("approval requested");
            assert!(req.prompt.contains("write"), "prompt: {}", req.prompt);
            req.reply.send(answer).unwrap();
        });
        collect(&mut driver, "write").await;
        answerer.await.unwrap();
        assert_eq!(file.exists(), should_exist, "answer={answer}");
        driver.shutdown().await.unwrap();
    }
}

#[tokio::test]
async fn session_resume_restores_the_conversation() {
    let root = tempfile::tempdir().unwrap();
    let mk = |model: &Arc<MockModel>| DriverOptions {
        sessions: true,
        session_id: Some("abcd1234".into()),
        session_dir: Some(root.path().to_path_buf()),
        ..opts(model)
    };

    let m1 = Arc::new(MockModel::from_turns([MockTurn::text("first answer")]));
    let mut d1 = AgentDriver::new(mk(&m1)).await.unwrap();
    collect(&mut d1, "remember the word pineapple").await;
    d1.shutdown().await.unwrap();
    assert!(root.path().join("abcd1234").is_dir());

    let m2 = Arc::new(MockModel::from_turns([MockTurn::text("second answer")]));
    let mut d2 = AgentDriver::new(mk(&m2)).await.unwrap();
    collect(&mut d2, "what word?").await;
    d2.shutdown().await.unwrap();

    let sent = format!("{:?}", m2.requests());
    assert!(sent.contains("pineapple"), "resumed request lacks history");
    assert!(sent.contains("first answer"));
}

#[tokio::test]
async fn oneshot_json_emits_parseable_events_and_exit_zero() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("hi there")]));
    let svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run_oneshot(svc, "hello".into(), true, &mut out, &mut err).await;
    assert_eq!(code, exit::OK);
    let lines: Vec<serde_json::Value> = String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(
        lines
            .iter()
            .any(|v| v["type"] == "text" && v["text"] == "hi there"),
        "{lines:?}"
    );
    assert_eq!(lines.last().unwrap()["type"], "done");
}

#[tokio::test]
async fn oneshot_print_separates_text_from_tool_markers() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    let model = write_edit_script(file.to_str().unwrap());
    let svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run_oneshot(svc, "go".into(), false, &mut out, &mut err).await;
    assert_eq!(code, exit::OK);
    assert_eq!(String::from_utf8(out).unwrap(), "done\n");
    let err = String::from_utf8(err).unwrap();
    assert!(err.contains("[write]") && err.contains("[edit]"), "{err}");
}

#[tokio::test]
async fn model_errors_give_nonzero_exit() {
    let model = Arc::new(MockModel::from_turns([MockTurn::error(|| {
        strands::Error::other("boom")
    })]));
    let svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run_oneshot(svc, "x".into(), false, &mut out, &mut err).await;
    assert_eq!(code, exit::AGENT_ERROR);
    assert!(String::from_utf8(err).unwrap().contains("error:"));
}

#[tokio::test]
async fn service_runs_queued_prompts_in_order() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("one"),
        MockTurn::text("two"),
    ]));
    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    svc.commands.send(Command::Prompt("a".into())).unwrap();
    svc.commands.send(Command::Prompt("b".into())).unwrap();
    svc.commands.send(Command::Shutdown).unwrap();
    let mut texts = Vec::new();
    while let Some(e) = svc.events.recv().await {
        if let UiEvent::Text { text } = e {
            texts.push(text);
        }
    }
    assert_eq!(texts, ["one", "two"]);
}

#[tokio::test]
async fn rpc_round_trip() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("pong")]));
    let svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    let (_atx, arx) = mpsc::unbounded_channel();
    let (client_w, server_r) = tokio::io::duplex(8192);
    let (server_w, client_r) = tokio::io::duplex(8192);
    let server = tokio::spawn(serve_rpc(
        svc,
        arx,
        "sess0001".into(),
        BufReader::new(server_r),
        server_w,
    ));

    let mut w = client_w;
    let mut lines = BufReader::new(client_r).lines();
    let ready: serde_json::Value =
        serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(ready, json!({"type": "ready", "session": "sess0001"}));

    w.write_all(b"not json\n").await.unwrap();
    let bad: serde_json::Value =
        serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert_eq!(bad["type"], "error");

    w.write_all(b"{\"type\":\"prompt\",\"text\":\"ping\"}\n")
        .await
        .unwrap();
    let mut seen = Vec::new();
    loop {
        let v: serde_json::Value =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        let done = v["type"] == "done";
        seen.push(v);
        if done {
            break;
        }
    }
    assert!(
        seen.iter()
            .any(|v| v["type"] == "text" && v["text"] == "pong"),
        "{seen:?}"
    );

    w.write_all(b"{\"type\":\"shutdown\"}\n").await.unwrap();
    assert_eq!(server.await.unwrap(), exit::OK);
}

#[tokio::test]
async fn cancel_stops_the_run_and_drops_queued_prompts() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("slow").with_delay(std::time::Duration::from_secs(30)),
        MockTurn::text("never"),
    ]));
    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    svc.commands.send(Command::Prompt("a".into())).unwrap();
    svc.commands.send(Command::Prompt("b".into())).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    svc.cancel.notify_one();
    svc.commands.send(Command::Shutdown).unwrap();

    let started = std::time::Instant::now();
    let mut events = Vec::new();
    while let Some(e) = svc.events.recv().await {
        events.push(e);
    }
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "cancel was not prompt"
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, UiEvent::Cancelled))
            .count(),
        1,
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, UiEvent::Text { text } if text == "never")),
        "queued prompt ran"
    );
}

#[tokio::test]
async fn stale_cancel_does_not_poison_the_next_run() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("fine")]));
    let mut driver = AgentDriver::new(opts(&model)).await.unwrap();
    driver.cancel_handle().notify_one(); // cancel while idle
    let events = collect(&mut driver, "go").await;
    assert!(
        matches!(events.last(), Some(UiEvent::Done { .. })),
        "{events:?}"
    );
}

struct EchoExt;

#[strands::tool]
/// Echo the given text back.
async fn echo(
    /// Text to echo.
    text: String,
) -> Result<String, strands::ToolError> {
    Ok(format!("echo:{text}"))
}

impl buu::Extension for EchoExt {
    fn name(&self) -> &str {
        "echo"
    }
    fn tools(&self) -> Vec<strands::tools::ToolSource> {
        vec![Echo.into()]
    }
}

#[tokio::test]
async fn extension_tools_are_callable() {
    let model = Arc::new(MockModel::from_turns([
        tool_turn("t1", "echo", json!({"text": "hi"})),
        MockTurn::text("ok"),
    ]));
    let mut o = opts(&model);
    o.extensions = vec![Arc::new(EchoExt)];
    let mut driver = AgentDriver::new(o).await.unwrap();
    let events = collect(&mut driver, "use echo").await;
    assert!(
        events
            .iter()
            .any(|e| matches!(e, UiEvent::ToolEnd { name, ok: true, .. } if name == "echo")),
        "{events:?}"
    );
    assert!(format!("{:?}", model.requests().last().unwrap()).contains("echo:hi"));
    driver.shutdown().await.unwrap();
}

#[tokio::test]
async fn protected_paths_are_blocked_even_with_approvals_off() {
    use buu::protect::{Protect, ProtectExtension};
    let dir = tempfile::tempdir().unwrap();
    let secret = dir.path().join(".env");
    let ok = dir.path().join("fine.txt");
    let model = Arc::new(MockModel::from_turns([
        tool_turn(
            "t1",
            "write",
            json!({"path": secret.to_str().unwrap(), "content": "TOKEN=1"}),
        ),
        tool_turn(
            "t2",
            "write",
            json!({"path": ok.to_str().unwrap(), "content": "hello"}),
        ),
        MockTurn::text("done"),
    ]));
    let mut o = opts(&model);
    o.extensions = vec![Arc::new(ProtectExtension(Protect::new(
        vec![".env".into()],
        dir.path().to_path_buf(),
        None,
    )))];
    let mut driver = AgentDriver::new(o).await.unwrap();
    let events = collect(&mut driver, "write both").await;
    assert!(!secret.exists(), "protected file was written");
    assert_eq!(std::fs::read_to_string(&ok).unwrap(), "hello");
    let ends: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            UiEvent::ToolEnd { ok, output, .. } => Some((*ok, output.clone())),
            _ => None,
        })
        .collect();
    assert!(!ends[0].0 && ends[0].1.contains("protected"), "{ends:?}");
    assert!(ends[1].0, "{ends:?}");
    driver.shutdown().await.unwrap();
}

#[tokio::test]
async fn fork_branches_a_session_without_touching_the_original() {
    let root = tempfile::tempdir().unwrap();
    let mk = |model: &Arc<MockModel>| DriverOptions {
        sessions: true,
        session_id: Some("aaaa0001".into()),
        session_dir: Some(root.path().to_path_buf()),
        ..opts(model)
    };
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("first answer"),
        MockTurn::text("branch answer"),
    ]));
    let mut driver = AgentDriver::new(mk(&model)).await.unwrap();
    collect(&mut driver, "remember pineapple").await;

    let new_id = driver.fork().await.unwrap();
    assert_ne!(new_id, "aaaa0001");
    assert_eq!(driver.session_id(), new_id);
    assert!(root.path().join(&new_id).is_dir());
    let listed = buu::sessions::list(root.path());
    let branch = listed.iter().find(|s| s.id == new_id).unwrap();
    assert_eq!(branch.parent.as_deref(), Some("aaaa0001"));

    collect(&mut driver, "on the branch").await;
    driver.shutdown().await.unwrap();

    // The branch saw the original history.
    let last = format!("{:?}", model.requests().last().unwrap());
    assert!(
        last.contains("pineapple") && last.contains("first answer"),
        "branch lost history"
    );

    // The original does not contain the branch's new prompt.
    let orig = std::fs::read_dir(root.path().join("aaaa0001"))
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap_or_default())
        .collect::<String>();
    let all_orig = format!("{orig}{}", dir_text(&root.path().join("aaaa0001")));
    assert!(
        !all_orig.contains("on the branch"),
        "original session was modified"
    );
}

fn dir_text(dir: &std::path::Path) -> String {
    let mut out = String::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.push_str(&dir_text(&p));
        } else {
            out.push_str(&std::fs::read_to_string(&p).unwrap_or_default());
        }
    }
    out
}

#[tokio::test]
async fn compact_replaces_history_with_the_summary() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("first answer"),
        MockTurn::text("second answer"),
        MockTurn::text("SUMMARY-TEXT-XYZ"), // the summarize call
        MockTurn::text("after compact"),
    ]));
    let mut driver = AgentDriver::new(opts(&model)).await.unwrap();
    collect(&mut driver, "alpha question").await;
    collect(&mut driver, "beta question").await;

    let report = driver.compact().await.unwrap();
    assert!(report.contains("compacted"), "{report}");

    collect(&mut driver, "gamma question").await;
    let last = format!("{:?}", model.requests().last().unwrap());
    assert!(last.contains("SUMMARY-TEXT-XYZ"), "summary missing: {last}");
    assert!(last.contains("gamma question"));
    assert!(
        !last.contains("first answer") && !last.contains("alpha question"),
        "old history kept"
    );
    driver.shutdown().await.unwrap();
}

#[tokio::test]
async fn compact_on_a_short_conversation_is_a_no_op() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("hi")]));
    let mut driver = AgentDriver::new(opts(&model)).await.unwrap();
    assert_eq!(driver.compact().await.unwrap(), "nothing to compact yet");
    assert_eq!(model.call_count(), 0, "must not call the model");
    driver.shutdown().await.unwrap();
}
