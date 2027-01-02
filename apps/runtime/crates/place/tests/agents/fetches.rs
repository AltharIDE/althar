//! What is fetched to run (packages/runtime/tests/workspace/launches/branchRunsHosted.test.ts and branchRuns.test.ts):
//! through the connection to the host where there is one, by the ref the host keeps for it, and why not where it can't be.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use althar_connectors::model::Product;
use althar_connectors::products::info_of;
use althar_connectors::testing::{FakePullRequest, FakeService, FakeServiceOptions};
use althar_git::forks::{Named, Parent, Place};
use althar_rt_place::connections::fetches::{Fetches, Wanted};
use althar_rt_place::connections::{Offered, Pasted};
use althar_web::Secret;
use althar_wire::generated::OfferedRefs;
use serde_json::{Value, json};

use crate::connections::{Case, by};

const PROJECT: &str = "proj_00000000000000000000000000000001";
const HOST: &str = "https://github.test";

fn git(cwd: &Path, args: &[&str]) -> String {
    let named = ["-c", "user.name=Test", "-c", "user.email=test@althar.test"];
    let ended = Command::new("git")
        .args(named.iter().chain(args))
        .current_dir(cwd)
        .output()
        .unwrap();
    assert!(ended.status.success(), "git {args:?}: {ended:?}");
    String::from_utf8(ended.stdout).unwrap().trim().to_owned()
}

/// The person's repository, its origin on a host only the connection reaches, and what is there: a branch nobody here pulled,
/// with a pull request open from it, and a fork's pull request, its commit at the host's ref for it alone.
struct Hosted {
    _held: tempfile::TempDir,
    here: PathBuf,
    bare: PathBuf,
    /// The commit of the branch, and the fork's.
    branch: String,
    fork: String,
}

impl Hosted {
    fn new() -> Self {
        let held = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(held.path()).unwrap();
        let (here, bare, other) = (root.join("api"), root.join("api.git"), root.join("other"));
        for folder in [&here, &other] {
            std::fs::create_dir(folder).unwrap();
        }
        let commit = |at: &Path, says: &str| {
            std::fs::write(at.join("serve.sh"), says).unwrap();
            git(at, &["add", "."]);
            git(at, &["commit", "-q", "-m", says]);
        };
        git(&here, &["init", "-q", "-b", "main"]);
        commit(&here, "Serve");
        git(
            &here,
            &[
                "remote",
                "add",
                "origin",
                &format!("{HOST}/meridian/api.git"),
            ],
        );
        git(
            &root,
            &["init", "-q", "--bare", "-b", "main", bare.to_str().unwrap()],
        );
        git(&here, &["push", "-q", bare.to_str().unwrap(), "main"]);
        git(&other, &["clone", "-q", bare.to_str().unwrap(), "."]);
        git(&other, &["switch", "-q", "-c", "feature/find-a-pro"]);
        commit(&other, "Add a services directory");
        git(&other, &["push", "-q", "origin", "feature/find-a-pro"]);
        let branch = git(&other, &["rev-parse", "HEAD"]);
        git(&other, &["switch", "-q", "--detach", "main"]);
        commit(&other, "Dark mode");
        git(&other, &["push", "-q", "origin", "HEAD:refs/pull/2/head"]);
        let fork = git(&other, &["rev-parse", "HEAD"]);
        Self {
            _held: held,
            here,
            bare,
            branch,
            fork,
        }
    }

    /// Its host, which has both pull requests, on `path`.
    fn service(&self, product: Product, path: &[&str]) -> Arc<FakeService> {
        let bare = self.bare.to_str().unwrap().to_owned();
        let service = Arc::new(FakeService::new(FakeServiceOptions {
            push_url: Some(Arc::new(move |_| bare.clone())),
            ..FakeServiceOptions::of(product)
        }));
        service.add_repository(path);
        let pull = |title: &str, source: &str, fork: bool| {
            let path = path.iter().map(|part| (*part).to_owned()).collect();
            service.add_pull_request(FakePullRequest {
                path,
                title: title.to_owned(),
                author: "sam".to_owned(),
                source: Some(source.to_owned()),
                fork: fork.then(|| vec!["sam".to_owned(), "api".to_owned()]),
                ..FakePullRequest::default()
            });
        };
        pull("Add a services directory", "feature/find-a-pro", false);
        pull("Dark mode", "dark-mode", true);
        service
    }

    /// A project of this repository's.
    fn project(&self) -> Value {
        let ones = |kind: &str| format!("{kind}_{}1", "0".repeat(31));
        let (binding, at) = (ones("repo"), "2026-11-01T09:00:00.000Z");
        let (person, device, location) = (ones("act"), ones("dev"), ones("loc"));
        json!({ "seed": [
            format!("INSERT INTO projects (id, name, slug, created_by_actor_id, created_at) VALUES ('{PROJECT}', 'Meridian', 'meridian', '{person}', '{at}')"),
            format!("INSERT INTO repository_bindings (id, project_id, slug, role, display_name, default_base_ref, created_at)
              VALUES ('{binding}', '{PROJECT}', 'api', 'primary', 'api', 'main', '{at}')"),
            format!("INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
              VALUES ('{location}', '{PROJECT}', '{binding}', '{device}', 'existing', '{}', 'ready', '{at}')", self.here.display()),
        ] })
    }
}

async fn on(hosted: &Hosted, service: Option<(Product, Arc<FakeService>)>) -> (Case, Fetches) {
    let product = service.as_ref().map(|(product, _)| *product);
    let offered = service.map(|(product, service)| Offered {
        make: Some(Arc::new(move |_| service.adapter())),
        access: None,
        ..Offered::from(info_of(product))
    });
    let case = Case::with(&hosted.project(), |connectors| {
        connectors.products = offered.into_iter().collect();
    })
    .await;
    if let Some(product) = product {
        let pasted = Pasted {
            product,
            web_url: Some(HOST.to_owned()),
            user: None,
            key: None,
            token: Secret::new("made-up"),
            connection_id: None,
        };
        case.connections.connect_token(pasted, by()).await.unwrap();
    }
    let parts = &case.parts;
    let fetches = Fetches::new(
        case.connections.clone(),
        parts.git.clone(),
        parts.reads.clone(),
        &parts.instance,
    );
    (case, fetches)
}

fn pull(which: &str) -> Wanted {
    Wanted::PullRequest(which.to_owned())
}

async fn why(fetches: &Fetches, hosted: &Hosted, wanted: Wanted) -> String {
    fetches.fetch(&hosted.here, &wanted).await.unwrap_err().0
}

async fn offered(fetches: &Fetches, text: Option<&str>) -> OfferedRefs {
    fetches.offered(PROJECT, text).await.unwrap().remove(0)
}

fn titles(offered: &OfferedRefs) -> Vec<&str> {
    let all = offered.pull_requests.iter();
    all.map(|one| one.title.as_str()).collect()
}

#[tokio::test]
async fn come_through_the_connection_a_branch_as_the_remotes_and_a_forks_by_the_hosts_ref() {
    let hosted = Hosted::new();
    let service = hosted.service(Product::GitHub, &["meridian", "api"]);
    let (_case, fetches) = on(&hosted, Some((Product::GitHub, service))).await;

    let listed = offered(&fetches, None).await;
    assert_eq!(listed.branches, ["main", "feature/find-a-pro"]);
    assert_eq!(titles(&listed), ["Dark mode", "Add a services directory"]);
    assert_eq!((listed.note, listed.unconnected), (None, None));
    let searched = offered(&fetches, Some(" services ")).await;
    assert_eq!(titles(&searched), ["Add a services directory"]);
    assert!(searched.branches.is_empty() && !searched.pull_requests[0].fork);
    assert!(listed.pull_requests[0].fork);

    let own = fetches.fetch(&hosted.here, &pull("#1")).await.unwrap();
    assert_eq!(own.label, "PR #1 · feature/find-a-pro");
    assert_eq!(own.at, "refs/remotes/origin/feature/find-a-pro");
    assert_eq!(own.commit, hosted.branch);
    let link = pull(&format!("{HOST}/meridian/api/pull/2"));
    let fork = fetches.fetch(&hosted.here, &link).await.unwrap();
    assert_eq!(fork.label, "PR #2 · dark-mode");
    assert_eq!(fork.at, "refs/althar/pull/2");
    assert_eq!(fork.commit, hosted.fork);
    let named = Wanted::Branch(" feature/find-a-pro ".to_owned());
    let branch = fetches.fetch(&hosted.here, &named).await.unwrap();
    assert_eq!(branch.commit, hosted.branch);
    assert_eq!(
        (branch.remote, own.remote),
        ("origin".into(), "origin".into())
    );
    let title = own.pull_request.and_then(|pull| pull.title);
    assert_eq!(title.as_deref(), Some("Add a services directory"));
    // Only refs came: no branch here moved, and nothing was checked out.
    assert_eq!(git(&hosted.here, &["branch", "--list"]), "* main");
    assert_eq!(git(&hosted.here, &["status", "--porcelain"]), "");
}

#[tokio::test]
async fn are_refused_in_words_where_what_is_asked_isnt_there_or_is_elsewhere() {
    let hosted = Hosted::new();
    let service = hosted.service(Product::GitHub, &["meridian", "api"]);
    let (_case, fetches) = on(&hosted, Some((Product::GitHub, service))).await;
    let branch = |name: &str| Wanted::Branch(name.to_owned());
    for (wanted, words) in [
        (
            pull("https://gitlab.com/meridian/api/-/merge_requests/1"),
            "That pull request is on gitlab.com/meridian/api, not github.test/meridian/api.",
        ),
        (
            pull(&format!("{HOST}/meridian/web/pull/1")),
            "That pull request is on github.test/meridian/web, not github.test/meridian/api.",
        ),
        (
            pull(&format!("{HOST}/meridian/api/issues/1")),
            "That link isn’t to a pull request.",
        ),
        (
            pull("twelve"),
            "Give the pull request’s number, as #12, or its link.",
        ),
        (
            pull("12"),
            "PR #12 isn’t on meridian/api, or Althar’s sign-in can’t see it.",
        ),
        (
            branch("find-a-person"),
            "origin has no branch called find-a-person. Branches like it: feature/find-a-pro.",
        ),
        (branch("zz"), "origin has no branch called zz."),
        (
            branch("--upload-pack=touch"),
            "“--upload-pack=touch” isn't a branch's name.",
        ),
        (branch("a..b"), "“a..b” isn't a branch's name."),
        (branch("  "), "That isn't a branch's name."),
    ] {
        assert_eq!(why(&fetches, &hosted, wanted).await, words);
    }
}

#[tokio::test]
async fn from_a_fork_come_by_data_centers_own_ref_and_say_so_where_it_is_gone() {
    let hosted = Hosted::new();
    git(
        &hosted.bare,
        &["update-ref", "refs/pull-requests/2/from", &hosted.fork],
    );
    let service = hosted.service(Product::BitbucketDataCenter, &["meridian", "api"]);
    service.add_pull_request(FakePullRequest {
        path: vec!["meridian".to_owned(), "api".to_owned()],
        title: "Light mode".to_owned(),
        author: "sam".to_owned(),
        source: Some("light-mode".to_owned()),
        fork: Some(vec!["sam".to_owned(), "api".to_owned()]),
        ..FakePullRequest::default()
    });
    let (_case, fetches) = on(&hosted, Some((Product::BitbucketDataCenter, service))).await;
    let got = fetches.fetch(&hosted.here, &pull("2")).await.unwrap();
    assert_eq!(got.commit, hosted.fork);
    assert_eq!(
        why(&fetches, &hosted, pull("3")).await,
        "PR #3’s branch is on a fork, and Althar can’t fetch a fork’s pull request from this host yet."
    );
}

fn forked(case: &Case) {
    let parent = Parent {
        named: Named {
            path: vec!["meridian".to_owned(), "api".to_owned()],
            ..Named::default()
        },
        source: None,
    };
    let url = format!("{HOST}/you/api.git");
    let at = case.ground.clock.shared().now_millis();
    (case.parts.git.forks()).tell(&url, Some(parent), at, Place::default());
}

#[tokio::test]
async fn of_a_fork_are_those_of_the_repository_it_came_from() {
    let hosted = Hosted::new();
    let url = format!("{HOST}/you/api.git");
    git(&hosted.here, &["remote", "set-url", "origin", &url]);
    let service = hosted.service(Product::GitHub, &["meridian", "api"]);
    service.add_repository(&["you", "api"]);
    let (case, fetches) = on(&hosted, Some((Product::GitHub, service))).await;
    forked(&case);
    let listed = offered(&fetches, None).await;
    assert_eq!(titles(&listed), ["Dark mode", "Add a services directory"]);
    assert_eq!(listed.note, None);
    // Each where the host's ref for it goes: the clone has no remote for its branch to be of.
    let own = fetches.fetch(&hosted.here, &pull("1")).await.unwrap();
    assert_eq!(
        (own.at.as_str(), &own.commit),
        ("refs/althar/pull/1", &hosted.branch)
    );
    let fork = fetches.fetch(&hosted.here, &pull("2")).await.unwrap();
    assert_eq!(
        (fork.at.as_str(), &fork.commit),
        ("refs/althar/pull/2", &hosted.fork)
    );
    assert_eq!(git(&hosted.here, &["remote"]), "origin");
}

#[tokio::test]
async fn of_a_fork_nothing_reaches_the_parent_of_are_never_the_forks_own() {
    let hosted = Hosted::new();
    let url = format!("{HOST}/you/api.git");
    git(&hosted.here, &["remote", "set-url", "origin", &url]);
    let (case, fetches) = on(&hosted, None).await;
    forked(&case);
    let words = "Its pull requests open on meridian/api, the repository it was forked from, which none of its remotes is and no connection reaches. Add it as a remote in the repository's settings, or connect its host in Settings.";
    assert_eq!(why(&fetches, &hosted, pull("1")).await, words);
    let listed = offered(&fetches, None).await;
    assert!(listed.pull_requests.is_empty());
}

#[tokio::test]
async fn with_no_connection_go_as_the_persons_git_does_and_name_the_host() {
    let hosted = Hosted::new();
    let bare = hosted.bare.to_str().unwrap();
    git(&hosted.here, &["remote", "set-url", "origin", bare]);
    let (_case, fetches) = on(&hosted, None).await;
    let got = fetches.fetch(&hosted.here, &pull("!2")).await.unwrap();
    assert_eq!((got.label.as_str(), &got.commit), ("PR #2", &hosted.fork));
    assert_eq!(
        why(&fetches, &hosted, pull("7")).await,
        "origin has no pull request #7 Althar can fetch. Connect its host in Settings, and Althar fetches with that."
    );
    let engine = "git@gitlab.fnt.invalid:fnt/engine.git";
    git(&hosted.here, &["remote", "set-url", "origin", engine]);
    git(&hosted.here, &["config", "core.sshCommand", "false"]);
    let listed = offered(&fetches, None).await;
    assert_eq!(listed.unconnected.as_deref(), Some("gitlab.fnt.invalid"));
    assert!(
        listed
            .note
            .unwrap()
            .starts_with("Althar couldn't reach api's remote")
    );
}
