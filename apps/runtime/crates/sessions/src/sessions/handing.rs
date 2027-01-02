//! Who takes a thread, from the moment a fresh session begins to until it holds it (`handovers`,
//! packages/runtime/src/sessions/sessions.ts): what the person picks meanwhile is that session's, whatever happens to the
//! one on its way out, which may be stopping or gone.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use althar_rt_store::ActError;

use super::leading::{Pick, Starting};
use super::running::Running;
use super::{Core, locked};
use crate::lead_choice::LeadChoice;

/// A fresh session under way on a thread.
pub(super) struct Handing {
    /// The agent taking the thread, and the model and effort it was asked to start on, where they were named.
    pub to: LeadChoice,
    /// The one on its way out, where one holds the thread still.
    from: Option<Arc<Running>>,
    /// The lead it takes up before its first turn: its own agent's model or effort, or another agent. Written only while it is
    /// under way, under the lock of all of them.
    pick: Mutex<Option<LeadChoice>>,
}

impl Handing {
    /// What was picked while it was under way: once it is over, that no longer changes.
    pub(super) fn picked(&self) -> Option<LeadChoice> {
        locked(&self.pick).clone()
    }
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

impl UnderWay {
    /// What it is of, which outlasts it.
    pub(super) fn handing(&self) -> Arc<Handing> {
        self.handing.clone()
    }

    /// Over, with what was picked while it was under way: a pick is this one's or whoever holds the thread's, never neither.
    pub(super) fn over(self) -> Option<LeadChoice> {
        let mut all = locked(&self.all.0);
        self.ends(&mut all);
        self.handing.picked()
    }

    fn ends(&self, all: &mut HashMap<String, Arc<Handing>>) {
        if (all.get(&self.thread_id)).is_some_and(|on| Arc::ptr_eq(on, &self.handing)) {
            all.remove(&self.thread_id);
        }
    }
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        self.ends(&mut locked(&self.all.0));
    }
}

/// A lead picked for the session taking a thread, and the session going out while it holds it.
type Picked = (LeadChoice, Option<Arc<Running>>);

impl Handings {
    /// A fresh session begins to take a thread. The one on its way out takes no more turns from here; what was picked for its
    /// next one as it was being handed over already is the fresh one's.
    pub(super) fn begin(
        &self,
        thread_id: &str,
        to: LeadChoice,
        from: Option<&Arc<Running>>,
    ) -> UnderWay {
        let mut all = locked(&self.0);
        let pick = from.and_then(|from| {
            let mut now = from.now();
            let was = std::mem::replace(&mut now.handing_over, true);
            now.moves.next_lead.clone().filter(|_| was)
        });
        let handing = Arc::new(Handing {
            to,
            from: from.cloned(),
            pick: Mutex::new(pick),
        });
        all.insert(thread_id.to_owned(), handing.clone());
        UnderWay {
            all: self.clone(),
            thread_id: thread_id.to_owned(),
            handing,
        }
    }

    /// A lead picked while a fresh session takes the thread is that one's, of its own agent unless the pick names another: the
    /// agent going out, picked back, takes the thread again after. With the session going out, which shows it while it holds
    /// the thread. None where none takes it.
    pub(super) fn pick(
        &self,
        picked: &Pick,
        starts: &Starting,
    ) -> Result<Option<Picked>, ActError> {
        let all = locked(&self.0);
        let Some(handing) = all.get(&picked.thread_id) else {
            return Ok(None);
        };
        let mut kept = locked(&handing.pick);
        let on = kept.as_ref().unwrap_or(&handing.to).agent_id.clone();
        let agent_id = picked.agent_id.clone().unwrap_or(on);
        let before = kept.clone().filter(|before| before.agent_id == agent_id);
        let (model, effort) = before.map_or((None, None), |before| (before.model, before.effort));
        let pick = LeadChoice {
            agent_id,
            model: picked.model.clone().or(model),
            effort: picked.effort.clone().or(effort),
        };
        starts.check(&pick)?;
        *kept = Some(pick.clone());
        Ok(Some((pick, handing.from.clone())))
    }

    /// A lead picked on the session holding the thread, just as a fresh one began to take it: that one's too.
    pub(super) fn keep(&self, thread_id: &str, pick: LeadChoice) {
        if let Some(handing) = locked(&self.0).get(thread_id) {
            *locked(&handing.pick) = Some(pick);
        }
    }

    /// Whether one takes the thread now.
    pub(super) fn is_on(&self, thread_id: &str) -> bool {
        locked(&self.0).contains_key(thread_id)
    }
}

impl Core {
    /// Who takes a thread, while one does.
    pub(super) fn handing_over(&self, thread_id: &str) -> Option<LeadChoice> {
        let handing = locked(&self.handings.0).get(thread_id).cloned()?;
        let to = &handing.to;
        match handing.picked() {
            // Another agent picked back takes the thread as picked; the incoming one starts as it was asked to, but for what is
            // picked.
            Some(pick) if pick.agent_id != to.agent_id => Some(pick),
            Some(pick) => Some(LeadChoice {
                agent_id: to.agent_id.clone(),
                model: pick.model.or_else(|| to.model.clone()),
                effort: pick.effort.or_else(|| to.effort.clone()),
            }),
            None => Some(to.clone()),
        }
    }
}
