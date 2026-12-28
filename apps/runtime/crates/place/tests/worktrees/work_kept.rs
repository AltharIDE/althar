//! Work that must never be lost, whatever git or the TypeScript would do.

use std::fs;
use std::path::PathBuf;

use althar_rt_place::worktrees::checkouts::{
    GaveBack, give_back, overwritten_by, read_checkout, take_checkout,
};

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
