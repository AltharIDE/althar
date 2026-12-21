//! A task that waits for other tasks (`shared/tasks/blockers.ts`): its plan starts by itself once they've all merged,
//! and waits on the person once one of them is abandoned. Its row in Up next, its header and its plan card say so in
//! the same words: "Starts when Pairing merges"; "Pairing was abandoned".

use althar_contract::{BlockerStanding, TaskBlocker, TaskPhase};
use althar_words::words;

/// The kit's standing of a blocker (`BlockerStands`).
// kit: foundations/BlockerStands once althar_kit is a dependency of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockerStands {
    Planned,
    Working,
    Stuck,
    Review,
    Merged,
    Abandoned,
}

/// What of a card says what it waits for.
#[derive(Clone, Copy, Debug)]
pub struct Waiting<'a> {
    pub phase: Option<TaskPhase>,
    pub waits_for: Option<&'a [TaskBlocker]>,
}

/// The tasks it still waits for: not merged. Empty once it has started, or where it waits for none.
pub fn open_blockers<'a>(task: Waiting<'a>) -> Vec<&'a TaskBlocker> {
    match task.phase {
        Some(TaskPhase::Planned | TaskPhase::Held) => task
            .waits_for
            .unwrap_or(&[])
            .iter()
            .filter(|one| one.stands != BlockerStanding::Merged)
            .collect(),
        _ => Vec::new(),
    }
}

/// The first it waits for that was abandoned: it then waits on the person.
pub fn abandoned_blocker<'a>(task: Waiting<'a>) -> Option<&'a TaskBlocker> {
    open_blockers(task)
        .into_iter()
        .find(|one| one.stands == BlockerStanding::Abandoned)
}

/// The kit's standing, from the runtime's.
pub fn stands_of(stands: BlockerStanding) -> BlockerStands {
    match stands {
        BlockerStanding::Planned => BlockerStands::Planned,
        BlockerStanding::Working => BlockerStands::Working,
        BlockerStanding::Stuck => BlockerStands::Stuck,
        BlockerStanding::Review => BlockerStands::Review,
        BlockerStanding::Merged => BlockerStands::Merged,
        BlockerStanding::Abandoned => BlockerStands::Abandoned,
    }
}

/// What it waits for, in a line: its row's reason in Up next and its header's words; none where it waits for no task.
pub fn blocker_words(task: Waiting<'_>) -> Option<String> {
    let text = words().app.shared.blockers;
    let open = open_blockers(task);
    if open.is_empty() {
        return None;
    }
    if let Some(gone) = open
        .iter()
        .find(|one| one.stands == BlockerStanding::Abandoned)
    {
        return Some(text.abandoned(&gone.title));
    }
    let titles: Vec<&str> = open.iter().map(|one| one.title.as_str()).collect();
    let when = text.starts_when(&titles);
    Some(if task.phase == Some(TaskPhase::Held) {
        text.held(&when)
    } else {
        when
    })
}
