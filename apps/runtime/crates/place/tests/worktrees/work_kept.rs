//! Work that must never be lost, whatever git or the TypeScript would do.

use std::fs;
use std::path::PathBuf;

use althar_rt_place::worktrees::checkouts::{
    GaveBack, give_back, overwritten_by, read_checkout, take_checkout,
};
use althar_rt_place::worktrees::restored::{restore_detached_worktree, restore_worktree};

use crate::stage::{Stage, althar, git, write};

/// A repository on `main`, which ignores logs, with a branch of the person's that has one.
fn with_a_log() -> (Stage, PathBuf) {
    let stage = Stage::new();
    let repo = stage.root.join("repo");
    fs::create_dir(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "maintenance.auto", "false"]);
    write(&repo.join(".gitignore"), "*.log\n");
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "Start"]);
    git(&repo, &["switch", "-q", "-c", "mine"]);
    write(&repo.join("a.log"), "theirs\n");
    git(&repo, &["add", "-f", "a.log"]);
    git(&repo, &["commit", "-q", "-m", "A log"]);
    git(&repo, &["switch", "-q", "main"]);
    (stage, repo)
}

#[tokio::test]
async fn an_ignored_file_is_never_written_over_as_a_checkout_is_taken() {
    let (_stage, repo) = with_a_log();
    write(&repo.join("a.log"), "the person’s own\n");
    let (althar, _) = althar();
    let failed = take_checkout(&althar, &repo, "althar/x", "mine")
        .await
        .unwrap_err();
    assert_eq!(
        failed.stderr,
        "error: it would overwrite a.log, which git doesn’t track. Move or remove it, then try again."
    );
    assert_eq!(
        fs::read_to_string(repo.join("a.log")).unwrap(),
        "the person’s own\n"
    );
    let now = read_checkout(&althar, &repo).await.unwrap();
    assert_eq!(now.on(), "main");
}

#[tokio::test]
async fn an_ignored_file_is_never_written_over_as_a_checkout_is_given_back() {
    let (_stage, repo) = with_a_log();
    git(&repo, &["switch", "-q", "mine"]);
    let (althar, _) = althar();
    let taken = take_checkout(&althar, &repo, "althar/x", "main")
        .await
        .unwrap();
    assert_eq!(taken.returns_to, "mine");
    write(&repo.join("a.log"), "made since\n");
    let given = give_back(&althar, &repo, &taken.branch, &taken.returns_to).await;
    assert_eq!(
        given.unwrap(),
        GaveBack::Overwrites(vec!["a.log".to_owned()])
    );
    assert_eq!(
        fs::read_to_string(repo.join("a.log")).unwrap(),
        "made since\n"
    );
}

#[tokio::test]
async fn a_failure_that_is_no_overwrite_names_no_files() {
    let (_stage, repo) = with_a_log();
    let (althar, _) = althar();
    let failed = take_checkout(&althar, &repo, "a..b", "main")
        .await
        .unwrap_err();
    assert_eq!(overwritten_by(&failed), Vec::<String>::new());
}

/// What only the record of the person's worktree on a disk that isn't plugged in holds: its commits on no branch, and what is
/// staged in it.
#[tokio::test]
async fn a_worktree_put_back_never_has_git_forget_another_whose_folder_is_away() {
    let (stage, repo) = with_a_log();
    let (theirs, task) = (
        stage.root.join("disk/theirs"),
        stage.root.join("trees/task"),
    );
    let at = |path: &PathBuf| path.to_str().unwrap().to_owned();
    git(&repo, &["worktree", "add", "-q", "--detach", &at(&theirs)]);
    git(
        &theirs,
        &["commit", "-q", "--allow-empty", "-m", "On no branch"],
    );
    write(&theirs.join("staged.md"), "staged\n");
    git(&theirs, &["add", "staged.md"]);
    let commit = git(&theirs, &["rev-parse", "HEAD"]);
    fs::rename(stage.root.join("disk"), stage.root.join("unplugged")).unwrap();
    git(
        &repo,
        &["worktree", "add", "-q", "-b", "althar/x", &at(&task)],
    );
    let start = git(&task, &["rev-parse", "HEAD"]);
    let (althar, _) = althar();
    for detached in [false, true, true] {
        fs::remove_dir_all(&task).unwrap();
        if detached {
            let back = restore_detached_worktree(&althar, &repo, &task, &start);
            back.await.unwrap();
        } else {
            let back = restore_worktree(&althar, &repo, &task, "althar/x");
            back.await.unwrap();
        }
    }
    // As the task's worktree is named by a link, too, or stood elsewhere on its branch.
    git(&task, &["switch", "-q", "althar/x"]);
    fs::rename(stage.root.join("trees"), stage.root.join("moved")).unwrap();
    let link = stage.root.join("link");
    std::os::unix::fs::symlink(stage.root.join("moved"), &link).unwrap();
    fs::remove_dir_all(link.join("task")).unwrap();
    let named = link.join("task");
    let back = restore_worktree(&althar, &repo, &named, "althar/x");
    back.await.unwrap();
    assert_eq!(git(&named, &["branch", "--show-current"]), "althar/x");
    // And with every folder it was in gone.
    fs::remove_dir_all(stage.root.join("moved")).unwrap();
    fs::create_dir(stage.root.join("moved")).unwrap();
    let back = restore_detached_worktree(&althar, &repo, &named, &start);
    back.await.unwrap();
    fs::rename(stage.root.join("unplugged"), stage.root.join("disk")).unwrap();
    assert_eq!(git(&theirs, &["rev-parse", "HEAD"]), commit);
    assert_eq!(git(&theirs, &["status", "--porcelain"]), "A  staged.md");
}

/// One that is locked is kept, and git says so.
#[tokio::test]
async fn a_locked_worktree_is_never_forgotten() {
    let (stage, repo) = with_a_log();
    let task = stage.root.join("task");
    let at = task.to_str().unwrap();
    git(&repo, &["worktree", "add", "-q", "-b", "althar/x", at]);
    git(&repo, &["worktree", "lock", at]);
    fs::remove_dir_all(&task).unwrap();
    let (althar, _) = althar();
    let back = restore_worktree(&althar, &repo, &task, "althar/x").await;
    let said = back.unwrap_err().stderr.clone();
    assert!(
        said.contains("locked") || said.contains("already"),
        "{said}"
    );
    assert!(git(&repo, &["worktree", "list"]).contains("[althar/x] locked"));
}
