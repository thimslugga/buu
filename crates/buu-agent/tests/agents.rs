//! Helper agents (`subagent`), Monty programs (`programmatic_tool_caller`) and
//! Cedar policies, with scripted models: no network, no credentials.

// Clippy exempts helper functions from the `unwrap`, `expect` and `panic!` lints only
// in code marked as test code. It no longer sees that from the path in a workspace.
#![cfg(test)]

use std::sync::{Arc, Mutex};

use buu_agent::{AgentDriver, Approval, ApprovalRequest, DriverOptions, UiEvent};
use serde_json::json;
use strands::testing::{MockModel, MockTurn};
use strands::{
    BaseModelConfig, BoxStream, ContentBlock, Model, ModelRequest, ModelSource, ModelStreamEvent,
    ToolUseBlock,
};
use tokio::sync::mpsc;

fn tool_turn(id: &str, name: &str, input: serde_json::Value) -> MockTurn {
    MockTurn::content([ContentBlock::ToolUse(ToolUseBlock::new(name, id, input))])
}

/// Gives the main agent and its helper each their own script. The two run at the
/// same time, so one shared script would be handed out in no fixed order. A
/// request belongs to the helper when its first message holds the task marker.
struct TwoScripts {
    main: MockModel,
    helper: MockModel,
}

const TASK: &str = "HELPER-TASK: count the files";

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

fn opts(model: Arc<dyn Model>) -> DriverOptions {
    DriverOptions {
        model_instance: Some(ModelSource::Model(model)),
        sessions: false,
        approval: Approval::Off,
        ..Default::default()
    }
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

/// `(id, parent)` of each tool start, in order.
fn starts(events: &[UiEvent]) -> Vec<(&str, Option<&str>)> {
    events
        .iter()
        .filter_map(|e| match e {
            UiEvent::ToolStart { id, parent, .. } => Some((id.as_str(), parent.as_deref())),
            _ => None,
        })
        .collect()
}

/// The end of the call `id`: `(ok, output, parent, has a diff)`.
fn end<'a>(events: &'a [UiEvent], id: &str) -> (bool, &'a str, Option<&'a str>, bool) {
    events
        .iter()
        .find_map(|e| match e {
            UiEvent::ToolEnd {
                id: i,
                ok,
                output,
                parent,
                diff,
                ..
            } if i == id => Some((*ok, output.as_str(), parent.as_deref(), diff.is_some())),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no end for {id}: {events:?}"))
}

fn position(events: &[UiEvent], want: impl Fn(&UiEvent) -> bool) -> usize {
    events.iter().position(want).expect("event missing")
}

/// Answers each approval request with `answer` and records its prompt.
fn responder(answer: bool) -> (Approval, Arc<Mutex<Vec<String>>>) {
    let (tx, mut rx) = mpsc::unbounded_channel::<ApprovalRequest>();
    let prompts = Arc::new(Mutex::new(Vec::new()));
    let seen = prompts.clone();
    tokio::spawn(async move {
        while let Some(req) = rx.recv().await {
            seen.lock().unwrap().push(req.prompt);
            let _ = req.reply.send(answer);
        }
    });
    (Approval::Ask(tx), prompts)
}

#[tokio::test]
async fn a_helper_agents_calls_show_under_the_subagent_call() {
    let dir = tempfile::tempdir().unwrap();
    let note = dir.path().join("note.txt");
    let secret = dir.path().join(".env");
    let model = Arc::new(TwoScripts {
        main: MockModel::from_turns([
            tool_turn("p1", "subagent", json!({"task": TASK})),
            MockTurn::text("the helper is working"),
            MockTurn::text("the helper counted three"),
        ]),
        helper: MockModel::from_turns([
            tool_turn("c1", "shell", json!({"command": "echo HELPER-OUT"})),
            tool_turn(
                "c2",
                "write",
                json!({"path": note.to_str().unwrap(), "content": "three\n"}),
            ),
            tool_turn(
                "c3",
                "write",
                json!({"path": secret.to_str().unwrap(), "content": "x"}),
            ),
            MockTurn::text("there are three files"),
        ]),
    });
    let mut o = opts(model);
    o.subagent = true;
    // Path protection is a plugin of the main agent. The helper inherits it.
    o.extensions = buu_agent::protect::from_config(&[".env".to_owned()])
        .into_iter()
        .map(|p| Arc::new(p) as Arc<dyn buu_agent::Extension>)
        .collect();
    let mut driver = AgentDriver::new(o).await.unwrap();
    let events = collect(&mut driver, "delegate the count").await;
    driver.shutdown().await.unwrap();

    assert_eq!(
        starts(&events),
        [
            ("p1", None),
            ("c1", Some("p1")),
            ("c2", Some("p1")),
            ("c3", Some("p1"))
        ],
        "{events:?}"
    );
    assert_eq!(end(&events, "c1"), (true, "HELPER-OUT", Some("p1"), false));
    // The helper's change comes with a diff, as a change of the main agent does.
    let (ok, _, parent, has_diff) = end(&events, "c2");
    assert!(ok && has_diff && parent == Some("p1"));
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "three\n");
    let (ok, output, ..) = end(&events, "c3");
    assert!(!ok && output.contains("protected"), "{output}");
    assert!(!secret.exists(), "the helper wrote a protected file");

    // `subagent` runs in the background: its call ends when the helper is done,
    // with the helper's answer, and after the helper's own calls.
    assert_eq!(
        end(&events, "p1"),
        (true, "there are three files", None, false)
    );
    let ended = |id: &'static str| {
        position(
            &events,
            move |e| matches!(e, UiEvent::ToolEnd { id: i, .. } if i == id),
        )
    };
    assert!(ended("c3") < ended("p1"));

    // The main agent answers once the helper's result has reached it.
    let said = |text: &'static str| {
        position(
            &events,
            move |e| matches!(e, UiEvent::Text { text: t } if t.contains(text)),
        )
    };
    assert!(said("the helper is working") < said("the helper counted three"));
    assert!(matches!(events.last(), Some(UiEvent::Done { .. })));
    // The helper's words reach the user as the result of the call, not as chat text.
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, UiEvent::Text { text } if text.contains("three files")))
    );
}

#[tokio::test]
async fn a_helper_asks_for_approval_like_the_main_agent() {
    for answer in [true, false] {
        let model = Arc::new(TwoScripts {
            main: MockModel::from_turns([
                tool_turn("p1", "subagent", json!({"task": TASK})),
                MockTurn::text("waiting"),
                MockTurn::text("done"),
            ]),
            helper: MockModel::from_turns([
                tool_turn("c1", "shell", json!({"command": "echo HELPER-OUT"})),
                MockTurn::text("finished"),
            ]),
        });
        let (approval, prompts) = responder(answer);
        let mut o = opts(model);
        o.subagent = true;
        o.approval = approval;
        let mut driver = AgentDriver::new(o).await.unwrap();
        let events = collect(&mut driver, "delegate").await;
        driver.shutdown().await.unwrap();

        let prompts = prompts.lock().unwrap().clone();
        // Starting a helper needs no approval. What the helper does is asked about.
        assert_eq!(prompts.len(), 1, "{prompts:?}");
        assert!(
            prompts[0].contains("shell") && prompts[0].contains("HELPER-OUT"),
            "{prompts:?}"
        );
        let (ok, output, ..) = end(&events, "c1");
        assert_eq!(ok, answer, "{output}");
        assert_eq!(output.contains("HELPER-OUT"), answer, "{output}");
    }
}

#[tokio::test]
async fn the_calls_of_a_monty_program_show_under_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("made.txt");
    let code = format!(
        "out = await shell(command=\"echo INNER-OUT\")\n\
         await write(path=\"{}\", content=out[\"output\"])\n\
         print(\"wrote\", out[\"output\"].strip())",
        file.display()
    );
    let model = Arc::new(MockModel::from_turns([
        tool_turn("m1", "programmatic_tool_caller", json!({"code": code})),
        MockTurn::text("done"),
    ]));
    let mut o = opts(model);
    o.monty = true;
    let mut driver = AgentDriver::new(o).await.unwrap();
    let events = collect(&mut driver, "chain it").await;
    driver.shutdown().await.unwrap();

    assert_eq!(
        starts(&events),
        [
            ("m1", None),
            ("m1:call:0", Some("m1")),
            ("m1:call:1", Some("m1"))
        ],
        "{events:?}"
    );
    assert_eq!(
        end(&events, "m1:call:0"),
        (true, "INNER-OUT", Some("m1"), false)
    );
    let (ok, _, parent, has_diff) = end(&events, "m1:call:1");
    assert!(ok && has_diff && parent == Some("m1"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "INNER-OUT\n");
    // Only what the program prints comes back.
    assert_eq!(end(&events, "m1"), (true, "wrote INNER-OUT", None, false));
}

#[tokio::test]
async fn a_monty_program_cannot_skip_the_approval() {
    let code = "print(await shell(command=\"echo INNER-OUT\"))";
    for answer in [true, false] {
        let model = Arc::new(MockModel::from_turns([
            tool_turn("m1", "programmatic_tool_caller", json!({"code": code})),
            MockTurn::text("done"),
        ]));
        let (approval, prompts) = responder(answer);
        let mut o = opts(model);
        o.monty = true;
        o.approval = approval;
        let mut driver = AgentDriver::new(o).await.unwrap();
        let events = collect(&mut driver, "chain it").await;
        driver.shutdown().await.unwrap();

        let prompts = prompts.lock().unwrap().clone();
        assert_eq!(prompts.len(), 1, "{prompts:?}");
        assert!(prompts[0].contains("shell"), "{prompts:?}");
        let (ok, output, ..) = end(&events, "m1:call:0");
        assert_eq!(ok, answer, "{output}");
        // A refused call raises an error in the program, which the model sees.
        let (_, printed, ..) = end(&events, "m1");
        assert_eq!(
            printed.starts_with("{'output': 'INNER-OUT"),
            answer,
            "{printed}"
        );
        assert_eq!(printed.contains("DENIED"), !answer, "{printed}");
    }
}

#[tokio::test]
async fn subagent_and_monty_are_off_unless_asked_for() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("hi")]));
    let mut driver = AgentDriver::new(opts(model.clone())).await.unwrap();
    collect(&mut driver, "hello").await;
    driver.shutdown().await.unwrap();
    let request = model.requests().last().unwrap().clone();
    let names: Vec<&str> = request.tool_specs.iter().map(|s| s.name.as_str()).collect();
    assert!(
        !names.contains(&"subagent") && !names.contains(&"programmatic_tool_caller"),
        "{names:?}"
    );
    assert!(!format!("{:?}", request.system_prompt).contains("More tools"));

    let model = Arc::new(MockModel::from_turns([MockTurn::text("hi")]));
    let mut o = opts(model.clone());
    o.subagent = true;
    o.monty = true;
    let mut driver = AgentDriver::new(o).await.unwrap();
    collect(&mut driver, "hello").await;
    driver.shutdown().await.unwrap();
    let request = model.requests().last().unwrap().clone();
    let names: Vec<&str> = request.tool_specs.iter().map(|s| s.name.as_str()).collect();
    assert!(
        names.contains(&"subagent") && names.contains(&"programmatic_tool_caller"),
        "{names:?}"
    );
    let system = format!("{:?}", request.system_prompt);
    assert!(
        system.contains("- subagent (") && system.contains("- programmatic_tool_caller ("),
        "{system}"
    );
}

const POLICY: &str = r#"
// Reading is always fine. A shell command must start with `echo`.
permit(principal, action == Action::"read", resource);
permit(principal, action == Action::"shell", resource)
when { context.input.command like "echo *" };
"#;

fn policy_script(file: &std::path::Path) -> Arc<MockModel> {
    Arc::new(MockModel::from_turns([
        tool_turn("t1", "shell", json!({"command": "echo POLICY-OK"})),
        tool_turn("t2", "shell", json!({"command": "touch forbidden"})),
        tool_turn(
            "t3",
            "write",
            json!({"path": file.to_str().unwrap(), "content": "x"}),
        ),
        MockTurn::text("done"),
    ]))
}

#[tokio::test]
async fn a_cedar_policy_decides_which_calls_run() {
    let dir = tempfile::tempdir().unwrap();
    let policy = dir.path().join("rules.cedar");
    std::fs::write(&policy, POLICY).unwrap();
    let file = dir.path().join("out.txt");

    // Without approvals, and where nobody can answer (`Deny`), the policy alone decides.
    for approval in [Approval::Off, Approval::Deny] {
        let mut o = opts(policy_script(&file));
        o.approval = approval;
        o.policy = Some(policy.clone());
        let mut driver = AgentDriver::new(o).await.unwrap();
        let events = collect(&mut driver, "go").await;
        driver.shutdown().await.unwrap();

        assert_eq!(end(&events, "t1"), (true, "POLICY-OK", None, false));
        for denied in ["t2", "t3"] {
            let (ok, output, ..) = end(&events, denied);
            assert!(
                !ok && output.contains("denied by Cedar policy"),
                "{denied}: {output}"
            );
        }
        assert!(!file.exists() && !std::path::Path::new("forbidden").exists());
    }

    // With approvals on, the user is asked only about what the policy permits.
    let (approval, prompts) = responder(true);
    let mut o = opts(policy_script(&file));
    o.approval = approval;
    o.policy = Some(policy.clone());
    let mut driver = AgentDriver::new(o).await.unwrap();
    let events = collect(&mut driver, "go").await;
    driver.shutdown().await.unwrap();
    let prompts = prompts.lock().unwrap().clone();
    assert_eq!(prompts.len(), 1, "{prompts:?}");
    assert!(prompts[0].contains("POLICY-OK"), "{prompts:?}");
    assert!(end(&events, "t1").0 && !end(&events, "t2").0 && !end(&events, "t3").0);
}

#[tokio::test]
async fn a_bad_policy_stops_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let model = || Arc::new(MockModel::from_turns([MockTurn::text("hi")]));

    let mut o = opts(model());
    o.policy = Some(dir.path().join("missing.cedar"));
    let Err(err) = AgentDriver::new(o).await else {
        panic!("a missing policy file must fail");
    };
    assert!(
        err.to_string().contains("cannot read the policy file"),
        "{err}"
    );

    let broken = dir.path().join("broken.cedar");
    std::fs::write(&broken, "permit(principal, action ==").unwrap();
    let mut o = opts(model());
    o.policy = Some(broken);
    let Err(err) = AgentDriver::new(o).await else {
        panic!("a policy that does not parse must fail");
    };
    assert!(err.to_string().contains("broken.cedar"), "{err}");
}

/// A tool call and whether the policy lets it run.
type ExampleCall = (&'static str, serde_json::Value, bool);

/// The calls to try against each example policy. A denied call here is harmless
/// even if it ran.
fn example_calls(dir: &std::path::Path) -> Vec<(&'static str, Vec<ExampleCall>)> {
    let path = |name: &str| dir.join(name).to_str().unwrap().to_owned();
    let shell = |command: &str, allowed| ("shell", json!({"command": command}), allowed);
    let write = |name: &str, allowed| {
        (
            "write",
            json!({"path": path(name), "content": "x"}),
            allowed,
        )
    };
    vec![
        (
            "read-only.cedar",
            vec![
                ("read", json!({"path": path("notes.txt")}), true),
                ("todo_write", json!({"todos": []}), true),
                write("notes.txt", false),
                shell("echo hi", false),
            ],
        ),
        (
            "cargo-project.cedar",
            vec![
                write("src/a.rs", true),
                write("notes.txt", false),
                write("src/../escape.txt", false),
                shell("cargo --version", true),
                shell("git status --short", true),
                shell("echo hi", false),
                shell("cargo --version; echo hi", false),
                shell("cargo --version | cat", false),
                shell("cargo --version >/dev/null", false),
                shell("cargo --version\necho hi", false),
            ],
        ),
        (
            "deny-list.cedar",
            vec![
                shell("echo hi", true),
                write("notes.txt", true),
                shell("echo rm -rf nothing", false),
                shell("echo git push", false),
                write(".git/config", false),
                write("Cargo.lock", false),
            ],
        ),
    ]
}

#[tokio::test]
async fn the_example_policies_allow_and_deny_what_they_say() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("notes.txt"), "notes").unwrap();

    for (file, calls) in example_calls(dir.path()) {
        let mut turns: Vec<MockTurn> = calls
            .iter()
            .enumerate()
            .map(|(n, (name, input, _))| tool_turn(&format!("t{n}"), name, input.clone()))
            .collect();
        turns.push(MockTurn::text("done"));
        let mut o = opts(Arc::new(MockModel::from_turns(turns)));
        o.todos = true;
        o.policy = Some(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../contrib/policies")
                .join(file),
        );
        let mut driver = AgentDriver::new(o).await.unwrap();
        let events = collect(&mut driver, "go").await;
        driver.shutdown().await.unwrap();

        for (n, (name, input, allowed)) in calls.iter().enumerate() {
            let (_, output, ..) = end(&events, &format!("t{n}"));
            assert_eq!(
                !output.contains("denied by Cedar policy"),
                *allowed,
                "{file}: {name} {input}: {output}"
            );
        }
    }
    assert!(!dir.path().join("escape.txt").exists());
}
