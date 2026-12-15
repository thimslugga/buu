//! `web_fetch` against a local server that plays the website, with a scripted model:
//! no real network and no real model.

// Clippy exempts helper functions from the `unwrap`, `expect` and `panic!` lints only
// in code marked as test code. It no longer sees that from the path in a workspace.
#![cfg(test)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use buu_agent::{AgentDriver, Approval, ApprovalRequest, DriverOptions, UiEvent};
use serde_json::json;
use strands::testing::{MockModel, MockTurn};
use strands::{ContentBlock, ModelSource, ToolUseBlock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

const PAGE: &str = "<html><head><style>p{}</style><script>evil()</script></head>\
<body><h1>Hello page</h1><p>The answer is 42.</p></body></html>";

/// A website on `127.0.0.1`. It counts the requests that it gets.
async fn site() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let count = hits.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            count.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 2048];
            let _ = socket.read(&mut buf).await;
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{PAGE}",
                PAGE.len()
            );
            let _ = socket.write_all(reply.as_bytes()).await;
        }
    });
    (format!("127.0.0.1:{}", addr.port()), hits)
}

fn fetch_turn(id: &str, url: &str) -> MockTurn {
    MockTurn::content([ContentBlock::ToolUse(ToolUseBlock::new(
        "web_fetch",
        id,
        json!({"url": url}),
    ))])
}

fn options(model: &Arc<MockModel>, approval: Approval) -> DriverOptions {
    DriverOptions {
        model_instance: Some(ModelSource::Model(model.clone())),
        sessions: false,
        approval,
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

/// The approval channel, and a task that answers each question with the next of `answers`
/// (the last one for the rest) and keeps the prompts.
fn asker(answers: Vec<bool>) -> (Approval, Arc<Mutex<Vec<String>>>) {
    let (tx, mut rx) = mpsc::unbounded_channel::<ApprovalRequest>();
    let prompts = Arc::new(Mutex::new(Vec::new()));
    let kept = prompts.clone();
    tokio::spawn(async move {
        let mut n = 0;
        while let Some(request) = rx.recv().await {
            kept.lock().unwrap().push(request.prompt);
            let yes = answers.get(n).or(answers.last()).copied().unwrap_or(false);
            n += 1;
            let _ = request.reply.send(yes);
        }
    });
    (Approval::Ask(tx), prompts)
}

fn seen(model: &MockModel) -> String {
    format!("{:?}", model.requests())
}

fn ended_ok(events: &[UiEvent]) -> Option<bool> {
    events.iter().find_map(|e| match e {
        UiEvent::ToolEnd { name, ok, .. } if name == "web_fetch" => Some(*ok),
        _ => None,
    })
}

#[tokio::test]
async fn a_page_comes_back_as_text_without_the_tags() {
    let (host, hits) = site().await;
    let model = Arc::new(MockModel::from_turns([
        fetch_turn("t1", &format!("http://{host}/page")),
        MockTurn::text("done"),
    ]));
    let mut driver = AgentDriver::new(options(&model, Approval::Off))
        .await
        .unwrap();
    let events = run(&mut driver, "read it").await;
    driver.shutdown().await.unwrap();
    assert_eq!(ended_ok(&events), Some(true), "{events:?}");
    let text = seen(&model);
    assert!(
        text.contains("Hello page") && text.contains("The answer is 42."),
        "{text}"
    );
    assert!(!text.contains("<h1>") && !text.contains("evil()"), "{text}");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_host_is_asked_about_one_time_and_another_port_is_another_host() {
    let (host, _) = site().await;
    let (other, _) = site().await;
    let model = Arc::new(MockModel::from_turns([
        fetch_turn("t1", &format!("http://{host}/a")),
        fetch_turn("t2", &format!("http://{host}/b")),
        fetch_turn("t3", &format!("http://{other}/c")),
        MockTurn::text("done"),
    ]));
    let (approval, prompts) = asker(vec![true]);
    let mut driver = AgentDriver::new(options(&model, approval)).await.unwrap();
    run(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    let prompts = prompts.lock().unwrap().clone();
    assert_eq!(prompts.len(), 2, "{prompts:?}");
    assert!(prompts[0].contains(&host) && prompts[1].contains(&other));
}

#[tokio::test]
async fn a_refusal_denies_the_call_sends_no_request_and_is_not_remembered() {
    let (host, hits) = site().await;
    let model = Arc::new(MockModel::from_turns([
        fetch_turn("t1", &format!("http://{host}/a")),
        fetch_turn("t2", &format!("http://{host}/b")),
        MockTurn::text("done"),
    ]));
    let (approval, prompts) = asker(vec![false, true]);
    let mut driver = AgentDriver::new(options(&model, approval)).await.unwrap();
    let events = run(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    assert_eq!(
        prompts.lock().unwrap().len(),
        2,
        "the next fetch asks again"
    );
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "only the approved fetch went out"
    );
    let oks: Vec<bool> = events
        .iter()
        .filter_map(|e| match e {
            UiEvent::ToolEnd { name, ok, .. } if name == "web_fetch" => Some(*ok),
            _ => None,
        })
        .collect();
    assert_eq!(oks, [false, true], "{events:?}");
}

#[tokio::test]
async fn a_metadata_address_is_denied_in_each_mode() {
    for approval in [Approval::Off, Approval::Deny] {
        let model = Arc::new(MockModel::from_turns([
            fetch_turn("t1", "http://169.254.169.254/latest/meta-data/"),
            MockTurn::text("done"),
        ]));
        let mut driver = AgentDriver::new(options(&model, approval)).await.unwrap();
        let events = run(&mut driver, "go").await;
        driver.shutdown().await.unwrap();
        assert_eq!(ended_ok(&events), Some(false), "{events:?}");
        assert!(seen(&model).contains("cloud metadata"), "{}", seen(&model));
    }
    // With the Ask mode the user is never asked.
    let model = Arc::new(MockModel::from_turns([
        fetch_turn("t1", "http://2852039166/"),
        MockTurn::text("done"),
    ]));
    let (approval, prompts) = asker(vec![true]);
    let mut driver = AgentDriver::new(options(&model, approval)).await.unwrap();
    run(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    assert!(prompts.lock().unwrap().is_empty());
}

#[tokio::test]
async fn print_mode_denies_and_a_policy_that_permits_the_tool_decides_alone() {
    let (host, hits) = site().await;
    let url = format!("http://{host}/p");
    let model = Arc::new(MockModel::from_turns([
        fetch_turn("t1", &url),
        MockTurn::text("done"),
    ]));
    let mut driver = AgentDriver::new(options(&model, Approval::Deny))
        .await
        .unwrap();
    let events = run(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    assert_eq!(ended_ok(&events), Some(false));
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    let dir = tempfile::tempdir().unwrap();
    let policy = dir.path().join("allow.cedar");
    std::fs::write(&policy, "permit (principal, action, resource);\n").unwrap();
    let model = Arc::new(MockModel::from_turns([
        fetch_turn("t1", &url),
        MockTurn::text("done"),
    ]));
    let mut opts = options(&model, Approval::Deny);
    opts.policy = Some(policy);
    let mut driver = AgentDriver::new(opts).await.unwrap();
    let events = run(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    assert_eq!(ended_ok(&events), Some(true), "{events:?}");
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_policy_that_forbids_the_tool_stops_it_before_the_question() {
    let (host, hits) = site().await;
    let dir = tempfile::tempdir().unwrap();
    let policy = dir.path().join("no-fetch.cedar");
    std::fs::write(
        &policy,
        "permit (principal, action, resource);\nforbid (principal, action == Action::\"web_fetch\", resource);\n",
    )
    .unwrap();
    let model = Arc::new(MockModel::from_turns([
        fetch_turn("t1", &format!("http://{host}/p")),
        MockTurn::text("done"),
    ]));
    let (approval, prompts) = asker(vec![true]);
    let mut opts = options(&model, approval);
    opts.policy = Some(policy);
    let mut driver = AgentDriver::new(opts).await.unwrap();
    let events = run(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    assert_eq!(ended_ok(&events), Some(false), "{events:?}");
    assert!(prompts.lock().unwrap().is_empty());
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn the_tool_is_on_by_default_and_off_when_the_list_leaves_it_out() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("ok")]));
    let mut driver = AgentDriver::new(options(&model, Approval::Off))
        .await
        .unwrap();
    run(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    assert!(
        seen(&model).contains("name: \"web_fetch\""),
        "on by default"
    );

    let model = Arc::new(MockModel::from_turns([MockTurn::text("ok")]));
    let mut opts = options(&model, Approval::Off);
    opts.builtin_tools = Some(vec!["read".into()]);
    let mut driver = AgentDriver::new(opts).await.unwrap();
    run(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    let text = seen(&model);
    assert!(
        !text.contains("name: \"web_fetch\"") && !text.contains("fetched page"),
        "{text}"
    );
}

#[tokio::test]
async fn a_new_session_forgets_the_approved_hosts() {
    let (host, _) = site().await;
    let url = format!("http://{host}/p");
    let model = Arc::new(MockModel::from_turns([
        fetch_turn("t1", &url),
        MockTurn::text("one"),
        fetch_turn("t2", &url),
        MockTurn::text("two"),
    ]));
    let (approval, prompts) = asker(vec![true]);
    let mut driver = AgentDriver::new(options(&model, approval)).await.unwrap();
    run(&mut driver, "first").await;
    driver.new_session().await.unwrap();
    run(&mut driver, "second").await;
    driver.shutdown().await.unwrap();
    assert_eq!(prompts.lock().unwrap().len(), 2);
}

#[tokio::test]
async fn a_fetch_with_a_prompt_returns_the_answer_of_the_summary_model() {
    let (host, _) = site().await;
    let model = Arc::new(MockModel::from_turns([
        MockTurn::content([ContentBlock::ToolUse(ToolUseBlock::new(
            "web_fetch",
            "t1",
            json!({"url": format!("http://{host}/p"), "prompt": "What is the answer?"}),
        ))]),
        MockTurn::text("SUMMARY-SAYS-42"),
        MockTurn::text("done"),
    ]));
    let mut driver = AgentDriver::new(options(&model, Approval::Off))
        .await
        .unwrap();
    run(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    let requests = model.requests();
    assert_eq!(requests.len(), 3);
    assert!(format!("{:?}", requests[2]).contains("SUMMARY-SAYS-42"));
    // The summary model got the text of the page, not the tags.
    let ask = format!("{:?}", requests[1]);
    assert!(
        ask.contains("The answer is 42.") && !ask.contains("<h1>"),
        "{ask}"
    );
}
