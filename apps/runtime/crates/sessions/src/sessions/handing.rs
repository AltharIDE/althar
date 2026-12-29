//! Who takes a thread, from the moment a fresh session begins to until it holds it (`handovers`,
//! packages/runtime/src/sessions/sessions.ts): what the person picks meanwhile is that session's, whatever happens to the
//! one on its way out, which may be stopping or gone.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::{Core, locked};
use crate::lead_choice::LeadChoice;

/// A fresh session under way on a thread.
struct Handing {
    /// The agent taking the thread, and the model and effort it was asked to start on, where they were named.
    to: LeadChoice,
    /// The lead it takes up before its first turn: its own agent's model or effort, or another agent.
    pick: Option<LeadChoice>,
}

/// The ones under way, by thread.
#[derive(Clone, Default)]
pub(super) struct Handings(Arc<Mutex<HashMap<String, Arc<Handing>>>>);

/// One of them, over as it is let go of: made or given up, what is picked from there is whoever holds the thread's.
pub(super) struct UnderWay {
    all: Handings,
    thread_id: String,
    handing: Arc<Handing>,
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        let mut all = locked(&self.all.0);
        if (all.get(&self.thread_id)).is_some_and(|on| Arc::ptr_eq(on, &self.handing)) {
            all.remove(&self.thread_id);
        }
    }
}

impl Handings {
    /// A fresh session begins to take a thread, with what was picked as it did.
    pub(super) fn begin(
        &self,
        thread_id: &str,
        to: LeadChoice,
        pick: Option<LeadChoice>,
    ) -> UnderWay {
        let handing = Arc::new(Handing { to, pick });
        locked(&self.0).insert(thread_id.to_owned(), handing.clone());
        UnderWay {
            all: self.clone(),
            thread_id: thread_id.to_owned(),
            handing,
        }
    }
}

impl Core {
    /// Who takes a thread, while one does.
    pub(super) fn handing_over(&self, thread_id: &str) -> Option<LeadChoice> {
        let handing = locked(&self.handings.0).get(thread_id).cloned()?;
        let (to, pick) = (&handing.to, &handing.pick);
        match pick {
            // Another agent picked back takes the thread as picked; the incoming one starts as it was asked to, but for what is
            // picked.
            Some(pick) if pick.agent_id != to.agent_id => Some(pick.clone()),
            Some(pick) => Some(LeadChoice {
                agent_id: to.agent_id.clone(),
                model: pick.model.clone().or_else(|| to.model.clone()),
                effort: pick.effort.clone().or_else(|| to.effort.clone()),
            }),
            None => Some(to.clone()),
        }
    }
}
