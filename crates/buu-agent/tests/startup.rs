//! Startup cost of building an agent with a scripted model. Run with:
//! `cargo test --release --test startup -- --ignored --nocapture`

// Clippy exempts helper functions from the `unwrap`, `expect` and `panic!` lints only
// in code marked as test code. It no longer sees that from the path in a workspace.
#![cfg(test)]

use std::sync::Arc;
use std::time::Instant;

use buu_agent::{AgentDriver, Approval, DriverOptions};
use strands::ModelSource;
use strands::testing::{MockModel, MockTurn};
use tokio::sync::mpsc;

fn rss_mib() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines()
        .find(|l| l.starts_with("VmHWM:"))
        .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
        .map_or(0, |kb| kb / 1024)
}

#[tokio::test]
#[ignore = "timing measurement"]
async fn agent_build_time() {
    let mut times = Vec::new();
    for _ in 0..20 {
        let model = Arc::new(MockModel::from_turns([MockTurn::text("hi")]));
        let t = Instant::now();
        let mut d = AgentDriver::new(DriverOptions {
            model_instance: Some(ModelSource::Model(model)),
            approval: Approval::Off,
            ..Default::default()
        })
        .await
        .unwrap();
        // Initialization is lazy, so include the first full run.
        let (tx, mut rx) = mpsc::unbounded_channel();
        d.run("hello", &tx).await;
        drop(tx);
        while rx.recv().await.is_some() {}
        times.push(t.elapsed().as_secs_f64() * 1000.0);
        d.shutdown().await.unwrap();
    }
    // The first run pays the one-time costs. Take it before sorting hides it.
    let first = times[0];
    times.sort_by(f64::total_cmp);
    println!(
        "build + first scripted run: first={first:.1} ms median={:.1} ms max={:.1} ms; peak RSS {} MiB",
        times[times.len() / 2],
        times[times.len() - 1],
        rss_mib()
    );
}
