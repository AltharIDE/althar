//! Commits that only bring a task's base branch in are none of its work: a merge of main that settled no conflict, whatever it
//! brought, measured by the task's change against its base. A merge that settled a conflict, or a commit of the task's own, is.

use althar_kit::clock::SystemClock;
use althar_rt_workflow::conflicts::base_only::only_base;
use tempfile::TempDir;

use crate::pushing::head;
use crate::stage::quiet_git;
use crate::waiting::{commit, git};

const FILE: &str = "retry.ts";

/// A file of forty lines, with these in place of its own.
fn lines(but: &[(usize, &str)]) -> String {
    let line = |at: usize| {
        let other = but.iter().find(|(line, _)| *line == at);
        other.map_or(format!("line {at}\n"), |(_, text)| format!("{text}\n"))
    };
    (1..=40).map(line).collect()
}

/// A repository whose main has a file of forty lines, and a task's branch off it that changes its third: what its pull request
/// has.
struct Work(TempDir);

impl Work {
    fn new() -> (Self, String) {
        let on = Self(tempfile::tempdir().unwrap());
        on.git(&["init", "-q", "-b", "main"]);
        on.commits(FILE, &lines(&[]));
        on.git(&["switch", "-q", "-c", "task"]);
        let opened = on.commits(FILE, &lines(&[(3, "retry twice")]));
        (on, opened)
    }

    fn git(&self, args: &[&str]) -> String {
        git(self.0.path(), args)
    }

    fn commits(&self, file: &str, words: &str) -> String {
        commit(self.0.path(), file, words);
        head(self.0.path(), "HEAD")
    }

    /// Main moves on while the task's pull request waits: other work, elsewhere, and what else `also` says.
    fn main_moves_on(&self, also: &[(usize, &str)]) {
        self.git(&["switch", "-q", "main"]);
        self.commits("usage.ts", "usage\n");
        self.commits(FILE, &lines(&[&[(30, "log it")], also].concat()));
        self.git(&["switch", "-q", "task"]);
    }

    fn merges_main(&self) -> String {
        self.git(&["merge", "-q", "--no-edit", "main"]);
        head(self.0.path(), "HEAD")
    }

    async fn is_only_base(&self, from: &str, to: &str, refs: &[&str]) -> bool {
        let refs: Vec<String> = refs.iter().map(|&one| one.to_owned()).collect();
        only_base(
            &quiet_git(SystemClock::shared()),
            self.0.path(),
            from,
            to,
            &refs,
        )
        .await
    }
}

#[tokio::test]
async fn a_merge_of_main_that_settled_no_conflict_is_none_of_the_task_s_work() {
    let (on, opened) = Work::new();
    let before = head(on.0.path(), "main");
    on.main_moves_on(&[]);
    on.git(&["branch", "stale", &before]);
    let merged = on.merges_main();
    let many = on.git(&["rev-list", "--count", &format!("{opened}..{merged}")]);
    assert_eq!(many, "3");
    assert!(on.is_only_base(&opened, &merged, &["main"]).await);
    // By the freshest of the base's refs.
    assert!(on.is_only_base(&opened, &merged, &["stale", "main"]).await);
    // With none git knows, nothing says it is the base's.
    assert!(
        !on.is_only_base(&opened, &merged, &["refs/heads/gone"])
            .await
    );
    assert!(!on.is_only_base(&opened, &merged, &[]).await);
    assert!(!on.is_only_base(&opened, &opened, &["main"]).await);
    // Nor of a commit git doesn't have.
    let gone = "0".repeat(40);
    assert!(!on.is_only_base(&gone, &merged, &["main"]).await);

    let tweak = on.commits(FILE, &lines(&[(3, "retry thrice"), (30, "log it")]));
    assert!(!on.is_only_base(&opened, &tweak, &["main"]).await);
}

#[tokio::test]
async fn a_merge_that_settled_a_conflict_is_the_task_s_work() {
    let (on, opened) = Work::new();
    on.main_moves_on(&[(3, "retry once")]);
    on.merges_main();
    let settled = lines(&[(3, "retry once\nretry twice"), (30, "log it")]);
    let merged = on.commits(FILE, &settled);
    assert_eq!(on.git(&["rev-list", "--merges", "--count", "HEAD"]), "1");
    assert!(!on.is_only_base(&opened, &merged, &["main"]).await);
}

#[tokio::test]
async fn a_commit_that_reads_like_the_one_before_is_the_task_s_work() {
    let (on, opened) = Work::new();
    let tweak = on.commits("notes.md", "twice\n");
    assert!(!on.is_only_base(&opened, &tweak, &["main"]).await);

    // An edit moved between two like lines.
    let same = |at: usize| -> String {
        let line = |line| if line == at { "retry\n" } else { "wait\n" };
        (1..=8).map(line).collect()
    };
    let second = on.commits("steps.txt", &same(2));
    let sixth = on.commits("steps.txt", &same(6));
    assert!(!on.is_only_base(&second, &sixth, &["main"]).await);

    // A binary changed again, before a merge of main and after it.
    let png = |version: u8| std::fs::write(on.0.path().join("a.png"), [0x89, 0, 0, version, 0]);
    png(1).unwrap();
    let first = on.commits("notes.md", "one\n");
    png(2).unwrap();
    let again = on.commits("notes.md", "one\n");
    assert!(!on.is_only_base(&first, &again, &["main"]).await);
    on.main_moves_on(&[]);
    let merged = on.merges_main();
    png(3).unwrap();
    let after = on.commits("notes.md", "one\n");
    assert!(on.is_only_base(&again, &merged, &["main"]).await);
    assert!(!on.is_only_base(&merged, &after, &["main"]).await);
}
