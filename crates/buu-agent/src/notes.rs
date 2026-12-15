//! Notes that the user sends during a run. They go into the next model call of the main
//! agent as a text block of the latest user message, so the model reads them in each call
//! after it too, and the saved conversation has them.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use strands::hooks::BeforeModelCallEvent;
use strands::{ContentBlock, LocalAgent, Plugin, Role, TextBlock};

use crate::driver::UiEvent;
use crate::extension::EventSink;

/// The rule that the system prompt gets, for the blocks that this module writes.
pub const RULE: &str = "A user_note block is a message that the user sent while you worked. Follow it from that point on.";

/// A queue of notes. Cloning it gives the same queue.
#[derive(Clone, Default)]
pub struct Notes(Arc<Mutex<VecDeque<String>>>);

impl Notes {
    /// Adds a note for the running agent.
    pub fn push(&self, note: String) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(note);
    }

    /// Takes each waiting note out of the queue, oldest first.
    pub fn drain(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect()
    }
}

/// The text block for a note.
pub fn block(note: &str) -> String {
    format!("<user_note>\n{}\n</user_note>", note.trim())
}

/// Puts the waiting notes into the latest user message before each model call of the
/// main agent. A helper agent never takes a note.
pub(crate) struct NotesPlugin {
    pub notes: Notes,
    pub sink: EventSink,
    /// Agents set up so far. The first is the main agent.
    pub agents: AtomicUsize,
}

#[strands::async_trait]
impl Plugin for NotesPlugin {
    fn name(&self) -> &'static str {
        "buu:notes"
    }

    async fn init_agent(&self, agent: &mut LocalAgent) -> strands::Result<()> {
        if self.agents.fetch_add(1, Ordering::SeqCst) > 0 {
            return Ok(());
        }
        let (notes, sink) = (self.notes.clone(), self.sink.clone());
        agent.add_hook(move |event: &mut BeforeModelCallEvent<'_>| {
            let waiting = notes.drain();
            if waiting.is_empty() {
                return;
            }
            let latest = event.agent_mut().messages_mut().last_mut();
            let Some(message) = latest.filter(|m| m.role == Role::User) else {
                // No user message to write into: the notes wait for the next call.
                for note in waiting {
                    notes.push(note);
                }
                return;
            };
            for note in waiting {
                message
                    .content
                    .push(ContentBlock::Text(TextBlock::new(block(&note))));
                sink(UiEvent::NoteDelivered { text: note });
            }
        });
        Ok(())
    }
}
