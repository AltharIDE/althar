//! A test's code host, in place of every service (apps/desktop/src/runtime/fakeConnectors.ts): GitHub, answered by the
//! connectors' fake service in the runtime's own process, on an instance at <https://github.test>, which no network reaches.
//! Its repositories are kestrel/api, with one issue, and kestrel/web where `ALTHAR_FAKE_REMOTE_WEB` is set, with the pull
//! requests `ALTHAR_FAKE_PULLS` lists for a test to review, its token said to reach only some of the account's where
//! `ALTHAR_FAKE_LIMITED` is set. A pasted token connects it, and so does gh's sign-in, which is signed in to it. Each other
//! thing a test sets of it is a field of [`FakeCodeHost`].

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, Weak};
use std::time::Duration;

use althar_connectors::checks::access::{
    AccessInput, AccessLine, AccessNeed, AccessReason, AccessReport, AccessState,
};
use althar_connectors::checks::probe::{PushAnswer, push_answer};
use althar_connectors::code_hosts::branch_copy::{CopyMerge, CopyMerged, MergeInCopy};
use althar_connectors::errors::Reason;
use althar_connectors::http::{Fetch, NoReply, Request, Response};
use althar_connectors::model::{CheckState, Limited, LimitedBy, MergeRules, Product};
use althar_connectors::products::{Hosted, ProductInfo, info_of};
use althar_connectors::testing::{
    FakeCheck, FakeFailure, FakeIssue, FakePullRequest, FakeService, FakeServiceOptions, HostActs,
    WaitsFor,
};
use althar_kit::clock::{Clock as _, SystemClock};
use althar_rt_place::connections::{
    Apps, Checks, CliTokens, CliTool, CliUnanswered, Connectors, Makes, Offered,
};
use althar_rt_read::TakesPictures;
use althar_web::{Secret, Web};
use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::is_faked;

/// How soon a call held is looked at again.
const HELD: Duration = Duration::from_millis(20);

/// Where it is.
const HOST: &str = "https://github.test";
/// Its API's root.
const API: &str = "https://github.test/api/v3";

/// The page a token's reach is changed on.
const TOKENS: &str = "https://github.test/settings/personal-access-tokens";

/// A test's code host, where its environment asks for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeCodeHost {
    /// The file that says what other people do on it, where a test says (`ALTHAR_FAKE_HOST_ACTS`).
    acts: Option<PathBuf>,
    /// Where a push to its repositories goes (`ALTHAR_FAKE_REMOTE`), but for one a test of several gives its own
    /// ([`remote_of`]). A pull request's head follows its branch there.
    remote: Option<String>,
    /// kestrel/web is there too, as a test gives it somewhere to push.
    web: bool,
    /// It takes pictures in its conversations, as GitHub's own does, but where `ALTHAR_FAKE_NO_PICTURES` is set.
    pictures: bool,
    /// The checks every pull request's commits have, as JSON (`ALTHAR_FAKE_CHECKS`); else those a test sets.
    checks: Option<String>,
    /// The file once there the named checks have passed (`ALTHAR_FAKE_CHECKS_PASS`).
    passes: Option<PathBuf>,
    /// What a merge into main requires, as JSON (`ALTHAR_FAKE_RULES`).
    rules: Option<String>,
    /// Merges go into its queue (`ALTHAR_FAKE_QUEUE`).
    queue: bool,
    /// The file each method's calls wait for, as JSON (`ALTHAR_FAKE_HELD`): as a host far away takes its time.
    held: Option<String>,
    /// The file each method's calls are refused by while it is there, in the words it holds, as JSON
    /// (`ALTHAR_FAKE_REFUSED`).
    refused: Option<String>,
    /// Its token reaches some of the account's repositories (`ALTHAR_FAKE_LIMITED`).
    limited: bool,
    /// Pull requests someone else opened on kestrel/api, as JSON (`ALTHAR_FAKE_PULLS`), numbered from 1 in the order given:
    /// each its head commit, which the test pushed to the remote as refs/pull/<n>/head.
    pulls: Option<String>,
}

/// A check a test names.
#[derive(Clone, Deserialize)]
struct NamedCheck {
    name: String,
    state: CheckState,
    log: Option<String>,
    url: Option<String>,
}

impl NamedCheck {
    fn ran(&self, passed: bool) -> FakeCheck {
        let state = if passed {
            CheckState::Passed
        } else {
            self.state
        };
        FakeCheck {
            log: self.log.clone().map(Ok),
            url: self.url.clone(),
            ..FakeCheck::new(self.name.clone(), state)
        }
    }
}

/// A pull request a test lists.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pull {
    title: String,
    author: String,
    head_sha: String,
}

/// What a test wrote as JSON in one of its settings. One that doesn't read is the test's fault, and stops it.
fn said<T: DeserializeOwned>(name: &str, said: Option<&String>) -> Option<T> {
    let read = said.map(|said| serde_json::from_str(said));
    read.map(|read| read.unwrap_or_else(|error| panic!("{name} doesn't read: {error}")))
}

/// Where a push to the repository of a name goes, where a test of several gives it a remote of its own
/// (`ALTHAR_FAKE_REMOTE_<NAME>`), whatever the names.
fn remote_of(name: &str) -> Option<String> {
    std::env::var(format!("ALTHAR_FAKE_REMOTE_{}", name.to_uppercase())).ok()
}

/// The commit a branch is at in a repository on this computer, bare or not, read from git's own files: as a host knows a push
/// the moment it lands. None for one over HTTP, or a branch that isn't there.
fn branch_at(remote: &str, branch: &str) -> Option<String> {
    if remote.is_empty() || remote.starts_with("http:") || remote.starts_with("https:") {
        return None;
    }
    let own = Path::new(remote).join(".git");
    let git = if own.exists() { own } else { remote.into() };
    let name = format!("refs/heads/{branch}");
    let loose = std::fs::read_to_string(git.join(&name)).unwrap_or_default();
    if !loose.trim().is_empty() {
        return Some(loose.trim().to_owned());
    }
    let packed = std::fs::read_to_string(git.join("packed-refs")).ok()?;
    let mut packed = packed.lines().filter_map(|line| line.split_once(' '));
    let found = packed.find(|(_, packed)| *packed == name);
    found.map(|(commit, _)| commit.to_owned())
}

/// Until the test has written the file.
async fn until_there(gate: &Path) {
    while !gate.exists() {
        SystemClock.sleep(HELD).await;
    }
}

impl FakeCodeHost {
    /// It, where a test starts the runtime with fakes, or with it alone.
    pub fn read(text: &impl Fn(&str) -> Option<String>) -> Option<Self> {
        let alone = text("ALTHAR_FAKE_CONNECTORS").as_deref() == Some("github");
        let is_set = |name| text(name).is_some();
        (is_faked(text) || alone).then(|| Self {
            acts: text("ALTHAR_FAKE_HOST_ACTS").map(PathBuf::from),
            remote: text("ALTHAR_FAKE_REMOTE"),
            web: is_set("ALTHAR_FAKE_REMOTE_WEB"),
            pictures: !is_set("ALTHAR_FAKE_NO_PICTURES"),
            checks: text("ALTHAR_FAKE_CHECKS"),
            passes: text("ALTHAR_FAKE_CHECKS_PASS").map(PathBuf::from),
            rules: text("ALTHAR_FAKE_RULES"),
            queue: is_set("ALTHAR_FAKE_QUEUE"),
            held: text("ALTHAR_FAKE_HELD"),
            refused: text("ALTHAR_FAKE_REFUSED"),
            limited: is_set("ALTHAR_FAKE_LIMITED"),
            pulls: text("ALTHAR_FAKE_PULLS"),
        })
    }

    /// Whether its connection takes pictures, for the reads.
    pub fn takes_pictures(&self) -> TakesPictures {
        match self.pictures {
            true => |_, _, _| true,
            false => |_, _, _| false,
        }
    }

    /// What a call waits for before it answers: the test's own file for its method, what is done on the host, and, where the
    /// test refuses it now, its refusal, which it then meets.
    fn waits_for(&self, itself: &Arc<OnceLock<Weak<FakeService>>>) -> WaitsFor {
        type Files = HashMap<String, PathBuf>;
        let held: Files = said("ALTHAR_FAKE_HELD", self.held.as_ref()).unwrap_or_default();
        let refused: Files = said("ALTHAR_FAKE_REFUSED", self.refused.as_ref()).unwrap_or_default();
        let acts = self.acts.clone().map(|path| Arc::new(HostActs::from(path)));
        let itself = itself.clone();
        Arc::new(move |method| {
            let host = itself.get().and_then(Weak::upgrade);
            let gate = held.get(method).cloned();
            let refuses = refused.get(method).cloned();
            let (acts, method) = (acts.clone(), method.to_owned());
            Box::pin(async move {
                if let Some(gate) = gate {
                    until_there(&gate).await;
                }
                let Some(host) = host else { return };
                let act = || {
                    if let Some(acts) = &acts {
                        acts.take(&host);
                    }
                };
                act();
                // Held, as by a slow host: what is done on it meanwhile is read again until it lets go.
                while host.is_held(&method) {
                    SystemClock.sleep(HELD).await;
                    act();
                }
                let why = refuses.and_then(|refuses| std::fs::read_to_string(refuses).ok());
                if let Some(message) = why {
                    let failure = FakeFailure {
                        status: Some(405),
                        message: Some(message),
                        ..FakeFailure::default()
                    };
                    host.fail_next(&method, Reason::Rejected, failure);
                }
            })
        })
    }

    fn options(&self, itself: &Arc<OnceLock<Weak<FakeService>>>) -> FakeServiceOptions {
        let remote = self.remote.clone().unwrap_or_default();
        let checks: Option<Vec<NamedCheck>> = said("ALTHAR_FAKE_CHECKS", self.checks.as_ref());
        let rules: Option<MergeRules> = said("ALTHAR_FAKE_RULES", self.rules.as_ref());
        let passes = self.passes.clone();
        FakeServiceOptions {
            push_url: Some(Arc::new(move |path| {
                let own = path.last().and_then(|name| remote_of(name));
                own.unwrap_or_else(|| remote.clone())
            })),
            branch_at: Some(Arc::new(branch_at)),
            web_url: Some(HOST.to_owned()),
            waits_for: Some(self.waits_for(itself)),
            pictures: Some(self.pictures),
            checks_for: checks.map(|checks| {
                let ran = move |_: u64, _: &str| {
                    let passed = passes.as_deref().is_some_and(Path::exists);
                    Some(checks.iter().map(|check| check.ran(passed)).collect())
                };
                Arc::new(ran) as _
            }),
            rules_of: rules.map(|rules| Arc::new(move |_| rules.clone()) as _),
            ..FakeServiceOptions::of(Product::GitHub)
        }
    }

    /// It, with its repositories and what is on them.
    fn service(&self) -> Arc<FakeService> {
        let itself: Arc<OnceLock<Weak<FakeService>>> = Arc::default();
        let github = Arc::new(FakeService::new(self.options(&itself)));
        let _ = itself.set(Arc::downgrade(&github));
        github.add_repository(&["kestrel", "api"]);
        if self.queue {
            github.merge_queue();
        }
        if self.web {
            github.add_repository(&["kestrel", "web"]);
        }
        if self.limited {
            github.limit_reach(Some(Limited {
                by: LimitedBy::Token,
                url: Some(TOKENS.to_owned()),
                owner: None,
            }));
        }
        github.add_issue(FakeIssue {
            body: "It should retry.".to_owned(),
            ..FakeIssue::new("kestrel/api#12", "Checkout gives up after one try")
        });
        let pulls: Option<Vec<Pull>> = said("ALTHAR_FAKE_PULLS", self.pulls.as_ref());
        for pull in pulls.unwrap_or_default() {
            github.add_pull_request(FakePullRequest {
                path: vec!["kestrel".to_owned(), "api".to_owned()],
                title: pull.title,
                author: pull.author,
                head_sha: Some(pull.head_sha),
                ..FakePullRequest::default()
            });
        }
        github
    }

    /// It alone, as what there is to connect to.
    pub fn connectors(&self, web: &Web) -> Connectors {
        let github = self.service();
        let made = github.clone();
        let make: Makes = Arc::new(move |_| made.adapter());
        // Where a test pushes over HTTP to a server of its own on this computer: the only address these tests reach.
        let pushed = self.remote.clone();
        let pushed = pushed.filter(|remote| remote.starts_with("http://127.0.0.1:"));
        let web: Arc<dyn Fetch> = Arc::new(web.clone());
        let access: Checks = Arc::new(move |input: AccessInput| {
            let (github, pushed, web) = (github.clone(), pushed.clone(), web.clone());
            Box::pin(async move {
                let report = github.access(&input).await;
                match pushed {
                    Some(remote) => {
                        pushes_to(
                            &remote,
                            AccessInput {
                                fetch: web,
                                ..input
                            },
                            report,
                        )
                        .await
                    }
                    None => report,
                }
            })
        });
        let hosted = Hosted {
            web_url: HOST,
            api_url: API,
        };
        let only = Offered {
            info: ProductInfo {
                hosted: Some(hosted),
                ..*info_of(Product::GitHub)
            },
            make: Some(make),
            access: Some(access),
        };
        Connectors {
            products: vec![only],
            callback_port: 0,
            ..Connectors::live(
                Apps::default(),
                Arc::new(NoNetwork),
                Arc::new(FakeGh),
                Arc::new(NoCopies),
            )
        }
    }
}

/// GitHub's check asks a test's server git's first question of a push, as the real check does, and says the repository it
/// refuses (`checkedPush`).
async fn pushes_to(remote: &str, input: AccessInput, mut report: AccessReport) -> AccessReport {
    let answer = push_answer(&input, remote, Secret::new("Basic e2e")).await;
    if answer == PushAnswer::No {
        let pushes = |line: &&mut AccessLine| line.need == AccessNeed::Push;
        for line in report.lines.iter_mut().filter(pushes) {
            *line = AccessLine {
                reason: Some(AccessReason::NoPush {
                    names: vec!["kestrel/api".to_owned()],
                    url: Some("https://github.com/settings/personal-access-tokens".to_owned()),
                }),
                ..AccessLine::new(AccessNeed::Push, AccessState::No)
            };
        }
    }
    report
}

struct NoNetwork;

impl Fetch for NoNetwork {
    fn fetch(&self, _: Request) -> BoxFuture<'_, Result<Response, NoReply>> {
        Box::pin(async { Err(NoReply("Error: The end-to-end tests reach no network")) })
    }
}

/// gh, signed in to the fake GitHub alone.
struct FakeGh;

impl CliTokens for FakeGh {
    fn token<'a>(
        &'a self,
        tool: CliTool,
        host: &'a str,
    ) -> BoxFuture<'a, Result<Option<Secret>, CliUnanswered>> {
        let its = tool == CliTool::Gh && host == "github.test";
        Box::pin(async move { Ok(its.then(|| Secret::new("made-up-for-a-test"))) })
    }
}

/// Merges in no copy: every branch of these tests is brought up to date on its host.
pub(super) struct NoCopies;

impl MergeInCopy for NoCopies {
    fn merge(&self, _: CopyMerge) -> BoxFuture<'_, CopyMerged> {
        let words = "The end-to-end tests merge in no copy".to_owned();
        Box::pin(async { CopyMerged::Refused(words) })
    }
}

#[cfg(test)]
mod tests {
    use althar_connectors::json::Num;
    use althar_connectors::model::{CodeHost as _, MergeHow, NewChange};

    use super::*;

    fn host(set: &[(&str, &str)]) -> Option<FakeCodeHost> {
        FakeCodeHost::read(&|name| {
            let found = set.iter().find(|(one, _)| *one == name);
            found.map(|(_, value)| (*value).to_owned())
        })
    }

    #[tokio::test]
    async fn sees_each_push_while_a_pull_request_is_open() {
        let folder = tempfile::tempdir().unwrap();
        let heads = folder.path().join("refs/heads/althar");
        std::fs::create_dir_all(&heads).unwrap();
        let packed = "# pack-refs with: peeled\nc0ffee1 refs/heads/althar/retry\n";
        std::fs::write(folder.path().join("packed-refs"), packed).unwrap();
        let remote = folder.path().to_str().unwrap();
        let set = [("ALTHAR_FAKE_AGENTS", "1"), ("ALTHAR_FAKE_REMOTE", remote)];
        let github = host(&set).unwrap().service();
        let path = ["kestrel".to_owned(), "api".to_owned()];
        let api = github.repository(&path).await.unwrap();
        let asked = NewChange {
            title: "Retry".to_owned(),
            body: String::new(),
            source: "althar/retry".to_owned(),
            target: "main".to_owned(),
            draft: false,
            from: None,
        };
        let opened = github.open_change(&api, &asked).await.unwrap();
        assert_eq!(opened.head_sha.as_deref(), Some("c0ffee1"));
        github.set_checks(1, &[FakeCheck::new("verify", CheckState::Failed)]);
        let checks = async |sha: &str| github.checks(&api, sha, false).await.unwrap().len();
        assert_eq!(checks("c0ffee1").await, 1);
        std::fs::write(heads.join("retry"), "c0ffee2\n").unwrap();
        assert_eq!(checks("c0ffee2").await, 0);
        // Read before the push, its merge is refused; read after, it isn't.
        let refused = github
            .merge(&api, &opened, MergeHow::default())
            .await
            .unwrap_err();
        assert_eq!(refused.message, "Head branch was modified");
        let read = async || github.change(&api, opened.number, false).await.unwrap();
        // Told of one before it is pushed, it keeps what its checks are said to be then.
        github.push_to(1, Some("c0ffee3"));
        std::fs::write(heads.join("retry"), "c0ffee3\n").unwrap();
        github.set_checks(1, &[FakeCheck::new("verify", CheckState::Passed)]);
        github.push_to(1, Some("c0ffee3"));
        assert_eq!(checks("c0ffee3").await, 1);
        let now = read().await;
        github.merge(&api, &now, MergeHow::default()).await.unwrap();
        std::fs::write(heads.join("retry"), "c0ffee4\n").unwrap();
        assert_eq!(read().await.head_sha.as_deref(), Some("c0ffee3"));
    }

    #[tokio::test]
    async fn is_as_the_spec_sets_it() {
        assert_eq!(host(&[]), None);
        assert!(host(&[("ALTHAR_FAKE_CONNECTORS", "github")]).is_some());
        let folder = tempfile::tempdir().unwrap();
        let passes = folder.path().join("passed");
        let refuses = folder.path().join("refused");
        let refused = serde_json::json!({ "change": refuses }).to_string();
        let github = host(&[
            ("ALTHAR_FAKE_AGENTS", "1"),
            ("ALTHAR_FAKE_REMOTE", "/all.git"),
            ("ALTHAR_FAKE_REMOTE_WEB", "/web.git"),
            (
                "ALTHAR_FAKE_PULLS",
                r#"[{"title":"Retry","author":"mira","headSha":"abc"}]"#,
            ),
            (
                "ALTHAR_FAKE_CHECKS",
                r#"[{"name":"test","state":"running"}]"#,
            ),
            ("ALTHAR_FAKE_CHECKS_PASS", passes.to_str().unwrap()),
            ("ALTHAR_FAKE_REFUSED", &refused),
            (
                "ALTHAR_FAKE_RULES",
                r#"{"requiredChecks":["test"],"needs":[]}"#,
            ),
        ]);
        let github = github.unwrap().service();
        let path = |name: &str| ["kestrel".to_owned(), name.to_owned()];
        let api = github.repository(&path("api")).await.unwrap();
        let web = github.repository(&path("web")).await.unwrap();
        assert_eq!(github.push_target(&api).await.unwrap().url, "/all.git");
        assert_eq!(web.path, path("web"));
        let pull = github.change(&api, Num(1.0), false).await.unwrap();
        assert_eq!(
            (pull.title.as_str(), pull.head_sha.as_deref()),
            ("Retry", Some("abc"))
        );
        let state = async || github.checks(&api, "abc", false).await.unwrap()[0].state;
        assert_eq!(state().await, CheckState::Running);
        std::fs::write(&passes, "").unwrap();
        assert_eq!(state().await, CheckState::Passed);
        assert!(github.merge_rules(&api, &pull).is_some());
        // Refused while the file is there, in its words.
        std::fs::write(&refuses, "A review is required").unwrap();
        let failed = github.change(&api, Num(1.0), false).await.unwrap_err();
        assert_eq!(
            (failed.message.as_str(), failed.status),
            ("A review is required", Some(405))
        );
        std::fs::remove_file(&refuses).unwrap();
        assert!(github.change(&api, Num(1.0), false).await.is_ok());
    }
}
