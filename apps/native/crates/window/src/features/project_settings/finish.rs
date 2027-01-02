//! What a project's tasks end with, as the runtime works it out (the renderer's `finishOf`, `TasksSection.tsx`).

use althar_contract::{ConnectionSummaryState, ProjectRepository, TaskEnd};

/// What a task ends with, or why no pull request is opened for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finish {
    End(TaskEnd),
    /// Its repositories' host isn't connected.
    Unconnected {
        host: String,
    },
    /// Its repositories' host isn't one Althar knows.
    Unknown,
}

/// The person's choice where a repository is on a host Althar knows; with none made, a draft where Althar is signed in to
/// one; else the task stays on its branch.
pub fn finish_of(end: Option<TaskEnd>, repositories: &[ProjectRepository]) -> Finish {
    // Kept on this computer, or its branch pushed alone, it needs no host.
    if let Some(end @ (TaskEnd::None | TaskEnd::Here)) = end {
        return Finish::End(end);
    }
    let mut known = repositories
        .iter()
        .filter_map(|one| one.host.as_ref())
        .filter(|host| host.product.is_some());
    let Some(first) = known.clone().next() else {
        return Finish::Unknown;
    };
    let ready = known.any(|host| {
        host.account
            .as_ref()
            .is_some_and(|account| account.state == ConnectionSummaryState::Ready)
    });
    if end.is_some() || ready {
        return Finish::End(end.unwrap_or(TaskEnd::Draft));
    }
    Finish::Unconnected {
        host: first.name.clone(),
    }
}
