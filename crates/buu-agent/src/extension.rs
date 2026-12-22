//! Compiled-in extensions: extra tools and plugins added at start-up.
//!
//! Runtime extension (no recompile) goes through MCP servers, skills and
//! prompt templates instead.

use std::sync::Arc;

use strands::Plugin;

use crate::driver::UiEvent;

/// Where an extension sends an event to the front end. Events only go out during a run.
pub type EventSink = Arc<dyn Fn(UiEvent) + Send + Sync>;
use strands::tools::ToolSource;

/// A compiled-in extension.
#[strands::async_trait]
pub trait Extension: Send + Sync {
    /// A short name for logs and `/help`.
    fn name(&self) -> &str;

    /// Tools this extension adds. A name clash with a built-in fails at start-up.
    fn tools(&self) -> Vec<ToolSource> {
        Vec::new()
    }

    /// SDK plugins this extension registers (hooks, middleware).
    fn plugins(&self) -> Vec<Arc<dyn Plugin>> {
        Vec::new()
    }

    /// Gives the extension the sink for its events. It comes again after each rebuild
    /// of the agent.
    fn on_events(&self, _sink: EventSink) {}

    /// The command that the model asked for, when `command` is a `shell` command that
    /// this extension rewrote. `None` for any other command. The UI shows the result.
    fn original_command(&self, _command: &str) -> Option<String> {
        None
    }

    /// Called when the driver shuts down: stop what the extension started.
    async fn shutdown(&self) {}
}
