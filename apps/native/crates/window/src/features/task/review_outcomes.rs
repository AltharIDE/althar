//! What became of each review's findings, for its line in the task's thread ("2 fixed, 1 declined"): read from what the
//! reviews found, as the Changes view reads them, one review at a time, and again each time a step reports, as settling a
//! review changes them (the renderer's `thread/reviewOutcomes.ts`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use althar_client::reads::Watch;
use althar_client::{Read, ReadKey, Workspace};
use althar_contract::{
    GetTaskFindingsPayload, HomeEventStepResultStep, TaskFindingState, TaskFindings, ThreadItem,
    calls,
};
use althar_words::words;

use crate::model::Scope;

/// A review's findings, settled, in words: none until the lead has settled one, then what became of each, and what is left
/// open.
pub fn outcome_of(states: &[TaskFindingState]) -> Option<String> {
    let text = &words().app.task.review_outcomes;
    let count = |of: TaskFindingState| states.iter().filter(|state| **state == of).count() as f64;
    let (fixed, declined, open) = (
        count(TaskFindingState::Fixed),
        count(TaskFindingState::SetAside),
        count(TaskFindingState::Open),
    );
    if fixed + declined == 0. {
        return None;
    }
    let said: Vec<String> = [
        (fixed > 0.).then(|| text.fixed(fixed)),
        (declined > 0.).then(|| text.declined(declined)),
        (open > 0.).then(|| text.open(open)),
    ]
    .into_iter()
    .flatten()
    .collect();
    Some(text.all(&said.iter().map(String::as_str).collect::<Vec<_>>()))
}

/// The reviews in a task's thread that found something, by their report: whose findings may have been settled.
pub fn reviews_in(items: &[ThreadItem]) -> Vec<String> {
    items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::StepResultItem(report)
                if report.content.step == HomeEventStepResultStep::Review
                    && !report.content.findings.is_empty() =>
            {
                Some(report.id.clone())
            }
            _ => None,
        })
        .collect()
}

/// What the latest report in a task's thread is: what became of its reviews' findings is read again when it changes.
pub fn latest_report(items: &[ThreadItem]) -> &str {
    let latest = items.iter().rev().find_map(|item| match item {
        ThreadItem::StepResultItem(report) => Some(report.id.as_str()),
        _ => None,
    });
    latest.unwrap_or_default()
}

struct One {
    moved: String,
    watch: Watch<TaskFindings>,
    /// What it said last, which stands while it is read again.
    said: Option<String>,
}

/// Clones are the same.
#[derive(Clone)]
pub struct ReviewOutcomes {
    workspace: Rc<Workspace>,
    scope: Scope,
    read: Rc<RefCell<HashMap<String, One>>>,
}

impl ReviewOutcomes {
    pub fn new(workspace: Rc<Workspace>, scope: &Scope) -> ReviewOutcomes {
        ReviewOutcomes {
            workspace,
            scope: scope.clone(),
            read: Rc::default(),
        }
    }

    /// Reads those of a task's thread as it stands now.
    pub fn look(&self, task_id: &str, items: &[ThreadItem]) {
        let moved = latest_report(items);
        for review in reviews_in(items) {
            let known = self.read.borrow();
            if known.get(&review).is_some_and(|one| one.moved == moved) {
                continue;
            }
            drop(known);
            let said = self.of(&review);
            let read = Read::call::<calls::GetTaskFindings>(
                ReadKey::new("review-outcome")
                    .and(task_id)
                    .and(&review)
                    .and(moved),
                GetTaskFindingsPayload {
                    task_id: task_id.to_owned(),
                    review: Some(review.clone()),
                    ..Default::default()
                },
            );
            let told = self.scope.clone();
            let watch = self
                .workspace
                .reads()
                .watch(&read, true, move || told.changed());
            let one = One {
                moved: moved.to_owned(),
                watch,
                said,
            };
            self.read.borrow_mut().insert(review, one);
        }
    }

    /// What became of a review's findings, in words, by its report.
    pub fn of(&self, review: &str) -> Option<String> {
        let read = self.read.borrow();
        let one = read.get(review)?;
        let Some(found) = one.watch.data() else {
            return one.said.clone();
        };
        let its: Vec<TaskFindingState> = found
            .findings
            .iter()
            .filter(|finding| Some(&finding.review) == found.review.as_ref())
            .map(|finding| finding.state)
            .collect();
        outcome_of(&its)
    }
}

#[cfg(test)]
mod tests {
    use super::outcome_of;
    use althar_contract::TaskFindingState::{Fixed, Open, SetAside};

    #[test]
    fn says_nothing_until_one_is_settled_then_what_became_of_each() {
        assert_eq!(outcome_of(&[]), None);
        assert_eq!(outcome_of(&[Open, Open]), None);
        let said = outcome_of(&[Fixed, Fixed, SetAside, Open]).expect("words");
        assert!(said.contains("2 fixed"), "{said}");
        assert!(said.contains("1 declined"), "{said}");
        assert!(said.contains("1 open"), "{said}");
        assert_eq!(outcome_of(&[Fixed]).as_deref(), Some("1 fixed"));
    }
}
