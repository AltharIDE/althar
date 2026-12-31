//! What a test does on the fake's changes as other people on the host, and what it reads of them afterwards.

use super::FakeService;
use super::changes::blank;
use super::options::By;
use super::state::{AskedMerge, Behind, BroughtUp, Failure, PostedOn, Uploaded, number_of};
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{
    ChangeRequest, ChangeState, Comment, LeftQueue, Review, ReviewDecision, Verdict,
};

/// A comment someone makes, as `comment_as` takes it: in a change's conversation, unless it says a line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FakeComment {
    /// The file it is on.
    pub path: Option<String>,
    /// The line of it.
    pub line: Option<Num>,
}

/// A change someone else opens, as `add_pull_request` takes it: open, by one of the repository's people, unless it says.
#[derive(Clone, Debug, Default)]
pub struct FakePullRequest {
    /// The repository's path.
    pub path: Vec<String>,
    /// Its title.
    pub title: String,
    /// Who opens it, by login.
    pub author: String,
    /// What it says.
    pub body: String,
    /// Whether its author can't write to the repository.
    pub outsider: bool,
    /// The fork it is from: empty for one that is gone.
    pub fork: Option<Vec<String>>,
    /// Its branch.
    pub source: Option<String>,
    /// Its target: the repository's default branch unless said.
    pub target: Option<String>,
    /// The commit its branch is at.
    pub head_sha: Option<String>,
    /// The commit its target is at.
    pub base_sha: Option<String>,
    /// Where it stands.
    pub state: Option<ChangeState>,
    /// The lines it adds.
    pub additions: Option<Num>,
    /// The lines it takes out.
    pub deletions: Option<Num>,
    /// The files it changes.
    pub changed_files: Option<Num>,
    /// Whether it is a draft.
    pub draft: bool,
    /// Whose review it asks for, by login.
    pub reviewers: Vec<String>,
}

/// How the next call to a method fails: when to try again for a rate limit, the HTTP status a host would give, the host's
/// words, and how many calls go through first.
#[derive(Clone, Debug, Default)]
pub struct FakeFailure {
    /// When to try again.
    pub retry_at: Option<String>,
    /// The HTTP status.
    pub status: Option<u16>,
    /// The host's words.
    pub message: Option<String>,
    /// How many calls go through first.
    pub after: u32,
    /// Whether it failed before it was sent.
    pub undone: bool,
}

impl FakeService {
    /// Someone comments on a change: in its conversation, or on a line. The account's own login is the account.
    #[track_caller]
    pub fn comment_as(
        &self,
        number: u64,
        author: &str,
        body: &str,
        on: FakeComment,
        by: By,
    ) -> Comment {
        let mut state = self.lock();
        let id = state.next_id();
        let comment = Comment {
            author: self.person(author, by.bot),
            member: !by.outsider,
            body: body.to_owned(),
            at: state.now(),
            url: Some(format!("{}#comment-{id}", state.known(number).url)),
            thread_id: on.path.is_some().then(|| id.clone()),
            path: on.path,
            line: on.line,
            id,
        };
        state.about(number).comments.push(comment.clone());
        comment
    }

    /// Its clock is at this time from now on, a second further at each thing that happens.
    pub fn clock_at(&self, iso: &str) {
        self.lock().clock_at(iso);
    }

    /// Someone reviews a change.
    pub fn review_as(
        &self,
        number: u64,
        author: &str,
        verdict: Verdict,
        body: &str,
        by: By,
    ) -> Review {
        let mut state = self.lock();
        let review = Review {
            id: state.next_id(),
            author: self.person(author, by.bot),
            member: !by.outsider,
            verdict,
            body: body.to_owned(),
            at: state.now(),
            url: None,
        };
        state.about(number).reviews.push(review.clone());
        review
    }

    /// Whether an open change conflicts with its target, as the host works it out now: reading or listing it says so, where
    /// `conflicts_of` says nothing. None is the host not saying again. Its `updated_at` stays, as GitHub's does.
    pub fn conflict(&self, number: u64, yes: Option<bool>) {
        self.lock().about(number).conflicting = yes;
    }

    /// Where a change's reviews leave it, as the host sums them up in a listing, over what `review_as`'s verdicts say; none
    /// goes back to those. Only `review_required` needs it: a verdict says the others.
    pub fn decide(&self, number: u64, decision: Option<Option<ReviewDecision>>) {
        self.lock().about(number).decided = decision;
    }

    /// Someone merges a change on the host itself.
    #[track_caller]
    pub fn merge_by_hand(&self, number: u64) {
        let mut state = self.lock();
        state.known(number);
        state.land(number);
    }

    /// Someone closes a change on the host itself.
    pub fn close(&self, number: u64) {
        let mut state = self.lock();
        state.update(number, |change| change.state = ChangeState::Closed);
    }

    /// Someone touches a change on the host in a way it says nothing of, as with a label: it was updated now.
    pub fn touch(&self, number: u64) {
        self.lock().update(number, |_| ());
    }

    /// Someone reopens a closed change on the host itself.
    pub fn reopen(&self, number: u64) {
        let mut state = self.lock();
        state.update(number, |change| change.state = ChangeState::Open);
    }

    /// Someone marks a draft ready on the host itself.
    pub fn ready_by_hand(&self, number: u64) {
        self.lock().update(number, |change| change.draft = false);
    }

    /// Someone puts a change back in draft on the host itself.
    pub fn draft_by_hand(&self, number: u64) {
        self.lock().update(number, |change| change.draft = true);
    }

    /// Reading a change answers it as it stands now, until `catch_up`, whatever happens to it meanwhile: as a host's replicas
    /// can, for a moment after it merged one.
    pub fn lag_reads(&self) {
        let mut state = self.lock();
        state.lagged = Some(state.changes.clone());
    }

    /// Reading a change answers it as it is again.
    pub fn catch_up(&self) {
        self.lock().lagged = None;
    }

    /// Merges are taken but left open, as Bitbucket answers one that takes long, until `merge_by_hand` lands it.
    pub fn land_later(&self) {
        self.lock().lands_later = true;
    }

    /// GitHub's update-branch lands after its read-back, which so says null, as GitHub's does on a host under load.
    pub fn read_back_later(&self) {
        self.lock().reads_back_later = true;
    }

    /// Target branches merge through a merge queue, as GitHub's can: a merge puts a change in it, open and queued, until
    /// `merge_by_hand` lands it or `dequeue` takes it out. GitLab's is its merge train; Bitbucket Cloud's refuses a plain merge
    /// and is entered only on its site (`enqueue_by_hand`).
    pub fn merge_queue(&self) {
        self.lock().queues = true;
    }

    /// Its target branches require these checks from now on, as its rules say where a test's `rules_of` doesn't.
    pub fn requires(&self, checks: Vec<String>) {
        self.lock().required = Some(checks);
    }

    /// A branch of its repositories is protected from now on.
    pub fn protect(&self, branch: &str) {
        self.lock().guarded.push(branch.to_owned());
    }

    /// Someone puts a change in the merge queue outside Althar, as on the host's site.
    pub fn enqueue_by_hand(&self, number: u64) {
        self.lock().queue(number);
    }

    /// The merge-group commit the queue built for a change, whose checks the queue judged: read with `queue`. `unconfirmed`, it
    /// is only the host's word, as GitHub's removal commit is while it doesn't answer the question that would confirm it.
    pub fn queue_commit(&self, number: u64, sha: &str, unconfirmed: bool) {
        let mut state = self.lock();
        let about = state.about(number);
        about.queue_sha = Some(sha.to_owned());
        about.unconfirmed = unconfirmed;
    }

    /// The merge queue takes a change out unmerged, saying why.
    pub fn dequeue(&self, number: u64, why: LeftQueue) {
        let mut state = self.lock();
        let about = state.about(number);
        about.in_queue = false;
        about.auto_merging = false;
        about.left_queue = Some(why);
    }

    /// Someone else writes to a branch of a repository (its first unless said), outside Althar: its new head.
    #[track_caller]
    pub fn write_to(&self, branch: &str, path: Option<&[&str]>) -> String {
        let mut state = self.lock();
        let repository = state.repository(path);
        state.writes += 1;
        let head = format!("other-{}", state.writes);
        state.history(&repository.id, branch).push(head.clone());
        head
    }

    /// Where a branch of a repository (its first unless said) is now.
    #[track_caller]
    pub fn branch_head_of(&self, branch: &str, path: Option<&[&str]>) -> String {
        let mut state = self.lock();
        let repository = state.repository(path);
        state.head(&repository.id, branch)
    }

    /// Someone pushes to a change's branch: its new head, the commit given where a test pushed one to git itself.
    #[track_caller]
    pub fn push_to(&self, number: u64, head: Option<&str>) -> String {
        let mut state = self.lock();
        self.see_pushes(&mut state);
        let head = match head {
            Some(head) => head.to_owned(),
            None => {
                let had = state.known(number).head_sha;
                state.writes += 1;
                let had = had.as_deref().unwrap_or("head");
                format!("{had}+push-{}", state.writes)
            }
        };
        let pushed = head.clone();
        state.update(number, |change| change.head_sha = Some(pushed));
        head
    }

    /// Someone pushes to the change's branch on the host, so it is at a commit the caller hasn't read.
    #[track_caller]
    pub fn push_by_hand(&self, number: u64) {
        let mut state = self.lock();
        let had = state.known(number).head_sha;
        let head = format!("{}-pushed", had.as_deref().unwrap_or("head"));
        state.update(number, |change| change.head_sha = Some(head));
    }

    /// Who made a commit, as the host reads its author (`made_by`): an account by its login. A commit none was said for is the
    /// account's, as Althar pushes as the account.
    pub fn made_as(&self, sha: &str, author: &str, bot: bool) {
        let author = self.person(author, bot);
        self.lock().makers.insert(sha.to_owned(), author);
    }

    /// Calls to a method, by its name in the TypeScript, are held from now on, until `let_go`: `is_held`, for what waits for
    /// them (`waits_for`).
    pub fn hold(&self, method: String) {
        self.lock().held.insert(method);
    }

    pub fn let_go(&self) {
        self.lock().held.clear();
    }

    pub fn is_held(&self, method: &str) -> bool {
        self.lock().held.contains(method)
    }

    /// The next call to a method, by its name in the TypeScript, fails with this.
    pub fn fail_next(&self, method: &str, reason: Reason, failure: FakeFailure) {
        let FakeFailure {
            retry_at,
            status,
            message,
            after,
            undone,
        } = failure;
        let message =
            message.unwrap_or_else(|| format!("The fake {method} failed ({})", reason.as_str()));
        let failed = ConnectorFailed {
            retry_at,
            status,
            undone,
            ..self.failed(reason, message)
        };
        let failure = Failure { failed, after };
        self.lock().failures.insert(method.to_owned(), failure);
    }

    /// The next `openChange` is done on the host and its answer lost on the way back, as `unreachable`.
    pub fn lose_opened(&self) {
        self.lock().lose_answer("openChange");
    }

    /// The fork a change came from, by its path; none for one from the repository's own branch.
    pub fn fork_of(&self, number: u64) -> Option<Vec<String>> {
        self.lock().about(number).fork.clone()
    }

    /// The fork a pull request's branch is on is gone, as the host says of it from now on.
    pub fn lose_fork(&self, number: u64) {
        self.lock().about(number).fork = Some(Vec::new());
    }

    /// Someone opens a change on one of the fake's repositories, as Althar reviews one it didn't open.
    #[track_caller]
    pub fn add_pull_request(&self, input: FakePullRequest) -> ChangeRequest {
        let mut state = self.lock();
        let path: Vec<&str> = input.path.iter().map(String::as_str).collect();
        let repository = state.repository(Some(&path));
        let number = state.changes.len() as u64 + 1;
        let mut opened = blank(&repository, number, state.now());
        let source = format!("{}/change-{number}", input.author);
        opened.title = input.title;
        opened.body = input.body;
        opened.state = input.state.unwrap_or(ChangeState::Open);
        opened.draft = input.draft;
        opened.source = input.source.unwrap_or(source);
        opened.target = input.target.unwrap_or(opened.target);
        opened.head_sha = input.head_sha.or_else(|| Some(format!("head-{number}")));
        opened.author = Some(self.person(&input.author, false));
        opened.additions = input.additions.or(Some(Num(58.0)));
        opened.deletions = input.deletions.or(Some(Num(20.0)));
        opened.changed_files = input.changed_files.or(Some(Num(4.0)));
        state.keep_change(&repository, opened.clone());
        let about = state.about(number);
        if input.fork.is_some() {
            about.fork = input.fork;
        }
        about.outsider = input.outsider;
        about.base = input.base_sha;
        about.asked = input.reviewers;
        opened
    }

    /// The target branch moves on, so the change's branch is behind it. With `conflicts`, it changed those files too, so
    /// bringing it up to date would conflict in them.
    #[track_caller]
    pub fn fall_behind(&self, number: u64, conflicts: &[&str]) {
        let mut state = self.lock();
        state.known(number);
        let about = state.about(number);
        let commits = about.behind.as_ref().map_or(0, |behind| behind.commits);
        about.behind = Some(Behind {
            commits: commits + 1,
            conflicts: conflicts.iter().map(|file| (*file).to_owned()).collect(),
        });
    }

    /// Someone changes a change's title or description on the host itself.
    pub fn edit_by_hand(&self, number: u64, title: Option<&str>, body: Option<&str>) {
        self.lock().update(number, |change| {
            if let Some(title) = title {
                change.title = title.to_owned();
            }
            if let Some(body) = body {
                change.body = body.to_owned();
            }
        });
    }

    /// Someone points a change at another branch on the host itself.
    pub fn point_by_hand(&self, number: u64, target: &str) {
        self.lock()
            .update(number, |change| change.target = target.to_owned());
    }

    /// A change's repository is renamed: its page is at another address from here, and it is found by the old path still.
    pub fn move_by_hand(&self, number: u64, url: &str) {
        self.lock()
            .update(number, |change| change.url = url.to_owned());
    }

    /// The account may push to the branch of a change from a fork (an outside author's, which allows it), or no longer: by
    /// default it may not.
    pub fn allow_fork_push(&self, number: u64, allow: bool) {
        self.lock().about(number).pushable = allow;
    }

    /// Someone deletes a comment on the host itself, Althar's included.
    pub fn delete_comment(&self, number: u64, id: &str) {
        let mut state = self.lock();
        let comments = &mut state.about(number).comments;
        comments.retain(|comment| comment.id != id);
    }

    /// Every merge Althar asked for, in order: plain, auto-merge turned on, or into the queue or train, in the way asked and at
    /// the head it named.
    pub fn merged(&self) -> Vec<AskedMerge> {
        self.lock().merges_asked.clone()
    }

    /// Every change whose branch Althar brought up to date as its target moved on, in order.
    pub fn updated(&self) -> Vec<u64> {
        self.lock().updates.clone()
    }

    /// Every branch brought up to date, in order, by the number of the change and the commit it is at after.
    pub fn branches_updated(&self) -> Vec<BroughtUp> {
        self.lock().brought_up.clone()
    }

    /// Every change opened, as it stands.
    pub fn changes(&self) -> Vec<ChangeRequest> {
        self.lock().changes.clone()
    }

    /// A change, as it stands.
    pub fn change_of(&self, number: u64) -> Option<ChangeRequest> {
        let state = self.lock();
        let is = |change: &&ChangeRequest| number_of(change.number) == number;
        state.changes.iter().find(is).cloned()
    }

    /// Every comment on a change, Althar's included.
    pub fn comments_on(&self, number: u64) -> Vec<Comment> {
        self.lock().about(number).comments.clone()
    }

    /// Every picture uploaded, in order, with the address the host gave it.
    pub fn uploads(&self) -> Vec<Uploaded> {
        self.lock().uploaded.clone()
    }

    /// Every review posted, in order, with the change it is on.
    pub fn reviews_posted(&self) -> Vec<PostedOn> {
        self.lock().posted.clone()
    }

    /// Every branch `delete_branch` deleted, by the number of the change it was the branch of, in order.
    pub fn branches_deleted(&self) -> Vec<u64> {
        self.lock().deleted.clone()
    }

    /// The methods called, by their names in the TypeScript, in order.
    pub fn calls(&self) -> Vec<String> {
        self.lock().calls.clone()
    }
}
