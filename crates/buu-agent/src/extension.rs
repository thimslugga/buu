//! Compiled-in extensions: extra tools and plugins added at start-up.
//!
//! Runtime extension (no recompile) goes through MCP servers, skills and
//! prompt templates instead.

use std::sync::Arc;

use strands::Plugin;
use strands::tools::ToolSource;

/// A compiled-in extension.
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
}
