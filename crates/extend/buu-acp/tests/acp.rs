//! The ACP front end, driven as an editor would over stdio, with a scripted model.

// Clippy exempts helper functions from the `unwrap`, `expect` and `panic!` lints only
// in code marked as test code. It no longer sees that from the path in a workspace.
#![cfg(test)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use buu_acp::{Started, serve_acp};
use buu_agent::exit;
use buu_agent::service;
use buu_agent::{AgentDriver, Approval, ApprovalRequest, DriverOptions};
use serde_json::{Value, json};
use strands::testing::{MockModel, MockTurn};
use strands::{ContentBlock, ModelSource, ToolUseBlock};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, Lines};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

struct Client {
    w: DuplexStream,
    lines: Lines<BufReader<DuplexStream>>,
    server: JoinHandle<i32>,
    model: Arc<MockModel>,
}

impl Client {
    /// Starts a server whose sessions run `turns` and ask for approvals.
    fn start(turns: Vec<MockTurn>) -> Self {
        Self::start_in(turns, None)
    }

    /// As `start`. Sessions are saved under `root` when there is one.
    fn start_in(turns: Vec<MockTurn>, root: Option<PathBuf>) -> Self {
        let model = Arc::new(MockModel::from_turns(turns));
        let (w, server_r) = tokio::io::duplex(8192);
        let (server_w, client_r) = tokio::io::duplex(8192);
        let script = model.clone();
        let new_session =
            move |_cwd: PathBuf,
                  saved: Option<String>,
                  approvals: mpsc::UnboundedSender<ApprovalRequest>| {
                let model = script.clone();
                let root = root.clone();
                async move {
                    let load = saved.is_some();
                    let id = saved.unwrap_or_else(|| "sess0001".to_owned());
                    let opts = DriverOptions {
                        model_instance: Some(ModelSource::Model(model)),
                        sessions: root.is_some(),
                        session_id: Some(id.clone()),
                        session_dir: root,
                        approval: Approval::Ask(approvals),
                        todos: true,
                        ..Default::default()
                    };
                    let mut driver = AgentDriver::new(opts).await.map_err(|e| e.to_string())?;
                    let history = if load {
                        driver.history().await.map_err(|e| e.to_string())?
                    } else {
                        Vec::new()
                    };
                    Ok(Started {
                        id,
                        service: service::spawn(driver),
                        history,
                    })
                }
            };
        let server = tokio::spawn(serve_acp(BufReader::new(server_r), server_w, new_session));
        Self {
            w,
            lines: BufReader::new(client_r).lines(),
            server,
            model,
        }
    }

    /// Waits until the model has its first request. The first scripted turn is then used.
    async fn until_model_call(&self) {
        tokio::time::timeout(Duration::from_secs(60), async {
            while self.model.requests().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the model gets a request in time");
    }

    async fn send(&mut self, v: Value) {
        self.w.write_all(format!("{v}\n").as_bytes()).await.unwrap();
    }

    async fn recv(&mut self) -> Value {
        let line = tokio::time::timeout(Duration::from_secs(10), self.lines.next_line())
            .await
            .expect("the server answers in time")
            .unwrap()
            .expect("the server is still running");
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["jsonrpc"], "2.0", "{v}");
        v
    }

    /// Sends a request and returns its answer.
    async fn call(&mut self, id: u64, method: &str, params: Value) -> Value {
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await;
        self.recv().await
    }

    /// `initialize`, then `session/new`. Returns the session id.
    async fn open(&mut self) -> String {
        let init = self
            .call(100, "initialize", json!({"protocolVersion": 1}))
            .await;
        assert_eq!(init["result"]["protocolVersion"], 1, "{init}");
        assert_eq!(init["result"]["agentCapabilities"]["loadSession"], true);
        let new = self
            .call(
                101,
                "session/new",
                json!({"cwd": "/work/project", "mcpServers": []}),
            )
            .await;
        new["result"]["sessionId"]
            .as_str()
            .unwrap_or_else(|| panic!("no session id: {new}"))
            .to_owned()
    }

    async fn prompt(&mut self, id: u64, session: &str, text: &str) {
        self.send(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "session/prompt",
            "params": {"sessionId": session, "prompt": [{"type": "text", "text": text}]},
        }))
        .await;
    }

    /// Reads up to the answer to request `id`. Returns what came before it, and it.
    async fn until_answer(&mut self, id: u64) -> (Vec<Value>, Value) {
        let mut before = Vec::new();
        loop {
            let v = self.recv().await;
            if v["id"] == id && v.get("method").is_none() {
                return (before, v);
            }
            before.push(v);
        }
    }

    async fn close(self) {
        drop(self.w);
        assert_eq!(self.server.await.unwrap(), exit::OK);
    }
}

fn tool_turn(id: &str, name: &str, input: Value) -> MockTurn {
    MockTurn::content([ContentBlock::ToolUse(ToolUseBlock::new(name, id, input))])
}

fn chunks(messages: &[Value]) -> String {
    messages
        .iter()
        .filter(|m| m["params"]["update"]["sessionUpdate"] == "agent_message_chunk")
        .filter_map(|m| m["params"]["update"]["content"]["text"].as_str())
        .collect()
}

#[tokio::test]
async fn text_arrives_before_the_prompt_answer_and_the_session_stays_usable() {
    let mut c = Client::start(vec![MockTurn::text("pong"), MockTurn::text("again")]);
    let sid = c.open().await;
    assert_eq!(sid, "sess0001");

    c.prompt(1, &sid, "ping").await;
    let (before, answer) = c.until_answer(1).await;
    assert_eq!(chunks(&before), "pong", "{before:?}");
    assert!(
        before
            .iter()
            .all(|m| m["method"] == "session/update" && m["params"]["sessionId"] == sid.as_str()),
        "{before:?}"
    );
    assert_eq!(answer["result"], json!({"stopReason": "end_turn"}));

    c.prompt(2, &sid, "ping").await;
    let (before, answer) = c.until_answer(2).await;
    assert_eq!(chunks(&before), "again");
    assert_eq!(answer["result"]["stopReason"], "end_turn");
    c.close().await;
}

#[tokio::test]
async fn a_read_is_reported_as_a_tool_call_and_its_update() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("f.txt");
    std::fs::write(&file, "the content\n").unwrap();
    let mut c = Client::start(vec![
        tool_turn("t1", "read", json!({"path": file.to_str().unwrap()})),
        MockTurn::text("ok"),
    ]);
    let sid = c.open().await;
    c.prompt(1, &sid, "read it").await;
    let (before, answer) = c.until_answer(1).await;
    assert_eq!(answer["result"]["stopReason"], "end_turn");

    let updates: Vec<&Value> = before.iter().map(|m| &m["params"]["update"]).collect();
    let start = updates
        .iter()
        .position(|u| u["sessionUpdate"] == "tool_call")
        .unwrap_or_else(|| panic!("no tool_call: {before:?}"));
    let end = updates
        .iter()
        .position(|u| u["sessionUpdate"] == "tool_call_update")
        .unwrap_or_else(|| panic!("no tool_call_update: {before:?}"));
    assert!(start < end);
    assert_eq!(updates[start]["toolCallId"], "t1");
    assert_eq!(updates[start]["kind"], "read");
    assert_eq!(updates[start]["status"], "in_progress");
    assert_eq!(updates[start]["rawInput"]["path"], file.to_str().unwrap());
    assert!(
        updates[start]["title"]
            .as_str()
            .is_some_and(|t| t.starts_with("read "))
    );
    assert_eq!(updates[end]["toolCallId"], "t1");
    assert_eq!(updates[end]["status"], "completed");
    assert!(
        updates[end]["content"][0]["content"]["text"]
            .as_str()
            .is_some_and(|t| t.contains("the content")),
        "{}",
        updates[end]
    );
    c.close().await;
}

#[tokio::test]
async fn a_write_follows_the_clients_permission_answer() {
    for (option, should_exist) in [("allow", true), ("reject", false)] {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f.txt");
        let mut c = Client::start(vec![
            tool_turn(
                "t1",
                "write",
                json!({"path": file.to_str().unwrap(), "content": "x"}),
            ),
            MockTurn::text("ok"),
        ]);
        let sid = c.open().await;
        c.prompt(1, &sid, "write it").await;

        let request = loop {
            let v = c.recv().await;
            if v["method"] == "session/request_permission" {
                break v;
            }
        };
        assert!(!file.exists(), "the write ran before the answer");
        let params = &request["params"];
        assert_eq!(params["sessionId"], sid.as_str());
        let call = &params["toolCall"];
        let shown = call["toolCallId"].as_str().unwrap().to_owned();
        assert_eq!(call["kind"], "edit", "{request}");
        assert_eq!(call["rawInput"]["content"], "x", "{request}");
        let kinds: Vec<&str> = params["options"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|o| o["kind"].as_str())
            .collect();
        assert_eq!(kinds, ["allow_once", "reject_once"]);

        c.send(json!({
            "jsonrpc": "2.0",
            "id": request["id"],
            "result": {"outcome": {"outcome": "selected", "optionId": option}},
        }))
        .await;
        let (before, answer) = c.until_answer(1).await;
        assert_eq!(answer["result"]["stopReason"], "end_turn");
        assert_eq!(file.exists(), should_exist, "option={option}");

        // The call keeps the id that the permission request gave it.
        let updates: Vec<&Value> = before
            .iter()
            .map(|m| &m["params"]["update"])
            .filter(|u| u.get("toolCallId").is_some())
            .collect();
        assert!(
            updates
                .iter()
                .all(|u| u["sessionUpdate"] == "tool_call_update"
                    && u["toolCallId"] == shown.as_str()),
            "{updates:?}"
        );
        let last = updates
            .last()
            .unwrap_or_else(|| panic!("no update: {before:?}"));
        assert_eq!(
            last["status"],
            if should_exist { "completed" } else { "failed" }
        );
        c.close().await;
    }
}

#[tokio::test]
async fn cancel_gives_the_cancelled_stop_reason_and_the_session_stays_usable() {
    let mut c = Client::start(vec![
        MockTurn::text("slow").with_delay(Duration::from_secs(30)),
        MockTurn::text("after"),
    ]);
    let sid = c.open().await;
    c.prompt(1, &sid, "go").await;
    // A cancel before the model call leaves the slow turn for the next prompt.
    c.until_model_call().await;
    c.send(json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": sid}}))
        .await;
    let (_, answer) = c.until_answer(1).await;
    assert_eq!(answer["result"], json!({"stopReason": "cancelled"}));

    c.prompt(2, &sid, "go on").await;
    let (before, answer) = c.until_answer(2).await;
    assert_eq!(chunks(&before), "after");
    assert_eq!(answer["result"]["stopReason"], "end_turn");
    c.close().await;
}

#[tokio::test]
async fn a_model_error_becomes_an_error_answer() {
    let mut c = Client::start(vec![MockTurn::error(|| strands::Error::other("boom"))]);
    let sid = c.open().await;
    c.prompt(1, &sid, "go").await;
    let (_, answer) = c.until_answer(1).await;
    assert_eq!(answer["error"]["code"], -32603, "{answer}");
    assert!(answer.get("result").is_none());
    c.close().await;
}

#[tokio::test]
async fn bad_requests_get_errors_and_do_not_stop_the_server() {
    let mut c = Client::start(vec![MockTurn::text("pong")]);

    c.w.write_all(b"not json\n").await.unwrap();
    let v = c.recv().await;
    assert_eq!(v["error"]["code"], -32700);
    assert_eq!(v["id"], Value::Null);

    // A line that is not UTF-8 is a bad line too, and not the end of the input.
    c.w.write_all(b"bad \xff\n").await.unwrap();
    let v = c.recv().await;
    assert_eq!(v["error"]["code"], -32700, "{v}");

    let v = c.call(1, "session/list", json!({})).await;
    assert_eq!(v["error"]["code"], -32601);

    let v = c
        .call(
            2,
            "session/new",
            json!({"cwd": "relative", "mcpServers": []}),
        )
        .await;
    assert_eq!(v["error"]["code"], -32602);

    let v = c
        .call(
            3,
            "session/prompt",
            json!({"sessionId": "nope", "prompt": [{"type": "text", "text": "hi"}]}),
        )
        .await;
    assert_eq!(v["error"]["code"], -32602);

    // A notification for an unknown method gets no answer. The next answer is to `initialize`.
    c.send(json!({"jsonrpc": "2.0", "method": "no/such"})).await;
    let sid = c.open().await;

    let v = c
        .call(
            4,
            "session/new",
            json!({"cwd": "/work/other", "mcpServers": []}),
        )
        .await;
    assert_eq!(v["error"]["code"], -32602, "{v}");

    let v = c
        .call(
            5,
            "session/prompt",
            json!({"sessionId": sid, "prompt": [{"type": "image", "data": "", "mimeType": "image/png"}]}),
        )
        .await;
    assert_eq!(v["error"]["code"], -32602);

    c.prompt(6, &sid, "ping").await;
    let (before, answer) = c.until_answer(6).await;
    assert_eq!(chunks(&before), "pong");
    assert_eq!(answer["result"]["stopReason"], "end_turn");
    c.close().await;
}

#[tokio::test]
async fn a_loaded_session_replays_its_conversation_and_goes_on() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("f.txt");
    std::fs::write(&file, "the content\n").unwrap();
    let saved = Some(root.path().join("sessions"));

    let mut c = Client::start_in(
        vec![
            tool_turn("t1", "read", json!({"path": file.to_str().unwrap()})),
            MockTurn::text("first answer"),
        ],
        saved.clone(),
    );
    let sid = c.open().await;
    c.prompt(1, &sid, "remember the word pineapple").await;
    c.until_answer(1).await;
    c.close().await;

    // Another process: nothing is left but the saved session.
    let mut c = Client::start_in(vec![MockTurn::text("second answer")], saved);
    c.send(json!({
        "jsonrpc": "2.0",
        "id": 7,
        "method": "session/load",
        "params": {"sessionId": sid, "cwd": "/work/project", "mcpServers": []},
    }))
    .await;
    let (before, answer) = c.until_answer(7).await;
    assert!(answer.get("error").is_none(), "{answer}");
    assert!(answer["result"].is_object(), "{answer}");

    let updates: Vec<&Value> = before.iter().map(|m| &m["params"]["update"]).collect();
    let kinds: Vec<&str> = updates
        .iter()
        .filter_map(|u| u["sessionUpdate"].as_str())
        .collect();
    assert_eq!(
        kinds,
        [
            "user_message_chunk",
            "tool_call",
            "tool_call_update",
            "agent_message_chunk"
        ],
        "{before:?}"
    );
    assert!(
        before
            .iter()
            .all(|m| m["params"]["sessionId"] == sid.as_str())
    );
    assert_eq!(updates[0]["content"]["text"], "remember the word pineapple");
    assert_eq!(updates[1]["toolCallId"], "t1");
    assert_eq!(updates[2]["status"], "completed");
    assert!(
        updates[2]["content"][0]["content"]["text"]
            .as_str()
            .is_some_and(|t| t.contains("the content")),
        "{}",
        updates[2]
    );
    assert_eq!(updates[3]["content"]["text"], "first answer");

    // Loading it twice is refused, and the session takes a new prompt.
    let again = c
        .call(
            8,
            "session/load",
            json!({"sessionId": sid, "cwd": "/work/project", "mcpServers": []}),
        )
        .await;
    assert_eq!(again["error"]["code"], -32602, "{again}");

    c.prompt(9, &sid, "what word?").await;
    let (before, answer) = c.until_answer(9).await;
    assert_eq!(chunks(&before), "second answer");
    assert_eq!(answer["result"]["stopReason"], "end_turn");
    c.close().await;
}

#[tokio::test]
async fn the_todo_list_is_sent_as_a_plan_without_a_permission_request() {
    let mut c = Client::start(vec![
        tool_turn(
            "t1",
            "todo_write",
            json!({"todos": [
                {"content": "Read the code", "activeForm": "Reading the code", "status": "completed"},
                {"content": "Run the tests", "activeForm": "Running the tests", "status": "in_progress"},
                {"content": "Write the docs", "activeForm": "Writing the docs", "status": "pending"},
            ]}),
        ),
        MockTurn::text("ok"),
    ]);
    let sid = c.open().await;
    c.prompt(1, &sid, "plan it").await;
    let (before, answer) = c.until_answer(1).await;
    assert_eq!(answer["result"]["stopReason"], "end_turn");
    assert!(
        before
            .iter()
            .all(|m| m["method"] != "session/request_permission"),
        "{before:?}"
    );
    let plans: Vec<&Value> = before
        .iter()
        .map(|m| &m["params"]["update"])
        .filter(|u| u["sessionUpdate"] == "plan")
        .collect();
    assert_eq!(plans.len(), 1, "{before:?}");
    assert_eq!(
        plans[0]["entries"],
        json!([
            {"content": "Read the code", "priority": "medium", "status": "completed"},
            {"content": "Run the tests", "priority": "medium", "status": "in_progress"},
            {"content": "Write the docs", "priority": "medium", "status": "pending"},
        ])
    );
    c.close().await;
}
