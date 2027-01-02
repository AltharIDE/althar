//! Two of a task's changes kept together, and one dropped: what is carried and what stays, and nothing lost where a folder
//! won't go.

use std::path::{Path, PathBuf};

use althar_rt_workflow::failed::Failed;

use crate::merged::id;
use crate::opening::{BRANCH, Ready};
use crate::pushing::head;
use crate::stage::{DEVICE, TASK, person};
use crate::support::home::PROJECT;
use crate::waiting::{commit, git};

const AT: &str = "2026-11-02T08:00:00.000Z";

const FACTS: &str =
    "SELECT coalesce(group_concat(type, ' '), '') FROM (SELECT type FROM record_events
    WHERE aggregate_type = 'folder' ORDER BY sequence)";

impl Ready {
    /// Another change of the task's, in a worktree of its own beside its first.
    fn starts(&self, n: u32, name: &str, branch: &str) -> PathBuf {
        let path = self.root.path().join(name);
        let named = path.to_str().unwrap();
        git(
            &self.work,
            &["worktree", "add", "-q", "-b", branch, named, "main"],
        );
        self.stage.run(&format!(
            "INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, branched_at, name)
               VALUES ('{folder}', '{PROJECT}', '{TASK}', '{binding}', '{DEVICE}', 'write', '{named}', 'main', '{base}', '{branch}', 'ready', '{AT}', '{AT}', '{name}')",
            folder = id("ws", n),
            binding = id("repo", 1),
            base = head(&self.work, "main"),
        ));
        path
    }

    async fn joins(&self, change: &str, into: Option<&str>) -> Result<(), String> {
        let (task, into) = (TASK.to_owned(), into.map(str::to_owned));
        let joined = self
            .stage
            .changes
            .join(person(), task, change.to_owned(), into);
        said(joined.await)
    }

    async fn drops(&self, change: &str) -> Result<(), String> {
        let (task, change) = (TASK.to_owned(), change.to_owned());
        said(self.stage.changes.drop_change(person(), task, change).await)
    }

    fn state_of(&self, n: u32) -> String {
        let folder = id("ws", n);
        let state = format!("SELECT state FROM folders WHERE id = '{folder}'");
        self.stage.one(&state)
    }
}

/// What it was refused with, as whoever asked reads it.
fn said(ended: Result<(), Failed>) -> Result<(), String> {
    ended.map_err(|failed| match failed {
        Failed::Refused(words) => words.into_owned(),
        other => format!("{other:?}"),
    })
}

fn is_clean(path: &Path) -> bool {
    git(path, &["status", "--porcelain"]).is_empty()
}

#[tokio::test]
async fn one_goes_onto_another_with_all_its_commits_and_its_folder_goes_its_branch_staying() {
    let on = Ready::new().await;
    let (docs, sizes) = (
        on.starts(2, "Docs", "althar/docs"),
        on.starts(3, "Sizes", "althar/sizes"),
    );
    commit(&docs, "docs.md", "how");
    commit(&docs, "more.md", "why");
    commit(&sizes, "sizes.txt", "tall");
    let kept = head(&docs, "HEAD");
    on.joins(" docs ", Some("althar/SIZES")).await.unwrap();
    assert!(!docs.exists());
    assert_eq!(head(&on.work, "althar/docs"), kept);
    let files = [
        "ls-tree",
        "--name-only",
        "althar/sizes",
        "docs.md",
        "more.md",
        "sizes.txt",
    ];
    assert_eq!(git(&on.work, &files), "docs.md\nmore.md\nsizes.txt");
    assert_eq!([on.state_of(2), on.state_of(3)], ["cleaned", "ready"]);
    assert_eq!(on.stage.one::<String>(FACTS), "folder.joined");
    let title = "Kept together: Docs's 2 commits are on althar/sizes now.";
    assert!(on.stage.lines().iter().any(|line| line == title));
    // By no name, into the task's first.
    on.joins("Sizes", None).await.unwrap();
    assert!(on.work.join("docs.md").exists());
    let again = "The task has no change “Sizes” here to keep together with another.";
    assert_eq!(on.joins("Sizes", None).await.unwrap_err(), again);
}

#[tokio::test]
async fn only_a_changes_own_commits_go_and_none_where_a_merge_was_settled_by_hand() {
    let on = Ready::new().await;
    let (docs, sizes) = (
        on.starts(2, "Docs", "althar/docs"),
        on.starts(3, "Sizes", "althar/sizes"),
    );
    commit(&docs, "docs.md", "how");
    let main = on.root.path().join("main-on");
    let main_on = main.to_str().unwrap();
    git(&on.work, &["worktree", "add", "-q", main_on, "main"]);
    commit(&main, "main.txt", "main went on");
    git(&docs, &["merge", "-q", "--no-edit", "main"]);
    let (merged, before) = (head(&docs, "HEAD"), head(&sizes, "HEAD"));
    std::fs::write(docs.join("main.txt"), "put another way").unwrap();
    git(&docs, &["commit", "-q", "-a", "--amend", "--no-edit"]);
    let by_hand = "A merge in “Docs” was settled by hand in main.txt, which its commits alone don't have: both stay as they were.";
    let refused = on.joins("Docs", Some("Sizes")).await;
    assert_eq!(refused.unwrap_err(), by_hand);
    assert!(docs.exists());
    assert_eq!(head(&sizes, "HEAD"), before);

    git(&docs, &["reset", "-q", "--hard", &merged]);
    on.joins("Docs", Some("Sizes")).await.unwrap();
    let went = format!("{before}..althar/sizes");
    assert_eq!(git(&on.work, &["rev-list", "--count", &went]), "1");
    assert!(!sizes.join("main.txt").exists());
}

#[tokio::test]
async fn both_stay_as_they_were_where_their_commits_conflict_or_the_folder_wont_go() {
    let on = Ready::new().await;
    let (docs, sizes) = (
        on.starts(2, "Docs", "althar/docs"),
        on.starts(3, "Sizes", "althar/sizes"),
    );
    commit(&docs, "lanes.txt", "how");
    commit(&sizes, "lanes.txt", "tall");
    let before = head(&sizes, "HEAD");
    let conflict = "“Docs”'s commits conflict with “Sizes” in lanes.txt: both stay as they were.";
    assert_eq!(on.joins("Docs", Some("Sizes")).await.unwrap_err(), conflict);
    assert!(is_clean(&sizes));
    assert_eq!(head(&sizes, "HEAD"), before);
    // Locked by the person, it is git's to refuse.
    let third = on.starts(4, "Notes", "althar/notes");
    commit(&third, "notes.md", "a note");
    git(&on.work, &["worktree", "lock", third.to_str().unwrap()]);
    let refused = on.joins("Notes", Some("Sizes")).await.unwrap_err();
    assert!(refused.contains("locked working tree"), "{refused}");
    assert_eq!(head(&sizes, "HEAD"), before);
    assert!(is_clean(&sizes) && third.join("notes.md").exists());
    assert!(on.drops("Notes").await.is_err());
    assert_eq!(on.state_of(4), "ready");
    assert_eq!(on.stage.one::<String>(FACTS), "");
}

#[tokio::test]
async fn whats_not_committed_waits_and_a_folder_off_its_branch_or_the_persons_own_never_goes() {
    let on = Ready::new().await;
    let docs = on.starts(2, "Docs", "althar/docs");
    std::fs::write(docs.join("half.md"), "half").unwrap();
    let waits = "Commit what's changed in “Docs” first (half.md).";
    assert_eq!(on.joins("Docs", None).await.unwrap_err(), waits);
    git(&docs, &["switch", "-q", "--detach"]);
    commit(&docs, "half.md", "half");
    let astray =
        "“Docs”'s folder is on no branch, not on its branch, althar/docs: put it back there first.";
    assert_eq!(on.joins("Docs", None).await.unwrap_err(), astray);
    assert_eq!(on.drops("Docs").await.unwrap_err(), astray);
    assert!(docs.join("half.md").exists());
    on.stage
        .run("UPDATE folders SET kind = 'checkout' WHERE name IS NULL");
    let own = "the task’s first change works Local: move it to a worktree first.";
    assert_eq!(on.joins(BRANCH, Some("Docs")).await.unwrap_err(), own);
}

#[tokio::test]
async fn a_copy_with_no_branch_yet_goes_only_with_nothing_in_it() {
    let on = Ready::new().await;
    let docs = on.starts(2, "Docs", "althar/docs");
    git(&docs, &["switch", "-q", "--detach"]);
    let head = git(&docs, &["rev-parse", "HEAD"]);
    on.stage.run(&format!(
        "UPDATE folders SET branched_at = NULL, base_commit = '{}' WHERE name = 'Docs'",
        head.trim()
    ));
    commit(&docs, "half.md", "half");
    let works = "“Docs” has work of its own and no branch for it yet: it takes one as its lead’s turn ends, and then it goes.";
    assert_eq!(on.drops("Docs").await.unwrap_err(), works);
    assert_eq!(on.joins("Docs", None).await.unwrap_err(), works);
    assert!(docs.join("half.md").exists());
    git(&docs, &["reset", "-q", "--hard", "HEAD~1"]);
    on.drops("Docs").await.unwrap();
    assert!(!docs.exists());
}

#[tokio::test]
async fn a_dropped_ones_work_is_committed_first_and_its_pull_request_followed_no_more() {
    let on = Ready::new().await;
    on.open().await.unwrap();
    let docs = on.starts(2, "Docs", "althar/docs");
    std::fs::write(docs.join("half.md"), "half\n").unwrap();
    let its = format!(
        "UPDATE repository_changes SET folder_id = '{}'",
        id("ws", 2)
    );
    on.stage.run(&its);
    let listened = "SELECT listening FROM external_links WHERE state = 'open' AND kind = 'change'";
    assert_eq!(on.stage.one::<i64>(listened), 1);
    on.drops("Docs").await.unwrap();
    assert_eq!(on.stage.one::<i64>(listened), 0);
    assert!(!docs.exists());
    assert_eq!(git(&on.work, &["show", "althar/docs:half.md"]), "half");
    let words = git(&on.work, &["log", "-1", "--format=%s", "althar/docs"]);
    assert_eq!(words, "Work in progress, as its change was dropped");
    let only = "the task’s first change is the task's only change: its lead needs a folder. Remove the task's worktree instead, which keeps its branch.";
    assert_eq!(on.drops(BRANCH).await.unwrap_err(), only);
    // A branch made in its folder: dropped, the folder is the change's that left it, on its branch.
    on.stage.run(&format!(
        "UPDATE folders SET state = 'away' WHERE id = '{first}';
         INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, branched_at, name)
           SELECT '{spike}', project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, 'althar/spike', 'ready', '{AT}', '{AT}', 'althar/spike'
             FROM folders WHERE id = '{first}'",
        first = id("ws", 1),
        spike = id("ws", 3),
    ));
    git(&on.work, &["switch", "-q", "-c", "althar/spike"]);
    std::fs::write(on.work.join("spike.txt"), "try it\n").unwrap();
    on.drops("althar/spike").await.unwrap();
    assert_eq!(git(&on.work, &["branch", "--show-current"]), BRANCH);
    assert_eq!(git(&on.work, &["show", "althar/spike:spike.txt"]), "try it");
    assert_eq!([on.state_of(1), on.state_of(3)], ["ready", "cleaned"]);
}

#[tokio::test]
async fn the_only_worktree_removed_is_a_copy_and_its_branch_keeps_what_was_not_committed() {
    let on = Ready::new().await;
    let leaves = async || {
        said(
            on.stage
                .changes
                .leave_worktree(person(), TASK.to_owned())
                .await,
        )
    };
    std::fs::write(on.work.join("half.txt"), "half").unwrap();
    on.starts(2, "Docs", "althar/docs");
    let several = "The task has several changes: name the one to drop.";
    assert_eq!(leaves().await.unwrap_err(), several);
    on.drops("Docs").await.unwrap();
    git(&on.work, &["switch", "-q", "--detach"]);
    assert!(
        leaves()
            .await
            .unwrap_err()
            .ends_with("put it back there first.")
    );
    git(&on.work, &["switch", "-q", BRANCH]);
    leaves().await.unwrap();
    assert_eq!(git(&on.work, &["branch", "--show-current"]), "");
    assert_eq!(head(&on.work, "HEAD"), head(&on.work, "main"));
    assert_eq!(
        git(&on.work, &["show", &format!("{BRANCH}:half.txt")]),
        "half"
    );
    let copy = "SELECT count(*) FROM folders WHERE branched_at IS NULL AND state = 'ready'";
    assert_eq!(on.stage.one::<i64>(copy), 1);
    let line = format!("The worktree is a copy now: {BRANCH} stays, with all its work.");
    assert_eq!(on.stage.lines().last(), Some(&line));
    let told = on
        .stage
        .lead
        .told
        .lock()
        .unwrap()
        .last()
        .unwrap()
        .body
        .clone();
    assert!(
        told.contains(", what you hadn’t committed committed first"),
        "{told}"
    );
    let none = "The task has no worktree here to remove.";
    assert_eq!(leaves().await.unwrap_err(), none);
}
