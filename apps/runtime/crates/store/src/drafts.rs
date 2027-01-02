//! The tasks a coordinator is drafting now, as far as it has written them (packages/runtime/src/store/threads/drafts.ts), so
//! the window can show a task's card from the moment its draft begins rather than once its plan is in.
//!
//! It follows the coordinator's own calls to `draft_task` and `propose_plan` as they stream: some agents send a call as it
//! begins, then its input again each time a field of it is written; those that send a call only whole give it all at once.
//! The `draft_task` handler says which task each draft became, so a draft shows even where its calls never came as events.
//! Nothing here is kept: it lasts the coordinator's turn, and the plan's card is the record.
//!
//! This is the pure part: what a thread's drafts are after each thing seen. Choosing who a step's model is, from the name
//! the coordinator wrote, is the caller's.

use std::collections::{HashMap, HashSet};

use althar_kit::js;
use althar_record::json::Json;
use serde::Serialize;

/// Who does a step, as the plan will say it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftStep {
    pub agent_id: String,
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// A step's pick as the coordinator wrote it, before it is resolved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WrittenPick {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The effort written, null among them; none where none was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<Option<String>>,
}

/// A task being drafted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    /// Stable while it lasts, and never another draft's, in a later turn either: the key its `draft_task` call's beginning
    /// was given (agents may number their calls again each turn), or its task's where no call was seen.
    pub key: String,
    /// Its title, once written.
    pub title: Option<String>,
    /// Its description is written.
    pub brief: bool,
    /// The task it became, once drafted.
    pub task_id: Option<String>,
    pub slug: Option<String>,
    /// Its plan is being written.
    pub planning: bool,
    /// Its lead, once written and known.
    pub lead: Option<DraftStep>,
    /// Its reviewer, once written and known; `no_review` once planned without one.
    pub review: Option<DraftStep>,
    pub no_review: bool,
    /// The preset its plan names, once written.
    pub preset: Option<String>,
    /// Its plan is in: its card is in the thread now.
    pub planned: bool,
    /// The person held it while it was drafted: its plan comes held.
    pub held: bool,
    /// Its plan's call failed and no other has begun: it waits for a plan that may not come, and says so rather than sizing
    /// it.
    pub unplanned: bool,
    /// Its task was discarded while it was drafted: it says so, and nothing of it goes on.
    pub discarded: bool,
}

impl Draft {
    fn blank(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            ..Self::default()
        }
    }
}

/// Which of the tools followed a call is to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Followed {
    DraftTask,
    ProposePlan,
}

/// Which of a plan's steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Lead,
    Review,
}

/// A call being followed: which draft it writes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Call {
    tool: Followed,
    draft: Option<String>,
}

/// Who a plan's input names for its steps, to be resolved ([`Drafts::resolved`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picks {
    pub lead: Option<WrittenPick>,
    pub review: Option<WrittenPick>,
}

/// A task `draft_task` made.
#[derive(Clone, Copy, Debug)]
pub struct Drafted<'a> {
    pub task_id: &'a str,
    pub slug: &'a str,
    pub title: &'a str,
}

/// A thread's drafts, while its coordinator's turn lasts; none once it ended: their cards in the thread say where each
/// stands, one that never got its plan included.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drafts {
    pub drafts: Vec<Draft>,
    calls: HashMap<String, Call>,
}

fn text(value: Option<&Json>) -> Option<String> {
    match value {
        Some(Json::Text(text)) => Some(js::trim(text))
            .filter(|text| !text.is_empty())
            .map(str::to_owned),
        _ => None,
    }
}

/// A pick as written, where the coordinator has written one: a model or an agent named.
pub fn written_pick(pick: Option<&Json>) -> Option<WrittenPick> {
    let pick = pick.filter(|pick| pick.fields().is_some())?;
    let (model, agent) = (text(pick.get("model")), text(pick.get("agent")));
    if model.is_none() && agent.is_none() {
        return None;
    }
    let effort = match pick.get("effort") {
        Some(Json::Text(effort)) => Some(Some(effort.clone())),
        Some(Json::Null) => Some(None),
        _ => None,
    };
    Some(WrittenPick {
        model,
        agent,
        effort,
    })
}

impl Drafts {
    fn by_key(&mut self, key: &str) -> Option<&mut Draft> {
        self.drafts.iter_mut().find(|draft| draft.key == key)
    }

    /// Whether there is nothing left of them.
    pub fn is_over(&self) -> bool {
        self.drafts.is_empty() && self.calls.is_empty()
    }

    /// Whether a call is one of those followed.
    pub fn follows(&self, call_id: &str) -> bool {
        self.calls.contains_key(call_id)
    }

    fn of_call(&self, call_id: &str) -> Option<&Draft> {
        let key = self.calls.get(call_id)?.draft.as_ref()?;
        self.drafts.iter().find(|draft| draft.key == *key)
    }

    /// Whether who does a step of the draft a call writes is known already.
    pub fn is_resolved(&self, call_id: &str, step: Step) -> bool {
        self.of_call(call_id).is_some_and(|draft| match step {
            Step::Lead => draft.lead.is_some(),
            Step::Review => draft.review.is_some(),
        })
    }

    /// The task whose plan a call writes; none for a call that writes none.
    pub fn planned_by(&self, call_id: &str) -> Option<&str> {
        let call = self.calls.get(call_id)?;
        let plans = call.tool == Followed::ProposePlan;
        self.of_call(call_id).filter(|_| plans)?.task_id.as_deref()
    }

    /// A call to one of the tools followed began; a draft's call makes a draft of the key given, unique to it: the agent may
    /// give a call of a later turn the same id, and a hold from a window behind, by this draft's key, must never reach that
    /// one's draft.
    pub fn call_began(&mut self, call_id: &str, tool: Followed, key: &str) {
        if self.calls.contains_key(call_id) {
            return;
        }
        let draft = match tool {
            Followed::DraftTask => {
                self.drafts.push(Draft::blank(key));
                Some(key.to_owned())
            }
            // A plan's call names its task first; until it does, it is the plan of the one draft waiting for one, where there
            // is one.
            Followed::ProposePlan => {
                let waits = |draft: &&mut Draft| !draft.planning && !draft.planned;
                let mut waiting = self.drafts.iter_mut().filter(waits);
                match (waiting.next(), waiting.next()) {
                    (Some(draft), None) => {
                        draft.planning = true;
                        draft.unplanned = false;
                        Some(draft.key.clone())
                    }
                    _ => None,
                }
            }
        };
        self.calls.insert(call_id.to_owned(), Call { tool, draft });
    }

    /// A followed call's input as far as it is written. What a plan's input names of who does its steps comes back as picks
    /// to resolve.
    pub fn input_written(&mut self, call_id: &str, input: &Json) -> Picks {
        let nothing = Picks::default();
        let Some(call) = self.calls.get(call_id).cloned() else {
            return nothing;
        };
        if input.fields().is_none() {
            return nothing;
        }
        if call.tool == Followed::DraftTask {
            let draft = call.draft.and_then(|key| self.by_key(&key));
            if let Some(draft) = draft {
                if let Some(title) = text(input.get("title"))
                    && draft.task_id.is_none()
                {
                    draft.title = Some(title);
                }
                draft.brief |= input.text_of("description").is_some();
            }
            return nothing;
        }
        // A plan: the draft it is for, by its slug, once named.
        let mut key = call.draft.clone();
        let slug = text(input.get("task"));
        let named = self
            .drafts
            .iter()
            .find(|draft| slug.is_some() && draft.slug == slug);
        if let Some(named) = named.map(|draft| draft.key.clone())
            && Some(&named) != key.as_ref()
        {
            // A plan once taken for another draft's leaves it waiting again.
            if let Some(other) = call.draft.and_then(|key| self.by_key(&key))
                && !other.planned
            {
                other.planning = false;
            }
            key = Some(named);
            if let Some(call) = self.calls.get_mut(call_id) {
                call.draft.clone_from(&key);
            }
        }
        let Some(key) = key else {
            return nothing;
        };
        let without_review = input.get("review") == Some(&Json::Null);
        if let Some(draft) = self.by_key(&key) {
            draft.planning = true;
            draft.unplanned = false;
            if let Some(preset) = text(input.get("preset")) {
                draft.preset = Some(preset);
            }
            if without_review {
                draft.no_review = true;
                draft.review = None;
            }
        }
        Picks {
            lead: written_pick(input.get("lead")),
            review: written_pick(input.get("review")),
        }
    }

    /// Who a plan's step is, resolved from what was written; for the draft its call writes.
    pub fn resolved(&mut self, call_id: &str, step: Step, who: DraftStep) {
        let key = self.calls.get(call_id).and_then(|call| call.draft.clone());
        let Some(draft) = key.and_then(|key| self.by_key(&key)) else {
            return;
        };
        match step {
            Step::Lead => draft.lead = Some(who),
            Step::Review => {
                draft.review = Some(who);
                draft.no_review = false;
            }
        }
    }

    /// A followed call ended: a plan that went through is in its card now; one that failed leaves its draft without a plan,
    /// which it says plainly rather than sizing it for ever, until another plan's call begins for it.
    pub fn call_ended(&mut self, call_id: &str, ok: bool) {
        let Some(Call {
            tool,
            draft: Some(key),
        }) = self.calls.remove(call_id)
        else {
            return;
        };
        if tool == Followed::DraftTask {
            // A draft that failed is no task: it goes, unless the handler said it became one.
            if !ok {
                self.drafts
                    .retain(|draft| draft.key != key || draft.task_id.is_some());
            }
            return;
        }
        let Some(draft) = self.by_key(&key) else {
            return;
        };
        if ok {
            draft.planned = true;
            draft.planning = false;
            return;
        }
        let was = std::mem::take(draft);
        *draft = Draft {
            key: was.key,
            title: was.title,
            brief: was.brief,
            task_id: was.task_id,
            slug: was.slug,
            held: was.held,
            discarded: was.discarded,
            unplanned: true,
            ..Draft::default()
        };
    }

    /// `draft_task` made a task: the draft it was is that task now. It is the draft of that title still waiting for its
    /// task, else the oldest waiting; where none is (its call never came as events), a draft of its own.
    pub fn drafted(&mut self, task: Drafted<'_>) {
        let known = |draft: &Draft| draft.task_id.as_deref() == Some(task.task_id);
        if self.drafts.iter().any(known) {
            return;
        }
        let waits = |draft: &Draft| draft.task_id.is_none();
        let titled = |draft: &Draft| waits(draft) && draft.title.as_deref() == Some(task.title);
        let at = (self.drafts.iter().position(titled))
            .or_else(|| self.drafts.iter().position(waits))
            .unwrap_or_else(|| {
                self.drafts
                    .push(Draft::blank(format!("task:{}", task.task_id)));
                self.drafts.len() - 1
            });
        if let Some(draft) = self.drafts.get_mut(at) {
            draft.title = Some(task.title.to_owned());
            draft.brief = true;
            draft.task_id = Some(task.task_id.to_owned());
            draft.slug = Some(task.slug.to_owned());
        }
    }

    /// The person held a draft: it is held from now on, and its plan comes held. Whether that is new.
    pub fn held(&mut self, key: &str) -> bool {
        match self.by_key(key) {
            Some(draft) => !std::mem::replace(&mut draft.held, true),
            None => false,
        }
    }

    /// Its plan is in after all, though its call said otherwise (a preset that didn't apply to a plan proposed): its card has
    /// it. Whether that is new.
    pub fn planned_anyway(&mut self, task_id: &str) -> bool {
        let of_task = |draft: &&mut Draft| draft.task_id.as_deref() == Some(task_id);
        let new = self
            .drafts
            .iter_mut()
            .filter(of_task)
            .any(|draft| !draft.planned);
        if !new {
            return false;
        }
        for draft in self.drafts.iter_mut().filter(of_task) {
            draft.planned = true;
            draft.planning = false;
            draft.unplanned = false;
        }
        new
    }

    /// These tasks were discarded: their drafts say so. Whether one of them didn't yet.
    pub fn discarded(&mut self, task_ids: &HashSet<String>) -> bool {
        let of_one = |draft: &&mut Draft| {
            let task_id = draft.task_id.as_ref();
            task_id.is_some_and(|task_id| task_ids.contains(task_id))
        };
        let new = self
            .drafts
            .iter_mut()
            .filter(of_one)
            .any(|draft| !draft.discarded);
        if !new {
            return false;
        }
        for draft in self.drafts.iter_mut().filter(of_one) {
            draft.discarded = true;
            draft.planning = false;
        }
        new
    }
}
