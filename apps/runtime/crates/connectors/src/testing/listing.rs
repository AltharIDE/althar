//! The fake's list of changes, as a host lists and narrows them.

use std::collections::HashMap;

use althar_kit::js::is_space;

use super::FakeService;
use super::state::{State, number_of};
use crate::errors::{ConnectorFailed, Reason};
use crate::model::{
    ChangeList, ChangeQuery, ChangeRequest, CheckState, ChecksOverall, ListedChange, ListedState,
    Repository, ReviewDecision, Verdict, no_listing,
};

impl FakeService {
    pub(super) async fn list_changes(
        &self,
        repository: &Repository,
        query: &ChangeQuery,
    ) -> Result<ChangeList, ConnectorFailed> {
        self.called("listChanges").await?;
        if !self.options.lists {
            return Err(no_listing(self.product, self.change_words(), None));
        }
        if let Some(scope) = &self.options.list_lacks {
            return Err(ConnectorFailed {
                status: Some(403),
                scope: Some(scope.clone()),
                ..self.failed(Reason::Forbidden, "Resource not accessible by token")
            });
        }
        let mut state = self.lock();
        let state = &mut *state;
        let changes = state.changes.clone().into_iter();
        let mut newest: Vec<ChangeRequest> = changes
            .filter(|change| {
                let wanted = query.state;
                let stands = wanted == ListedState::All || change.state.as_str() == wanted.as_str();
                stands && state.about(number_of(change.number)).repository == repository.id
            })
            .collect();
        newest.sort_by(|a, b| {
            let newer = b.updated_at.cmp(&a.updated_at);
            newer.then(b.number.0.total_cmp(&a.number.0))
        });
        let all = newest.len();
        newest.truncate(self.options.list_reads.unwrap_or(all));
        let read = newest.len();
        let mut found = newest;
        found.retain(|change| self.is_asked_for(state, change, query));
        let more = found.len() > query.limit || read < all;
        found.truncate(query.limit);
        let listed = found.into_iter().map(|change| self.listed(state, change));
        Ok(ChangeList {
            changes: listed.collect(),
            more,
        })
    }

    fn is_asked_for(&self, state: &mut State, change: &ChangeRequest, query: &ChangeQuery) -> bool {
        let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        let by = |wanted: &String| {
            let author = change.author.as_ref();
            author.is_some_and(|author| same(&author.login, wanted))
        };
        let title = change.title.to_lowercase();
        let words = query.text.as_deref().unwrap_or_default().to_lowercase();
        let asked = &state.about(number_of(change.number)).asked;
        query.author.as_ref().is_none_or(by)
            && words.split(is_space).all(|word| title.contains(word))
            && (query.review_requested != Some(true) || asked.contains(&self.account.login))
            && query.draft.is_none_or(|draft| change.draft == draft)
            && query
                .updated_until
                .as_ref()
                .is_none_or(|until| change.updated_at <= *until)
    }

    fn listed(&self, state: &mut State, change: ChangeRequest) -> ListedChange {
        let head = self.head_now(&change);
        let said = head.and_then(|head| state.standing.get(&head).copied());
        let conflicts = self.conflicts(state, &change);
        let about = state.about(number_of(change.number));
        let fork = about.fork.as_ref().and_then(|fork| fork.first());
        // Each reviewer's latest verdict: a request for changes holds over an approval.
        let latest: HashMap<&str, Verdict> = about
            .reviews
            .iter()
            .map(|review| (review.author.login.as_str(), review.verdict))
            .collect();
        let any = |verdict: Verdict| latest.values().any(|one| *one == verdict);
        let decision = if any(Verdict::ChangesRequested) {
            Some(ReviewDecision::ChangesRequested)
        } else if any(Verdict::Approved) {
            Some(ReviewDecision::Approved)
        } else {
            None
        };
        ListedChange {
            fork_owner: fork.filter(|owner| !owner.is_empty()).cloned(),
            review_decision: about.decided.unwrap_or(decision),
            ended_at: about.ended_at.clone(),
            checks: said.or_else(|| overall(about.checks.iter().map(|check| check.state))),
            change: ChangeRequest {
                body: String::new(),
                conflicts,
                ..change
            },
        }
    }
}

/// How checks stand together; none where there are none.
fn overall(checks: impl Iterator<Item = CheckState>) -> Option<ChecksOverall> {
    checks.fold(None, |so_far, state| {
        let one = match state {
            CheckState::Failed => ChecksOverall::Failed,
            CheckState::Queued | CheckState::Running => ChecksOverall::Running,
            _ => ChecksOverall::Passed,
        };
        Some(match (so_far, one) {
            (Some(ChecksOverall::Failed), _) | (_, ChecksOverall::Failed) => ChecksOverall::Failed,
            (Some(ChecksOverall::Running), _) => ChecksOverall::Running,
            (_, one) => one,
        })
    })
}
