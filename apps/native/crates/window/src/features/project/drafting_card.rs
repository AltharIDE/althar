//! A task's card while the coordinator drafts it (`useDrafts`; the renderer's `features/project/DraftingCard.tsx`): the
//! plan card's own, filling in as the draft is written, from the moment it begins, rather than the whole card after a
//! long wait. Hold is its one action: a draft held here comes as a held plan. The thread's card takes its place once the
//! plan is in. Where its plan's call failed it says it has no plan, still, offering to plan or discard it; discarded,
//! from here or anywhere, it says so.
//!
//! The component (`DraftingCard`) and the hook `useDraftingCards` are the view model's and the view's. The hook, for its
//! author, keeps `pressed` (the keys of the drafts held here, taken back where the hold is refused) and `heard` (for each
//! draft that became a task whose card isn't read yet, the item last in the thread when the window heard it, [`Anchor`]);
//! it makes `shown` (the drafts not yet a task, but those a card read as being drafted before the draft was heard to be
//! its task fills), `placed` (the thread with a stand-in, [`stand_in_id`], after each anchor), `inPlace(card)` (the live
//! draft where its plan isn't in, or one read from a card [`draft_of_card`]), `held(draft)` and `hold(draft)`, which calls
//! the runtime's hold (`onHold(threadId, key, taskId?)`).

use althar_contract::{Draft, TaskCard};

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
