//! A task's work merged here, where it has no pull request: what the person saw, in every repository or in none, with their own
//! work in its checkouts as it was, and said once whatever stopped Althar on the way.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_kit::errors::{ChangedSinceSeenWhat, ErrorCode, MergeRefusal, OpenRefusal};
use althar_rt_store::ActError;
use althar_rt_workflow::failed::Failed;
use serde_json::json;

use crate::merged::id;
use crate::opening::{BRANCH, Ready};
use crate::pushing::head;
use crate::stage::{Stage, TASK, person};
use crate::waiting::{commit, git};

const STATE: &str = "SELECT state FROM tasks";
const DONE: &str = "SELECT payload FROM record_events WHERE type = 'task.done'";

/// A task whose folder is a worktree of the person's checkout, which is on main.
struct Here {
    on: Ready,
    tree: PathBuf,
}

/// The repository at `root` has its branch in a worktree, and is on main itself.
fn apart(root: &Path, tree: &Path) {
    git(root, &["switch", "-q", "main"]);
    let tree = tree.to_str().unwrap();
    git(root, &["worktree", "add", "-q", tree, BRANCH]);
}

impl Here {
    async fn new() -> Self {
        let on = Ready::new().await;
        let tree = on.root.path().join("tree");
        apart(&on.work, &tree);
        on.stage.run(&format!(
            "UPDATE folders SET path = '{}'",
            tree.to_str().unwrap()
        ));
        Self { on, tree }
    }

    /// With a second repository the task works in, called web, whose checkout is on main.
    async fn of_two() -> (Self, PathBuf, PathBuf) {
        let here = Self::new().await;
        here.on.changes_web();
        let [web, tree] = ["web", "web-tree"].map(|name| here.on.root.path().join(name));
        apart(&web, &tree);
        here.stage().run(&format!(
            "UPDATE folders SET path = '{}' WHERE id <> '{}'",
            tree.to_str().unwrap(),
            id("ws", 1)
        ));
        (here, web, tree)
    }

    fn stage(&self) -> &Stage {
        &self.on.stage
    }

    fn main(&self) -> String {
        head(&self.on.work, "main")
    }

    async fn merge_at(&self, heads: &[(&str, &str)]) -> Result<(), Failed> {
        let heads = heads
            .iter()
            .map(|(slug, head)| (slug.to_string(), head.to_string()));
        let changes = &self.stage().changes;
        let merging = changes.merge_here(person(), TASK.to_owned(), heads.collect());
        let merged = merging.await;
        self.stage().home.background.settled().await;
        merged
    }

    /// The person merges what its branch is on.
    async fn merge(&self) -> Result<(), Failed> {
        self.merge_at(&[("api", &head(&self.tree, "HEAD"))]).await
    }

    async fn push(&self) -> Result<(), Failed> {
        let changes = &self.stage().changes;
        changes.push_here(person(), TASK.to_owned(), None).await
    }

    /// The person pushes what they saw main at.
    async fn push_at(&self, tip: &str) -> Result<(), Failed> {
        let heads = Some(vec![("api".to_owned(), tip.to_owned())]);
        let changes = &self.stage().changes;
        changes.push_here(person(), TASK.to_owned(), heads).await
    }

    fn marks(&self, root: &Path) -> String {
        git(root, &["for-each-ref", "refs/althar/merging"])
    }

    /// Althar stopped with this marked in `roots`, and the branches as they are.
    fn marked(&self, roots: &[&Path], merges: &[(u32, &str, &str, &str)]) {
        let merges = merges.iter().map(|(folder, from, to, seen)| {
            json!({ "folder": id("ws", *folder), "base": "main", "from": from, "to": to, "seen": seen })
        });
        let merges: Vec<_> = merges.collect();
        let words = json!({ "at": "2026-11-02T08:00:00.000Z", "merges": merges, "warnings": [] });
        for root in roots {
            let mark = ["commit-tree", "-m", &words.to_string(), "HEAD^{tree}"];
            let mark = git(root, &mark);
            git(
                root,
                &["update-ref", &format!("refs/althar/merging/{TASK}"), &mark],
            );
        }
    }
}

/// Why it wasn't merged, into what, the files, and the detail.
fn cant(merged: Result<(), Failed>) -> (MergeRefusal, String, Vec<String>, String) {
    let code = match merged.unwrap_err() {
        Failed::Act(ActError::Refused(code) | ActError::Said { code, .. }) => *code,
        other => panic!("another refusal: {other:?}"),
    };
    match code {
        ErrorCode::CantMerge {
            why,
            into,
            files,
            detail,
            ..
        } => (why, into.unwrap_or_default(), files, detail),
        other => panic!("another refusal: {other:?}"),
    }
}

fn why(merged: Result<(), Failed>) -> MergeRefusal {
    cant(merged).0
}

#[tokio::test]
async fn it_goes_into_the_persons_checkout_credited_and_the_task_is_done_as_theirs() {
    let here = Here::new().await;
    fs::write(here.on.work.join("a.txt"), "the person's\n").unwrap();
    here.merge().await.unwrap();
    // The commit was made again as it is sent, and its own branch is on it.
    assert_eq!(here.main(), head(&here.tree, "HEAD"));
    assert!(here.on.work.join("b.txt").exists());
    assert_eq!(git(&here.on.work, &["status", "--porcelain"]), "M a.txt");
    assert_eq!(here.stage().one::<String>(STATE), "done");
    assert_eq!(here.stage().lines(), ["Merged into main here."]);
    let done: String = here.stage().one(DONE);
    let merged = r#"{"merged":true,"here":[{"repository":"API","branch":"main","already":false}]}"#;
    assert_eq!(done, merged);
    assert_eq!(here.marks(&here.on.work), "");
    assert_eq!(why(here.merge().await), MergeRefusal::Settled);
}

#[tokio::test]
async fn an_agents_merge_asks_whether_the_word_it_is_done_on_stands_only_as_nothing_else_moves_its_branches()
 {
    let here = Here::new().await;
    let was = here.main();
    let changes = &here.stage().changes;
    let heads = vec![("api".to_owned(), head(&here.tree, "HEAD"))];
    // Another merge holds the task's branches, and is refused in the end.
    let (let_go, held) = tokio::sync::oneshot::channel::<()>();
    let over = |code: &'static str| Err(Failed::Refused(code.into()));
    let holding = async move {
        held.await.unwrap();
        over("held")
    };
    let holding =
        changes.merge_here_while(person(), TASK.to_owned(), heads.clone(), Box::pin(holding));
    // The word stands as the merge is asked, and no more by the time the other is over.
    let asked = Arc::new(AtomicBool::new(false));
    let looked = Arc::clone(&asked);
    let word = async move {
        looked.store(true, Ordering::Relaxed);
        over("the turn is over")
    };
    let merging = changes.merge_here_while(person(), TASK.to_owned(), heads, Box::pin(word));
    let (mut holding, mut merging) = (Box::pin(holding), Box::pin(merging));
    let first = async {
        // Each goes as far as it can.
        for _ in 0..200 {
            tokio::select! {
                biased;
                _ = &mut holding => panic!("it was held"),
                _ = &mut merging => panic!("it went by the one held"),
                () = tokio::task::yield_now() => {}
            }
        }
        assert!(!asked.load(Ordering::Relaxed));
        let_go.send(()).unwrap();
    };
    first.await;
    assert!(matches!(holding.await, Err(Failed::Refused(said)) if said == "held"));
    assert!(matches!(merging.await, Err(Failed::Refused(said)) if said == "the turn is over"));
    assert!(asked.load(Ordering::Relaxed));
    assert_eq!(here.main(), was);
    assert_eq!(here.stage().one::<String>(STATE), "open");
}

#[tokio::test]
async fn a_merge_commit_is_made_where_main_moved_on_and_main_moves_alone_where_nothing_has_it() {
    let here = Here::new().await;
    commit(&here.on.work, "c.txt", "three");
    let was = here.main();
    git(&here.on.work, &["switch", "-q", "--detach"]);
    here.merge().await.unwrap();
    let parents = git(&here.on.work, &["rev-list", "--parents", "-n", "1", "main"]);
    let its = head(&here.tree, "HEAD");
    assert_eq!(parents, format!("{} {was} {its}", here.main()));
    let words = git(&here.on.work, &["log", "-1", "--format=%B", "main"]);
    assert_eq!(words.trim(), format!("Merge {BRANCH}\n\nRound up"));
    assert_eq!(head(&here.on.work, "HEAD"), was);
}

#[tokio::test]
async fn nothing_merges_that_the_person_didnt_see() {
    let here = Here::new().await;
    let was = here.main();
    let saw = head(&here.tree, "HEAD");
    // Of another repository; rewritten since; and nothing there.
    let elsewhere = here.merge_at(&[("web", &saw)]).await;
    assert_eq!(why(elsewhere), MergeRefusal::Changed);
    git(&here.tree, &["commit", "-q", "--amend", "-m", "Another"]);
    let rewritten = here.merge_at(&[("api", &saw)]).await;
    assert_eq!(why(rewritten), MergeRefusal::Changed);
    // A colleague's branch looked at in its folder, though what they saw is on it too.
    let saw = head(&here.tree, "HEAD");
    git(&here.tree, &["switch", "-q", "-c", "theirs"]);
    commit(&here.tree, "t.txt", "theirs");
    let other = here.merge_at(&[("api", &saw)]).await.unwrap_err();
    assert!(matches!(other, Failed::Act(ActError::Refused(code))
        if matches!(*code, ErrorCode::NoChangeToOpen { why: OpenRefusal::Elsewhere, .. })));
    git(&here.tree, &["switch", "-q", BRANCH]);
    // A commit since they looked stays out.
    commit(&here.tree, "d.txt", "later");
    assert_eq!(here.main(), was);
    here.merge_at(&[("api", &saw)]).await.unwrap();
    assert!(here.on.work.join("b.txt").exists());
    assert!(!here.on.work.join("d.txt").exists() && !here.on.work.join("t.txt").exists());
}

#[tokio::test]
async fn nothing_moves_over_the_persons_own_work_or_what_git_is_in_the_middle_of() {
    let here = Here::new().await;
    let (work, was) = (&here.on.work, here.main());
    let at = work.to_str().unwrap().to_owned();
    fs::write(work.join("b.txt"), "mine").unwrap();
    let files = vec!["b.txt".to_owned()];
    let untracked = (
        MergeRefusal::Untracked,
        "main".to_owned(),
        files.clone(),
        at.clone(),
    );
    assert_eq!(cant(here.merge().await), untracked);
    git(work, &["add", "b.txt"]);
    let busy = (MergeRefusal::Busy, "main".to_owned(), files, at.clone());
    assert_eq!(cant(here.merge().await), busy);
    git(work, &["rm", "-q", "-f", "b.txt"]);

    // Main being rebased is on no checkout until the rebase ends, which would lose what moved it.
    commit(work, "c.txt", "three");
    git(work, &["switch", "-q", "-c", "other", "HEAD~1"]);
    commit(work, "c.txt", "otherwise");
    git(work, &["switch", "-q", "main"]);
    let was_on = here.main();
    let args = [
        "-c",
        "user.name=A",
        "-c",
        "user.email=a@b.test",
        "rebase",
        "-q",
        "other",
    ];
    std::process::Command::new("git")
        .current_dir(work)
        .args(args)
        .output()
        .unwrap();
    assert!(work.join(".git/rebase-merge").exists());
    let busy = (MergeRefusal::Busy, "main".to_owned(), Vec::new(), at);
    assert_eq!(cant(here.merge().await), busy);
    assert_eq!(here.main(), was_on);
    git(work, &["rebase", "--abort"]);
    git(work, &["reset", "-q", "--hard", &was]);
    assert_eq!(here.stage().lines(), Vec::<String>::new());
    here.merge().await.unwrap();
}

#[tokio::test]
async fn a_file_the_persons_git_ignores_is_never_written_over() {
    let mut here = Here::new().await;
    let (work, was) = (here.on.work.clone(), here.main());
    fs::write(work.join(".git/info/exclude"), ".env\nlogs\n").unwrap();
    fs::write(work.join(".env"), "SECRET=mine\n").unwrap();
    fs::write(work.join("logs"), "mine\n").unwrap();
    fs::create_dir(here.tree.join("logs")).unwrap();
    fs::write(here.tree.join("logs/one.txt"), "theirs\n").unwrap();
    fs::write(here.tree.join(".env"), "SECRET=theirs\n").unwrap();
    git(&here.tree, &["add", "-f", ".env", "logs"]);
    git(&here.tree, &["commit", "-q", "-m", "env"]);
    let (why, _, files, _) = cant(here.merge().await);
    assert_eq!(why, MergeRefusal::Untracked);
    assert_eq!(files, [".env", "logs"]);
    assert_eq!(here.main(), was);
    let there = |name: &str| fs::read_to_string(work.join(name)).unwrap();
    assert_eq!([there(".env"), there("logs")], ["SECRET=mine\n", "mine\n"]);

    // Nor as a merge goes back over one the person has where it took a file away.
    fs::remove_file(work.join(".env")).unwrap();
    fs::remove_file(work.join("logs")).unwrap();
    git(&here.tree, &["rm", "-q", "a.txt"]);
    git(&here.tree, &["commit", "-q", "-m", "gone"]);
    let to = head(&here.tree, "HEAD");
    git(&work, &["merge", "-q", "--ff-only", &to]);
    fs::write(work.join(".git/info/exclude"), "a.txt\n").unwrap();
    fs::write(work.join("a.txt"), "mine\n").unwrap();
    here.marked(&[&work], &[(1, &was, &to, &to), (2, &was, &to, &to)]);
    here.on.stage.starts_again().await;
    assert_eq!(fs::read_to_string(work.join("a.txt")).unwrap(), "mine\n");
    assert_eq!(here.main(), to);
}

#[tokio::test]
async fn a_checkout_a_stop_left_half_moved_goes_back_and_merges_again() {
    let mut here = Here::new().await;
    let work = here.on.work.clone();
    fs::create_dir(here.tree.join("deep")).unwrap();
    fs::write(here.tree.join("a.txt"), "two\n").unwrap();
    fs::write(here.tree.join("deep/d.txt"), "deep\n").unwrap();
    git(&here.tree, &["add", "."]);
    git(&here.tree, &["commit", "-q", "-m", "more"]);
    let (was, to) = (here.main(), head(&here.tree, "HEAD"));
    let before = fs::read_to_string(work.join("a.txt")).unwrap();
    let marked = [(1, was.as_str(), to.as_str(), to.as_str())];
    fs::write(work.join("mine.txt"), "mine\n").unwrap();

    // Some of the files are written, and the index is as it was.
    fs::write(work.join("a.txt"), "two\n").unwrap();
    fs::create_dir(work.join("deep")).unwrap();
    fs::write(work.join("deep/d.txt"), "deep\n").unwrap();
    here.marked(&[&work], &marked);
    here.on.stage.starts_again().await;
    assert_eq!(git(&work, &["status", "--porcelain"]), "?? mine.txt");
    assert_eq!(fs::read_to_string(work.join("a.txt")).unwrap(), before);
    assert!(!work.join("deep").exists());
    assert_eq!(
        (here.main(), here.marks(&work)),
        (was.clone(), String::new())
    );

    // All of it is, the index too, and only the branch isn't: and one file was written in since, so all is left, and said.
    git(&work, &["read-tree", "-m", "-u", &was, &to]);
    fs::write(work.join("b.txt"), "mine\n").unwrap();
    here.marked(&[&work], &marked);
    let (why, _, files, _) = cant(here.merge().await);
    assert_eq!((why, files), (MergeRefusal::Busy, vec!["b.txt".to_owned()]));
    assert_eq!(fs::read_to_string(work.join("a.txt")).unwrap(), "two\n");
    assert_eq!(fs::read_to_string(work.join("b.txt")).unwrap(), "mine\n");
    assert_ne!(here.marks(&work), "");
    git(&work, &["checkout", "-q", "b.txt"]);
    here.merge().await.unwrap();
    assert_eq!(git(&work, &["status", "--porcelain"]), "?? mine.txt");
    assert_eq!(here.main(), head(&here.tree, "HEAD"));
    assert_eq!(here.stage().one::<String>(STATE), "done");
}

#[tokio::test]
async fn one_going_back_that_stopped_partway_goes_all_the_way() {
    let (mut here, web, tree) = Here::of_two().await;
    let work = here.on.work.clone();
    let (was, to) = (here.main(), head(&here.tree, "HEAD"));
    let (web_was, web_to) = (head(&web, "main"), head(&tree, "HEAD"));
    git(&work, &["merge", "-q", "--ff-only", &to]);
    fs::remove_file(work.join("b.txt")).unwrap();
    let merges = [
        (1, was.as_str(), to.as_str(), to.as_str()),
        (2, web_was.as_str(), web_to.as_str(), web_to.as_str()),
    ];
    here.marked(&[&work, &web], &merges);
    here.on.stage.starts_again().await;
    assert_eq!(here.main(), was);
    assert_eq!(git(&work, &["status", "--porcelain"]), "");
}

/// A program for the person's git, which says `script` does what it does.
#[cfg(unix)]
fn program(at: &Path, script: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    fs::write(at, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(at, fs::Permissions::from_mode(0o755)).unwrap();
    at.to_str().unwrap().to_owned()
}

#[cfg(unix)]
#[tokio::test]
async fn a_fast_forward_stopped_partway_leaves_the_checkout_as_it_was() {
    let here = Here::new().await;
    let (work, was) = (&here.on.work, here.main());
    commit(&here.tree, "z.txt", "last");
    // Git goes down as it writes the last file, the ones before it written.
    fs::write(work.join(".git/info/attributes"), "z.txt filter=dies\n").unwrap();
    git(work, &["config", "filter.dies.smudge", "kill -9 $PPID"]);
    here.merge().await.unwrap_err();
    let status = git(work, &["status", "--porcelain"]);
    // Killed outright, git leaves its lock, which nothing here takes away: the person's git may be what holds it.
    let locked = work.join(".git/index.lock");
    assert_eq!((status.as_str(), locked.exists()), ("?? b.txt", true));
    assert_ne!(here.marks(work), "");
    fs::remove_file(locked).unwrap();
    git(work, &["config", "filter.dies.smudge", "kill $PPID"]);
    here.merge().await.unwrap_err();
    assert_eq!(git(work, &["status", "--porcelain"]), "");
    assert_eq!((here.main(), here.marks(work)), (was, String::new()));
    git(work, &["config", "filter.dies.smudge", "cat"]);
    here.merge().await.unwrap();
    assert!(work.join("z.txt").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn a_merge_commit_is_signed_as_the_persons_are_and_their_changes_are_never_stashed() {
    let here = Here::new().await;
    let work = &here.on.work;
    commit(work, "m.txt", "moved on");
    let was = here.main();
    git(work, &["config", "commit.gpgSign", "true"]);
    let signer = here.on.root.path().join("signer");
    let refuses = program(&signer, "echo 'no such key' >&2; exit 1");
    git(work, &["config", "gpg.program", &refuses]);
    let Failed::Git(refused) = here.merge().await.unwrap_err() else {
        panic!("another refusal");
    };
    assert!(refused.stderr.contains("no such key"), "{refused}");
    assert_eq!(here.main(), was);
    let signs = "cat >/dev/null; echo '[GNUPG:] SIG_CREATED ' >&2; echo made-up-for-a-test";
    program(&signer, signs);

    git(work, &["config", "merge.autoStash", "true"]);
    fs::write(work.join("a.txt"), "the person's\n").unwrap();
    git(work, &["add", "a.txt"]);
    here.merge().await.unwrap();
    let made = git(work, &["cat-file", "commit", "main"]);
    assert!(made.contains("gpgsig made-up-for-a-test"), "{made}");
    assert_eq!(git(work, &["status", "--porcelain"]), "M  a.txt");
}

#[tokio::test]
async fn what_conflicts_or_has_nothing_to_merge_or_nowhere_to_go_is_said() {
    let here = Here::new().await;
    let work = &here.on.work;
    commit(work, "b.txt", "main's own");
    here.stage().run("UPDATE tasks SET resolve_conflicts = 0");
    let conflicts = (
        MergeRefusal::Conflicts,
        "main".to_owned(),
        vec!["b.txt".to_owned()],
        "b.txt".to_owned(),
    );
    assert_eq!(cant(here.merge().await), conflicts);
    // Its lead's to resolve, which it is asked to once, however often it is merged meanwhile.
    here.stage().run("UPDATE tasks SET resolve_conflicts = 1");
    let resolving = (
        MergeRefusal::Resolving,
        conflicts.1,
        conflicts.2,
        conflicts.3,
    );
    for _ in 0..2 {
        assert_eq!(cant(here.merge().await), resolving);
    }
    let asked = here.stage().told();
    assert_eq!(asked.len(), 1);
    let begins = "main has moved on, and merging this task's branch into it conflicts in b.txt.";
    assert!(asked[0].0.starts_with(begins), "{asked:?}");
    git(work, &["branch", "-m", "main", "trunk"]);
    let gone = here.merge().await;
    let missing = Failed::to_string(gone.as_ref().unwrap_err());
    assert!(
        missing.ends_with("has no main branch to merge into."),
        "{missing}"
    );
    assert_eq!(cant(gone).0, MergeRefusal::Missing);
    git(work, &["branch", "main", &head(&here.tree, "HEAD")]);
    assert_eq!(why(here.merge().await), MergeRefusal::Nothing);
    assert_eq!(here.stage().one::<String>(STATE), "open");
    assert_eq!(here.stage().lines(), ["It conflicts with main, in b.txt."]);
}

#[tokio::test]
async fn every_repository_merges_or_none_does() {
    let (here, web, tree) = Here::of_two().await;
    let was = here.main();
    let heads = [head(&here.tree, "HEAD"), head(&tree, "HEAD")];
    let heads = [("api", heads[0].as_str()), ("web", heads[1].as_str())];
    assert_eq!(why(here.merge_at(&heads[..1]).await), MergeRefusal::Changed);
    fs::write(web.join("w.txt"), "mine").unwrap();
    let (why, into, ..) = cant(here.merge_at(&heads).await);
    assert_eq!(
        (why, into.as_str()),
        (MergeRefusal::Untracked, "Web’s main")
    );
    assert_eq!(here.main(), was);

    // One whose checkout refuses only as it moves puts back the one that did.
    fs::remove_file(web.join("w.txt")).unwrap();
    git(&here.on.work, &["switch", "-q", "--detach"]);
    fs::write(web.join(".git/index.lock"), "").unwrap();
    here.merge_at(&heads).await.unwrap_err();
    assert_eq!(here.main(), was);
    fs::remove_file(web.join(".git/index.lock")).unwrap();
    assert_eq!(here.marks(&here.on.work) + &here.marks(&web), "");

    here.merge_at(&heads).await.unwrap();
    assert_eq!(here.stage().lines(), ["Merged 2 repositories here."]);
    assert_eq!(here.stage().one::<String>(STATE), "done");
}

#[tokio::test]
async fn one_made_before_the_record_had_it_is_kept_as_althar_starts_and_said_once() {
    // The same press again finds it made.
    let again = Here::new().await;
    again.on.stops_at("INSERT ON thread_items");
    again.merge().await.unwrap();
    again.on.goes_on();
    again.merge().await.unwrap();
    assert_eq!(again.stage().one::<String>(STATE), "done");
    assert_eq!(again.stage().lines(), ["Merged into main here."]);

    let mut here = Here::new().await;
    here.on.stops_at("INSERT ON thread_items");
    here.merge().await.unwrap();
    assert_eq!(here.stage().one::<String>(STATE), "open");
    assert_ne!(here.marks(&here.on.work), "");
    here.on.goes_on();
    here.on.stage.starts_again().await;
    assert_eq!(here.stage().one::<String>(STATE), "done");
    assert_eq!(here.stage().lines(), ["Merged into main here."]);
    assert_eq!(here.marks(&here.on.work), "");
}

#[tokio::test]
async fn one_stopped_between_two_repositories_goes_back_but_for_what_the_person_did_since() {
    let (mut here, web, tree) = Here::of_two().await;
    let [api_was, web_was] = [here.main(), head(&web, "main")];
    let [api_to, web_to] = [head(&here.tree, "HEAD"), head(&tree, "HEAD")];
    let (work, web) = (here.on.work.clone(), web.as_path());
    let merges = [
        (1, api_was.as_str(), api_to.as_str(), api_to.as_str()),
        (2, web_was.as_str(), web_to.as_str(), web_to.as_str()),
    ];
    fs::write(work.join("a.txt"), "the person's\n").unwrap();
    git(&work, &["merge", "-q", "--ff-only", &api_to]);
    here.marked(&[&work, web], &merges);
    here.on.stage.starts_again().await;
    assert_eq!(
        [here.main(), head(web, "main")],
        [api_was.clone(), web_was.clone()]
    );
    assert_eq!(git(&work, &["status", "--porcelain"]), "M a.txt");
    assert_eq!(here.marks(&work) + &here.marks(web), "");
    assert_eq!(here.stage().lines(), Vec::<String>::new());

    // The person went on from it: it stays.
    git(&work, &["checkout", "-q", "a.txt"]);
    git(&work, &["merge", "-q", "--ff-only", &api_to]);
    commit(&work, "m.txt", "more");
    let more = here.main();
    here.marked(&[&work, web], &merges);
    here.on.stage.starts_again().await;
    assert_eq!(here.main(), more);
    // Merged again, the rest goes in, and the task is done.
    here.merge_at(&[("api", &api_to), ("web", &web_to)])
        .await
        .unwrap();
    assert_eq!(here.main(), more);
    assert_eq!(here.stage().one::<String>(STATE), "done");
}

#[tokio::test]
async fn what_merged_here_goes_to_the_remote_its_branch_follows_and_nothing_else_does() {
    let here = Here::new().await;
    let (work, remote) = (&here.on.work, &here.on.remote);
    let was = here.on.there("main");
    // Not merged yet, and following nothing.
    here.push().await.unwrap();
    here.merge().await.unwrap();
    here.push().await.unwrap();
    git(work, &["branch", "-q", "other"]);
    git(work, &["branch", "-q", "--set-upstream-to=other", "main"]);
    here.push().await.unwrap();
    assert_eq!(here.on.there("main"), was);

    git(
        work,
        &["remote", "add", "team/api", remote.to_str().unwrap()],
    );
    git(work, &["fetch", "-q", "team/api"]);
    git(
        work,
        &["branch", "-q", "--set-upstream-to=team/api/main", "main"],
    );
    // The person's own commits go with it: only the ones they saw do.
    let saw = here.main();
    commit(work, "own.txt", "mine");
    let refused = here.push_at(&saw).await.unwrap_err();
    let what = Some(ChangedSinceSeenWhat::Branch);
    let Failed::Act(ActError::Refused(code)) = refused else {
        panic!("another refusal: {refused:?}");
    };
    assert_eq!(*code, ErrorCode::ChangedSinceSeen { what });
    assert_eq!(here.on.there("main"), was);
    here.push_at(&here.main()).await.unwrap();
    assert_eq!(here.on.there("main"), here.main());
    let said = ["Merged into main here.", "Pushed main, 2 commits."];
    assert_eq!(here.stage().lines(), said);

    // The remote moved on: nothing is forced.
    git(
        here.on.root.path(),
        &["clone", "-q", "remote.git", "theirs"],
    );
    let theirs = here.on.root.path().join("theirs");
    commit(&theirs, "t.txt", "theirs");
    git(&theirs, &["push", "-q", "origin", "main"]);
    commit(work, "m.txt", "more");
    assert!(matches!(here.push().await, Err(Failed::Push(_))));
    assert_eq!(here.on.there("main"), head(&theirs, "HEAD"));
}
