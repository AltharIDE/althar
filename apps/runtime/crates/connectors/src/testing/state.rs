//! What a fake holds: its repositories, changes and issues, and all that was said and done on them.

use std::collections::{HashMap, HashSet};

use althar_kit::clock::iso_of_millis;
use serde::Serialize;

use super::options::{CheckRerun, FakeServiceOptions};
use super::releases::Releases;
use super::repositories::Repositories;
use crate::dates::date_parse;
use crate::errors::{ConnectorFailed, Reason};
use crate::json::Num;
use crate::model::{
    Account, ChangeRequest, ChangeState, Check, ChecksOverall, Comment, Container, Issue,
    IssueChange, LeftQueue, MergeMethod, NewLink, NewReview, Person, Product, Repository, Review,
    ReviewDecision,
};

/// 2026-10-01T09:00:00.000Z, where its clock starts.
const START: i64 = 1_790_845_200_000;

/// A change's number, to find it by: 0, which none has, for one that isn't a whole number.
pub(super) fn number_of(number: Num) -> u64 {
    if number.is_whole() {
        number.0 as u64
    } else {
        0
    }
}

/// How Althar merged a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MergedHow {
    /// Plainly.
    Merge,
    /// By turning auto-merge on.
    Auto,
    /// Into the queue, or the train.
    Queue,
}

/// A merge Althar asked for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AskedMerge {
    /// The change's.
    pub number: u64,
    /// Which kind.
    pub how: MergedHow,
    /// In which way, where the host takes one.
    pub method: Option<MergeMethod>,
    /// The head it named.
    pub head: Option<String>,
}

/// A picture uploaded, with the address the host gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Uploaded {
    /// Its name.
    pub name: String,
    /// Its type.
    pub media_type: String,
    /// How many bytes it is.
    pub bytes: usize,
    /// Where it is.
    pub url: String,
}

/// A review posted, with the change it is on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PostedOn {
    /// The change's.
    pub number: u64,
    /// The review's own id.
    pub id: String,
    /// The review.
    pub review: NewReview,
}

/// A branch brought up to date: the change's number, and the commit it is at after.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BroughtUp {
    /// The change's.
    pub number: u64,
    /// Where its branch is.
    pub head: String,
}

/// A change `update` made to an issue.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IssueChanged {
    /// The issue's ref.
    #[serde(rename = "ref")]
    pub reference: String,
    /// The change.
    pub change: IssueChange,
}

/// How far a change's branch is behind its target, in commits, and the files it would conflict in.
#[derive(Clone, Debug)]
pub(super) struct Behind {
    pub commits: u32,
    pub conflicts: Vec<String>,
}

/// What is known of a change beside what it says of itself, by its number, whether or not there is one yet.
#[derive(Default)]
pub(super) struct About {
    /// The repository's id.
    pub repository: String,
    /// The fork it came from, by its path: empty for one that is gone.
    pub fork: Option<Vec<String>>,
    /// Its author isn't one of the repository's people.
    pub outsider: bool,
    /// When it merged or closed.
    pub ended_at: Option<String>,
    /// Whose review it asks for, by login.
    pub asked: Vec<String>,
    /// Where its target branch is, where a test says.
    pub base: Option<String>,
    pub behind: Option<Behind>,
    /// The account may push to its branch on a fork.
    pub pushable: bool,
    /// The commit of its target its branch has: where its target was when it opened, or was brought up to date.
    pub up_to: Option<String>,
    /// The commit its branch was last seen pushed at.
    pub pushed_at: Option<String>,
    pub comments: Vec<Comment>,
    pub reviews: Vec<Review>,
    pub checks: Vec<Check>,
    /// Whether it conflicts, and where its reviews leave it, where a test said.
    pub conflicting: Option<bool>,
    pub decided: Option<Option<ReviewDecision>>,
    pub in_queue: bool,
    pub left_queue: Option<LeftQueue>,
    /// The merge-group commit the queue built for it, read with `queue`.
    pub queue_sha: Option<String>,
    pub unconfirmed: bool,
    /// Set to merge by itself, as GitLab's and Data Center's auto-merge, until `merge_by_hand` lands it.
    pub auto_merging: bool,
}

/// How a call a test asked to fail does.
#[derive(Clone, Debug)]
pub(super) struct Failure {
    pub failed: ConnectorFailed,
    /// How many calls go through first.
    pub after: u32,
}

pub(super) struct State {
    tick: i64,
    ids: u64,
    pub writes: u64,
    pub calls: Vec<String>,
    pub failures: HashMap<String, Failure>,
    /// The methods whose calls wait.
    pub held: HashSet<String>,
    lost_answers: HashSet<String>,
    pub repositories: Repositories,
    pub releases: Releases,
    pub changes: Vec<ChangeRequest>,
    about: HashMap<u64, About>,
    /// Changes as reading them answers while reads lag: as they stood when they began to.
    pub lagged: Option<Vec<ChangeRequest>>,
    /// Whether a merge is taken but not landed yet.
    pub lands_later: bool,
    pub reads_back_later: bool,
    /// Whether merges go through a merge queue.
    pub queues: bool,
    /// The checks its target branches require, where an act said.
    pub required: Option<Vec<String>>,
    /// Its branches that are protected.
    pub guarded: Vec<String>,
    /// Each branch's commits, oldest first, by its repository's id and its name: its head is the last.
    histories: HashMap<(String, String), Vec<String>>,
    pub merges_asked: Vec<AskedMerge>,
    pub updates: Vec<u64>,
    pub brought_up: Vec<BroughtUp>,
    pub posted: Vec<PostedOn>,
    pub uploaded: Vec<Uploaded>,
    pub deleted: Vec<u64>,
    pub logs: HashMap<String, Option<Result<String, ConnectorFailed>>>,
    pub reran: Vec<String>,
    /// Checks run again, until a reading says so.
    pub starting: HashSet<String>,
    /// Checks that don't run again when asked, by id.
    pub fixed: HashMap<String, CheckRerun>,
    /// Who made each commit a test said, by the commit.
    pub makers: HashMap<String, Person>,
    /// How each commit's checks stand where a test said, by the commit.
    pub standing: HashMap<String, ChecksOverall>,
    pub issues: Vec<Issue>,
    /// The issues the account was put on as they were added, by their refs.
    pub assigned: HashSet<String>,
    pub issue_comments: HashMap<String, Vec<String>>,
    pub links: HashMap<String, Vec<NewLink>>,
    pub containers: Vec<Container>,
    pub created: Vec<Issue>,
    pub issue_changes: Vec<IssueChanged>,
}

impl State {
    pub fn new(product: Product, account: &Account, options: &FakeServiceOptions) -> Self {
        Self {
            tick: 0,
            ids: 0,
            writes: 0,
            calls: Vec::new(),
            failures: HashMap::new(),
            held: HashSet::new(),
            lost_answers: HashSet::new(),
            repositories: Repositories::new(product, account, options.web_url.clone()),
            releases: Releases::default(),
            changes: Vec::new(),
            about: HashMap::new(),
            lagged: None,
            lands_later: false,
            reads_back_later: false,
            queues: false,
            required: None,
            guarded: Vec::new(),
            histories: HashMap::new(),
            merges_asked: Vec::new(),
            updates: Vec::new(),
            brought_up: Vec::new(),
            posted: Vec::new(),
            uploaded: Vec::new(),
            deleted: Vec::new(),
            logs: HashMap::new(),
            reran: Vec::new(),
            starting: HashSet::new(),
            fixed: HashMap::new(),
            makers: HashMap::new(),
            standing: HashMap::new(),
            issues: Vec::new(),
            assigned: HashSet::new(),
            issue_comments: HashMap::new(),
            links: HashMap::new(),
            containers: Vec::new(),
            created: Vec::new(),
            issue_changes: Vec::new(),
        }
    }

    pub fn clock_at(&mut self, iso: &str) {
        let at = date_parse(iso).unwrap_or(START);
        self.tick = (at - START).div_euclid(1_000);
    }

    /// The time now, a second on from the last it was asked.
    pub fn now(&mut self) -> String {
        self.tick += 1;
        iso_of_millis(START + self.tick * 1000)
    }

    pub fn next_id(&mut self) -> String {
        self.ids += 1;
        self.ids.to_string()
    }

    /// The failure a test asked of a call, once those it lets through first have gone.
    pub fn failing(&mut self, method: &str) -> Result<(), ConnectorFailed> {
        match self.failures.get_mut(method) {
            None => Ok(()),
            Some(failure) if failure.after > 0 => {
                failure.after -= 1;
                Ok(())
            }
            Some(_) => match self.failures.remove(method) {
                Some(failure) => Err(failure.failed),
                None => Ok(()),
            },
        }
    }

    pub fn lose_answer(&mut self, method: &str) {
        self.lost_answers.insert(method.to_owned());
    }

    /// What a call did, or, where a test lost its answer, the failure the caller sees instead.
    pub fn answered<T>(
        &mut self,
        product: Product,
        method: &str,
        answer: T,
    ) -> Result<T, ConnectorFailed> {
        if !self.lost_answers.remove(method) {
            return Ok(answer);
        }
        let message = format!("The fake {method}'s answer was lost");
        Err(ConnectorFailed::new(product, Reason::Unreachable, message))
    }

    /// What is known of a change beside what it says of itself.
    pub fn about(&mut self, number: u64) -> &mut About {
        self.about.entry(number).or_default()
    }

    /// A change by its number.
    pub fn numbered(&self, number: u64) -> Option<&ChangeRequest> {
        let is = |change: &&ChangeRequest| number_of(change.number) == number;
        self.changes.iter().find(is)
    }

    /// A change a test names, which there is.
    #[track_caller]
    pub fn known(&self, number: u64) -> ChangeRequest {
        match self.numbered(number) {
            Some(change) => change.clone(),
            None => panic!("No change {number}"),
        }
    }

    /// Changes a change, if there is one, a second on.
    pub fn update(&mut self, number: u64, set: impl FnOnce(&mut ChangeRequest)) {
        let at = |change: &ChangeRequest| number_of(change.number) == number;
        let Some(at) = self.changes.iter().position(at) else {
            return;
        };
        let now = self.now();
        let Some(change) = self.changes.get_mut(at) else {
            return;
        };
        let was = change.state;
        set(change);
        change.updated_at.clone_from(&now);
        let state = change.state;
        if state != was {
            self.about(number).ended_at = (state != ChangeState::Open).then_some(now);
        }
    }

    /// The commits of a branch: it starts at one of its own.
    pub fn history(&mut self, repository: &str, branch: &str) -> &mut Vec<String> {
        let at = (repository.to_owned(), branch.to_owned());
        let started = || vec![format!("{branch}-0")];
        self.histories.entry(at).or_insert_with(started)
    }

    /// Where a branch is.
    pub fn head(&mut self, repository: &str, branch: &str) -> String {
        let head = self.history(repository, branch).last().cloned();
        head.unwrap_or_else(|| format!("{branch}-0"))
    }

    /// Lands a change: it is merged, and its target moves on to its merge.
    pub fn land(&mut self, number: u64) {
        let about = self.about(number);
        about.in_queue = false;
        about.auto_merging = false;
        let repository = about.repository.clone();
        let Some(change) = self.numbered(number) else {
            return;
        };
        if change.state != ChangeState::Open {
            return;
        }
        let target = change.target.clone();
        let merge = format!("merge-{number}");
        self.update(number, |change| {
            change.state = ChangeState::Merged;
            change.merge_commit = Some(Some(merge.clone()));
        });
        self.history(&repository, &target).push(merge);
    }

    /// Puts a change in the queue, whatever took it out before.
    pub fn queue(&mut self, number: u64) {
        let about = self.about(number);
        about.in_queue = true;
        about.left_queue = None;
        about.queue_sha = None;
    }

    /// The open changes from a branch into a repository: from the fork `from` says, or from its own.
    pub fn open_from(
        &mut self,
        repository: &Repository,
        source: &str,
        from: Option<&Repository>,
    ) -> Vec<ChangeRequest> {
        let from = from.map(|from| &from.path);
        let changes = self.changes.iter();
        let open = changes.filter(|change| {
            let about = self.about.get(&number_of(change.number));
            change.state == ChangeState::Open
                && change.source == source
                && about.is_some_and(|about| {
                    about.repository == repository.id && about.fork.as_ref() == from
                })
        });
        open.cloned().collect()
    }

    pub fn issue(&self, reference: &str) -> Option<&Issue> {
        let is = |issue: &&Issue| issue.reference == reference;
        self.issues.iter().find(is)
    }

    /// Keeps an issue by its ref, in place of the one that has it.
    pub fn keep_issue(&mut self, issue: Issue) {
        let is = |kept: &&mut Issue| kept.reference == issue.reference;
        match self.issues.iter_mut().find(is) {
            Some(kept) => *kept = issue,
            None => self.issues.push(issue),
        }
    }
}
