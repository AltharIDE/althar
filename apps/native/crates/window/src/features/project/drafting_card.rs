//! A task's card while the coordinator drafts it (`useDrafts`; the renderer's `features/project/DraftingCard.tsx`): the
//! plan card's own, filling in as the draft is written, from the moment it begins, rather than the whole card after a
//! long wait. Hold is its one action: a draft held here comes as a held plan. The thread's card takes its place once the
//! plan is in. Where its plan's call failed it says it has no plan, still, offering to plan or discard it; discarded,
//! from here or anywhere, it says so.
//!
//! [`Drafting`] is `useDrafts` and `useDraftingCards`: the drafts heard now, where each shows in the thread, and Hold for
//! them. The card is drawn by `card_view`.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use althar_client::{Hearing, Workspace};
use althar_contract::{Draft, HeardLiveLaneEvent, HoldDraftPayload, TaskCard, ThreadItem, calls};
use serde_json::json;

use crate::model::{Scope, State};
use crate::shared::conversation::Conversation;
use crate::shared::items::model::{created_at_of, id_of, sequence_of};
use althar_contract::CoordinatorSnapshot;

/// What drafting is at, from what is written so far.
// kit: coordinator/LaunchPhase once the kit is the model's to name
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchPhase {
    Writing,
    Sizing,
    Lead,
    Review,
    End,
}

/// What drafting is at, from what is written so far.
pub fn phase_of(draft: &Draft) -> LaunchPhase {
    if !draft.brief {
        return LaunchPhase::Writing;
    }
    if !draft.planning && !draft.planned {
        return LaunchPhase::Sizing;
    }
    if draft.lead.is_none() {
        return LaunchPhase::Lead;
    }
    if !draft.no_review && draft.review.is_none() && !draft.planned {
        return LaunchPhase::Review;
    }
    LaunchPhase::End
}

/// How a draft came to nothing: its task was discarded, as here as anywhere, or its plan's call failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Discarded,
    Unplanned,
}

/// How a draft ended; none while it is written. `discarding`: the person discards its task here.
pub fn ended_of(draft: &Draft, discarding: bool) -> Option<Ended> {
    // Each is said false too, while it isn't so.
    if discarding || draft.discarded == Some(true) {
        Some(Ended::Discarded)
    } else {
        (draft.unplanned == Some(true)).then_some(Ended::Unplanned)
    }
}

/// Where a draft that became a task was in the thread then: after the item last there, the thread's start where none was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub id: String,
    pub created_at: String,
}

/// The id of the stand-in for a draft's card, until its own is read.
pub const STAND_IN: &str = "drafting:";

/// The id of a draft's stand-in in the thread, by its task.
pub fn stand_in_id(task_id: &str) -> String {
    format!("{STAND_IN}{task_id}")
}

/// A card read as being drafted: no plan has come for it yet, and it wasn't discarded.
pub fn being_drafted(card: &TaskCard) -> bool {
    card.phase == althar_contract::TaskPhase::Drafting
        && card.unplanned.is_none()
        && card.discarded.is_none()
}

/// A card read as being drafted, with no live draft to fill it (a window opened in the middle of the coordinator's turn,
/// before it hears the draft): it says it is being drafted, and holds as the live one does, by its task.
pub fn draft_of_card(card: &TaskCard) -> Draft {
    Draft {
        key: format!("task:{}", card.task_id),
        title: Some(card.title.clone()),
        brief: true,
        task_id: Some(card.task_id.clone()),
        slug: Some(card.slug.clone()),
        planning: false,
        lead: None,
        review: None,
        no_review: false,
        preset: None,
        planned: false,
        held: false,
        ..Draft::default()
    }
}

/// A card being drafted, as the thread has one until its own is read.
fn stand_in(draft: &Draft, before: Option<&ThreadItem>) -> Option<ThreadItem> {
    let task_id = draft.task_id.as_deref()?;
    serde_json::from_value(json!({
        "id": stand_in_id(task_id),
        "sequence": before.map_or(0., sequence_of),
        "createdAt": before.map_or("1970-01-01T00:00:00.000Z", created_at_of),
        "agentId": null,
        "kind": "task",
        "content": {
            "taskId": task_id, "threadId": "", "slug": draft.slug, "title": draft.title, "phase": "drafting",
            "kind": "change", "plan": null, "issue": null, "change": null, "step": null, "summary": null,
            "lead": null, "leadModel": null, "leadEffort": null, "branch": null, "startedAt": null,
            "waits": null, "queued": null,
        },
    }))
    .ok()
}

fn stands_in(item: &ThreadItem) -> bool {
    id_of(item).starts_with(STAND_IN)
}

/// The drafts on a thread, as they are placed in it.
#[derive(Clone, Default)]
pub struct Placed {
    /// The thread with a stand-in for each draft that is a task, its card not read yet, where it will be.
    pub items: Rc<Vec<ThreadItem>>,
    /// Those not yet a task: after the thread.
    pub shown: Vec<Draft>,
    drafts: Vec<Draft>,
    /// The tasks whose cards aren't read yet.
    standing: HashSet<String>,
    /// The drafts that fill a card read before the window heard which of them became its task, by the task.
    unheard: HashMap<String, Draft>,
}

impl Placed {
    /// The draft that fills a card's place, until its plan is in: the live one, or, read as being drafted with nothing
    /// live to fill it, one that says so.
    pub fn in_place(&self, card: &TaskCard) -> Option<Draft> {
        let live = self
            .drafts
            .iter()
            .find(|draft| draft.task_id.as_ref() == Some(&card.task_id));
        if let Some(live) = live {
            return (!live.planned || self.standing.contains(&card.task_id)).then(|| live.clone());
        }
        being_drafted(card).then(|| {
            self.unheard
                .get(&card.task_id)
                .cloned()
                .unwrap_or_else(|| draft_of_card(card))
        })
    }
}

/// `items` with the `drafts` in them; `heard` is where each that became a task was in the thread then.
pub fn place(
    items: &Rc<Vec<ThreadItem>>,
    drafts: &[Draft],
    heard: &mut HashMap<String, Option<Anchor>>,
) -> Placed {
    let cards: Vec<&TaskCard> = items
        .iter()
        .filter(|item| !stands_in(item))
        .filter_map(|item| match item {
            ThreadItem::TaskItem(item) => Some(&item.content),
            _ => None,
        })
        .collect();
    let waiting: Vec<&Draft> = drafts
        .iter()
        .filter(|draft| {
            draft
                .task_id
                .as_ref()
                .is_some_and(|task| !cards.iter().any(|card| card.task_id == *task))
        })
        .collect();
    for task in waiting.iter().filter_map(|draft| draft.task_id.clone()) {
        heard.entry(task).or_insert_with(|| {
            items.last().map(|last| Anchor {
                id: id_of(last).to_owned(),
                created_at: created_at_of(last).to_owned(),
            })
        });
    }
    // A card read as being drafted before the window hears which draft became its task: the draft of its title still
    // waiting for a task fills it, as the runtime matches them, rather than showing again after the thread.
    let mut unheard: HashMap<String, Draft> = HashMap::new();
    let mut filling: HashSet<String> = HashSet::new();
    for card in cards.iter().filter(|card| being_drafted(card)) {
        if drafts
            .iter()
            .any(|draft| draft.task_id.as_ref() == Some(&card.task_id))
        {
            continue;
        }
        let draft = drafts.iter().find(|one| {
            one.task_id.is_none()
                && one.title.as_ref() == Some(&card.title)
                && !filling.contains(&one.key)
        });
        if let Some(draft) = draft {
            filling.insert(draft.key.clone());
            unheard.insert(card.task_id.clone(), draft.clone());
        }
    }
    let placed = if waiting.is_empty() {
        items.clone()
    } else {
        let mut out = items.to_vec();
        for draft in &waiting {
            let anchor = draft
                .task_id
                .as_ref()
                .and_then(|task| heard.get(task).cloned().flatten());
            // Its item, or, where that went (a message the runtime has under its own id now), the last before it.
            let mut at = anchor.map_or(0, |anchor| {
                out.iter()
                    .position(|item| id_of(item) == anchor.id)
                    .or_else(|| {
                        out.iter().rposition(|item| {
                            !stands_in(item) && *created_at_of(item) <= *anchor.created_at
                        })
                    })
                    .map_or(0, |at| at + 1)
            });
            while out.get(at).is_some_and(stands_in) {
                at += 1;
            }
            let before = at.checked_sub(1).and_then(|at| out.get(at));
            if let Some(item) = stand_in(draft, before) {
                out.insert(at, item);
            }
        }
        Rc::new(out)
    };
    Placed {
        items: placed,
        shown: drafts
            .iter()
            .filter(|draft| draft.task_id.is_none() && !filling.contains(&draft.key))
            .cloned()
            .collect(),
        drafts: drafts.to_vec(),
        standing: waiting
            .iter()
            .filter_map(|draft| draft.task_id.clone())
            .collect(),
        unheard,
    }
}

/// The drafts as last placed: in which items, and in which drafts of those heard.
type Kept = Option<(Rc<Vec<ThreadItem>>, u64, Rc<Placed>)>;

/// The tasks the coordinator is drafting on a thread now, as far as it has written them, heard only while the thread
/// shows, and Hold for them. Clones are the same.
#[derive(Clone)]
pub struct Drafting(Rc<Inner>);

struct Inner {
    workspace: Rc<Workspace>,
    conversation: Conversation<CoordinatorSnapshot>,
    thread_id: String,
    /// The drafts, and how many times they moved.
    drafts: Rc<RefCell<(Vec<Draft>, u64)>>,
    /// Whether its screen shows.
    shown: Rc<Cell<bool>>,
    /// The drafts held here, by key.
    pressed: State<HashSet<String>>,
    heard: RefCell<HashMap<String, Option<Anchor>>>,
    placed: RefCell<Kept>,
    _live: Hearing,
    rewatched: u64,
    scope: Scope,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.workspace.feed().unrewatched(self.rewatched);
    }
}

/// Lets go of the drafts heard; whether there were any.
fn forget(drafts: &RefCell<(Vec<Draft>, u64)>) -> bool {
    let mut drafts = drafts.borrow_mut();
    if drafts.0.is_empty() {
        return false;
    }
    *drafts = (Vec::new(), drafts.1 + 1);
    true
}

impl Drafting {
    pub fn new(
        workspace: Rc<Workspace>,
        thread_id: &str,
        conversation: Conversation<CoordinatorSnapshot>,
        scope: &Scope,
    ) -> Drafting {
        let drafts: Rc<RefCell<(Vec<Draft>, u64)>> = Rc::default();
        let shown = Rc::new(Cell::new(false));
        let live = {
            let (drafts, scope, thread) = (drafts.clone(), scope.clone(), thread_id.to_owned());
            let shown = shown.clone();
            workspace.live().listen(move |event| {
                if shown.get()
                    && let HeardLiveLaneEvent::Drafting(event) = event
                    && event.thread_id == thread
                {
                    let version = drafts.borrow().1 + 1;
                    *drafts.borrow_mut() = (event.drafts.clone(), version);
                    scope.changed();
                }
            })
        };
        let rewatched = {
            let (drafts, scope) = (drafts.clone(), scope.clone());
            workspace.feed().rewatched(move || {
                if forget(&drafts) {
                    scope.changed();
                }
            })
        };
        Drafting(Rc::new(Inner {
            workspace,
            conversation,
            thread_id: thread_id.to_owned(),
            drafts,
            shown,
            pressed: State::new(HashSet::new(), scope),
            heard: RefCell::default(),
            placed: RefCell::default(),
            _live: live,
            rewatched,
            scope: scope.clone(),
        }))
    }

    /// It shows, or no longer does. Hidden it hears nothing, and lets go of what it heard, as it misses the rest.
    pub fn set_shown(&self, shown: bool) {
        self.0.shown.set(shown);
        if !shown {
            forget(&self.0.drafts);
        }
    }

    /// The thread's items with its drafts in them.
    pub fn placed(&self, items: &Rc<Vec<ThreadItem>>) -> Rc<Placed> {
        let drafts = self.0.drafts.borrow();
        if let Some((of, version, placed)) = self.0.placed.borrow().as_ref()
            && Rc::ptr_eq(of, items)
            && *version == drafts.1
        {
            return placed.clone();
        }
        let placed = Rc::new(place(items, &drafts.0, &mut self.0.heard.borrow_mut()));
        *self.0.placed.borrow_mut() = Some((items.clone(), drafts.1, placed.clone()));
        placed
    }

    pub fn held(&self, draft: &Draft) -> bool {
        draft.held || self.0.pressed.get().contains(&draft.key)
    }

    /// Holds a draft, which makes its plan held as it comes, whether this screen is still open then or not: held from the
    /// press, and as the runtime has it where it is turned down.
    pub fn hold(&self, draft: &Draft) {
        let key = draft.key.clone();
        self.0.pressed.update(|pressed| {
            pressed.insert(key.clone());
        });
        // With its task, where it is one: the runtime may have heard its turn end, and let its draft go, before this comes.
        let payload = HoldDraftPayload {
            command_id: althar_client::command_id(),
            key: key.clone(),
            task_id: draft.task_id.clone(),
            thread_id: self.0.thread_id.clone(),
            ..HoldDraftPayload::default()
        };
        let sent = self.0.workspace.calls().call::<calls::HoldDraft>(payload);
        let drafting = self.clone();
        self.0.scope.detach(async move {
            if let Err(failed) = sent.await {
                drafting.0.conversation.fail(&failed);
                drafting.0.pressed.update(|pressed| {
                    pressed.remove(&key);
                });
            }
        });
    }
}
