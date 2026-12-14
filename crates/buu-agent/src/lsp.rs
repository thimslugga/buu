//! Language servers: after `write` and `edit`, the diagnostics of the file go into the
//! tool result, and the `lsp_diagnostics` tool gives the latest ones later.
//!
//! A server starts at the first `write` or `edit` of a file that it handles, and it
//! stays up until buu ends.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use buu_config::config::LspServer;
use buu_lsp::{Client, format_diagnostics};
use serde_json::{Value, json};
use strands::hooks::AfterToolCallEvent;
use strands::tools::{FunctionTool, ToolError, ToolSource};
use strands::{LocalAgent, Plugin, TextBlock, ToolResultContent, ToolResultStatus};

use crate::driver::UiEvent;
use crate::extension::{EventSink, Extension};
use crate::protect::Protect;

/// How long a `write` or `edit` waits for the diagnostics.
const WAIT: Duration = Duration::from_secs(2);

/// The name of the tool that gives the latest diagnostics.
pub const TOOL: &str = "lsp_diagnostics";

/// Turns a command line into the one that runs in the sandbox.
pub type Wrap = Arc<dyn Fn(&str) -> String + Send + Sync>;

enum Slot {
    Up(Arc<Client>),
    /// It did not start or it exited. buu does not start it again in this session.
    Failed,
}

struct Inner {
    servers: BTreeMap<String, LspServer>,
    root: PathBuf,
    protect: Protect,
    wrap: Option<Wrap>,
    wait: Duration,
    slots: tokio::sync::Mutex<HashMap<String, Slot>>,
    sink: Mutex<Option<EventSink>>,
}

/// The extension: a plugin with the hook and the tool.
pub struct LspExtension {
    inner: Arc<Inner>,
}

impl LspExtension {
    /// `None` when no server is configured. `wrap` runs each server in the sandbox.
    pub fn new(
        servers: BTreeMap<String, LspServer>,
        root: PathBuf,
        protect: Protect,
        wrap: Option<Wrap>,
    ) -> Option<Self> {
        Self::with_wait(servers, root, protect, wrap, WAIT)
    }

    fn with_wait(
        servers: BTreeMap<String, LspServer>,
        root: PathBuf,
        protect: Protect,
        wrap: Option<Wrap>,
        wait: Duration,
    ) -> Option<Self> {
        (!servers.is_empty()).then(|| Self {
            inner: Arc::new(Inner {
                servers,
                root,
                protect,
                wrap,
                wait,
                slots: tokio::sync::Mutex::new(HashMap::new()),
                sink: Mutex::new(None),
            }),
        })
    }
}

impl Inner {
    fn emit(&self, event: UiEvent) {
        if let Some(sink) = &*self.sink.lock().unwrap_or_else(PoisonError::into_inner) {
            sink(event);
        }
    }

    fn absolute(&self, path: &str) -> PathBuf {
        let p = Path::new(path);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.root.join(p)
        }
    }

    /// The names of the servers that run.
    fn running(slots: &HashMap<String, Slot>) -> Vec<String> {
        let mut names: Vec<String> = slots
            .iter()
            .filter(|(_, s)| matches!(s, Slot::Up(c) if !c.is_closed()))
            .map(|(n, _)| n.clone())
            .collect();
        names.sort();
        names
    }

    /// The client of a server: it starts the server at the first call. `None` when the
    /// server failed, and a notice says so one time.
    async fn client(&self, name: &str, config: &LspServer) -> Option<Arc<Client>> {
        let mut slots = self.slots.lock().await;
        match slots.get(name) {
            Some(Slot::Up(c)) if !c.is_closed() => return Some(c.clone()),
            Some(Slot::Up(_)) => {
                slots.insert(name.to_owned(), Slot::Failed);
                self.emit(UiEvent::Notice {
                    message: format!("lsp: {name} exited"),
                });
                self.emit(UiEvent::Lsp {
                    servers: Self::running(&slots),
                });
                return None;
            }
            Some(Slot::Failed) => return None,
            None => {}
        }
        let wrap = self.wrap.clone();
        let wrap_ref = wrap
            .as_deref()
            .map(|f| f as &(dyn Fn(&str) -> String + Sync));
        match Client::spawn(config, wrap_ref, &self.root).await {
            Ok(client) => {
                let client = Arc::new(client);
                slots.insert(name.to_owned(), Slot::Up(client.clone()));
                self.emit(UiEvent::Lsp {
                    servers: Self::running(&slots),
                });
                Some(client)
            }
            Err(e) => {
                slots.insert(name.to_owned(), Slot::Failed);
                self.emit(UiEvent::Notice {
                    message: format!("lsp: {name} did not start: {e}"),
                });
                None
            }
        }
    }

    /// The text to add to the result of a `write` or `edit` of `path`.
    async fn after_edit(&self, path: &Path) -> Option<String> {
        let (name, config) = self.servers.iter().find(|(_, s)| s.handles(path))?;
        // A file that `protect` covers does not go to a server.
        if self.protect.is_protected(&path.to_string_lossy()) {
            return None;
        }
        let text = tokio::fs::read_to_string(path).await.ok()?;
        let client = self.client(name, config).await?;
        match client.update(path, &text, self.wait).await {
            Some(list) => format_diagnostics(name, path, &list),
            None if client.is_closed() => {
                // The server exited. This call says so with a notice, one time.
                self.client(name, config).await;
                None
            }
            None => Some(format!(
                "Diagnostics ({name}): not ready. Call {TOOL} later."
            )),
        }
    }

    /// The latest diagnostics of `path`, or of each file, for the tool.
    async fn latest(&self, path: Option<&Path>) -> String {
        let slots = self.slots.lock().await;
        let mut out = Vec::new();
        for (name, slot) in slots.iter() {
            let Slot::Up(client) = slot else { continue };
            for (file, list) in client.latest(path) {
                out.extend(format_diagnostics(name, &file, &list));
            }
        }
        if out.is_empty() {
            "No errors or warnings.".to_owned()
        } else {
            out.join("\n")
        }
    }
}

struct LspPlugin(Arc<Inner>);

#[strands::async_trait]
impl Plugin for LspPlugin {
    fn name(&self) -> &'static str {
        "buu:lsp"
    }

    async fn init_agent(&self, agent: &mut LocalAgent) -> strands::Result<()> {
        let inner = self.0.clone();
        agent.add_async_hook::<AfterToolCallEvent>(move |event| {
            let inner = inner.clone();
            Box::pin(async move {
                let tool_use = event.tool_use();
                if !matches!(tool_use.name.as_str(), "write" | "edit")
                    || !matches!(event.result().status, ToolResultStatus::Success)
                {
                    return;
                }
                let Some(path) = tool_use.input.get("path").and_then(Value::as_str) else {
                    return;
                };
                let path = inner.absolute(path);
                if let Some(block) = inner.after_edit(&path).await {
                    event
                        .result_mut()
                        .content
                        .push(ToolResultContent::Text(TextBlock::new(block)));
                }
            })
        });
        Ok(())
    }

    fn get_tools(&self) -> Vec<ToolSource> {
        let inner = self.0.clone();
        let tool = FunctionTool::builder(
            TOOL,
            "The errors and warnings that the language servers found, for one file or for each file they know.",
        )
        .input_schema(json!({
            "type": "object",
            "properties": {"path": {"type": "string", "description": "A file. Leave it out for each file."}}
        }))
        .callback(move |input, _ctx| {
            let inner = inner.clone();
            async move {
                let path = input
                    .get("path")
                    .and_then(Value::as_str)
                    .map(|p| inner.absolute(p));
                Ok::<Value, ToolError>(Value::from(inner.latest(path.as_deref()).await))
            }
        });
        vec![tool.into()]
    }
}

#[strands::async_trait]
impl Extension for LspExtension {
    fn name(&self) -> &'static str {
        "lsp"
    }

    fn plugins(&self) -> Vec<Arc<dyn Plugin>> {
        vec![Arc::new(LspPlugin(self.inner.clone()))]
    }

    fn on_events(&self, sink: EventSink) {
        *self
            .inner
            .sink
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(sink);
    }

    async fn shutdown(&self) {
        let slots = std::mem::take(&mut *self.inner.slots.lock().await);
        for slot in slots.into_values() {
            if let Slot::Up(client) = slot {
                client.shutdown().await;
            }
        }
    }
}
