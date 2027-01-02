//! A task is done once all of it merged, by its branches as they are and never by what couldn't be read.

use std::path::Path;

use crate::merged::{id, stage};
use crate::stage::{DEVICE, Stage};
use crate::support::home::PROJECT;
use crate::waiting::{commit, cut, git};

const AT: &str = "2026-11-02T08:00:00.000Z";
const STATE: &str = "SELECT state FROM tasks";
const BRANCHED: &str = "branched_at) VALUES ('2026-11-02T08:00:00.000Z'";

/// The folders of a stage are of a repository, whose own is at `path`.
pub fn in_repository(stage: &Stage, path: &str) {
    stage.run(&format!(
        "INSERT INTO repository_bindings (id, project_id, slug, role, display_name, default_base_ref, created_at)
           VALUES ('{binding}', '{PROJECT}', 'api', 'primary', 'API', 'main', '{AT}');
         INSERT INTO repository_locations (id, project_id, binding_id, device_id, kind, path, state, created_at)
           VALUES ('{location}', '{PROJECT}', '{binding}', '{DEVICE}', 'checkout', '{path}', 'ready', '{AT}');",
        binding = id("repo", 1),
        location = id("loc", 1),
    ));
}

/// A task whose second folder, on a branch of its own, has had no pull request: both folders of the repository at `work`.
async fn beside(work: &Path) -> Stage {
    let path = work.to_str().unwrap();
    let stage = stage(BRANCHED, path).await;
    in_repository(&stage, path);
    stage
}

#[tokio::test]
async fn a_branch_with_commits_and_no_pull_request_keeps_its_task_open_whatever_its_folder_is_on() {
    let root = tempfile::tempdir().unwrap();
    let work = cut(root.path(), "two", "three");
    git(&work, &["switch", "-q", "main"]);
    let stage = beside(&work).await;
    stage.look().await;
    stage.host.merge_by_hand(1);
    stage.look().await;
    assert_eq!(stage.one::<String>(STATE), "open", "{:?}", stage.lines());
    let said = "Not done yet: API isn't merged.";
    assert!(stage.lines().iter().any(|line| line == said));

    // Gone, it can't be known to be in.
    let gone = beside(&work).await;
    git(&work, &["branch", "-D", "althar/receipts"]);
    gone.look().await;
    gone.host.merge_by_hand(1);
    gone.look().await;
    assert_eq!(gone.one::<String>(STATE), "open");

    git(&work, &["branch", "althar/receipts", "main"]);
    let merged = beside(&work).await;
    merged.look().await;
    merged.host.merge_by_hand(1);
    merged.look().await;
    assert_eq!(merged.one::<String>(STATE), "done", "{:?}", merged.lines());
}

#[tokio::test]
async fn a_task_isn_t_done_on_a_pull_request_or_a_history_that_can_t_be_read() {
    let root = tempfile::tempdir().unwrap();
    let work = cut(root.path(), "two", "three");
    git(&work, &["branch", "-f", "main", "althar/receipts"]);

    let listening = "SELECT listening FROM external_links WHERE key = '#1'";
    let unread = beside(&work).await;
    unread.run(&format!(
        "INSERT INTO external_links (id, project_id, task_id, connection_id, product, kind, external_id, ref, key, url, snapshot,
             listening, created_at, updated_at, state)
           SELECT '{}', project_id, task_id, connection_id, product, kind, 'another', 'meridian/web#7', '#7',
             'https://github.com/meridian/web/pull/7', '{{\"state\":\"open\"}}', 0, created_at, updated_at, 'open' FROM external_links",
        id("xlink", 2),
    ));
    unread.look().await;
    unread.host.merge_by_hand(1);
    unread.look().await;
    assert_eq!(unread.one::<String>(STATE), "open");
    assert_eq!(unread.one::<i64>(listening), 1);

    // #1's own folder, with a commit after it whose parent git has lost.
    git(&work, &["switch", "-q", "-c", "althar/round-up"]);
    let head = git(&work, &["rev-parse", "HEAD"]);
    commit(&work, "e.txt", "five");
    let lost = git(&work, &["rev-parse", "HEAD"]);
    commit(&work, "e.txt", "six");
    let stage = beside(&work).await;
    stage.run(&format!(
        "UPDATE folders SET path = '{}', branched_at = '{AT}' WHERE branch = 'althar/round-up';
         UPDATE repository_changes SET head_commit = '{head}';",
        work.display()
    ));
    stage.look().await;
    let object = work.join(".git/objects").join(&lost[..2]).join(&lost[2..]);
    let bytes = std::fs::read(&object).unwrap();
    std::fs::remove_file(&object).unwrap();
    stage.host.merge_by_hand(1);
    stage.look().await;
    assert_eq!(stage.one::<String>(STATE), "open", "{:?}", stage.lines());
    assert_eq!(stage.one::<i64>(listening), 1);
    assert!(!stage.lines().iter().any(|line| line.contains("Not done")));
    std::fs::write(&object, bytes).unwrap();
    stage.look().await;
    let said = "Not done yet: 2 commits in no pull request.";
    assert!(
        stage.lines().iter().any(|line| line == said),
        "{:?}",
        stage.lines()
    );
}

/// The task of #1, from a branch of two commits that went up, once `after` was done to that branch, or its folder, and the
/// host merged #1 as one commit: its state, and what is said of it.
async fn squashed(after: impl Fn(&Path)) -> (String, Vec<String>) {
    let root = tempfile::tempdir().unwrap();
    let work = cut(root.path(), "two", "three");
    git(
        &work,
        &["switch", "-q", "-c", "althar/round-up", "origin/main"],
    );
    commit(&work, "retry.txt", "retry");
    commit(&work, "backoff.txt", "backoff");
    git(&work, &["branch", "-f", "went-up"]);
    after(&work);
    // Main has it as one commit, which the person's repository fetched.
    let copy = root.path().join("copy");
    git(root.path(), &["clone", "-q", "origin", "copy"]);
    git(&copy, &["fetch", "-q", "../clone", "went-up"]);
    git(&copy, &["merge", "-q", "--squash", "FETCH_HEAD"]);
    git(&copy, &["commit", "-q", "-m", "Squashed"]);
    let from = copy.to_str().unwrap();
    git(
        &work,
        &["fetch", "-q", from, "+main:refs/remotes/origin/main"],
    );
    git(&work, &["branch", "-f", "althar/receipts", "origin/main"]);

    let stage = beside(&work).await;
    let folder = work.with_file_name("folder");
    let head = git(&work, &["rev-parse", "went-up"]);
    stage.run(&format!(
        "UPDATE folders SET path = '{}', branched_at = '{AT}' WHERE branch = 'althar/round-up';
         UPDATE repository_changes SET head_commit = '{head}';",
        folder.display()
    ));
    stage.look().await;
    stage.host.merge_by_hand(1);
    stage.look().await;
    (stage.one(STATE), stage.lines())
}

/// The task's folder, a worktree of its branch beside the person's own.
fn folder_of(work: &Path) -> std::path::PathBuf {
    let folder = work.with_file_name("folder");
    git(work, &["switch", "-q", "--detach"]);
    let at = folder.to_str().unwrap();
    git(work, &["worktree", "add", "-q", at, "althar/round-up"]);
    folder
}

/// Main moved on elsewhere, as the task's repository last fetched it.
fn main_moves_on(work: &Path) {
    let origin = work.with_file_name("origin");
    commit(&origin, "elsewhere.txt", "elsewhere");
    git(work, &["fetch", "-q", "origin"]);
}

const ONE: &str = "Not done yet: 1 commit in no pull request.";

#[tokio::test]
async fn a_branch_written_again_after_it_went_up_is_done_only_where_all_it_has_is_in() {
    let is_open = async |after: fn(&Path)| {
        let (state, lines) = squashed(after).await;
        assert_eq!(state, "open", "{lines:?}");
        assert!(lines.iter().any(|line| line == ONE), "{lines:?}");
    };
    is_open(|work| {
        let folder = folder_of(work);
        std::fs::write(folder.join("backoff.txt"), "backoff, with jitter").unwrap();
        git(&folder, &["commit", "-q", "-a", "--amend", "-m", "Jitter"]);
    })
    .await;
    is_open(|work| {
        let folder = folder_of(work);
        main_moves_on(work);
        git(&folder, &["rebase", "-q", "origin/main"]);
        commit(&folder, "jitter.txt", "jitter");
    })
    .await;

    let is_done = async |after: fn(&Path)| {
        let (state, lines) = squashed(after).await;
        assert_eq!(state, "done", "{lines:?}");
    };
    // Its words alone; rebased as it was; its commits made one, as they were and on a main that moved on.
    is_done(|work| {
        let folder = folder_of(work);
        git(&folder, &["commit", "-q", "--amend", "-m", "Back off"]);
    })
    .await;
    is_done(|work| {
        let folder = folder_of(work);
        main_moves_on(work);
        git(&folder, &["rebase", "-q", "origin/main"]);
    })
    .await;
    let as_one = |folder: &Path| {
        git(folder, &["reset", "-q", "--soft", "HEAD~2"]);
        git(folder, &["commit", "-q", "-m", "A retry, with a backoff"]);
    };
    let (state, lines) = squashed(|work| as_one(&folder_of(work))).await;
    assert_eq!(state, "done", "{lines:?}");
    let (state, lines) = squashed(|work| {
        let folder = folder_of(work);
        as_one(&folder);
        main_moves_on(work);
        git(&folder, &["rebase", "-q", "origin/main"]);
    })
    .await;
    assert_eq!(state, "done", "{lines:?}");
}

#[tokio::test]
async fn a_folder_that_isn_t_there_or_on_its_branch_is_read_by_that_branch() {
    let gone = |after: bool| {
        move |work: &Path| {
            let folder = folder_of(work);
            if after {
                commit(&folder, "jitter.txt", "jitter");
            }
            std::fs::remove_dir_all(&folder).unwrap();
        }
    };
    let (state, lines) = squashed(gone(true)).await;
    assert_eq!(state, "open", "{lines:?}");
    assert!(lines.iter().any(|line| line == ONE), "{lines:?}");
    let (state, lines) = squashed(gone(false)).await;
    assert_eq!(state, "done", "{lines:?}");
    let (state, lines) = squashed(|work| {
        let folder = folder_of(work);
        commit(&folder, "jitter.txt", "jitter");
        git(&folder, &["switch", "-q", "--detach", "origin/main"]);
    })
    .await;
    assert_eq!(state, "open", "{lines:?}");
    assert!(lines.iter().any(|line| line == ONE), "{lines:?}");
}
