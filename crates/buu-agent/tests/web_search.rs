//! `web_search` is off where buu cannot apply the user's rules to it. Nothing here
//! calls a model API or a search service.

// Clippy exempts helper functions from the `unwrap`, `expect` and `panic!` lints only
// in code marked as test code.
#![cfg(test)]

use std::sync::Arc;

use buu_agent::{AgentDriver, Approval, DriverOptions, UiEvent};
use strands::ModelSource;
use strands::testing::{MockModel, MockTurn};
use tokio::sync::mpsc;

fn options(model: &Arc<MockModel>) -> DriverOptions {
    DriverOptions {
        model_instance: Some(ModelSource::Model(model.clone())),
        sessions: false,
        approval: Approval::Off,
        ..Default::default()
    }
}

async fn run_once(opts: DriverOptions) {
    let mut driver = AgentDriver::new(opts).await.unwrap();
    let (tx, _rx) = mpsc::unbounded_channel::<UiEvent>();
    driver.run("hi", &tx).await;
    driver.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_scripted_model_gets_no_web_search_tool_and_no_word_of_it() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("ok")]));
    run_once(options(&model)).await;
    let seen = format!("{:?}", model.requests());
    assert!(seen.contains("web_fetch"), "web_fetch stays: {seen}");
    assert!(!seen.contains("web_search"), "{seen}");
}

#[tokio::test]
async fn the_notice_names_the_reason_only_when_the_list_has_the_tool() {
    let model = Arc::new(MockModel::from_turns([MockTurn::text("ok")]));
    let mut opts = options(&model);
    opts.builtin_tools = Some(vec!["read".into(), "web_search".into()]);
    let driver = AgentDriver::new(opts).await.unwrap();
    let note = driver.web_search_notice().unwrap();
    assert!(note.starts_with("web_search is off:") && note.contains("no built-in web search"));

    let mut opts = options(&model);
    opts.builtin_tools = Some(vec!["read".into()]);
    assert_eq!(
        AgentDriver::new(opts).await.unwrap().web_search_notice(),
        None
    );
    // The default list has the tool, and the user did not name it.
    assert_eq!(
        AgentDriver::new(options(&model))
            .await
            .unwrap()
            .web_search_notice(),
        None
    );
}

#[test]
fn a_policy_is_the_reason_for_a_model_that_has_search() {
    let opts = DriverOptions {
        model: Some("anthropic/claude-opus-5-5".into()),
        policy: Some("p.cedar".into()),
        ..Default::default()
    };
    assert!(buu_agent::driver::web_search_allowed(&opts).is_err());
}
