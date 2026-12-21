//! Side questions: one answer from the model about the conversation so far. The question
//! and the answer are not part of the conversation, and the agent does not wait for them.
//!
//! A hook copies the request of each model call of the main agent into a [`Snapshot`], and
//! the driver copies it again between runs. A question reads the copy, so it needs no
//! access to the agent that the run uses.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use strands::hooks::BeforeModelCallEvent;
use strands::{
    ContentBlock, LocalAgent, Message, Model, ModelRequest, Plugin, Role, SystemPrompt, TextBlock,
    ToolSpec,
};
use tokio::sync::mpsc;

use crate::driver::{UiEvent, complete_text};

/// The line that ends each question.
const INSTRUCTION: &str = "Answer briefly. Do not call tools.";

/// What a question needs from the main agent.
struct Captured {
    model: Arc<dyn Model>,
    system_prompt: Option<SystemPrompt>,
    tool_specs: Vec<ToolSpec>,
    messages: Vec<Message>,
}

/// The latest copy of the conversation. Cloning it gives the same cell.
#[derive(Clone, Default)]
pub struct Snapshot(Arc<Mutex<Option<Captured>>>);

impl Snapshot {
    /// Copies the conversation, the system prompt and the model of `agent`.
    pub(crate) fn capture(
        &self,
        model: &Arc<dyn Model>,
        system_prompt: Option<&SystemPrompt>,
        tool_specs: Vec<ToolSpec>,
        messages: &[Message],
    ) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(Captured {
            model: model.clone(),
            system_prompt: system_prompt.cloned(),
            tool_specs,
            messages: messages.to_vec(),
        });
    }

    /// The request for `question`, or `None` before the first copy.
    fn request(&self, question: &str) -> Option<(Arc<dyn Model>, ModelRequest)> {
        let guard = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let c = guard.as_ref()?;
        let mut messages = c.messages.clone();
        messages.push(Message::new(
            Role::User,
            vec![ContentBlock::Text(TextBlock::new(format!(
                "{question}\n\n{INSTRUCTION}"
            )))],
        ));
        let request = ModelRequest {
            messages,
            system_prompt: c.system_prompt.clone(),
            // The tools stay in the request: a provider refuses a history with tool calls
            // when the request defines no tools.
            tool_specs: c.tool_specs.clone(),
            ..ModelRequest::default()
        };
        Some((c.model.clone(), request))
    }
}

/// Asks side questions. Each answer arrives as a [`UiEvent`].
#[derive(Clone)]
pub struct Aside {
    snapshot: Snapshot,
    /// Weak, so that the event channel closes when the agent task ends.
    events: mpsc::WeakUnboundedSender<UiEvent>,
}

impl Aside {
    pub(crate) fn new(snapshot: Snapshot, events: &mpsc::UnboundedSender<UiEvent>) -> Self {
        Self {
            snapshot,
            events: events.downgrade(),
        }
    }

    /// Starts a question on its own task and returns at once. The answer is
    /// `UiEvent::Aside`, or `UiEvent::AsideFailed` with the reason.
    pub fn ask(&self, question: String) {
        let Some(events) = self.events.upgrade() else {
            return;
        };
        let snapshot = self.snapshot.clone();
        tokio::spawn(async move {
            let event = match snapshot.request(&question) {
                None => UiEvent::AsideFailed {
                    question,
                    error: "the agent is not ready".into(),
                },
                Some((model, request)) => match complete_text(&model, request, "answer").await {
                    Ok(text) => UiEvent::Aside { question, text },
                    Err(error) => UiEvent::AsideFailed { question, error },
                },
            };
            let _ = events.send(event);
        });
    }
}

/// Copies the request of each model call of the main agent. A helper agent is skipped.
pub(crate) struct AsidePlugin {
    pub snapshot: Snapshot,
    /// Agents set up so far. The first is the main agent.
    pub agents: AtomicUsize,
}

#[strands::async_trait]
impl Plugin for AsidePlugin {
    fn name(&self) -> &'static str {
        "buu:aside"
    }

    async fn init_agent(&self, agent: &mut LocalAgent) -> strands::Result<()> {
        if self.agents.fetch_add(1, Ordering::SeqCst) > 0 {
            return Ok(());
        }
        let snapshot = self.snapshot.clone();
        agent.add_hook(move |event: &mut BeforeModelCallEvent<'_>| {
            let agent = event.agent();
            snapshot.capture(
                agent.model(),
                agent.system_prompt(),
                agent.tool_registry().tool_specs(),
                agent.messages(),
            );
        });
        Ok(())
    }
}
