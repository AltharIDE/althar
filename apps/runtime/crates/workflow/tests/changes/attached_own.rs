//! What of a task's own goes on top of a pull request it is attached to, and what is never lost as its branch starts there.

use std::fs;

use althar_kit::errors::{AttachRefusedWhy as Why, ErrorCode};
use althar_rt_workflow::failed::Failed;

use crate::attaching::{LISTENED, THEIRS, attaches, beside, on_branch, refused, they_commit, why};
use crate::merged::id;
use crate::opening::{BRANCH, Ready};
use crate::pushing::head;
use crate::stage::{DEVICE, TASK, person};
use crate::support::home::PROJECT;
use crate::waiting::{commit, git};

fn files(on: &Ready) -> Vec<String> {
    let files = git(&on.work, &["ls-tree", "--name-only", "HEAD"]);
    files.lines().map(str::to_owned).collect()
}

/// Its default branch moves on its host, which the task's clone hasn't heard: its lead merges it in by its address.
fn default_moves(on: &Ready, file: &str) {
    let theirs = on.root.path().join("theirs");
    git(&theirs, &["switch", "-q", "main"]);
    commit(&theirs, file, "theirs");
    git(&theirs, &["push", "-q", "origin", "main"]);
    git(&theirs, &["switch", "-q", THEIRS]);
}

async fn refused_with(on: &Ready) -> (Why, Vec<String>) {
    match refused(on, "2", true).await {
        ErrorCode::AttachRefused { why, files, .. } => (why, files.unwrap()),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_file_git_ignores_here_that_the_head_has_is_never_written_over() {
    let on = beside().await;
    they_commit(&on, ".env", "THEIRS=1");
    let ours = on.commits(".gitignore", ".env\n");
    fs::write(on.work.join(".env"), "MINE=1").unwrap();
    let expected = (Why::Uncommitted, vec![".env".to_owned()]);
    assert_eq!(refused_with(&on).await, expected);
    assert_eq!(fs::read_to_string(on.work.join(".env")).unwrap(), "MINE=1");
    assert_eq!(head(&on.work, "HEAD"), ours);
    assert_eq!(on_branch(&on.work), BRANCH);
    assert!(on.stage.column::<String>(LISTENED).is_empty());
    fs::remove_file(on.work.join(".env")).unwrap();
    attaches(&on, "2", true).await.unwrap();
}

#[tokio::test]
async fn a_folder_on_another_branch_moves_neither() {
    let on = beside().await;
    let ours = head(&on.work, "HEAD");
    git(&on.work, &["switch", "-q", "main"]);
    let code = refused(&on, "2", true).await;
    assert!(matches!(code, ErrorCode::NoChangeToOpen { .. }), "{code:?}");
    assert_eq!(head(&on.work, BRANCH), ours);
    assert_eq!(on_branch(&on.work), "main");
}

#[tokio::test]
async fn only_the_task_s_own_go_on_top_and_none_that_was_merged_in_or_left_out() {
    let on = beside().await;
    let left = format!("refs/althar/left-out/{}", id("ws", 1));
    git(&on.work, &["update-ref", &left, "HEAD"]);
    default_moves(&on, "theirs.txt");
    let remote = on.remote.to_str().unwrap();
    git(
        &on.work,
        &["pull", "-q", "--no-rebase", "--no-edit", remote, "main"],
    );
    on.commits("mine.txt", "mine");
    assert_eq!(attaches(&on, "2", false).await.unwrap().own, 1);
    assert_eq!(attaches(&on, "2", true).await.unwrap().own, 1);
    assert_eq!(head(&on.work, "HEAD^"), on.there(THEIRS));
    let files = files(&on);
    assert!(files.contains(&"mine.txt".to_owned()), "{files:?}");
    for not in ["b.txt", "theirs.txt"] {
        assert!(!files.contains(&not.to_owned()), "{files:?}");
    }
}

#[tokio::test]
async fn what_it_sent_before_the_person_left_some_out_is_still_its_own() {
    let on = beside().await;
    // Sent as its own pull request's, from its own branch, which its clone knows the remote has.
    let sent = head(&on.work, "HEAD");
    git(
        &on.work,
        &[
            "update-ref",
            &format!("refs/remotes/origin/{BRANCH}"),
            &sent,
        ],
    );
    let left = on.commits("left.txt", "left");
    git(
        &on.work,
        &[
            "update-ref",
            &format!("refs/althar/left-out/{}", id("ws", 1)),
            &left,
        ],
    );
    on.commits("mine.txt", "mine");
    on.stage.run(&format!(
        "INSERT INTO change_sets (id, project_id, task_id, state, created_at)
           VALUES ('{set}', '{PROJECT}', '{TASK}', 'published', '2026-11-02T08:00:00.000Z');
         INSERT INTO repository_changes (id, project_id, change_set_id, binding_id, folder_id, base_commit, head_commit, branch,
             pull_request_url, pull_request_state, created_at, updated_at)
           VALUES ('{change}', '{PROJECT}', '{set}', '{binding}', '{folder}', '{sent}', '{sent}', '{BRANCH}', 'https://its.test/1', 'ready',
             '2026-11-02T08:00:00.000Z', '2026-11-02T08:00:00.000Z');",
        set = id("chg", 9),
        change = id("rchg", 9),
        binding = id("repo", 1),
        folder = id("ws", 1),
    ));
    assert_eq!(attaches(&on, "2", true).await.unwrap().own, 2);
    let files = files(&on);
    assert!(files.contains(&"b.txt".to_owned()), "{files:?}");
    assert!(files.contains(&"mine.txt".to_owned()), "{files:?}");
    assert!(!files.contains(&"left.txt".to_owned()), "{files:?}");
}

#[tokio::test]
async fn what_a_merge_settled_by_hand_isn_t_left_behind_nor_what_an_earlier_start_kept() {
    let on = beside().await;
    let before = format!("refs/althar/before-attach/{BRANCH}");
    git(&on.work, &["update-ref", &before, "main"]);
    let ours = on.commits("both.txt", "ours");
    default_moves(&on, "both.txt");
    let remote = on.remote.to_str().unwrap();
    git(&on.work, &["fetch", "-q", remote, "main"]);
    git(
        &on.work,
        &["merge", "-q", "--no-commit", "-X", "ours", "FETCH_HEAD"],
    );
    fs::write(on.work.join("both.txt"), "both").unwrap();
    git(&on.work, &["commit", "-qam", "Merge main"]);
    let merged = head(&on.work, "HEAD");
    let expected = (Why::Conflicts, vec!["both.txt".to_owned()]);
    assert_eq!(refused_with(&on).await, expected);
    assert_eq!(head(&on.work, "HEAD"), merged);
    git(&on.work, &["reset", "-q", "--hard", &ours]);
    attaches(&on, "2", true).await.unwrap();
    assert_eq!(head(&on.work, &before), head(&on.work, "main"));
    assert_eq!(head(&on.work, &format!("{before}-2")), ours);
}

#[tokio::test]
async fn where_the_branch_it_goes_into_can_t_be_fetched_whose_the_commits_are_isn_t_guessed() {
    let on = beside().await;
    git(&on.remote, &["branch", "-q", "-m", "main", "trunk"]);
    assert_eq!(why(&on, "2", false).await, Why::Unfetched);
}

#[tokio::test]
async fn two_tasks_attaching_one_at_once_leave_it_to_one_of_them() {
    let on = beside().await;
    let other = id("task", 2);
    let work = on.root.path().join("other");
    let at = work.to_str().unwrap();
    git(
        &on.work,
        &["worktree", "add", "-q", "-b", "althar/retries", at, "main"],
    );
    on.stage.run(&format!(
        "INSERT INTO tasks (id, project_id, title, slug, state, created_by_actor_id, created_at)
           SELECT '{other}', project_id, 'Retries', 'retries', 'open', created_by_actor_id, created_at FROM tasks WHERE id = '{TASK}';
         INSERT INTO threads (id, project_id, kind, task_id, created_at)
           VALUES ('{thread}', '{PROJECT}', 'task', '{other}', '2026-11-02T08:00:00.000Z');
         INSERT INTO folders (id, project_id, task_id, binding_id, device_id, access, path, base_ref, base_commit, branch, state, created_at, branched_at)
           SELECT '{folder}', project_id, '{other}', binding_id, '{DEVICE}', 'write', '{at}', 'main', base_commit, 'althar/retries', 'ready',
             created_at, branched_at FROM folders;",
        thread = id("thr", 2),
        folder = id("ws", 2),
    ));
    let changes = &on.stage.changes;
    let attach = |task: &str| changes.attach(person(), task.to_owned(), "2".to_owned(), true);
    let both = tokio::join!(attach(TASK), attach(&other));
    on.stage.home.background.settled().await;
    let refused = match both {
        (Ok(_), Err(refused)) | (Err(refused), Ok(_)) => refused,
        both => panic!("{both:?}"),
    };
    let Failed::Act(refused) = refused else {
        panic!("{refused:?}");
    };
    assert!(refused.to_string().contains("PR #2"), "{refused}");
    assert_eq!(on.stage.column::<String>(LISTENED), ["#2 1"]);
}
