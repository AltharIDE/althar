//! What other people do on the fake code host of a runtime in its own process, where the test that says it can't call the
//! fake (packages/connectors/src/testing/hostActs.ts): a file it adds to, an act a line, as JSON. The fake takes what is new
//! in it before it answers a call, so an act is done once the runtime next asks the host anything, in the order written.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use serde::Deserialize;

use super::{
    By, FakeCheck, FakeComment, FakeFailure, FakeGate, FakeIssue, FakePullRequest, FakeRun,
    FakeService,
};
use crate::code_hosts::releases::GateKind;
use crate::errors::Reason;
use crate::json::Num;
use crate::model::{ChangeState, CheckState, ChecksOverall, ForkedFrom, LeftQueue, Verdict};

/// A check, as an act gives it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActedCheck {
    name: String,
    state: CheckState,
    log: Option<String>,
    url: Option<String>,
}

/// A gate a run waits on, as an act gives it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActedGate {
    name: String,
    kind: Option<GateKind>,
    approvable: Option<bool>,
}

fn member() -> bool {
    true
}

/// One thing someone does on the host.
#[derive(Deserialize)]
#[serde(
    tag = "act",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum HostAct {
    Open {
        path: Vec<String>,
        title: String,
        author: String,
        #[serde(default)]
        body: String,
        #[serde(default = "member")]
        member: bool,
        fork: Option<Vec<String>>,
        source: Option<String>,
        target: Option<String>,
        head_sha: Option<String>,
        base_sha: Option<String>,
        state: Option<ChangeState>,
        additions: Option<Num>,
        deletions: Option<Num>,
        changed_files: Option<Num>,
        #[serde(default)]
        draft: bool,
        #[serde(default)]
        reviewers: Vec<String>,
    },
    Comment {
        number: u64,
        author: String,
        body: String,
        path: Option<String>,
        line: Option<Num>,
        #[serde(default)]
        bot: bool,
        #[serde(default = "member")]
        member: bool,
    },
    Review {
        number: u64,
        author: String,
        verdict: Verdict,
        #[serde(default)]
        body: String,
        #[serde(default)]
        bot: bool,
        #[serde(default = "member")]
        member: bool,
    },
    Checks {
        number: u64,
        checks: Vec<ActedCheck>,
    },
    ChecksAt {
        sha: String,
        state: ChecksOverall,
    },
    Conflict {
        number: u64,
        yes: bool,
    },
    /// Its target branch moves on, so its branch is behind; in `conflicts`, both changed the same.
    Behind {
        number: u64,
        #[serde(default)]
        conflicts: Vec<String>,
    },
    Push {
        number: u64,
        head: Option<String>,
    },
    Merge {
        number: u64,
    },
    Close {
        number: u64,
    },
    Reopen {
        number: u64,
    },
    Ready {
        number: u64,
    },
    Draft {
        number: u64,
    },
    Enqueue {
        number: u64,
    },
    Dequeue {
        number: u64,
        why: LeftQueue,
    },
    Clock {
        at: String,
    },
    Issue {
        #[serde(rename = "ref")]
        reference: String,
        title: String,
        #[serde(default)]
        labels: Vec<String>,
        #[serde(default)]
        assigned: bool,
    },
    Fork {
        path: Vec<String>,
        of: Vec<String>,
        can_push: bool,
    },
    Queues {},
    Requires {
        checks: Vec<String>,
    },
    MoveBranch {
        path: Vec<String>,
        branch: String,
        commit: String,
    },
    Tag {
        path: Vec<String>,
        name: String,
        commit: String,
    },
    StartRun {
        path: Vec<String>,
        #[serde(rename = "ref")]
        reference: String,
        name: Option<String>,
        state: Option<CheckState>,
        #[serde(default)]
        gates: Vec<ActedGate>,
    },
    FinishRun {
        id: String,
        state: CheckState,
    },
    DraftRelease {
        path: Vec<String>,
        tag: String,
        #[serde(default)]
        files: Vec<String>,
    },
    Hold {
        method: String,
    },
    LetGo {},
    Fail {
        method: String,
        reason: Reason,
        retry_at: Option<String>,
        status: Option<u16>,
        message: Option<String>,
        #[serde(default)]
        after: u32,
        #[serde(default)]
        undone: bool,
    },
}

fn strs(all: &[String]) -> Vec<&str> {
    all.iter().map(String::as_str).collect()
}

impl FakeService {
    fn done(&self, one: HostAct) {
        match one {
            HostAct::Open {
                path,
                title,
                author,
                body,
                member,
                fork,
                source,
                target,
                head_sha,
                base_sha,
                state,
                additions,
                deletions,
                changed_files,
                draft,
                reviewers,
            } => {
                self.add_pull_request(FakePullRequest {
                    path,
                    title,
                    author,
                    body,
                    outsider: !member,
                    fork,
                    source,
                    target,
                    head_sha,
                    base_sha,
                    state,
                    additions,
                    deletions,
                    changed_files,
                    draft,
                    reviewers,
                });
            }
            HostAct::Comment {
                number,
                author,
                body,
                path,
                line,
                bot,
                member,
            } => {
                let outsider = !member;
                let on = FakeComment { path, line };
                self.comment_as(number, &author, &body, on, By { bot, outsider });
            }
            HostAct::Review {
                number,
                author,
                verdict,
                body,
                bot,
                member,
            } => {
                let outsider = !member;
                self.review_as(number, &author, verdict, &body, By { bot, outsider });
            }
            HostAct::Checks { number, checks } => {
                let checks = checks.into_iter().map(|check| FakeCheck {
                    log: check.log.map(Ok),
                    url: check.url,
                    ..FakeCheck::new(check.name, check.state)
                });
                self.set_checks(number, &checks.collect::<Vec<_>>());
            }
            HostAct::ChecksAt { sha, state } => self.checks_at(&sha, state),
            HostAct::Conflict { number, yes } => self.conflict(number, Some(yes)),
            HostAct::Behind { number, conflicts } => {
                let conflicts: Vec<_> = conflicts.iter().map(String::as_str).collect();
                self.fall_behind(number, &conflicts);
            }
            HostAct::Push { number, head } => {
                self.push_to(number, head.as_deref());
            }
            HostAct::Merge { number } => self.merge_by_hand(number),
            HostAct::Close { number } => self.close(number),
            HostAct::Reopen { number } => self.reopen(number),
            HostAct::Ready { number } => self.ready_by_hand(number),
            HostAct::Draft { number } => self.draft_by_hand(number),
            HostAct::Enqueue { number } => self.enqueue_by_hand(number),
            HostAct::Dequeue { number, why } => self.dequeue(number, why),
            HostAct::Clock { at } => self.clock_at(&at),
            HostAct::Issue {
                reference,
                title,
                labels,
                assigned,
            } => {
                let issue = FakeIssue {
                    assigned,
                    ..FakeIssue::new(reference, title)
                };
                self.add_issue_with(issue, |issue| issue.labels = labels);
            }
            HostAct::Fork { path, of, can_push } => {
                let (path, of): (Vec<&str>, Vec<&str>) = (
                    path.iter().map(String::as_str).collect(),
                    of.iter().map(String::as_str).collect(),
                );
                self.add_repository(&of);
                self.let_push(&of, can_push);
                self.fork_from(&path, Some(ForkedFrom::at(&of)));
            }
            HostAct::Queues {} => self.merge_queue(),
            HostAct::Requires { checks } => self.requires(checks),
            HostAct::MoveBranch {
                path,
                branch,
                commit,
            } => self.move_branch(&strs(&path), &branch, &commit),
            HostAct::Tag { path, name, commit } => self.tag_by_hand(&strs(&path), &name, &commit),
            HostAct::StartRun {
                path,
                reference,
                name,
                state,
                gates,
            } => {
                let gates = gates.into_iter().map(|gate| FakeGate {
                    name: gate.name,
                    kind: gate.kind,
                    approvable: gate.approvable != Some(false),
                });
                let run = FakeRun {
                    reference,
                    name,
                    state,
                    gates: gates.collect(),
                };
                self.start_run(&strs(&path), run);
            }
            HostAct::FinishRun { id, state } => self.finish_run(&id, state),
            HostAct::DraftRelease { path, tag, files } => {
                self.draft_release(&strs(&path), &tag, &strs(&files));
            }
            HostAct::Hold { method } => self.hold(method),
            HostAct::LetGo {} => self.let_go(),
            HostAct::Fail {
                method,
                reason,
                retry_at,
                status,
                message,
                after,
                undone,
            } => {
                let failure = FakeFailure {
                    retry_at,
                    status,
                    message,
                    after,
                    undone,
                };
                self.fail_next(&method, reason, failure);
            }
        }
    }
}

/// The file a test adds acts to, and how many of them are done.
pub struct HostActs {
    path: PathBuf,
    taken: Mutex<usize>,
}

impl HostActs {
    /// Those of the file at `path`, there or not yet.
    pub fn from(path: PathBuf) -> Self {
        Self {
            path,
            taken: Mutex::default(),
        }
    }

    /// Does on the fake what the file says and hasn't been done. An act that can't be read panics, as the test is wrong.
    pub fn take(&self, host: &FakeService) {
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            return;
        };
        let mut taken = self.taken.lock().unwrap_or_else(PoisonError::into_inner);
        let whole = text
            .split_inclusive('\n')
            .filter(|line| line.ends_with('\n'));
        for line in whole.skip(*taken) {
            *taken += 1;
            let act = serde_json::from_str(line);
            host.done(act.unwrap_or_else(|error| panic!("{line} is no act of a host's: {error}")));
        }
    }
}
