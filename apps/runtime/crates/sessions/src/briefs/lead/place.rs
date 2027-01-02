//! How a lead's brief opens, and where the task's worktrees are.

use std::collections::BTreeSet;

use super::read::Other;
use crate::briefs::parts::{listed, role, short};
use crate::state::thread::{TaskRepository, TaskThread, Why};

/// Who it is, and how it came to the task.
pub fn opens(thread: &TaskThread, why: &Why, local: bool) -> String {
    let several = thread.repositories.len() > 1;
    let folders = match (local, several) {
        (true, true) => "checkouts",
        (true, false) => "checkout",
        (false, true) => "worktrees",
        (false, false) => "worktree",
    };
    match why {
        Why::Start | Why::Compaction if several => {
            let place = if local {
                "in the person's own checkout of it"
            } else {
                "in a git worktree of its own"
            };
            format!(
                "You are working on a task across several repositories, each {place}. Althar keeps its record \
                and answers your permission requests."
            )
        }
        Why::Start | Why::Compaction => {
            let place = if local {
                "in the person's own checkout of its repository"
            } else {
                "in a git worktree of its own"
            };
            format!(
                "You are working on a task {place}. Althar keeps its record and answers your permission \
                requests."
            )
        }
        Why::Handover { lost } => {
            let (which, why) = if *lost {
                ("same", "because that session was lost")
            } else {
                ("new", "because its folder moved")
            };
            format!(
                "You are carrying on a task an earlier session of yours worked on, in the {which} {folders}: \
                Althar started you afresh {why}. Its record so far is below."
            )
        }
        Why::Takeover { from } => {
            let from = from
                .as_ref()
                .map_or_else(String::new, |from| format!(" from {from}"));
            format!(
                "You are taking over a task{from}, in the same {folders}. Its record so far is below."
            )
        }
    }
}

/// Where a repository is, and what its branch started from and goes into.
fn place_of(repository: &TaskRepository) -> String {
    let TaskRepository {
        worktree,
        branch,
        base_ref,
        default_branch,
        ..
    } = repository;
    let branch = if repository.branched {
        format!("on the branch {branch}, which started from")
    } else {
        "with no branch yet, at".to_owned()
    };
    let at = (repository.base_commit.as_deref())
        .map_or_else(String::new, |commit| format!(" at {}", short(commit)));
    let toward = (repository.toward.as_ref())
        .map_or_else(String::new, |toward| format!(". Its work goes into {toward}, not {default_branch}: its pull request goes there, and {toward} is \
            what you bring in to keep it current"));
    let within = (repository.within.as_ref())
        .map_or_else(String::new, |within| format!(". The project is its folder {within}: start there, and change the rest of the repository where \
            the task needs it"));
    format!("{worktree}, {branch} {base_ref}{at}{toward}{within}")
}

/// The branch its work goes into, in words: the default branch, or the one it works toward (ADR-093).
pub fn into_words(thread: &TaskThread) -> String {
    let towards: BTreeSet<&String> = (thread.repositories.iter())
        .filter_map(|repository| repository.toward.as_ref())
        .collect();
    match towards.first() {
        None => "the default branch".to_owned(),
        Some(only) if towards.len() == 1 => (*only).clone(),
        Some(_) => "the branch it goes into".to_owned(),
    }
}

/// Where the task's repositories are: several changes (a task is a conversation plus parts), each its own worktree and
/// branch, named, side by side; several repositories; or its one.
pub fn its_place(thread: &TaskThread, local: bool) -> String {
    let (cwd, repositories) = (&thread.cwd, thread.repositories.as_slice());
    // More than one change of its own: some repository has more than one worktree.
    if repositories
        .iter()
        .any(|repository| repository.change.is_some())
    {
        let names: BTreeSet<&String> = repositories.iter().map(|one| &one.name).collect();
        let list = listed(repositories, |repository| {
            let change = repository.change.as_ref().unwrap_or(&thread.asked.title);
            let of = if names.len() > 1 {
                format!(" ({})", role(repository))
            } else {
                String::new()
            };
            format!("- {change}{of}: {}.", place_of(repository))
        });
        return format!(
            "It holds several changes, each one line of work with its own branch, worktree and pull request, \
            which ships and is reviewed on its own. They are side by side in {cwd}; commit each change's work \
            in its own folder, and say which change a commit went to:\n{list}\nWhat the person says is for \
            the task, not one change: work out which change it is about, as you would in a conversation. \
            Start another change with start_change where work should be reviewed or merged apart, or go \
            elsewhere."
        );
    }
    if repositories.len() > 1 {
        let list = listed(repositories, |repository| {
            format!("- {}: {}.", role(repository), place_of(repository))
        });
        return format!(
            "Its repositories are side by side in {cwd}, each with its own branch and history; commit in each \
            one you change:\n{list}"
        );
    }
    let kind = if local { "checkout" } else { "worktree" };
    let place = repositories.first().map_or_else(
        || thread.worktree.clone(),
        |only| format!("{}. The repository is {}", place_of(only), role(only)),
    );
    format!("The {kind} is {place}.")
}

/// The project's other repositories, where it has any.
pub fn others_words(others: &[Other]) -> Option<String> {
    let list: Vec<String> = (others.iter())
        .map(|other| format!("{}, at {}", other.name, other.path))
        .collect();
    (!list.is_empty()).then(|| format!("The project's other repositories, to read but not change (they are the person's own checkouts, on \
        whatever branch they left them): {}.", list.join("; ")))
}
