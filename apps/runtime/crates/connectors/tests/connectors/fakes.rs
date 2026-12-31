//! The Rust fake (src/testing), as the vectors name what a test does to the TypeScript's: every call of it, everything done
//! on it as other people, and all a test reads of it afterwards.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use althar_connectors::code_hosts::releases::GateKind;
use althar_connectors::errors::ConnectorFailed;
use althar_connectors::model::{Container, ForkSource, ForkedFrom, Issue, MergeRules, Product};
use althar_connectors::products::Adapter;
use althar_connectors::testing::{
    BranchAt, By, CheckRerun, FakeCheck, FakeComment, FakeFailure, FakeGate, FakeIssue,
    FakeListing, FakePullRequest, FakeRun, FakeService, FakeServiceOptions, PushUrl, Said,
};
use althar_web::Secret;
use futures_util::future::BoxFuture;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::adapters::{Made, capabilities, text};
use crate::replay::{Play, Step, failure, ok, read};

/// A fake being played.
pub struct Fake {
    fake: Arc<FakeService>,
    calls: Made,
}

fn may<T: DeserializeOwned>(kept: &Value) -> Option<T> {
    (!kept.is_null()).then(|| read(kept))
}

/// What a test says by a table, by a change's number.
fn told<T: Send + Sync + 'static>(
    kept: &Value,
    as_one: impl Fn(&Value) -> T + Send + Sync + 'static,
) -> Option<Said<T>> {
    let table = kept.as_object()?.clone();
    Some(Arc::new(move |number| {
        as_one(table.get(&number.to_string()).unwrap_or(&Value::Null))
    }))
}

fn log(kept: &Value) -> Option<Result<String, ConnectorFailed>> {
    match kept {
        Value::Null => None,
        Value::String(log) => Some(Ok(log.clone())),
        refused => Some(Err(failure(refused))),
    }
}

fn checks(kept: &Value) -> Option<Vec<FakeCheck>> {
    let one = |kept: &Value| FakeCheck {
        started_at: kept.get("startedAt").map(read),
        completed_at: kept.get("completedAt").map(read),
        log: log(&kept["log"]),
        url: may(&kept["url"]),
        rerun: match &kept["rerun"] {
            Value::Null => None,
            Value::Bool(_) => Some(CheckRerun::Not),
            refused => Some(CheckRerun::Refused(failure(refused))),
        },
        ..FakeCheck::new(text(&kept["name"]), read(&kept["state"]))
    };
    kept.as_array()
        .map(|checks| checks.iter().map(one).collect())
}

fn options(kept: &Value) -> FakeServiceOptions {
    let own = FakeServiceOptions::of(may(&kept["product"]).unwrap_or(Product::GitHub));
    let table = |name: &str| kept[name].clone();
    let (of_changes, of_commits) = (table("checksFor"), table("checksOn"));
    let bypass = kept["canBypassQueue"].as_bool();
    let rules: Option<MergeRules> = may(&kept["rulesOf"]);
    let branches = table("branchAt");
    let pushes = kept["pushUrl"].as_str().map(str::to_owned);
    let push_header = kept["pushHeader"].as_str();
    FakeServiceOptions {
        account: may(&kept["account"]),
        web_url: may(&kept["webUrl"]),
        push_url: pushes.map(|within| -> PushUrl {
            Arc::new(move |path| format!("{within}/{}.git", path.join("/")))
        }),
        branch_at: kept["branchAt"].is_object().then(|| -> BranchAt {
            Arc::new(move |url, branch| may(&branches[format!("{url} {branch}")]))
        }),
        push_header: push_header.map(Secret::new),
        head_of: told(&kept["headOf"], may),
        conflicts_of: told(&kept["conflictsOf"], may),
        rules_of: rules.map(|rules| -> Said<MergeRules> { Arc::new(move |_| rules.clone()) }),
        can_bypass_queue: bypass.map(|may| Arc::new(move || may) as _),
        checks_for: Some(Arc::new(move |number, _| {
            checks(&of_changes[number.to_string()])
        })),
        checks_on: Some(Arc::new(move |sha| checks(&of_commits[sha]))),
        lists: may(&kept["lists"]).unwrap_or(true),
        list_lacks: may(&kept["listLacks"]),
        list_reads: may(&kept["listReads"]),
        reruns: may(&kept["reruns"]).unwrap_or(true),
        reviews: may(&kept["reviews"]),
        pictures: may(&kept["pictures"]),
        says_head: may(&kept["saysHead"]).unwrap_or(true),
        changes: may(&kept["changes"]),
        creates: may(&kept["creates"]),
        finds: may(&kept["finds"]),
        auto_merge: may(&kept["autoMerge"]),
        rules_wait: told(&kept["rulesWait"], |waits| *waits == json!(true)),
        ..own
    }
}

/// Who a test acts as.
fn by(kept: &Value) -> By {
    By {
        bot: kept["bot"] == json!(true),
        outsider: kept["member"] == json!(false),
    }
}

/// An issue with what else a test said it has, over what it was added with.
fn with(issue: &mut Issue, kept: &Value) {
    let mut all = json!(issue);
    for (name, value) in kept.as_object().into_iter().flatten() {
        all[name] = value.clone();
    }
    *issue = read(&all);
}

fn pull_request(kept: &Value) -> FakePullRequest {
    FakePullRequest {
        path: read(&kept["path"]),
        title: read(&kept["title"]),
        author: read(&kept["author"]),
        body: may(&kept["body"]).unwrap_or_default(),
        outsider: by(kept).outsider,
        fork: may(&kept["fork"]),
        source: may(&kept["source"]),
        target: may(&kept["target"]),
        head_sha: may(&kept["headSha"]),
        base_sha: may(&kept["baseSha"]),
        state: may(&kept["state"]),
        additions: may(&kept["additions"]),
        deletions: may(&kept["deletions"]),
        changed_files: may(&kept["changedFiles"]),
        draft: kept["draft"] == json!(true),
        reviewers: may(&kept["reviewers"]).unwrap_or_default(),
    }
}

/// What it threw, as the vectors hold it.
fn died(thrown: &(dyn std::any::Any + Send)) -> Value {
    let said = thrown.downcast_ref::<String>().map(String::as_str);
    json!({ "died": format!("Error: {}", said.unwrap_or("?")) })
}

impl Fake {
    pub fn of(kept: &Value) -> Box<Self> {
        let fake = Arc::new(FakeService::new(options(kept)));
        let calls = Made(Adapter {
            host: Some(Arc::clone(&fake) as _),
            tracker: Some(Arc::clone(&fake) as _),
        });
        Box::new(Self { fake, calls })
    }

    /// It as an adapter, which it is.
    pub fn adapter(&self) -> &Adapter {
        &self.calls.0
    }

    /// What a test reads of it.
    fn said(&self, name: &str) -> Option<Value> {
        let fake = &self.fake;
        match name {
            "words" => ok(self.calls.0.host.as_ref()?.words()),
            "capabilities" => ok(capabilities(&self.calls.0)),
            "releasing" => ok(self.calls.0.host.as_ref()?.releasing()),
            "repositoriesMade" => ok(fake.repositories_made()),
            "merged" => ok(fake.merged()),
            "updated" => ok(fake.updated()),
            "changes" => ok(fake.changes()),
            "reruns" => ok(fake.reruns()),
            "created" => ok(fake.created()),
            "issueChanges" => ok(fake.issue_changes()),
            "branchesUpdated" => ok(fake.branches_updated()),
            "uploads" => ok(fake.uploads()),
            "reviewsPosted" => ok(fake.reviews_posted()),
            "branchesDeleted" => ok(fake.branches_deleted()),
            "calls" => ok(fake.calls()),
            "tagsPushed" => ok(fake.tags_pushed()),
            "tagsDeleted" => ok(fake.tags_deleted()),
            "approvals" => ok(fake.approvals()),
            "published" => ok(fake.published()),
            "rerunRuns" => ok(fake.rerun_runs()),
            _ => None,
        }
    }

    /// What a test does on its changes as other people.
    fn on_changes(&self, step: &Step) -> Option<Value> {
        let fake = &self.fake;
        let given = |at: usize| step.input.get(at).unwrap_or(&Value::Null);
        let number = given(0).as_u64().unwrap_or_default();
        let third: Option<&str> = given(2).as_str();
        match step.call.as_str() {
            "commentAs" => {
                let options = given(3);
                let on = FakeComment {
                    path: may(&options["path"]),
                    line: may(&options["line"]),
                };
                let body = third.expect("a body");
                return ok(fake.comment_as(number, text(given(1)), body, on, by(options)));
            }
            "reviewAs" => {
                let (author, verdict) = (text(given(1)), read(given(2)));
                let body = given(3).as_str().unwrap_or_default();
                return ok(fake.review_as(number, author, verdict, body, by(given(4))));
            }
            "addPullRequest" => return ok(fake.add_pull_request(pull_request(given(0)))),
            "commentsOn" => return ok(fake.comments_on(number)),
            "forkOf" => return ok(fake.fork_of(number).map(|fork| fork.join("/"))),
            "pushTo" => return ok(fake.push_to(number, given(1).as_str())),
            "setChecks" => fake.set_checks(number, &checks(given(1)).expect("checks")),
            "conflict" => fake.conflict(number, given(1).as_bool()),
            // Null is a decision: none. Left out, it is the reviews' again.
            "decide" => fake.decide(number, step.input.get(1).map(read)),
            "mergeByHand" => fake.merge_by_hand(number),
            "close" => fake.close(number),
            "reopen" => fake.reopen(number),
            "readyByHand" => fake.ready_by_hand(number),
            "enqueueByHand" => fake.enqueue_by_hand(number),
            "queueCommit" => {
                fake.queue_commit(number, text(given(1)), given(2) == &json!(true));
            }
            "dequeue" => fake.dequeue(number, read(given(1))),
            "loseFork" => fake.lose_fork(number),
            "fallBehind" => {
                let conflicts: Vec<String> = may(given(1)).unwrap_or_default();
                let conflicts: Vec<&str> = conflicts.iter().map(String::as_str).collect();
                fake.fall_behind(number, &conflicts);
            }
            "pushByHand" => fake.push_by_hand(number),
            "editByHand" => {
                let edit = given(1);
                fake.edit_by_hand(number, edit["title"].as_str(), edit["body"].as_str());
            }
            "allowForkPush" => fake.allow_fork_push(number, given(1) != &json!(false)),
            "deleteComment" => fake.delete_comment(number, text(given(1))),
            _ => return None,
        }
        ok(())
    }

    /// What a test does on the host itself, its repositories and its releases.
    fn on_host(&self, step: &Step) -> Option<Value> {
        let fake = &self.fake;
        let given = |at: usize| step.input.get(at).unwrap_or(&Value::Null);
        // A path, where it is one: another control's first input is a text, or what it is told of each.
        let path_at = |at: usize| serde_json::from_value::<Vec<String>>(given(at).clone()).ok();
        let path = path_at(0).unwrap_or_default();
        let path: Vec<&str> = path.iter().map(String::as_str).collect();
        match step.call.as_str() {
            "addRepository" => {
                let listed = given(2);
                let listing = FakeListing {
                    description: may(&listed["description"]),
                    private: listed["private"] == json!(true),
                    pushed_at: may(&listed["pushedAt"]),
                    archived: listed["archived"] == json!(true),
                };
                let branch = given(1).as_str().unwrap_or("main");
                return ok(fake.add_repository_as(&path, branch, listing));
            }
            "writeTo" | "branchHeadOf" => {
                let within = path_at(1);
                let within: Option<Vec<&str>> = within
                    .as_ref()
                    .map(|path| path.iter().map(String::as_str).collect());
                let branch = text(given(0));
                return ok(if step.call == "writeTo" {
                    fake.write_to(branch, within.as_deref())
                } else {
                    fake.branch_head_of(branch, within.as_deref())
                });
            }
            "startRun" => {
                let run = given(1);
                let gates = run["gates"].as_array().into_iter().flatten();
                let gates = gates.map(|gate| FakeGate {
                    name: read(&gate["name"]),
                    kind: may::<GateKind>(&gate["kind"]),
                    approvable: gate["approvable"] != json!(false),
                });
                let run = FakeRun {
                    reference: read(&run["ref"]),
                    name: may(&run["name"]),
                    state: may(&run["state"]),
                    gates: gates.collect(),
                };
                return ok(fake.start_run(&path, run));
            }
            "draftRelease" => {
                let files: Vec<String> = may(given(2)).unwrap_or_default();
                let files: Vec<&str> = files.iter().map(String::as_str).collect();
                return ok(fake.draft_release(&path, text(given(1)), &files));
            }
            "setOwners" => fake.set_owners(read(given(0))),
            "limitReach" => fake.limit_reach(may(given(0))),
            "letPush" => fake.let_push(&path, given(1) == &json!(true)),
            "forkFrom" => {
                let more = given(2);
                let source = may(&more["source"]).map(|path| ForkSource {
                    path,
                    addresses: None,
                });
                let parent = path_at(1).map(|path| ForkedFrom {
                    path,
                    addresses: may(&more["addresses"]),
                    source,
                });
                fake.fork_from(&path, parent);
            }
            "checksAt" => fake.checks_at(text(given(0)), read(given(1))),
            "lagReads" => fake.lag_reads(),
            "catchUp" => fake.catch_up(),
            "landLater" => fake.land_later(),
            "readBackLater" => fake.read_back_later(),
            "mergeQueue" => fake.merge_queue(),
            "madeAs" => fake.made_as(text(given(0)), text(given(1)), by(given(2)).bot),
            "failNext" => {
                let said = given(4);
                let failure = FakeFailure {
                    retry_at: may(given(2)),
                    status: may(given(3)),
                    message: may(&said["message"]),
                    after: may(&said["after"]).unwrap_or_default(),
                    undone: may(&said["undone"]).unwrap_or_default(),
                };
                fake.fail_next(text(given(0)), read(given(1)), failure);
            }
            "loseAnswer" => fake.lose_opened(),
            "moveBranch" => fake.move_branch(&path, text(given(1)), text(given(2))),
            "tagByHand" => fake.tag_by_hand(&path, text(given(1)), text(given(2))),
            "finishRun" => fake.finish_run(text(given(0)), read(given(1))),
            _ => return None,
        }
        ok(())
    }

    /// What a test does on the tracker.
    fn on_tracker(&self, step: &Step) -> Option<Value> {
        let fake = &self.fake;
        let first = step.input.first()?;
        match step.call.as_str() {
            "addIssue" => {
                let issue = FakeIssue {
                    key: may(&first["key"]),
                    body: may(&first["body"]).unwrap_or_default(),
                    assigned: first["assigned"] != json!(false),
                    status: may(&first["status"]),
                    ..FakeIssue::new(text(&first["ref"]), text(&first["title"]))
                };
                ok(fake.add_issue_with(issue, |issue| with(issue, &first["with"])))
            }
            "addContainer" => ok(fake.add_container(read::<Container>(first))),
            "issueComments" => ok(fake.issue_comments(text(first))),
            "linksOn" => ok(fake.links_on(text(first))),
            _ => None,
        }
    }
}

impl Play for Fake {
    fn play<'a>(&'a self, step: &'a Step) -> BoxFuture<'a, Option<Value>> {
        Box::pin(async move {
            if step.call == "access" {
                let repositories: Vec<Vec<String>> = read(&step.input[0]["repositories"]);
                return ok(self.fake.access_to(&repositories).await);
            }
            // What a test did wrong is thrown there, and a panic here.
            let done = catch_unwind(AssertUnwindSafe(|| {
                self.said(&step.call)
                    .or_else(|| self.on_changes(step))
                    .or_else(|| self.on_host(step))
                    .or_else(|| self.on_tracker(step))
            }));
            match done {
                Ok(Some(said)) => Some(said),
                Ok(None) => self.calls.play(step).await,
                Err(thrown) => Some(died(thrown.as_ref())),
            }
        })
    }
}
