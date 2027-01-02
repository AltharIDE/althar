//! The issues a task came from, on any trackers, and the ones its lead drafted that wait to be filed.

use althar_contract::{
    IssueDraftState, TaskEnd, TaskIssue, TaskIssuePriority, TaskKind, ThreadItem,
    ThreadSnapshotTask,
};

/// Each issue it came from: from a runtime before, its one issue.
pub fn issues_of(task: &ThreadSnapshotTask) -> Vec<TaskIssue> {
    if let Some(issues) = &task.from_issues {
        return issues.clone();
    }
    let one = task.issue.as_ref().map(|issue| TaskIssue {
        container: issue.container.clone(),
        key: issue.key.clone(),
        link: None,
        part_of: task.issue_part_of,
        priority: issue.priority.as_ref().map(|priority| TaskIssuePriority {
            level: priority.level.clone(),
            name: priority.name.clone(),
            extra: Default::default(),
        }),
        product: issue.product,
        r#ref: issue.r#ref.clone(),
        status: issue.status.clone(),
        title: issue.title.clone(),
        url: issue.url.clone(),
        extra: Default::default(),
    });
    one.into_iter().collect()
}

/// Whether its work ends in a merge, which closes its issue or leaves it open: a task that ends with its branch alone merges
/// nothing, unless a pull request is open for it already.
pub fn merges(task: &ThreadSnapshotTask) -> bool {
    !matches!(task.state.as_str(), "done" | "abandoned")
        && !matches!(task.kind, Some(TaskKind::Plain | TaskKind::Review))
        && (task.end != Some(TaskEnd::None)
            || task
                .changes
                .iter()
                .any(|change| change.state.as_str() == "open"))
}

/// An issue its lead drafted, as its card shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct WaitingIssue {
    pub draft_id: String,
    pub revision: Option<i64>,
    pub title: String,
}

/// The issues its lead drafted that wait to be filed, oldest first: one press files them all.
pub fn waiting_issues(items: &[ThreadItem]) -> Vec<WaitingIssue> {
    items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::IssueDraftItem(item) if item.content.state == IssueDraftState::Pending => {
                Some(WaitingIssue {
                    draft_id: item.content.draft_id.clone(),
                    revision: item.content.revision,
                    title: item.content.title.clone(),
                })
            }
            _ => None,
        })
        .collect()
}
