//! The last report of each lead's turn (`reported`, packages/runtime/src/workflow/runs/runTools.ts), and what it was told where
//! it ended its step: the same report again, by the same turn, is told that and changes nothing.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::Mutex as Turned;

/// How many threads' reports are kept.
const KEPT: usize = 64;

/// What a report was told, once it ended its step. Held while it is under way, so the same again waits for it.
pub(super) type Told = Arc<Turned<Option<String>>>;

/// The latest threads last.
#[derive(Debug, Default)]
pub(super) struct Reported(Mutex<VecDeque<(String, String, Told)>>);

impl Reported {
    /// A thread's report, by its turn and its words: as it is kept where it is the last one again, else kept in its place.
    pub(super) fn of(&self, thread_id: &str, report: String) -> Told {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let same = (kept.iter()).find(|(thread, last, _)| thread == thread_id && *last == report);
        if let Some((_, _, told)) = same {
            return told.clone();
        }
        kept.retain(|(thread, ..)| thread != thread_id);
        let told = Told::default();
        kept.push_back((thread_id.to_owned(), report, told.clone()));
        while kept.len() > KEPT {
            kept.pop_front();
        }
        told
    }
}
