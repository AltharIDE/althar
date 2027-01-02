//! The merge in a copy, by real git on repositories of this computer (packages/connectors/tests/codeHosts/branchUpdate.test.ts):
//! a merge commit that keeps the branch's own commits, a conflict that names its files and pushes nothing, a branch that moved,
//! a push the remote refuses, and a fork; and that what signs git in is never among what it is given.

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use std::time::Duration;

use althar_connectors::code_hosts::branch_copy::{BranchAt, CopyMerge, CopyMerged, MergeInCopy};
use althar_connectors::code_hosts::branch_copy_git::GitCopies;
use althar_connectors::model::PushTarget;
use althar_kit::clock::SystemClock;
use althar_kit::machine::spawner::{Command, Lanes, Spawner, Started};
use althar_web::Secret;
use tempfile::TempDir;

/// Git as the person who made these repositories runs it.
fn git(cwd: &Path, args: &[&str]) -> String {
    let ran = Process::new("git")
        .args(["-c", "protocol.file.allow=always"])
        .args(args)
        .current_dir(cwd)
        .env("HOME", cwd)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_AUTHOR_NAME", "Dev")
        .env("GIT_AUTHOR_EMAIL", "dev@example.com")
        .env("GIT_COMMITTER_NAME", "Dev")
        .env("GIT_COMMITTER_EMAIL", "dev@example.com")
        .output()
        .expect("git runs");
    assert!(ran.status.success(), "git {args:?}: {ran:?}");
    let said = String::from_utf8(ran.stdout).expect("text");
    said.trim().to_owned()
}

/// A bare repository with a `main`, and a `refunds` branch of its own, behind main by one commit.
struct Hosting {
    root: TempDir,
    bare: PathBuf,
    work: PathBuf,
}

fn commit(work: &Path, files: &[(&str, &str)], words: &str) {
    for (name, text) in files {
        std::fs::write(work.join(name), text).expect("a file");
    }
    git(work, &["add", "."]);
    git(work, &["commit", "--quiet", "-m", words]);
}

impl Hosting {
    fn new() -> Self {
        Self::with("limiter.ts")
    }

    fn with(limiter: &str) -> Self {
        let root = tempfile::tempdir().expect("a folder");
        let (bare, work) = (root.path().join("origin.git"), root.path().join("work"));
        std::fs::create_dir(&work).expect("a folder");
        let init = ["init", "--quiet", "--initial-branch=main"];
        git(root.path(), &[&init[..], &["--bare", text(&bare)]].concat());
        git(&work, &init);
        let first = [
            (limiter, "export const limit = 1\n"),
            ("README.md", "readme\n"),
        ];
        commit(&work, &first, "first");
        git(&work, &["switch", "--quiet", "-c", "refunds"]);
        let refund = ("refunds.ts", "export const refund = 1\n");
        commit(&work, &[refund], "refunds");
        git(&work, &["switch", "--quiet", "main"]);
        commit(&work, &[("README.md", "readme, newer\n")], "main moves on");
        git(&work, &["push", "--quiet", text(&bare), "main", "refunds"]);
        Self { root, bare, work }
    }

    fn tip(&self, branch: &str) -> String {
        tip(&self.bare, branch)
    }

    /// Main merged into its branch, read at this head.
    fn merge(&self, head: String) -> CopyMerge {
        CopyMerge {
            into: at(&self.bare, "refunds"),
            head,
            from: at(&self.bare, "main"),
            push: true,
        }
    }
}

fn text(path: &Path) -> &str {
    path.to_str().expect("a path in text")
}

fn tip(bare: &Path, branch: &str) -> String {
    git(bare, &["rev-parse", &format!("refs/heads/{branch}")])
}

fn at(bare: &Path, branch: &str) -> BranchAt {
    BranchAt {
        target: PushTarget {
            url: text(bare).to_owned(),
            header: None,
        },
        branch: branch.to_owned(),
    }
}

fn copies(spawner: Arc<dyn Spawner>) -> GitCopies {
    GitCopies::new(spawner, Arc::new(SystemClock), std::env::vars_os())
}

async fn merged(merge: CopyMerge) -> CopyMerged {
    copies(Arc::new(Lanes::new())).merge(merge).await
}

#[tokio::test]
async fn it_merges_as_a_merge_commit_that_keeps_the_branchs_own_and_pushes_it_plainly() {
    let host = Hosting::new();
    let (before, main) = (host.tip("refunds"), host.tip("main"));
    let done = merged(host.merge(before.clone())).await;
    let after = host.tip("refunds");
    assert_eq!(done, CopyMerged::Updated(after.clone()));
    // A merge of the two, not a rebase: the branch's old head and the target's are both its parents, and main stays where it
    // was.
    let parents = git(&host.bare, &["rev-list", "--parents", "-n", "1", &after]);
    assert_eq!(parents, format!("{after} {before} {main}"));
    assert_eq!(host.tip("main"), main);
    let show = |file: &str| git(&host.bare, &["show", &format!("{after}:{file}")]);
    assert_eq!(show("README.md"), "readme, newer");
    assert_eq!(show("refunds.ts"), "export const refund = 1");
    let by = git(&host.bare, &["log", "-1", "--format=%an <%ae>%n%s", &after]);
    let wanted = "Althar <althar@users.noreply.github.com>\nMerge branch 'main' into refunds";
    assert_eq!(by, wanted);
    // Asked again with the head it has now, there is nothing to merge.
    assert_eq!(merged(host.merge(after)).await, CopyMerged::Current);
}

#[tokio::test]
async fn it_names_the_files_that_conflict_settles_none_and_pushes_nothing() {
    let limiter = " vérificateur.ts";
    let host = Hosting::with(limiter);
    git(&host.work, &["switch", "--quiet", "refunds"]);
    let theirs = [
        ("README.md", "readme, refunds\n"),
        (limiter, "export const limit = 2\n"),
    ];
    commit(&host.work, &theirs, "edit the readme");
    git(&host.work, &["switch", "--quiet", "main"]);
    let ours = (limiter, "export const limit = 3\n");
    commit(&host.work, &[ours], "limit three");
    let push = ["push", "--quiet", text(&host.bare), "main", "refunds"];
    git(&host.work, &push);
    let before = host.tip("refunds");
    let files = vec![limiter.to_owned(), "README.md".to_owned()];
    let done = merged(host.merge(before.clone())).await;
    assert_eq!(done, CopyMerged::Conflict(files));
    assert_eq!(host.tip("refunds"), before);
}

#[tokio::test]
async fn it_leaves_a_branch_that_is_not_at_the_head_it_was_read_at() {
    let host = Hosting::new();
    let read = host.tip("refunds");
    git(&host.work, &["switch", "--quiet", "refunds"]);
    commit(&host.work, &[("more.ts", "x\n")], "someone pushes");
    git(
        &host.work,
        &["push", "--quiet", text(&host.bare), "refunds"],
    );
    let now = host.tip("refunds");
    let done = merged(host.merge(read)).await;
    assert_eq!(done, CopyMerged::Moved(Some(now.clone())));
    assert_eq!(host.tip("refunds"), now);
}

#[tokio::test]
async fn without_a_push_it_finds_the_result_and_leaves_the_remote_as_it_is() {
    let host = Hosting::new();
    let before = host.tip("refunds");
    let merge = CopyMerge {
        push: false,
        ..host.merge(before.clone())
    };
    assert!(matches!(merged(merge).await, CopyMerged::Updated(_)));
    assert_eq!(host.tip("refunds"), before);
}

/// Has a repository run this as a push reaches it, as a server would its own rules.
#[cfg(unix)]
fn on_push(host: &Hosting, script: &str) {
    on(host, "pre-receive", script);
}

/// Has a repository run this at one of git's hooks.
#[cfg(unix)]
fn on(host: &Hosting, hook: &str, script: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    let hook = host.bare.join("hooks").join(hook);
    std::fs::write(&hook, format!("#!/bin/sh\n{script}\n")).expect("a hook");
    let mode = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(&hook, mode).expect("a hook that runs");
}

#[cfg(unix)]
#[tokio::test]
async fn it_says_in_gits_words_that_the_remote_refused_the_push_and_leaves_the_branch() {
    let host = Hosting::new();
    on_push(&host, "echo 'remote: protected branch refunds' >&2\nexit 1");
    let before = host.tip("refunds");
    let CopyMerged::Refused(said) = merged(host.merge(before.clone())).await else {
        panic!("the push was refused");
    };
    assert!(said.contains("protected branch"), "{said}");
    assert_eq!(host.tip("refunds"), before);
}

#[cfg(unix)]
#[tokio::test]
async fn it_says_where_a_branch_is_that_another_push_reached_first() {
    let host = Hosting::new();
    let (before, main) = (host.tip("refunds"), host.tip("main"));
    // The other push gets there while this one is on its way.
    on_push(
        &host,
        &format!(
            "unset GIT_QUARANTINE_PATH\ngit update-ref refs/heads/refunds {main} {before}\nexit 1"
        ),
    );
    let done = merged(host.merge(before)).await;
    assert_eq!(done, CopyMerged::Moved(Some(main)));
}

#[cfg(unix)]
#[tokio::test]
async fn it_says_a_push_that_landed_is_done_though_its_answer_was_lost() {
    let host = Hosting::new();
    // The host's end goes away once the branch is written, before it says so.
    let leaves = "if [ \"$1\" = committed ]; then kill -9 $PPID; fi";
    on(&host, "reference-transaction", leaves);
    let before = host.tip("refunds");
    let done = merged(host.merge(before.clone())).await;
    assert_ne!(host.tip("refunds"), before);
    assert_eq!(done, CopyMerged::Updated(host.tip("refunds")));
}

#[tokio::test]
async fn it_brings_a_forks_branch_up_to_date_and_touches_only_the_fork() {
    let host = Hosting::new();
    let root = host.root.path();
    let fork = root.join("fork.git");
    let clone = ["clone", "--quiet", "--bare", text(&host.bare), text(&fork)];
    git(root, &clone);
    // Main moves again upstream, after the fork was made.
    commit(&host.work, &[("upstream.ts", "u\n")], "upstream moves");
    git(&host.work, &["push", "--quiet", text(&host.bare), "main"]);
    let before = tip(&fork, "refunds");
    let merge = CopyMerge {
        into: at(&fork, "refunds"),
        ..host.merge(before.clone())
    };
    let done = merged(merge).await;
    let after = tip(&fork, "refunds");
    assert_eq!(done, CopyMerged::Updated(after.clone()));
    assert_eq!(git(&fork, &["show", &format!("{after}:upstream.ts")]), "u");
    assert_eq!(host.tip("refunds"), before);
}

#[tokio::test]
async fn it_says_a_branch_it_cant_read_in_its_own_words() {
    let host = Hosting::new();
    let gone = host.root.path().join("gone.git");
    let merge = CopyMerge {
        into: at(&gone, "refunds"),
        ..host.merge(host.tip("refunds"))
    };
    let CopyMerged::Refused(said) = merged(merge).await else {
        panic!("there is no such repository");
    };
    let words = "Althar could not read the branch refunds: ";
    assert!(said.starts_with(words), "{said}");
}

/// The runtime's lanes, each command kept as it starts.
struct Watched {
    lanes: Lanes,
    started: Mutex<Vec<Command>>,
}

impl Watched {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            lanes: Lanes::new(),
            started: Mutex::default(),
        })
    }

    fn started(&self) -> Vec<Command> {
        self.started.lock().expect("what started").clone()
    }
}

impl Spawner for Watched {
    fn start(&self, command: Command) -> Started {
        let mut started = self.started.lock().expect("what started");
        started.push(command.clone());
        self.lanes.start(command)
    }
}

#[tokio::test]
async fn what_signs_git_in_goes_by_its_environment_and_only_where_it_reaches_the_repository() {
    let header = "Authorization: Bearer made-up-for-a-test";
    let host = Hosting::new();
    let mut merge = host.merge(host.tip("refunds"));
    merge.into.target.header = Some(Secret::new(header.to_owned()));
    assert!(!format!("{merge:?}").contains("made-up-for-a-test"));
    let watched = Watched::new();
    let done = copies(Arc::clone(&watched) as Arc<dyn Spawner>);
    let done = done.merge(merge).await;
    assert!(matches!(done, CopyMerged::Updated(_)), "{done:?}");
    let mut signed_in = Vec::new();
    for command in watched.started() {
        let told = |text: &std::ffi::OsStr| text.to_string_lossy().contains("made-up-for-a-test");
        assert!(!command.args.iter().any(|arg| told(arg)));
        if command.env.iter().any(|(_, value)| told(value)) {
            signed_in.push(command.args[8].to_string_lossy().into_owned());
        }
        let of = |name: &str| command.env.iter().filter(|(one, _)| one == name).count();
        assert_eq!((of("GIT_CONFIG_GLOBAL"), of("LC_ALL")), (1, 1));
    }
    // The branch's own fetch and push: the other repository, which has no sign-in of its own, isn't given it.
    assert_eq!(signed_in, ["fetch", "push"]);
}

#[cfg(unix)]
#[tokio::test]
async fn one_whose_caller_leaves_is_stopped_and_its_copy_is_gone() {
    let host = Hosting::new();
    let before = host.tip("refunds");
    let reached = host.root.path().join("reached");
    on_push(&host, &format!("touch '{}'\nsleep 30", text(&reached)));
    let watched = Watched::new();
    let copies = copies(Arc::clone(&watched) as Arc<dyn Spawner>);
    let pushing = async {
        while !reached.exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::select! {
        done = copies.merge(host.merge(before.clone())) => panic!("{done:?}"),
        () = pushing => {}
    }
    let copy = watched.started()[0].cwd.clone().expect("a folder");
    let gone = async {
        while copy.exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let gone = tokio::time::timeout(Duration::from_secs(20), gone).await;
    gone.expect("the copy is gone");
    assert_eq!(host.tip("refunds"), before);
}
