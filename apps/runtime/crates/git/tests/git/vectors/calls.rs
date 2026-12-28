//! Every function of the crate that runs git, called by the name the TypeScript's vectors call it (`FUNCTIONS` in
//! packages/runtime/tests/kit/git/vectors/gitStage.ts), its answer as JSON.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_git::checkouts::Submodules;
use althar_git::commits::{CommitRecord, Signature};
use althar_git::environment::Variables;
use althar_git::forks::{Named, Parent, Place, Remote};
use althar_git::identity::{Identity, Person, Source};
use althar_git::remotes::{BranchOn, Push, RefInto, Which};
use althar_git::same_content::SameWork;
use althar_git::{Git, GitFailed, Outcome, Target};
use futures_util::FutureExt as _;
use serde_json::{Value, json};

/// A case's arguments, read as each function takes them.
#[derive(Clone, Copy)]
struct Args<'a>(&'a Value);

impl<'a> Args<'a> {
    fn value(self, at: usize) -> &'a Value {
        self.0.get(at).unwrap_or(&Value::Null)
    }

    fn maybe(self, at: usize) -> Option<&'a str> {
        self.value(at).as_str()
    }

    fn text(self, at: usize) -> &'a str {
        self.maybe(at).expect("an argument of text")
    }

    fn path(self, at: usize) -> PathBuf {
        PathBuf::from(self.text(at))
    }

    fn list(self, at: usize) -> Vec<&'a str> {
        let list = self.value(at).as_array().into_iter().flatten();
        list.map(|one| one.as_str().expect("text")).collect()
    }

    fn variables(self, at: usize) -> Variables {
        let all = self.value(at).as_object().expect("variables").iter();
        all.map(|(name, value)| (name.clone(), value.as_str().expect("text").to_owned()))
            .collect()
    }

    fn target(self, at: usize) -> Target {
        let value = self.value(at);
        Target {
            url: value["url"].as_str().expect("a URL").to_owned(),
            header: value["header"].as_str().map(str::to_owned),
        }
    }
}

fn outcome(outcome: Outcome) -> Value {
    json!({ "code": outcome.code, "stdout": outcome.stdout })
}

fn signature(of: &Signature) -> Value {
    json!({ "name": of.name, "email": of.email, "date": of.date })
}

fn record(of: &CommitRecord) -> Value {
    json!({
        "tree": of.tree,
        "parents": of.parents,
        "author": signature(&of.author),
        "committer": signature(&of.committer),
        "message": of.message,
        "keeps": of.keeps,
        "signed": of.signed,
    })
}

fn record_from(value: &Value) -> CommitRecord {
    let text = |value: &Value| value.as_str().expect("text").to_owned();
    let signature = |value: &Value| Signature {
        name: text(&value["name"]),
        email: text(&value["email"]),
        date: text(&value["date"]),
    };
    let parents = value["parents"].as_array().expect("parents").iter();
    CommitRecord {
        tree: text(&value["tree"]),
        parents: parents.map(text).collect(),
        author: signature(&value["author"]),
        committer: signature(&value["committer"]),
        message: text(&value["message"]),
        keeps: value["keeps"] == true,
        signed: value["signed"] == true,
    }
}

pub fn remotes(list: &[Remote]) -> Value {
    list.iter()
        .map(|remote| json!({ "name": remote.name, "url": remote.url }))
        .collect()
}

pub fn source(of: Option<&Source>) -> Value {
    of.map_or(
        Value::Null,
        |of| json!({ "value": of.value, "key": of.key, "origin": of.origin }),
    )
}

fn person(of: &Person) -> Value {
    json!({
        "resolved": of.resolved.as_ref().map(|who| json!({ "name": who.name, "email": who.email })),
        "name": source(of.name.as_ref()),
        "email": source(of.email.as_ref()),
    })
}

fn identity(of: &Identity) -> Value {
    json!({ "author": person(&of.author), "committer": person(&of.committer) })
}

fn same_work(of: Option<SameWork>) -> Value {
    of.map_or(
        Value::Null,
        |of| json!({ "from": of.from, "after": of.after }),
    )
}

/// The command's answer where a mender of a folder says whether it mended it, and the folders it was asked of.
async fn mending(git: &Git, args: Args<'_>) -> Value {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (kept, mends) = (asked.clone(), args.value(2) == true);
    let mender = Arc::new(move |at: PathBuf, _| {
        kept.lock().expect("asked").push(at);
        async move { mends }.boxed()
    });
    let held = git.mending_under(&args.path(1), mender);
    let said = git.git(&args.path(0), args.list(3)).await.ok();
    drop(held);
    json!({ "said": said, "asked": *asked.lock().expect("asked") })
}

/// Calls a function by its name in the TypeScript.
pub async fn call(git: &Git, function: &str, args: &Value) -> Result<Value, GitFailed> {
    let args = Args(args);
    let cwd = PathBuf::from(args.maybe(0).unwrap_or_default());
    let cwd: &Path = &cwd;
    Ok(match function {
        "git" => json!(git.git(cwd, args.list(1)).await?),
        "foreground" => json!(git.foreground().git(cwd, args.list(1)).await?),
        "gitWithin" => {
            let within = Duration::from_millis(args.value(0).as_u64().expect("a time"));
            json!(git.git_within(within, &args.path(1), args.list(2)).await?)
        }
        "gitOutcome" => outcome(git.outcome(cwd, args.list(1)).await),
        "gitWith" => {
            let at = args.path(1);
            let said = git.git_with(args.variables(0), &at, args.list(2));
            json!(said.await?)
        }
        "gitOutcomeWith" => {
            let at = args.path(1);
            let said = git.outcome_with(args.variables(0), &at, args.list(2));
            outcome(said.await)
        }
        "gitExactly" => json!(git.exactly(cwd, args.list(1)).await?),
        "gitWithInput" => json!(git.with_input(cwd, args.text(1), args.list(2)).await?),
        "looking" => json!(git.looking().git(cwd, args.list(1)).await?),
        "untouched" => {
            let args = args.list(1);
            let said = git.untouched(cwd, async |git| git.git(cwd, args).await);
            json!(said.await??)
        }
        "mending" => mending(git, args).await,
        "branchRemoteIn" => {
            if let Some(url) = args.value(3)["url"].as_str() {
                let parent = args.value(3)["parent"].as_array().expect("a path").iter();
                let path = parent.map(|part| part.as_str().expect("text").to_owned());
                let named = Named {
                    path: path.collect(),
                    addresses: vec![],
                };
                let parent = Parent {
                    named,
                    source: None,
                };
                git.forks().tell(url, Some(parent), 1, Place::default());
            }
            let target = serde_json::from_value(args.value(2).clone()).expect("a target");
            json!(git.branch_remote_in(cwd, args.text(1), target).await)
        }
        "committerIdentity" => {
            let said = git.committer_identity(cwd, git.environment()).await;
            json!({ "as": said.env, "warning": said.warning })
        }
        "identityIn" => identity(&git.identity_in(cwd, git.environment()).await),
        "sshHostName" => json!(git.ssh_host_name(args.text(0)).await),
        "reachedRemote" => {
            let known = args.list(1);
            let reached = git.reached_remote(args.text(0), |host| known.contains(&host));
            json!(reached.await)
        }
        _ => match commits(git, cwd, function, args).await? {
            Some(value) => value,
            None => match remote(git, cwd, function, args).await? {
                Some(value) => value,
                None => checkouts(git, cwd, function, args).await?,
            },
        },
    })
}

/// The functions of commits, trees and what holds what; none for another.
async fn commits(
    git: &Git,
    cwd: &Path,
    function: &str,
    args: Args<'_>,
) -> Result<Option<Value>, GitFailed> {
    let head = args.maybe(2).unwrap_or("HEAD");
    Ok(Some(match function {
        "blobBase64" => {
            let most = args.value(2).as_u64().map(|most| most as usize);
            json!(git.blob_base64(cwd, args.text(1), most).await?)
        }
        "patchIdsOf" => json!(git.patch_ids_of(cwd, &args.list(1)).await?),
        "treeOf" => json!(git.tree_of(cwd).await?),
        "workTreeOf" => json!(git.work_tree_of(cwd).await?),
        "sameWork" => json!(git.same_work(cwd, args.text(1), args.text(2)).await),
        "commitTree" => {
            let made = git.commit_tree(cwd, args.text(1), args.text(2), args.text(3));
            json!(made.await?)
        }
        "commitRecord" => record(&git.commit_record(cwd, args.text(1)).await?),
        "signsCommits" => json!(git.signs_commits(cwd).await),
        "recommit" => {
            let record = record_from(args.value(1));
            let (parents, sign) = (args.list(2), args.value(4) == true);
            let made = git.recommit(cwd, &record, &parents, args.text(3), sign);
            json!(made.await?)
        }
        "commitOf" => json!(git.commit_of(cwd, args.text(1)).await?),
        "commitsOf" => json!(git.commits_of(cwd, &args.list(1)).await),
        "isUnder" => json!(git.is_under(cwd, args.text(1), args.text(2)).await),
        "inBranchOrItsRemote" => {
            let there = git.in_branch_or_its_remote(cwd, args.text(1), args.text(2));
            json!(there.await)
        }
        "countBetween" => json!(git.count_between(cwd, args.text(1), args.text(2)).await?),
        "logBetween" => {
            let listed = git.log_between(cwd, args.text(1), args.text(2), args.text(3));
            json!(listed.await?)
        }
        "commitsAhead" => json!(git.commits_ahead(cwd, args.text(1), head).await?),
        "onHead" => json!(git.on_head(cwd, args.text(1)).await),
        "sameWorkOn" => {
            let tips = args.list(3);
            let same = git.same_work_on(cwd, args.text(1), args.text(2), &tips);
            same_work(same.await)
        }
        "madeOnto" => {
            let tips = args.list(3);
            let made = git.made_onto(cwd, args.text(1), args.text(2), &tips);
            made.await.map_or(
                Value::Null,
                |made| json!({ "made": made.made, "after": made.after }),
            )
        }
        "madeAgainOn" => json!(git.made_again_on(cwd, args.text(1), &args.list(2)).await),
        "sameTree" => json!(git.same_tree(cwd, args.text(1), args.text(2)).await),
        _ => return Ok(None),
    }))
}

/// The functions that reach a remote, or read what the clone knows of one; none for another.
async fn remote(
    git: &Git,
    cwd: &Path,
    function: &str,
    args: Args<'_>,
) -> Result<Option<Value>, GitFailed> {
    let target = || args.target(1);
    let origin = |at: usize| args.maybe(at).unwrap_or("origin");
    Ok(Some(match function {
        "gitSignInFor" => json!(git.git_sign_in_for(cwd, args.text(1)).await),
        "remoteTip" => json!(git.remote_tip(cwd, &target(), args.text(2)).await),
        "askedRemoteTip" => json!(git.asked_remote_tip(cwd, &target(), args.text(2)).await?),
        "remoteHasRefs" => json!(git.remote_has_refs(cwd, &target()).await?),
        "fetchedInto" => {
            let target = target();
            let fetched = git.fetched_into(cwd, &target, args.text(2), args.text(3));
            json!(fetched.await?)
        }
        "fetchInto" => {
            let target = target();
            let fetched = git.fetch_into(cwd, &target, args.text(2), args.text(3));
            json!(fetched.await)
        }
        "fetchedRefs" => {
            let refs = args.value(2).as_array().expect("refs").iter();
            let refs: Vec<RefInto<'_>> = refs
                .map(|one| RefInto {
                    from: one["from"].as_str().expect("a ref"),
                    into: one["into"].as_str().expect("a ref"),
                })
                .collect();
            git.fetched_refs(cwd, &target(), &refs).await?;
            Value::Null
        }
        "remoteHeads" => {
            let heads = git.remote_heads(cwd, &target()).await;
            let head = |head: &althar_git::remotes::Head| json!({ "name": head.name, "commit": head.commit });
            heads.map_or(Value::Null, |heads| heads.iter().map(head).collect())
        }
        "branchOn" => match git.branch_on(cwd, &target(), args.text(2)).await {
            BranchOn::At(commit) => json!({ "at": commit }),
            BranchOn::NotThere => json!("not there"),
            BranchOn::Unasked => json!("unasked"),
        },
        "fetchSpecs" => json!(git.fetch_specs(cwd, &target(), &args.list(2)).await),
        "cloneInto" => json!(git.clone_into(cwd, args.text(1), &args.target(2)).await?),
        "defaultBranch" => json!(git.default_branch(cwd, origin(1)).await),
        "fetchBranch" => json!(git.fetch_branch(cwd, args.text(1), origin(2)).await),
        "fetchRemote" => json!(git.fetch_remote(cwd, args.text(1)).await),
        "remoteUrls" => json!(git.remote_urls(cwd).await?),
        "namedRemotes" => {
            let which = match args.maybe(1) {
                Some("push") => Which::Push,
                _ => Which::Fetch,
            };
            remotes(&git.named_remotes(cwd, which).await?)
        }
        "pushTo" => {
            let push = Push {
                commit: args.maybe(3),
                lease: args.maybe(4),
                onto: args.maybe(5),
            };
            json!(git.push_to(cwd, &target(), args.text(2), push).await?)
        }
        "remoteOf" => json!(git.remote_of(cwd, args.text(1)).await),
        "remoteBranches" => json!(git.remote_branches(cwd, args.text(1), args.text(2)).await),
        _ => return Ok(None),
    }))
}

/// The functions of checkouts and what they hold.
async fn checkouts(
    git: &Git,
    cwd: &Path,
    function: &str,
    args: Args<'_>,
) -> Result<Value, GitFailed> {
    let path = || args.path(1);
    Ok(match function {
        "repairWorktree" => json!(git.repair_worktree(cwd, &path()).await?),
        "ignoredAmong" => json!(git.ignored_among(cwd, &args.list(1)).await?),
        "topLevel" => json!(git.top_level(cwd).await?),
        "startRepository" => json!(git.start_repository(cwd).await?),
        "commitFirst" => json!(git.commit_first(cwd).await?),
        "branchExists" => json!(git.branch_exists(cwd, args.text(1)).await),
        "currentBranch" => json!(git.current_branch(cwd).await),
        "addWorktree" => {
            let added = path();
            let added = git.add_worktree(cwd, &added, args.text(2), args.text(3));
            json!(added.await?)
        }
        "addDetachedWorktree" => {
            json!(
                git.add_detached_worktree(cwd, &path(), args.text(2))
                    .await?
            )
        }
        "restoreWorktree" => json!(git.restore_worktree(cwd, &path(), args.text(2)).await?),
        "restoreDetachedWorktree" => {
            let restored = path();
            let restored = git.restore_detached_worktree(cwd, &restored, args.text(2));
            json!(restored.await?)
        }
        "trackedStatus" => {
            let submodules = match args.maybe(1) {
                Some("dirty") => Submodules::AtTheirCommit,
                _ => Submodules::LeftOut,
            };
            json!(git.tracked_status(cwd, submodules).await?)
        }
        "addReadCopy" => {
            let refs = args.value(3).as_array().expect("refs").iter();
            let word = |value: &'_ Value| value.as_str().expect("text").to_owned();
            let refs: Vec<(String, String)> =
                refs.map(|one| (word(&one[0]), word(&one[1]))).collect();
            let refs: Vec<(&str, &str)> = refs
                .iter()
                .map(|(name, at)| (name.as_str(), at.as_str()))
                .collect();
            json!(git.add_read_copy(cwd, &path(), args.text(2), &refs).await?)
        }
        "changedFiles" => json!(git.changed_files(cwd).await?),
        "untrackedFiles" => json!(git.untracked_files(cwd).await?),
        "uncommittedFiles" => json!(git.uncommitted_files(cwd).await?),
        _ => panic!("no function is named {function}"),
    })
}
