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
