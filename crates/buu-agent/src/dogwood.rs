//! A Dogwood policy (`.dw`) as the policy of the tool calls. Dogwood is Cedar plus
//! conditions over earlier calls, so the policy holds a history of calls.
//!
//! Dogwood checks a policy against a schema of the tools, and the whole tool list is only
//! known after the agent has started its plugins and MCP servers. `Guard` is registered
//! before that and filled after it. It denies each call while it is empty.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use serde_json::json;
use strands::hooks::{AfterToolCallEvent, BeforeToolCallEvent};
use strands::interventions::{InterventionAction, InterventionHandler, InterventionResult};
use strands::types::ToolSpec;
use strands::vended_interventions::dogwood::{DogwoodAuthorization, DogwoodAuthorizationConfig};

/// The property that Strands offers the model on the tools it can run in the background.
/// It is not in the spec of the tool, and Dogwood denies a call with an input that its
/// schema does not have.
const BACKGROUND_PROPERTY: &str = "_background_execution";

/// True for a policy file that Dogwood reads. Cedar reads the others.
pub(crate) fn is_dogwood(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "dw")
}

/// A policy with the history of the calls it decided. Clones share the history.
#[derive(Clone)]
pub(crate) struct Policy {
    text: String,
    tools: Vec<ToolSpec>,
    engine: Arc<DogwoodAuthorization>,
}

impl Policy {
    /// Reads the policy at `path` and checks it against `tools`. Gives back `old`, with its
    /// history, when it has the same text and the same tools.
    pub(crate) fn load(
        path: &Path,
        mut tools: Vec<ToolSpec>,
        old: Option<&Self>,
    ) -> strands::Result<Self> {
        let failed =
            |e: String| strands::Error::other(format!("policy file {}: {e}", path.display()));
        let text = std::fs::read_to_string(path).map_err(|e| failed(e.to_string()))?;
        tools.sort_by(|a, b| a.name.cmp(&b.name));
        if let Some(old) = old.filter(|old| old.text == text && old.tools == tools) {
            return Ok(old.clone());
        }
        let engine = DogwoodAuthorization::new(DogwoodAuthorizationConfig {
            policies: text.clone(),
            tools: Some(tools.iter().cloned().map(with_background).collect()),
            ..Default::default()
        })
        .map_err(|e| failed(e.to_string()))?;
        Ok(Self {
            text,
            tools,
            engine: Arc::new(engine),
        })
    }

    /// True when both have one history.
    pub(crate) fn shares_history(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.engine, &other.engine)
    }

    /// Forgets the calls so far.
    pub(crate) fn clear_history(&self) {
        self.engine.reset();
    }
}

/// `tool` with the background property in its input schema.
fn with_background(mut tool: ToolSpec) -> ToolSpec {
    let schema = tool
        .input_schema
        .get_or_insert_with(|| json!({"type": "object"}));
    if let Some(schema) = schema.as_object_mut() {
        let properties = schema.entry("properties").or_insert_with(|| json!({}));
        if let Some(properties) = properties.as_object_mut() {
            properties
                .entry(BACKGROUND_PROPERTY)
                .or_insert_with(|| json!({"type": "boolean"}));
        }
    }
    tool
}

/// The policy check of one agent. A rebuild of the agent makes a new one, and it can hold
/// the policy of the one before it.
#[derive(Clone, Default)]
pub(crate) struct Guard(Arc<OnceLock<Policy>>);

impl Guard {
    /// Starts to decide calls with `policy`. A guard takes one policy.
    pub(crate) fn fill(&self, policy: Policy) {
        self.0.get_or_init(|| policy);
    }
}

#[strands::async_trait]
impl InterventionHandler for Guard {
    fn name(&self) -> &'static str {
        "dogwood"
    }

    async fn before_tool_call(
        &self,
        event: &mut BeforeToolCallEvent,
    ) -> InterventionResult<BeforeToolCallEvent> {
        match self.0.get() {
            Some(policy) => policy.engine.before_tool_call(event).await,
            None => Ok(InterventionAction::deny("the Dogwood policy is not loaded")),
        }
    }

    async fn after_tool_call(
        &self,
        event: &mut AfterToolCallEvent,
    ) -> InterventionResult<AfterToolCallEvent> {
        match self.0.get() {
            Some(policy) => policy.engine.after_tool_call(event).await,
            None => Ok(InterventionAction::proceed()),
        }
    }
}
