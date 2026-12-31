//! The fake's changes as a host answers for them: found, opened, read, edited, closed, and brought up to date.

use super::FakeService;
use super::state::{BroughtUp, State, number_of};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{
    BranchUpdate, ChangeEdit, ChangeRequest, ChangeState, NewChange, Person, Product, Repository,
    merged_for_good, no_reopen, not_open, still_open,
};

impl FakeService {
    /// Where a change's branch is, as the host reads it now.
    pub(super) fn head_now(&self, change: &ChangeRequest) -> Option<String> {
        let read = self.options.head_of.as_ref();
        let read = read.and_then(|head_of| head_of(number_of(change.number)));
        read.or_else(|| change.head_sha.clone())
    }

    /// Puts each open change where its branch was pushed since the last call, with no checks on it yet, as on a real host.
    pub(super) fn see_pushes(&self, state: &mut State) {
        let (Some(branch_at), Some(push_url)) = (&self.options.branch_at, &self.options.push_url)
        else {
            return;
        };
        let open = state
            .changes
            .iter()
            .filter(|change| change.state == ChangeState::Open);
        let open: Vec<_> = open
            .map(|change| {
                (
                    number_of(change.number),
                    change.source.clone(),
                    change.head_sha.clone(),
                )
            })
            .collect();
        for (number, source, head) in open {
            let about = state.about(number);
            let own = format!("head-{number}");
            let its = head.as_deref() == Some(&own) || head.is_some() && head == about.pushed_at;
            let (fork, repository) = (about.fork.clone(), about.repository.clone());
            let path = fork.or_else(|| state.repositories.path_of(&repository));
            let Some(path) = path.filter(|path| its && !path.is_empty()) else {
                continue;
            };
            let Some(pushed) = branch_at(&push_url(&path), &source) else {
                continue;
            };
            let about = state.about(number);
            let was = about.pushed_at.replace(pushed.clone());
            if was.is_some_and(|was| was != pushed) {
                about.checks.clear();
            }
            let change = (state.changes.iter_mut()).find(|one| number_of(one.number) == number);
            if let Some(change) = change {
                change.head_sha = Some(pushed);
            }
        }
    }

    /// A change a call is on.
    pub(super) fn here(
        &self,
        state: &State,
        number: u64,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        let found = state.numbered(number).cloned();
        found.ok_or_else(|| self.missing(format!("change {number}")))
    }

    /// Whether an open change conflicts, as far as the host says.
    pub(super) fn conflicts(&self, state: &mut State, change: &ChangeRequest) -> Option<bool> {
        if change.state != ChangeState::Open {
            return None;
        }
        let number = number_of(change.number);
        let worked_out = self.options.conflicts_of.as_ref();
        let worked_out = worked_out.and_then(|conflicts_of| conflicts_of(number));
        worked_out.or(state.about(number).conflicting)
    }

    pub(super) async fn find_change(
        &self,
        repository: &Repository,
        source: &str,
        from: Option<&Repository>,
    ) -> Result<Option<ChangeRequest>, ConnectorFailed> {
        self.called("findChange").await?;
        let open = self.lock().open_from(repository, source, from);
        Ok(open.into_iter().next())
    }

    pub(super) async fn find_changes(
        &self,
        repository: &Repository,
        source: &str,
        from: Option<&Repository>,
    ) -> Result<Vec<ChangeRequest>, ConnectorFailed> {
        self.called("findChanges").await?;
        Ok(self.lock().open_from(repository, source, from))
    }

    pub(super) async fn open_change(
        &self,
        repository: &Repository,
        change: &NewChange,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        self.called("openChange").await?;
        let mut state = self.lock();
        let open = state.open_from(repository, &change.source, change.from.as_ref());
        if let Some(open) = open.into_iter().next() {
            return state.answered(self.product, "openChange", open);
        }
        let number = state.changes.len() as u64 + 1;
        let read = self.options.head_of.as_ref();
        let read = read.and_then(|head_of| head_of(number));
        let opened = ChangeRequest {
            title: change.title.clone(),
            body: change.body.clone(),
            draft: change.draft,
            source: change.source.clone(),
            target: change.target.clone(),
            // As GitHub answers it: the head of the branch it was opened from, where the test says what that is, as every
            // read after does.
            head_sha: read.or_else(|| Some(format!("head-{number}"))),
            author: Some(self.me()),
            ..blank(repository, number, state.now())
        };
        state.keep_change(repository, opened);
        if let Some(from) = &change.from {
            state.about(number).fork = Some(from.path.clone());
        }
        self.see_pushes(&mut state);
        let stands = self.here(&state, number)?;
        state.answered(self.product, "openChange", stands)
    }

    pub(super) async fn change(
        &self,
        _repository: &Repository,
        number: Num,
        queue: bool,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        self.called("change").await?;
        let number = number_of(number);
        let mut state = self.lock();
        let read = state.lagged.as_ref().unwrap_or(&state.changes);
        let found = read
            .iter()
            .find(|change| number_of(change.number) == number);
        let Some(found) = found.cloned() else {
            return Err(self.missing(format!("change {number}")));
        };
        let conflicts = self.conflicts(&mut state, &found);
        let queues = state.queues;
        let about = state.about(number);
        let mut read = ChangeRequest {
            head_sha: self.head_now(&found),
            conflicts,
            ..found
        };
        if self.options.says_head {
            read.head_repository = Some(about.fork.clone());
        }
        if about.fork.is_some() {
            read.maintainer_edits = Some(about.pushable);
        }
        if queue && queues && read.state == ChangeState::Open {
            read.queued = Some(about.in_queue);
            read.left_queue = Some(about.left_queue);
            read.queue_sha = Some(about.queue_sha.clone());
            read.queue_unconfirmed = about.unconfirmed.then_some(true);
        }
        // GitLab says it on every read, Data Center when asked.
        if self.auto_merges() && (self.product == Product::GitLab || queue) {
            read.auto_merge = Some(about.auto_merging);
        }
        Ok(read)
    }

    pub(super) async fn mark_ready(
        &self,
        _repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        self.called("markReady").await?;
        let number = number_of(change.number);
        let mut state = self.lock();
        state.update(number, |change| change.draft = false);
        self.here(&state, number)
    }

    /// As GitHub: one merged or closed already stays as it is.
    pub(super) async fn close_change(
        &self,
        _repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        self.called("closeChange").await?;
        let number = number_of(change.number);
        let mut state = self.lock();
        if self.here(&state, number)?.state == ChangeState::Open {
            state.update(number, |change| change.state = ChangeState::Closed);
        }
        self.here(&state, number)
    }

    pub(super) async fn reopen_change(
        &self,
        _repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        self.called("reopenChange").await?;
        let (product, words) = (self.product, self.change_words());
        if product == Product::BitbucketCloud {
            return Err(no_reopen(product, words, change.number));
        }
        let number = number_of(change.number);
        let mut state = self.lock();
        match self.here(&state, number)?.state {
            ChangeState::Merged => return Err(merged_for_good(product, words, change.number)),
            ChangeState::Closed => state.update(number, |change| change.state = ChangeState::Open),
            ChangeState::Open => {}
        }
        self.here(&state, number)
    }

    pub(super) async fn edit_change(
        &self,
        _repository: &Repository,
        change: &ChangeRequest,
        edit: &ChangeEdit,
    ) -> Result<ChangeRequest, ConnectorFailed> {
        self.called("editChange").await?;
        let number = number_of(change.number);
        let mut state = self.lock();
        state.update(number, |change| {
            if let Some(title) = &edit.title {
                change.title.clone_from(title);
            }
            if let Some(body) = &edit.body {
                change.body.clone_from(body);
            }
            if let Some(base) = &edit.base {
                change.target.clone_from(base);
            }
        });
        self.here(&state, number)
    }

    pub(super) async fn delete_branch(
        &self,
        _repository: &Repository,
        change: &ChangeRequest,
    ) -> Result<(), ConnectorFailed> {
        self.called("deleteBranch").await?;
        let number = number_of(change.number);
        let mut state = self.lock();
        if self.here(&state, number)?.state == ChangeState::Open {
            let words = self.change_words();
            return Err(still_open(self.product, words, change.number));
        }
        if !state.deleted.contains(&number) {
            state.deleted.push(number);
        }
        Ok(())
    }

    pub(super) async fn update_branch(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        expected_head: &str,
    ) -> Result<BranchUpdate, ConnectorFailed> {
        self.called("updateBranch").await?;
        let number = number_of(change.number);
        let mut state = self.lock();
        let now = self.here(&state, number)?;
        if now.state != ChangeState::Open {
            let words = self.change_words();
            return Err(not_open(self.product, words, change.number, now.state));
        }
        // A push since the caller read it: never merged unseen, or overwritten.
        let head = self.head_now(&now);
        if head.as_deref() != Some(expected_head) {
            return Ok(BranchUpdate::Moved { head });
        }
        // A branch from a fork is the author's: the account pushes to it only where they allowed it.
        let about = state.about(number);
        if about.fork.is_some() && !about.pushable {
            let source = &now.source;
            return Ok(BranchUpdate::NoAccess {
                reason: format!("The account may not push to {source} on the author’s fork."),
            });
        }
        let Some(behind) = about.behind.clone() else {
            // Unless a test said it fell behind, it is behind where its target moved on past what its branch has, as the
            // merge line reads it.
            let target = state.head(&repository.id, &now.target);
            if state.about(number).up_to.as_ref() == Some(&target) {
                return Ok(BranchUpdate::Current);
            }
            let made = format!("{expected_head}+{target}");
            state.about(number).up_to = Some(target);
            state.updates.push(number);
            let later = state.reads_back_later && self.product == Product::GitHub;
            state.bring_up(number, made.clone());
            return Ok(BranchUpdate::Updated {
                head: (!later).then_some(made),
            });
        };
        if behind.commits == 0 {
            return Ok(BranchUpdate::Current);
        }
        if !behind.conflicts.is_empty() {
            return Ok(BranchUpdate::Conflict {
                files: behind.conflicts,
            });
        }
        let merged = format!("merge-{number}-{}", state.brought_up.len() + 1);
        state.about(number).behind = None;
        state.bring_up(number, merged.clone());
        // GitHub merges in the background and says only that it will; the others, in a copy, know the commit they pushed.
        Ok(BranchUpdate::Updated {
            head: (self.product != Product::GitHub).then_some(merged),
        })
    }

    pub(super) async fn branch_head(
        &self,
        repository: &Repository,
        branch: &str,
    ) -> Result<String, ConnectorFailed> {
        self.called("branchHead").await?;
        Ok(self.lock().head(&repository.id, branch))
    }

    pub(super) async fn made_by(
        &self,
        _repository: &Repository,
        sha: &str,
    ) -> Result<Option<Person>, ConnectorFailed> {
        self.called("madeBy").await?;
        let maker = self.lock().makers.get(sha).cloned();
        Ok(Some(maker.unwrap_or_else(|| self.me())))
    }

    pub(super) async fn contains(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        sha: &str,
    ) -> Result<bool, ConnectorFailed> {
        self.called("contains").await?;
        let mut state = self.lock();
        let up_to = state.about(number_of(change.number)).up_to.clone();
        let history = state.history(&repository.id, &change.target);
        let has = up_to.or_else(|| history.first().cloned());
        let at = |commit: &str| history.iter().position(|one| one == commit);
        let has = has.and_then(|has| at(&has));
        Ok(at(sha).is_some_and(|at| has.is_some_and(|has| at <= has)))
    }

    /// As GitHub's alone, which merges in the background: whether a head is the merge its update made from another.
    pub(super) async fn made_from(
        &self,
        repository: &Repository,
        change: &ChangeRequest,
        from: &str,
        base: Option<&str>,
    ) -> Result<bool, ConnectorFailed> {
        self.called("madeFrom").await?;
        let head = change.head_sha.as_deref();
        let merged = head.and_then(|head| head.strip_prefix(&format!("{from}+")));
        let (Some(merged), Some(base)) = (merged, base) else {
            return Ok(merged.is_some());
        };
        // Its target's head asked for, or a later one, where the target moved on before the merge.
        let mut state = self.lock();
        let history = state.history(&repository.id, &change.target);
        let at = |commit: &str| history.iter().position(|one| one == commit);
        Ok(merged == base || at(base).is_some_and(|base| at(merged) >= Some(base)))
    }

    /// A change that is closed to calls it isn't open for: `Pull request is closed` and the like.
    pub(super) fn refused_as(&self, status: u16, message: &str) -> ConnectorFailed {
        self.failed(Reason::Rejected, message).with_status(status)
    }
}

/// A change with nothing said of it but where it is.
pub(super) fn blank(repository: &Repository, number: u64, now: String) -> ChangeRequest {
    ChangeRequest {
        id: format!("change-{number}"),
        number: Num(number as f64),
        title: String::new(),
        body: String::new(),
        url: format!("{}/pull/{number}", repository.web_url),
        state: ChangeState::Open,
        draft: false,
        source: String::new(),
        target: repository.default_branch.clone(),
        head_sha: None,
        merge_commit: None,
        author: None,
        additions: Some(Num(12.0)),
        deletions: Some(Num(3.0)),
        changed_files: Some(Num(2.0)),
        updated_at: now,
        conflicts: None,
        head_repository: None,
        maintainer_edits: None,
        queued: None,
        left_queue: None,
        queue_sha: None,
        queue_error: None,
        queue_unconfirmed: None,
        auto_merge: None,
    }
}

impl State {
    /// Keeps a new change on a repository, its branch at where its target is.
    pub(super) fn keep_change(&mut self, repository: &Repository, change: ChangeRequest) {
        let up_to = self.head(&repository.id, &change.target);
        let about = self.about(number_of(change.number));
        about.repository.clone_from(&repository.id);
        about.up_to = Some(up_to);
        self.changes.push(change);
    }

    /// Puts a change's branch at the merge that brought it up to date.
    fn bring_up(&mut self, number: u64, head: String) {
        self.update(number, |change| change.head_sha = Some(head.clone()));
        self.brought_up.push(BroughtUp { number, head });
    }
}
