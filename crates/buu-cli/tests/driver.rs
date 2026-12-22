//! Scripted-model tests: no network, no credentials.

// Clippy exempts helper functions from the `unwrap`, `expect` and `panic!` lints only
// in code marked as test code. It no longer sees that from the path in a workspace.
#![cfg(test)]

use std::sync::Arc;

use buu::modes::{run_oneshot, serve_rpc};
use buu_agent::exit;
use buu_agent::service::{self, Command};
use buu_agent::{AgentDriver, Approval, DriverOptions, Todo, TodoStatus, UiEvent};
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
    // Each change comes with a unified diff against the file as it was before.
    let diffs: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            UiEvent::ToolEnd { diff, .. } => diff.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(
        diffs,
        [
            "@@ -0,0 +1 @@\n+hello world\n",
            "@@ -1 +1 @@\n-hello world\n+hello buu\n"
        ]
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, UiEvent::ToolEnd { output, .. } if !output.is_empty())),
        "tool output missing: {events:?}"
    );
    driver.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_long_failed_command_keeps_the_error_at_its_end() {
    // 3,000 lines, far more than the 4,000 characters kept for display, then the error.
    let command = "seq 1 3000; echo 'error: linking failed' >&2; exit 3";
    let model = Arc::new(MockModel::from_turns([
        tool_turn("t1", "shell", json!({"command": command})),
        MockTurn::text("done"),
    ]));
    let mut driver = AgentDriver::new(opts(&model)).await.unwrap();
    let events = collect(&mut driver, "build").await;
    let (ok, output) = events
        .iter()
        .find_map(|e| match e {
            UiEvent::ToolEnd { ok, output, .. } => Some((*ok, output.as_str())),
            _ => None,
        })
        .expect("no tool result");
    assert!(!ok, "{output}");
    assert!(
        output.contains("error: linking failed"),
        "the error was cut off:\n{output}"
    );
    assert!(output.starts_with("1\n2\n"), "{output}");
    assert!(
        output.ends_with("3000\nerror: linking failed\nexit code 3"),
        "{output}"
    );
    assert!(output.contains("lines omitted"), "{output}");
    assert!(output.chars().count() < 4100, "{}", output.chars().count());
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
        let (atx, mut arx) = mpsc::unbounded_channel::<buu_agent::ApprovalRequest>();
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

/// A writer whose reader is gone, such as the pipe of `buu -p .. | head -1`.
struct Closed(std::io::ErrorKind);

impl std::io::Write for Closed {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(self.0.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

async fn oneshot_into(kind: std::io::ErrorKind, json: bool) -> i32 {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    let call = ToolUseBlock::new(
        "write",
        "t1",
        json!({"path": file.to_str().unwrap(), "content": "x"}),
    );
    let model = Arc::new(MockModel::from_turns([
        MockTurn::content([ContentBlock::text("first"), ContentBlock::ToolUse(call)]),
        MockTurn::text("late").with_delay(std::time::Duration::from_secs(30)),
    ]));
    let svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    let (mut out, mut err) = (Closed(kind), Vec::new());
    let run = run_oneshot(svc, "go".into(), json, &mut out, &mut err);
    tokio::time::timeout(std::time::Duration::from_secs(10), run)
        .await
        .expect("the run stops when the output cannot be written")
}

#[tokio::test]
async fn oneshot_stops_the_run_when_the_reader_of_the_output_is_gone() {
    use std::io::ErrorKind::{BrokenPipe, StorageFull};
    assert_eq!(oneshot_into(BrokenPipe, true).await, exit::OK);
    assert_eq!(oneshot_into(BrokenPipe, false).await, exit::OK);
    assert_eq!(oneshot_into(StorageFull, true).await, exit::AGENT_ERROR);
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

    // A line that is not UTF-8 is a bad line too, and not the end of the input.
    w.write_all(b"bad \xff\n").await.unwrap();
    let bad = tokio::time::timeout(std::time::Duration::from_secs(10), lines.next_line())
        .await
        .expect("the server answers a line that is not UTF-8");
    let bad: serde_json::Value = serde_json::from_str(&bad.unwrap().unwrap()).unwrap();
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

/// Sends the RPC lines and a shutdown to a server for `driver`, and returns its output.
async fn rpc_session(driver: AgentDriver, input: &[serde_json::Value]) -> Vec<serde_json::Value> {
    let session = driver.session_id().to_owned();
    let (_atx, arx) = mpsc::unbounded_channel();
    let (mut client_w, server_r) = tokio::io::duplex(8192);
    let (server_w, client_r) = tokio::io::duplex(8192);
    let server = tokio::spawn(serve_rpc(
        service::spawn(driver),
        arx,
        session,
        BufReader::new(server_r),
        server_w,
    ));
    let expected = input.iter().filter(|v| v["type"] == "history").count();
    for line in input {
        client_w
            .write_all(format!("{line}\n").as_bytes())
            .await
            .unwrap();
    }
    let mut lines = BufReader::new(client_r).lines();
    let mut out: Vec<serde_json::Value> = Vec::new();
    while out.iter().filter(|v| v["type"] == "history").count() < expected {
        let line = tokio::time::timeout(std::time::Duration::from_secs(10), lines.next_line())
            .await
            .unwrap_or_else(|_| panic!("no history in {out:?}"))
            .unwrap()
            .unwrap();
        out.push(serde_json::from_str(&line).unwrap());
    }
    client_w
        .write_all(b"{\"type\":\"shutdown\"}\n")
        .await
        .unwrap();
    assert_eq!(server.await.unwrap(), exit::OK);
    out
}

#[tokio::test]
async fn rpc_history_returns_the_saved_conversation_after_a_resume() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.txt");
    let saved = |model: &Arc<MockModel>, id: &str| DriverOptions {
        sessions: true,
        session_id: Some(id.into()),
        session_dir: Some(dir.path().join("sessions")),
        ..opts(model)
    };
    let model = write_edit_script(file.to_str().unwrap());
    let mut driver = AgentDriver::new(saved(&model, "first001")).await.unwrap();
    collect(&mut driver, "make the file").await;
    driver.shutdown().await.unwrap();

    let model = Arc::new(MockModel::from_turns([MockTurn::text("unused")]));
    let driver = AgentDriver::new(saved(&model, "second02")).await.unwrap();
    let out = rpc_session(
        driver,
        &[
            json!({"type": "history"}),
            json!({"type": "resume", "id": "first001"}),
            json!({"type": "history"}),
        ],
    )
    .await;
    let found: Vec<_> = out.iter().filter(|v| v["type"] == "history").collect();
    assert_eq!(
        *found[0],
        json!({"type": "history", "session": "second02", "items": []})
    );

    assert_eq!(found[1]["session"], "first001");
    let items = found[1]["items"].as_array().unwrap();
    assert_eq!(items[0], json!({"type": "user", "text": "make the file"}));
    let kinds: Vec<_> = items.iter().map(|v| v["type"].as_str().unwrap()).collect();
    assert_eq!(
        kinds,
        [
            "user",
            "tool_start",
            "tool_end",
            "tool_start",
            "tool_end",
            "text"
        ],
        "{items:?}"
    );
    assert_eq!(items[1]["name"], "write");
    assert_eq!(items[2]["id"], items[1]["id"]);
    assert_eq!(items[2]["ok"], true);
    assert!(model.requests().is_empty(), "history calls no model");
}

#[tokio::test]
async fn rpc_history_waits_for_the_prompt_before_it() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("pong").with_delay(std::time::Duration::from_millis(200))
    ]));
    let driver = AgentDriver::new(opts(&model)).await.unwrap();
    let out = rpc_session(
        driver,
        &[
            json!({"type": "prompt", "text": "ping"}),
            json!({"type": "history"}),
        ],
    )
    .await;
    assert_eq!(
        out.last().unwrap()["items"],
        json!([{"type": "user", "text": "ping"}, {"type": "text", "text": "pong"}])
    );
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
async fn a_cancel_that_comes_before_a_queued_prompt_starts_cancels_it() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("never"),
        MockTurn::text("never"),
    ]));
    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    // The task of the service has not run yet: the prompts wait, and then the cancel comes.
    svc.commands.send(Command::Prompt("a".into())).unwrap();
    svc.commands.send(Command::Prompt("b".into())).unwrap();
    svc.cancel.notify_one();
    svc.commands.send(Command::Shutdown).unwrap();

    let mut events = Vec::new();
    while let Some(e) = svc.events.recv().await {
        events.push(e);
    }
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, UiEvent::Cancelled))
            .count(),
        1,
        "{events:?}"
    );
    assert!(
        !events.iter().any(|e| matches!(e, UiEvent::Text { .. })),
        "a cancelled prompt ran: {events:?}"
    );
}

#[tokio::test]
async fn a_cancel_while_the_service_is_idle_does_not_cancel_a_later_prompt() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("fine")]));
    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    svc.cancel.notify_one();
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    svc.commands.send(Command::Prompt("go".into())).unwrap();
    svc.commands.send(Command::Shutdown).unwrap();

    let mut events = Vec::new();
    while let Some(e) = svc.events.recv().await {
        events.push(e);
    }
    assert!(
        events.iter().any(|e| matches!(e, UiEvent::Done { .. })),
        "{events:?}"
    );
    assert!(!events.contains(&UiEvent::Cancelled), "{events:?}");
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

#[tokio::test]
async fn an_unknown_effort_stops_the_build_and_names_the_levels() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("ok")]));
    let mut o = opts(&model);
    o.effort = Some("bogus".into());
    let err = match AgentDriver::new(o).await {
        Ok(_) => panic!("an unknown effort was accepted"),
        Err(e) => e.to_string(),
    };
    assert!(err.contains("bogus") && err.contains("xhigh"), "{err}");

    let mut o = opts(&model);
    o.effort = Some("high".into());
    let mut driver = AgentDriver::new(o).await.unwrap();
    let events = collect(&mut driver, "go").await;
    assert!(
        matches!(events.last(), Some(UiEvent::Done { .. })),
        "{events:?}"
    );
    driver.shutdown().await.unwrap();
}

fn todo_lists(events: &[UiEvent]) -> Vec<&Vec<Todo>> {
    events
        .iter()
        .filter_map(|e| match e {
            UiEvent::Todos { items } => Some(items),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn the_todo_list_reaches_the_front_end_without_an_approval() {
    let model = Arc::new(MockModel::from_turns([
        tool_turn(
            "t1",
            "todo_write",
            json!({"todos": [
                {"content": "Read the code", "activeForm": "Reading the code", "status": "completed"},
                {"content": "Run the tests", "activeForm": "Running the tests", "status": "in_progress"},
            ]}),
        ),
        tool_turn("t2", "todo_write", json!({"todos": []})),
        MockTurn::text("done"),
    ]));
    let mut o = opts(&model);
    o.todos = true;
    // Nobody can answer here, so a call that needed approval would be denied.
    o.approval = Approval::Deny;
    let mut driver = AgentDriver::new(o).await.unwrap();
    let events = collect(&mut driver, "plan it").await;
    driver.shutdown().await.unwrap();

    assert!(
        events.iter().all(|e| !matches!(
            e,
            UiEvent::ToolEnd { name, ok: false, .. } if name == "todo_write"
        )),
        "{events:?}"
    );
    let lists = todo_lists(&events);
    assert_eq!(lists.len(), 2, "{events:?}");
    assert_eq!(
        *lists[0],
        [
            Todo {
                content: "Read the code".into(),
                active_form: "Reading the code".into(),
                status: TodoStatus::Completed,
            },
            Todo {
                content: "Run the tests".into(),
                active_form: "Running the tests".into(),
                status: TodoStatus::InProgress,
            },
        ]
    );
    assert_eq!(*lists[1], [], "the cleared list was not sent");
    assert!(format!("{:?}", model.requests()).contains("todo_write"));

    // Off, the model is not offered the tool and no list is sent.
    let model = Arc::new(MockModel::from_turns([MockTurn::text("ok")]));
    let mut driver = AgentDriver::new(opts(&model)).await.unwrap();
    let events = collect(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    assert_eq!(todo_lists(&events).len(), 0);
    assert!(!format!("{:?}", model.requests()).contains("todo_write"));
}

#[tokio::test]
async fn a_resumed_session_brings_its_todo_list_back() {
    let root = tempfile::tempdir().unwrap();
    let mk = |model: &Arc<MockModel>| DriverOptions {
        sessions: true,
        session_id: Some("abcd1234".into()),
        session_dir: Some(root.path().to_path_buf()),
        todos: true,
        ..opts(model)
    };
    let m1 = Arc::new(MockModel::from_turns([
        tool_turn(
            "t1",
            "todo_write",
            json!({"todos": [
                {"content": "Ship it", "activeForm": "Shipping it", "status": "pending"},
            ]}),
        ),
        MockTurn::text("noted"),
    ]));
    let mut d1 = AgentDriver::new(mk(&m1)).await.unwrap();
    let first = collect(&mut d1, "plan it").await;
    d1.shutdown().await.unwrap();
    // One event for one change: the end of the run does not repeat the list.
    assert_eq!(todo_lists(&first).len(), 1, "{first:?}");

    // Another process: the model does not touch the list, and the front end still gets it.
    let m2 = Arc::new(MockModel::from_turns([MockTurn::text("going on")]));
    let mut d2 = AgentDriver::new(mk(&m2)).await.unwrap();
    let second = collect(&mut d2, "go on").await;
    d2.shutdown().await.unwrap();
    let lists = todo_lists(&second);
    assert_eq!(lists.len(), 1, "{second:?}");
    assert_eq!(lists[0][0].content, "Ship it");
    assert_eq!(lists[0][0].status, TodoStatus::Pending);
    assert!(
        matches!(second.last(), Some(UiEvent::Done { .. })),
        "{second:?}"
    );
}

struct EchoExt;

#[expect(
    clippy::unused_async,
    reason = "`#[strands::tool]` takes only async functions"
)]
#[strands::tool]
/// Echo the given text back.
async fn echo(
    /// Text to echo.
    text: String,
) -> Result<String, strands::ToolError> {
    Ok(format!("echo:{text}"))
}

impl buu_agent::Extension for EchoExt {
    fn name(&self) -> &'static str {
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
    use buu_agent::protect::{Protect, ProtectExtension};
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
    let listed = buu_config::sessions::list(root.path());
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

/// The script of a conversation with four prompts: two plain ones, one that runs
/// a tool, and a correction. The 10 messages it makes are cut after the fourth.
fn four_turns() -> Vec<MockTurn> {
    vec![
        MockTurn::text("first answer"),
        MockTurn::text("second answer"),
        tool_turn("t9", "shell", json!({"command": "echo RESULT-MARK"})),
        MockTurn::text("the tests ran"),
        MockTurn::text("tabs it is"),
    ]
}

async fn run_four_turns(driver: &mut AgentDriver) {
    for prompt in [
        "alpha question",
        "beta question",
        "run the tests",
        "CORRECTION: indent with tabs",
    ] {
        collect(driver, prompt).await;
    }
}

/// Checks a request sent after a compaction: the summary, then the recent turns
/// word for word, with the tool result right after the call it answers.
fn assert_compacted(request: &strands::ModelRequest) {
    let text = format!("{request:?}");
    assert!(text.contains("SUMMARY-TEXT-XYZ"), "summary missing: {text}");
    assert!(
        text.contains("CORRECTION: indent with tabs"),
        "latest correction lost: {text}"
    );
    assert!(
        text.contains("RESULT-MARK"),
        "recent tool result lost: {text}"
    );
    assert!(
        !text.contains("alpha question") && !text.contains("second answer"),
        "old turns kept: {text}"
    );
    let call = request
        .messages
        .iter()
        .position(|m| {
            m.content
                .iter()
                .any(|b| matches!(b, ContentBlock::ToolUse(u) if u.tool_use_id == "t9"))
        })
        .expect("the tool call is gone");
    assert!(
        request.messages[call + 1]
            .content
            .iter()
            .any(|b| matches!(b, ContentBlock::ToolResult(r) if r.tool_use_id == "t9")),
        "the result does not follow its call"
    );
    // The summary opens the first kept prompt: no two user messages in a row.
    let first = &request.messages[0];
    assert!(
        format!("{:?}", first.content[0]).contains("SUMMARY-TEXT-XYZ"),
        "{first:?}"
    );
    assert!(format!("{first:?}").contains("run the tests"), "{first:?}");
    for pair in request.messages.windows(2) {
        assert_ne!(
            pair[0].role, pair[1].role,
            "two {:?} messages in a row",
            pair[0].role
        );
    }
}

#[tokio::test]
async fn compact_summarizes_old_turns_and_keeps_recent_ones() {
    let root = tempfile::tempdir().unwrap();
    let mk = |model: &Arc<MockModel>| DriverOptions {
        sessions: true,
        session_id: Some("cccc0001".into()),
        session_dir: Some(root.path().to_path_buf()),
        ..opts(model)
    };
    let mut turns = four_turns();
    turns.push(MockTurn::text("SUMMARY-TEXT-XYZ")); // the summary call
    turns.push(MockTurn::text("after compact"));
    let model = Arc::new(MockModel::from_turns(turns));
    let mut driver = AgentDriver::new(mk(&model)).await.unwrap();
    run_four_turns(&mut driver).await;

    let report = driver.compact().await.unwrap();
    assert_eq!(
        report,
        "compacted 4 messages into a summary and kept the last 6"
    );

    // The summary call saw the old turns and not the recent ones.
    let asked = format!("{:?}", model.requests().last().unwrap());
    assert!(
        asked.contains("alpha question") && asked.contains("second answer"),
        "{asked}"
    );
    assert!(
        !asked.contains("CORRECTION") && !asked.contains("RESULT-MARK"),
        "{asked}"
    );

    collect(&mut driver, "gamma question").await;
    assert_compacted(model.requests().last().unwrap());
    driver.shutdown().await.unwrap();

    // The compacted history is what the session saved.
    let model = Arc::new(MockModel::from_turns([MockTurn::text("resumed")]));
    let mut driver = AgentDriver::new(mk(&model)).await.unwrap();
    collect(&mut driver, "delta question").await;
    let request = model.requests().last().unwrap().clone();
    assert_compacted(&request);
    assert!(format!("{request:?}").contains("gamma question"));
    driver.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_resume_of_a_session_that_is_not_saved_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let model = Arc::new(MockModel::from_turns([MockTurn::text("one")]));
    let mut o = opts(&model);
    o.sessions = true;
    o.session_dir = Some(dir.path().to_path_buf());
    o.session_id = Some("first001".into());
    let mut driver = AgentDriver::new(o).await.unwrap();
    collect(&mut driver, "hello").await;

    let error = driver.resume("nosuch01".into()).await.unwrap_err();
    assert!(
        error.to_string().contains("no saved session nosuch01"),
        "{error}"
    );
    assert_eq!(driver.session_id(), "first001");
    assert!(!dir.path().join("nosuch01").exists());
    driver.resume("first001".into()).await.unwrap();
    driver.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_bad_summary_leaves_the_history_as_it_was() {
    use strands::StopReason;
    let bad_summaries = [
        (
            MockTurn::error(|| strands::Error::other("provider down")),
            "the summary failed",
        ),
        (
            MockTurn::text("a summary that stops in the mid")
                .with_stop_reason(StopReason::MaxTokens),
            "the summary was cut off",
        ),
        (MockTurn::text("  "), "wrote no summary"),
    ];
    for (bad, why) in bad_summaries {
        let mut turns = four_turns();
        turns.push(bad);
        turns.push(MockTurn::text("still here"));
        let model = Arc::new(MockModel::from_turns(turns));
        let mut driver = AgentDriver::new(opts(&model)).await.unwrap();
        run_four_turns(&mut driver).await;

        let err = driver.compact().await.unwrap_err().to_string();
        assert!(err.contains(why), "{err}");
        assert!(err.contains("the history is unchanged"), "{err}");

        collect(&mut driver, "gamma question").await;
        let last = format!("{:?}", model.requests().last().unwrap());
        for kept in [
            "alpha question",
            "second answer",
            "RESULT-MARK",
            "CORRECTION",
        ] {
            assert!(last.contains(kept), "{why}: lost {kept:?}");
        }
        assert!(
            !last.contains("stops in the mid"),
            "{why}: the bad summary was used"
        );
        driver.shutdown().await.unwrap();
    }
}

#[tokio::test]
async fn compact_keeps_the_latest_turn_of_a_two_turn_conversation() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("first answer"),
        MockTurn::text("second answer"),
        MockTurn::text("SUMMARY-TEXT-XYZ"),
        MockTurn::text("after compact"),
    ]));
    let mut driver = AgentDriver::new(opts(&model)).await.unwrap();
    collect(&mut driver, "alpha question").await;
    collect(&mut driver, "beta question").await;
    let report = driver.compact().await.unwrap();
    assert_eq!(
        report,
        "compacted 2 messages into a summary and kept the last 2"
    );
    collect(&mut driver, "gamma question").await;
    let last = format!("{:?}", model.requests().last().unwrap());
    assert!(
        last.contains("SUMMARY-TEXT-XYZ") && last.contains("beta question"),
        "{last}"
    );
    assert!(
        last.contains("second answer") && !last.contains("alpha question"),
        "{last}"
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

#[tokio::test]
async fn only_the_chosen_base_tools_are_offered() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("ok")]));
    let mut o = opts(&model);
    o.builtin_tools = Some(vec!["read".into(), "shell".into()]);
    let mut driver = AgentDriver::new(o).await.unwrap();
    collect(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    let request = model.requests().last().unwrap().clone();
    let names: Vec<&str> = request.tool_specs.iter().map(|s| s.name.as_str()).collect();
    assert!(
        names.contains(&"read") && names.contains(&"shell"),
        "{names:?}"
    );
    assert!(
        !names.contains(&"write") && !names.contains(&"edit"),
        "{names:?}"
    );
    let system = format!("{:?}", request.system_prompt);
    assert!(
        system.contains("Tools: read (view files), shell (run commands)."),
        "{system}"
    );
    assert!(
        !system.contains("edit (") && !system.contains("write ("),
        "{system}"
    );

    let mut o = opts(&model);
    o.builtin_tools = Some(vec!["read".into(), "delete".into()]);
    let err = match AgentDriver::new(o).await {
        Ok(_) => panic!("an unknown tool name was accepted"),
        Err(e) => e.to_string(),
    };
    assert!(
        err.contains("delete") && err.contains("builtin_tools"),
        "{err}"
    );
}

async fn drain(svc: &mut service::Service) -> Vec<UiEvent> {
    let mut events = Vec::new();
    while let Some(e) = svc.events.recv().await {
        events.push(e);
    }
    events
}

#[tokio::test]
async fn a_set_command_rebuilds_the_agent_and_reports_the_setting() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("ok")]));
    let mut o = opts(&model);
    o.todos = true;
    let mut svc = service::spawn(AgentDriver::new(o).await.unwrap());
    svc.commands
        .send(Command::Set {
            key: "todos".into(),
            value: "false".into(),
        })
        .unwrap();
    svc.commands.send(Command::Prompt("go".into())).unwrap();
    svc.commands.send(Command::Shutdown).unwrap();
    let events = drain(&mut svc).await;
    assert!(events.contains(&UiEvent::Setting {
        key: "todos".into(),
        value: "false".into()
    }));
    assert!(!format!("{:?}", model.requests()).contains("todo_write"));
}

#[tokio::test]
async fn a_set_command_that_fails_keeps_the_old_agent() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("still here")]));
    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    for (key, value) in [
        ("model", "nope/x"),
        ("protect", ".env"),
        ("model_effort", "fast"),
    ] {
        svc.commands
            .send(Command::Set {
                key: key.into(),
                value: value.into(),
            })
            .unwrap();
    }
    svc.commands.send(Command::Prompt("go".into())).unwrap();
    svc.commands.send(Command::Shutdown).unwrap();
    let events = drain(&mut svc).await;
    assert!(
        events.iter().all(|e| !matches!(e, UiEvent::Setting { .. })),
        "{events:?}"
    );
    let failures = events
        .iter()
        .filter(|e| matches!(e, UiEvent::Notice { message } if message.contains("change failed")))
        .count();
    assert_eq!(failures, 3, "{events:?}");
    assert!(events.contains(&UiEvent::Text {
        text: "still here".into()
    }));
}

fn loaded(
    model: &Arc<MockModel>,
    dir: &std::path::Path,
    todos: bool,
    name: &str,
) -> service::Loaded {
    service::Loaded {
        opts: DriverOptions {
            sessions: true,
            session_dir: Some(dir.to_path_buf()),
            todos,
            instructions: Some(format!("INSTR-{name}")),
            ..opts(model)
        },
        info: service::AgentInfo {
            name: Some(name.into()),
            description: None,
            model: None,
            theme: None,
            sidebar: true,
            mcp: Vec::new(),
            skills: Vec::new(),
            settings: Vec::new(),
        },
    }
}

#[tokio::test]
async fn switching_the_agent_keeps_the_conversation_and_applies_the_new_options() {
    let dir = tempfile::tempdir().unwrap();
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("one"),
        MockTurn::text("two"),
    ]));
    let start = loaded(&model, dir.path(), true, "a").opts;
    let driver = AgentDriver::new(DriverOptions {
        session_id: Some("s1".into()),
        ..start
    })
    .await
    .unwrap();
    let (m, d) = (model.clone(), dir.path().to_path_buf());
    let loader: service::Loader = Arc::new(move |name| match name {
        Some("bad") => Err("no agent profile \"bad\"".to_owned()),
        Some(n) => Ok(loaded(&m, &d, false, n)),
        None => Ok(loaded(&m, &d, true, "none")),
    });
    let mut svc = service::spawn_with(driver, loader);
    let send = |c| svc.commands.send(c).unwrap();
    send(Command::Prompt("hello there".into()));
    send(Command::SwitchAgent(Some("bad".into())));
    send(Command::SwitchAgent(Some("b".into())));
    send(Command::Prompt("and again".into()));
    send(Command::Shutdown);
    let events = drain(&mut svc).await;
    let switched: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            UiEvent::AgentSwitched { info } => info.name.clone(),
            _ => None,
        })
        .collect();
    assert_eq!(switched, ["b"], "{events:?}");
    assert!(events.iter().any(|e| matches!(
        e, UiEvent::Notice { message } if message.contains("agent switch failed") && message.contains("bad")
    )));
    let requests = model.requests();
    let last = format!("{:?}", requests.last().unwrap());
    assert!(last.contains("hello there"), "the first prompt was lost");
    let first = format!("{:?}", requests[0]);
    assert!(first.contains("INSTR-a") && first.contains("todo_write"));
    assert!(
        last.contains("INSTR-b") && !last.contains("INSTR-a") && !last.contains("todo_write"),
        "the new options did not apply"
    );
}

#[tokio::test]
async fn switching_the_agent_is_refused_with_sessions_off_or_without_a_loader() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("ok")]));
    let (m, d) = (model.clone(), std::env::temp_dir());
    let loader: service::Loader = Arc::new(move |n| Ok(loaded(&m, &d, true, n.unwrap_or("x"))));
    let mut svc = service::spawn_with(AgentDriver::new(opts(&model)).await.unwrap(), loader);
    svc.commands
        .send(Command::SwitchAgent(Some("p".into())))
        .unwrap();
    svc.commands.send(Command::Shutdown).unwrap();
    let events = drain(&mut svc).await;
    assert!(
        events.iter().any(|e| matches!(
            e, UiEvent::Notice { message } if message.contains("sessions are off")
        )),
        "{events:?}"
    );

    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    svc.commands.send(Command::SwitchAgent(None)).unwrap();
    svc.commands.send(Command::Shutdown).unwrap();
    let events = drain(&mut svc).await;
    assert!(
        events.iter().any(|e| matches!(
            e, UiEvent::Notice { message } if message.contains("cannot switch the agent")
        )),
        "{events:?}"
    );
}

#[tokio::test]
async fn a_resumed_session_uses_the_instructions_of_the_new_run() {
    let dir = tempfile::tempdir().unwrap();
    let start = |model: &Arc<MockModel>, instructions: &str| DriverOptions {
        sessions: true,
        session_dir: Some(dir.path().to_path_buf()),
        session_id: Some("s1".into()),
        instructions: Some(instructions.into()),
        ..opts(model)
    };
    let model = Arc::new(MockModel::from_turns([MockTurn::text("one")]));
    let mut driver = AgentDriver::new(start(&model, "INSTR-old")).await.unwrap();
    collect(&mut driver, "first").await;
    driver.shutdown().await.unwrap();

    let model = Arc::new(MockModel::from_turns([MockTurn::text("two")]));
    let mut driver = AgentDriver::new(start(&model, "INSTR-new")).await.unwrap();
    collect(&mut driver, "second").await;
    driver.shutdown().await.unwrap();
    let seen = format!("{:?}", model.requests()[0]);
    assert!(seen.contains("first"), "the session was not restored");
    assert!(
        seen.contains("INSTR-new") && !seen.contains("INSTR-old"),
        "{seen}"
    );
}

#[tokio::test]
async fn the_ponytail_level_changes_the_prompt_of_the_next_run() {
    use buu_agent::ponytail::Level;
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("one"),
        MockTurn::text("two"),
        MockTurn::text("three"),
    ]));
    let mut driver = AgentDriver::new(opts(&model)).await.unwrap();
    assert_eq!(driver.ponytail(), Level::Off);
    collect(&mut driver, "first").await;
    driver.set_ponytail(Level::Ultra).unwrap();
    collect(&mut driver, "second").await;
    driver.set_ponytail(Level::Off).unwrap();
    collect(&mut driver, "third").await;
    let seen: Vec<String> = model.requests().iter().map(|r| format!("{r:?}")).collect();
    assert!(!seen[0].contains("lazy senior developer"), "{}", seen[0]);
    assert!(seen[1].contains("lazy senior developer"), "{}", seen[1]);
    assert!(seen[1].contains("push back"), "{}", seen[1]);
    assert!(!seen[2].contains("lazy senior developer"), "{}", seen[2]);
    assert!(seen[2].contains("second"), "the conversation was lost");
}

#[tokio::test]
async fn the_service_sets_and_reports_the_ponytail_level() {
    use buu_agent::ponytail::Level;
    let model = Arc::new(MockModel::from_turns([MockTurn::text("one")]));
    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    svc.commands.send(Command::Ponytail(Level::Ultra)).unwrap();
    svc.commands.send(Command::Prompt("go".into())).unwrap();
    svc.commands.send(Command::Shutdown).unwrap();
    let events = drain(&mut svc).await;
    let shown: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            UiEvent::Ponytail { level } => Some(level.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(shown, ["ultra"], "{events:?}");
    assert!(events.iter().any(
        |e| matches!(e, UiEvent::Notice { message } if message == "Ponytail mode set to ultra.")
    ));
    assert!(format!("{:?}", model.requests()[0]).contains("push back"));
}

#[tokio::test]
async fn a_resumed_session_brings_back_its_ponytail_level() {
    use buu_agent::ponytail::Level;
    let dir = tempfile::tempdir().unwrap();
    let start = |model: &Arc<MockModel>, level| DriverOptions {
        sessions: true,
        session_dir: Some(dir.path().to_path_buf()),
        session_id: Some("s1".into()),
        ponytail: level,
        ..opts(model)
    };
    let model = Arc::new(MockModel::from_turns([MockTurn::text("one")]));
    let mut driver = AgentDriver::new(start(&model, Level::Off)).await.unwrap();
    driver.set_ponytail(Level::Lite).unwrap();
    collect(&mut driver, "first").await;
    driver.shutdown().await.unwrap();
    let first = format!("{:?}", model.requests()[0]);
    assert!(
        first.contains("Name the smaller option"),
        "a level set before the first run: {first}"
    );

    let model = Arc::new(MockModel::from_turns([MockTurn::text("two")]));
    let mut driver = AgentDriver::new(start(&model, Level::Off)).await.unwrap();
    assert_eq!(driver.ponytail(), Level::Lite);
    collect(&mut driver, "second").await;
    driver.shutdown().await.unwrap();
    let seen = format!("{:?}", model.requests()[0]);
    assert!(seen.contains("Name the smaller option"), "{seen}");
}

#[tokio::test]
async fn export_writes_the_conversation_once_and_reports_each_failure() {
    let dir = tempfile::tempdir().unwrap();
    let model = Arc::new(MockModel::from_turns([
        tool_turn("t1", "shell", json!({"command": "echo hi"})),
        MockTurn::text("done"),
    ]));
    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    let file = dir.path().join("run.md");
    svc.commands.send(Command::Export(file.clone())).unwrap();
    svc.commands.send(Command::Prompt("say hi".into())).unwrap();
    svc.commands.send(Command::Export(file.clone())).unwrap();
    svc.commands.send(Command::Export(file.clone())).unwrap();
    svc.commands
        .send(Command::Export(dir.path().join("no/such/dir.md")))
        .unwrap();
    svc.commands.send(Command::Shutdown).unwrap();
    let events = drain(&mut svc).await;
    let notices: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            UiEvent::Notice { message } => Some(message.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(notices[0], "nothing to export", "{notices:?}");
    assert!(
        notices[1].starts_with("exported 2 messages to "),
        "{notices:?}"
    );
    assert!(notices[2].contains("exists"), "{notices:?}");
    assert!(notices[3].starts_with("export failed"), "{notices:?}");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("## User\n\nsay hi") && text.contains("- `shell` echo hi (ok)"),
        "{text}"
    );
    assert!(text.contains("## buu") && text.contains("done"), "{text}");
}

fn verdict(met: bool, reason: &str) -> MockTurn {
    MockTurn::text(json!({"met": met, "reason": reason}).to_string())
}

fn goal_events(events: &[UiEvent]) -> Vec<Option<String>> {
    events
        .iter()
        .filter_map(|e| match e {
            UiEvent::Goal {
                condition,
                checking: false,
                ..
            } => Some(condition.clone()),
            _ => None,
        })
        .collect()
}

fn auto_prompts(events: &[UiEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| match e {
            UiEvent::AutoPrompt { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn has_notice(events: &[UiEvent], start: &str) -> bool {
    events
        .iter()
        .any(|e| matches!(e, UiEvent::Notice { message } if message.starts_with(start)))
}

async fn run_goal(model: &Arc<MockModel>, commands: Vec<Command>) -> Vec<UiEvent> {
    let mut svc = service::spawn(AgentDriver::new(opts(model)).await.unwrap());
    for c in commands {
        svc.commands.send(c).unwrap();
    }
    svc.commands.send(Command::Shutdown).unwrap();
    drain(&mut svc).await
}

fn goal(text: &str) -> Command {
    Command::Goal(Some(text.into()))
}

#[tokio::test]
async fn a_goal_that_is_met_at_the_first_check_ends_the_loop() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("I fixed it"),
        verdict(true, "3 tests pass"),
    ]));
    let events = run_goal(&model, vec![goal("all tests pass")]).await;
    assert!(has_notice(&events, "goal met: 3 tests pass"), "{events:?}");
    assert_eq!(goal_events(&events), [Some("all tests pass".into()), None]);
    assert_eq!(
        auto_prompts(&events),
        ["Goal: all tests pass. Work until it is met."]
    );
    assert_eq!(model.requests().len(), 2);
}

#[tokio::test]
async fn a_goal_that_is_not_met_sends_the_agent_back_to_work() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("fixed one"),
        verdict(false, "2 tests still fail"),
        MockTurn::text("fixed the rest"),
        verdict(true, "all pass"),
    ]));
    let events = run_goal(&model, vec![goal("all tests pass")]).await;
    let autos = auto_prompts(&events);
    assert_eq!(autos.len(), 2, "{autos:?}");
    assert!(autos[1].starts_with("The goal is not met yet: 2 tests still fail"));
    assert!(autos[1].contains("Goal: all tests pass") && autos[1].ends_with("Continue."));
    assert!(has_notice(&events, "goal met: all pass"));
    let requests = model.requests();
    assert_eq!(requests.len(), 4);
    let work = format!("{:?}", requests[2]);
    assert!(work.contains("The goal is not met yet"), "{work}");
    assert!(
        !work.contains("Judge whether"),
        "the check is in the conversation: {work}"
    );
    let judge = format!("{:?}", requests[3]);
    assert!(judge.contains("Judge whether") && judge.contains("The goal is not met yet"));
}

#[tokio::test]
async fn a_goal_that_is_never_met_stops_after_ten_turns_and_stays_set() {
    let mut turns = vec![MockTurn::text("start")];
    for n in 0..10 {
        turns.push(verdict(false, "still failing"));
        turns.push(MockTurn::text(format!("try {n}")));
    }
    turns.push(verdict(false, "still failing"));
    let model = Arc::new(MockModel::from_turns(turns));
    let events = run_goal(&model, vec![goal("never")]).await;
    assert_eq!(
        auto_prompts(&events).len(),
        11,
        "the first prompt and ten turns"
    );
    assert!(has_notice(
        &events,
        "goal not met after 10 turns: still failing"
    ));
    assert_eq!(goal_events(&events).last(), Some(&Some("never".to_owned())));
    assert_eq!(model.requests().len(), 22);
}

#[tokio::test]
async fn a_cancel_stops_the_loop_before_the_check_and_the_goal_stays() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("slow").with_delay(std::time::Duration::from_secs(30)),
        verdict(true, "never asked"),
    ]));
    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    svc.commands.send(goal("done")).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    svc.cancel.notify_one();
    svc.commands.send(Command::Shutdown).unwrap();
    let events = drain(&mut svc).await;
    assert!(events.iter().any(|e| matches!(e, UiEvent::Cancelled)));
    assert_eq!(model.requests().len(), 1, "the check did not run");
    assert_eq!(goal_events(&events).last(), Some(&Some("done".to_owned())));
}

#[tokio::test]
async fn a_goal_check_is_announced_and_a_cancel_ends_it() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("worked"),
        verdict(true, "never read").with_delay(std::time::Duration::from_secs(30)),
    ]));
    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    svc.commands.send(goal("done")).unwrap();
    let mut events = Vec::new();
    loop {
        let wait = tokio::time::timeout(std::time::Duration::from_secs(10), svc.events.recv());
        let event = wait.await.unwrap().unwrap();
        let checking = matches!(event, UiEvent::Goal { checking: true, .. });
        events.push(event);
        if checking {
            break;
        }
    }
    svc.cancel.notify_one();
    svc.commands.send(Command::Shutdown).unwrap();
    events.extend(drain(&mut svc).await);
    assert!(has_notice(&events, "goal check cancelled"), "{events:?}");
    let last = events.iter().rfind(|e| matches!(e, UiEvent::Goal { .. }));
    assert!(
        matches!(last, Some(UiEvent::Goal { condition: Some(c), checking: false, .. }) if c == "done"),
        "the goal stays and the check is over: {last:?}"
    );
}

#[tokio::test]
async fn a_run_that_ends_with_an_error_does_not_lead_to_a_check() {
    // The script has no turn left, so the run fails.
    let model = Arc::new(MockModel::from_turns(Vec::<MockTurn>::new()));
    let events = run_goal(&model, vec![goal("done")]).await;
    assert!(
        events.iter().any(|e| matches!(e, UiEvent::Error { .. })),
        "{events:?}"
    );
    assert!(!has_notice(&events, "goal"), "{events:?}");
}

#[tokio::test]
async fn a_verdict_that_does_not_parse_stops_the_loop_with_its_text() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("worked"),
        MockTurn::text("yes, it is done"),
    ]));
    let events = run_goal(&model, vec![goal("done")]).await;
    assert!(
        has_notice(
            &events,
            "goal check failed: the verdict did not parse: yes, it is done"
        ),
        "{events:?}"
    );
    assert_eq!(auto_prompts(&events).len(), 1);
}

#[tokio::test]
async fn a_prompt_of_the_user_in_the_queue_runs_before_the_check() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("first"),
        MockTurn::text("answer to the user"),
        verdict(true, "done"),
    ]));
    let events = run_goal(
        &model,
        vec![goal("done"), Command::Prompt("user says hi".into())],
    )
    .await;
    let requests = model.requests();
    assert_eq!(requests.len(), 3, "{events:?}");
    assert!(format!("{:?}", requests[1]).contains("user says hi"));
    let judge = format!("{:?}", requests[2]);
    assert!(judge.contains("Judge whether") && judge.contains("answer to the user"));
    assert_eq!(auto_prompts(&events).len(), 1);
}

#[tokio::test]
async fn clearing_the_goal_or_starting_a_session_removes_it() {
    let slow = || MockTurn::text("slow").with_delay(std::time::Duration::from_secs(30));
    for command in [Command::Goal(None), Command::NewSession] {
        let model = Arc::new(MockModel::from_turns([slow(), MockTurn::text("plain")]));
        let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
        svc.commands.send(goal("done")).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        svc.cancel.notify_one();
        // The prompts that are queued at the cancel are dropped, so wait for it.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        svc.commands.send(command.clone()).unwrap();
        svc.commands.send(Command::Prompt("next".into())).unwrap();
        svc.commands.send(Command::Shutdown).unwrap();
        let events = drain(&mut svc).await;
        assert_eq!(goal_events(&events).last(), Some(&None), "{command:?}");
        assert_eq!(
            model.requests().len(),
            2,
            "no check after {command:?}: {events:?}"
        );
    }
}

fn asides_of(events: &[UiEvent]) -> Vec<(String, String)> {
    events
        .iter()
        .filter_map(|e| match e {
            UiEvent::Aside { question, text } => Some((question.clone(), text.clone())),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_side_question_is_answered_during_a_run_and_leaves_the_conversation_alone() {
    let dir = tempfile::tempdir().unwrap();
    let start = |model: &Arc<MockModel>| DriverOptions {
        sessions: true,
        session_dir: Some(dir.path().to_path_buf()),
        session_id: Some("s1".into()),
        ..opts(model)
    };
    let model = Arc::new(MockModel::from_turns([
        tool_turn("t1", "shell", json!({"command": "sleep 1"})),
        // The scripted model gives its turns in the order of the requests, so the side
        // question, which comes during the tool call, gets the second one.
        MockTurn::text("a flag that sets the mode"),
        MockTurn::text("done"),
    ]));
    let mut svc = service::spawn(AgentDriver::new(start(&model)).await.unwrap());
    svc.commands.send(Command::Prompt("work".into())).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    svc.aside.ask("what is -m?".into());
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    svc.commands.send(Command::Shutdown).unwrap();
    let events = drain(&mut svc).await;

    assert_eq!(
        asides_of(&events),
        [(
            "what is -m?".to_owned(),
            "a flag that sets the mode".to_owned()
        )],
        "{events:?}"
    );
    let requests = model.requests();
    assert_eq!(requests.len(), 3, "{events:?}");
    let side = requests
        .iter()
        .map(|r| format!("{r:?}"))
        .find(|r| r.contains("what is -m?"))
        .unwrap_or_default();
    assert!(
        side.contains("Answer briefly. Do not call tools."),
        "{side}"
    );
    assert!(
        side.contains("work"),
        "the question follows the conversation: {side}"
    );

    let model = Arc::new(MockModel::from_turns([MockTurn::text("later")]));
    let mut driver = AgentDriver::new(start(&model)).await.unwrap();
    let saved = format!("{:?}", driver.history().await.unwrap());
    assert!(!saved.contains("what is -m?"), "{saved}");
    assert!(!saved.contains("a flag that sets the mode"), "{saved}");
    driver.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_side_question_between_runs_sees_the_whole_conversation() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("the answer is 42"),
        MockTurn::text("it was 42"),
    ]));
    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    svc.commands
        .send(Command::Prompt("compute".into()))
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    svc.aside.ask("what did you answer?".into());
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    svc.commands.send(Command::Shutdown).unwrap();
    let events = drain(&mut svc).await;
    assert_eq!(asides_of(&events).len(), 1, "{events:?}");
    let side = format!("{:?}", model.requests()[1]);
    assert!(side.contains("the answer is 42"), "{side}");
}

#[tokio::test]
async fn a_failed_side_question_reports_an_error_and_changes_nothing_else() {
    let model = Arc::new(MockModel::from_turns([
        MockTurn::text("first"),
        MockTurn::error(|| strands::Error::other("provider down")),
    ]));
    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    svc.commands.send(Command::Prompt("hi".into())).unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    svc.aside.ask("why?".into());
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    svc.commands.send(Command::Shutdown).unwrap();
    let events = drain(&mut svc).await;
    assert!(
        events.iter().any(|e| matches!(
            e,
            UiEvent::AsideFailed { question, error }
                if question == "why?" && error.contains("provider down")
        )),
        "{events:?}"
    );
    assert_eq!(asides_of(&events).len(), 0);
    assert!(!events.iter().any(|e| matches!(e, UiEvent::Error { .. })));
}

#[tokio::test]
async fn a_side_question_before_any_model_call_sees_the_system_prompt_only() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("a coding agent")]));
    let mut svc = service::spawn(AgentDriver::new(opts(&model)).await.unwrap());
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    svc.aside.ask("what are you?".into());
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    svc.commands.send(Command::Shutdown).unwrap();
    let events = drain(&mut svc).await;
    assert_eq!(asides_of(&events).len(), 1, "{events:?}");
}
