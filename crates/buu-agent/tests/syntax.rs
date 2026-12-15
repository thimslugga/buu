//! The syntax extension: the check after `write` and `edit`, and its three tools, with a
//! scripted model.

// Clippy exempts helper functions from the `unwrap`, `expect` and `panic!` lints only
// in code marked as test code. It no longer sees that from the path in a workspace.
#![cfg(test)]

use std::path::Path;
use std::sync::Arc;

use buu_agent::protect::Protect;
use buu_agent::syntax::SyntaxExtension;
use buu_agent::{AgentDriver, Approval, DriverOptions, Extension};
use serde_json::{Value, json};
use strands::testing::{MockModel, MockTurn};
use strands::{ContentBlock, ModelSource, ToolUseBlock};
use tokio::sync::mpsc;

fn tool_turn(id: &str, name: &str, input: Value) -> MockTurn {
    MockTurn::content([ContentBlock::ToolUse(ToolUseBlock::new(name, id, input))])
}

/// Runs the turns in `root`, with each approval denied. The tools of the extension must
/// still run, because they need no approval.
async fn run(root: &Path, protect: Vec<String>, turns: Vec<MockTurn>) -> String {
    run_with(Approval::Deny, root, protect, turns).await
}

/// Runs the turns in `root`, with approvals off, for `write` and `edit`.
async fn run_off(root: &Path, protect: Vec<String>, turns: Vec<MockTurn>) -> String {
    run_with(Approval::Off, root, protect, turns).await
}

async fn run_with(
    approval: Approval,
    root: &Path,
    protect: Vec<String>,
    turns: Vec<MockTurn>,
) -> String {
    let model = Arc::new(MockModel::from_turns(turns));
    let ext = SyntaxExtension::new(
        root.to_path_buf(),
        Protect::new(protect, root.to_path_buf(), None),
    );
    let opts = DriverOptions {
        model_instance: Some(ModelSource::Model(model.clone())),
        sessions: false,
        approval,
        extensions: vec![Arc::new(ext) as Arc<dyn Extension>],
        ..Default::default()
    };
    let mut driver = AgentDriver::new(opts).await.unwrap();
    let (tx, mut rx) = mpsc::unbounded_channel();
    driver.run("go", &tx).await;
    drop(tx);
    while rx.recv().await.is_some() {}
    driver.shutdown().await.unwrap();
    format!("{:?}", model.requests())
}

fn project() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[tokio::test]
async fn a_write_with_a_syntax_error_gets_the_error_and_is_still_written() {
    let dir = project();
    let path = dir.path().join("a.rs");
    let seen = run_off(
        dir.path(),
        vec![],
        vec![
            tool_turn(
                "t1",
                "write",
                json!({"path": path, "content": "fn main() {\n    let x = 1;\n"}),
            ),
            MockTurn::text("done"),
        ],
    )
    .await;
    assert!(seen.contains("Syntax errors (tree-sitter):"), "{seen}");
    assert!(seen.contains("a.rs:1:1 syntax error"), "{seen}");
    assert!(!seen.contains("present before"), "{seen}");
    assert!(
        seen.contains("the parser can misread rare syntax"),
        "{seen}"
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "fn main() {\n    let x = 1;\n"
    );
}

#[tokio::test]
async fn a_valid_file_and_a_file_without_a_grammar_keep_the_result_as_it_was() {
    let dir = project();
    let ok = dir.path().join("a.rs");
    let notes = dir.path().join("notes.txt");
    let seen = run_off(
        dir.path(),
        vec![],
        vec![
            tool_turn(
                "t1",
                "write",
                json!({"path": ok, "content": "fn main() {}\n"}),
            ),
            tool_turn(
                "t2",
                "write",
                json!({"path": notes, "content": "fn main( {\n"}),
            ),
            MockTurn::text("done"),
        ],
    )
    .await;
    assert!(!seen.contains("Syntax errors"), "{seen}");
}

#[tokio::test]
async fn an_edit_of_a_file_that_was_already_broken_says_so() {
    let dir = project();
    let path = dir.path().join("a.rs");
    std::fs::write(&path, "fn broken( {\nfn other() {}\n").unwrap();
    let seen = run_off(
        dir.path(),
        vec![],
        vec![
            tool_turn(
                "t1",
                "edit",
                json!({"path": path, "old_str": "other", "new_str": "second"}),
            ),
            MockTurn::text("done"),
        ],
    )
    .await;
    assert!(
        seen.contains("Syntax errors (tree-sitter), present before this edit:"),
        "{seen}"
    );
}

#[tokio::test]
async fn an_edit_that_breaks_a_clean_file_is_not_called_old() {
    let dir = project();
    let path = dir.path().join("a.rs");
    std::fs::write(&path, "fn main() {}\n").unwrap();
    let seen = run_off(
        dir.path(),
        vec![],
        vec![
            tool_turn(
                "t1",
                "edit",
                json!({"path": path, "old_str": "{}", "new_str": "{"}),
            ),
            MockTurn::text("done"),
        ],
    )
    .await;
    assert!(seen.contains("Syntax errors (tree-sitter):"), "{seen}");
    assert!(!seen.contains("present before"), "{seen}");
}

#[tokio::test]
async fn outline_lists_the_symbols_and_filters_by_kind() {
    let dir = project();
    let path = dir.path().join("a.rs");
    std::fs::write(
        &path,
        "struct Config {}\nimpl Config {\n    fn load() {}\n}\nfn main() {}\n",
    )
    .unwrap();
    let seen = run(
        dir.path(),
        vec![],
        vec![
            tool_turn("t1", "outline", json!({"path": "a.rs"})),
            tool_turn("t2", "outline", json!({"path": "a.rs", "kind": "method"})),
            MockTurn::text("done"),
        ],
    )
    .await;
    assert!(seen.contains("a.rs (rust)"), "{seen}");
    assert!(seen.contains("1-1  struct Config"), "{seen}");
    assert!(seen.contains("2-4  impl Config"), "{seen}");
    assert!(seen.contains("  3-3  method load"), "{seen}");
    assert!(seen.contains("5-5  function main"), "{seen}");
}

#[tokio::test]
async fn find_symbol_walks_the_project_and_skips_ignored_and_protected_paths() {
    let dir = project();
    let root = dir.path();
    std::fs::create_dir_all(root.join("src/deep")).unwrap();
    std::fs::create_dir_all(root.join("skip")).unwrap();
    std::fs::create_dir_all(root.join("secret")).unwrap();
    std::fs::write(root.join(".gitignore"), "skip/\n").unwrap();
    std::fs::write(root.join("src/deep/lib.rs"), "pub fn target_fn() {}\n").unwrap();
    std::fs::write(root.join("skip/ignored.rs"), "fn target_fn() {}\n").unwrap();
    std::fs::write(root.join("secret/keys.rs"), "fn target_fn() {}\n").unwrap();
    let seen = run(
        root,
        vec!["secret".into()],
        vec![
            tool_turn("t1", "find_symbol", json!({"name": "target_fn"})),
            MockTurn::text("done"),
        ],
    )
    .await;
    assert!(
        seen.contains("src/deep/lib.rs:1 function target_fn"),
        "{seen}"
    );
    assert!(!seen.contains("ignored.rs"), "{seen}");
    assert!(!seen.contains("keys.rs"), "{seen}");
}

#[tokio::test]
async fn get_symbol_returns_the_source_with_line_numbers() {
    let dir = project();
    let path = dir.path().join("a.py");
    std::fs::write(
        &path,
        "x = 1\n\ndef greet(name):\n    return name\n\ny = 2\n",
    )
    .unwrap();
    let seen = run(
        dir.path(),
        vec![],
        vec![
            tool_turn("t1", "get_symbol", json!({"name": "greet"})),
            MockTurn::text("done"),
        ],
    )
    .await;
    assert!(seen.contains("a.py:3-4 function greet"), "{seen}");
    assert!(seen.contains("3\\tdef greet(name):"), "{seen}");
    assert!(seen.contains("4\\t    return name"), "{seen}");
    assert!(!seen.contains("y = 2"), "{seen}");
}

#[tokio::test]
async fn a_protected_file_is_not_outlined() {
    let dir = project();
    std::fs::write(dir.path().join("key.rs"), "fn secret() {}\n").unwrap();
    let seen = run(
        dir.path(),
        vec!["key.rs".into()],
        vec![
            tool_turn("t1", "outline", json!({"path": "key.rs"})),
            MockTurn::text("done"),
        ],
    )
    .await;
    assert!(seen.contains("is protected by buu"), "{seen}");
    assert!(!seen.contains("function secret"), "{seen}");
}
