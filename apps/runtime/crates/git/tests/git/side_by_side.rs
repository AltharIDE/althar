//! Worktrees made side by side: git ends as it meets the record of one that another git is still writing, and is asked again.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use althar_git::{Git, Parts};
use althar_kit::machine::spawner::{Command, Spawner, Started};

use crate::support::{folder, git, parts, repository};

/// Runs git, and has the record another git is writing whole as the nth command starts.
struct Meanwhile {
    spawner: Arc<dyn Spawner>,
    record: PathBuf,
    whole_at: usize,
    asked: AtomicUsize,
}

impl Spawner for Meanwhile {
    fn start(&self, command: Command) -> Started {
        if self.asked.fetch_add(1, Ordering::SeqCst) + 1 == self.whole_at {
            fs::write(self.record.join("commondir"), "../..\n").expect("its record");
        }
        self.spawner.start(command)
    }
}

fn beside(repository: &std::path::Path, whole_at: usize) -> (Git, Arc<Meanwhile>) {
    let record = repository.join(".git/worktrees/other");
    fs::create_dir_all(&record).expect("its record");
    fs::write(record.join("gitdir"), "/nowhere/other/.git\n").expect("its record");
    fs::write(record.join("HEAD"), "ref: refs/heads/other\n").expect("its record");
    fs::write(record.join("commondir"), "").expect("its record");
    let parts = parts();
    let meanwhile = Arc::new(Meanwhile {
        spawner: parts.spawner.clone(),
        record,
        whole_at,
        asked: AtomicUsize::new(0),
    });
    let althar = Git::new(Parts {
        spawner: meanwhile.clone(),
        ..parts
    });
    (althar, meanwhile)
}

#[tokio::test]
async fn a_worktree_is_made_where_another_is_being_made() {
    let repository = repository();
    let (at, head) = (folder(), git(&repository, &["rev-parse", "HEAD"]));
    let (althar, meanwhile) = beside(&repository, 3);
    let made = at.join("on-a-branch");
    let added = althar.add_worktree(&repository, &made, "task", &head).await;
    added.expect("it is made");
    assert_eq!(meanwhile.asked.load(Ordering::SeqCst), 3);
    assert_eq!(git(&made, &["symbolic-ref", "--short", "HEAD"]), "task");
    assert_eq!(git(&made, &["rev-parse", "HEAD"]), head);

    let (althar, meanwhile) = beside(&repository, 2);
    let made = at.join("on-none");
    let added = althar
        .add_detached_worktree(&repository, &made, &head)
        .await;
    added.expect("it is made");
    assert_eq!(meanwhile.asked.load(Ordering::SeqCst), 2);
    assert_eq!(git(&made, &["rev-parse", "HEAD"]), head);
}

#[tokio::test]
async fn a_branch_that_stands_is_refused_once_and_kept() {
    let repository = repository();
    let (at, head) = (folder(), git(&repository, &["rev-parse", "HEAD"]));
    git(&repository, &["branch", "task"]);
    git(
        &repository,
        &["commit", "-q", "--allow-empty", "-m", "Next"],
    );
    let (althar, meanwhile) = beside(&repository, 1);
    let made = at.join("task");
    let refused = althar.add_worktree(&repository, &made, "task", "HEAD");
    let refused = refused.await.expect_err("the branch stands");
    assert!(
        refused.stderr.contains("already exists"),
        "{}",
        refused.stderr
    );
    assert_eq!(meanwhile.asked.load(Ordering::SeqCst), 1);
    assert_eq!(git(&repository, &["rev-parse", "task"]), head);
}

#[tokio::test]
async fn a_record_left_half_written_is_said() {
    let repository = repository();
    let at = folder();
    let (althar, _) = beside(&repository, usize::MAX);
    let made = at.join("task");
    let refused = althar.add_worktree(&repository, &made, "task", "HEAD");
    let refused = refused.await.expect_err("it can't be read");
    assert!(refused.stderr.contains("commondir"), "{}", refused.stderr);
}
