//! Committed work for the first or next pull request (`shared/tasks/shipping.ts`).

/// `shipsToOpen` (contracts): a first or next pull request follows the task's ending through Ship, including its review,
/// where there is committed work.
pub fn ships_to_open(end: Option<&str>, open: bool, commits: f64) -> bool {
    matches!(end, Some("draft" | "ready")) && !open && commits > 0.0
}

/// What of a task's card says what waits to ship.
#[derive(Clone, Copy, Debug)]
pub struct Shipping<'a> {
    pub end: Option<&'a str>,
    /// Whether it has changes (pull requests) of its own.
    pub has_changes: bool,
    pub commits: f64,
    /// `unshipped.commits`, where the card says it.
    pub unshipped_commits: Option<f64>,
}

/// Committed work for the first or next pull request, sent through the task's review and ending by Ship.
pub fn commits_to_ship(task: Shipping<'_>) -> f64 {
    // unshipped counts only folders without an open pull request; a sibling's open pull request does not publish these.
    let commits = if task.has_changes {
        task.unshipped_commits.unwrap_or(0.0)
    } else {
        task.commits
    };
    if ships_to_open(task.end, false, commits) {
        commits
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_commits_only_where_the_task_ends_through_ship() {
        let task = Shipping {
            end: Some("ready"),
            has_changes: false,
            commits: 3.0,
            unshipped_commits: None,
        };
        assert_eq!(commits_to_ship(task), 3.0);
        assert_eq!(commits_to_ship(Shipping { end: None, ..task }), 0.0);
        let with = Shipping {
            has_changes: true,
            unshipped_commits: Some(2.0),
            ..task
        };
        assert_eq!(commits_to_ship(with), 2.0);
    }
}
