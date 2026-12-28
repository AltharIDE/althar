//! What git says of commits named by their ids never changes, so it is asked once, and an answer worked out from it is kept
//! as any other (packages/runtime/tests/kit/git/gitByIds.test.ts). Shown by taking the repository away after the first
//! answer: kept, the same answer comes.

use std::fs;
use std::sync::Arc;

use althar_git::GitFailed;
use althar_git::stands_on::Noting;
use althar_kit::clock::SystemClock;

use crate::support::{althar, commit, folder, git, head, repository, text};

fn nowhere() -> Noting {
    Noting::nowhere(Arc::new(SystemClock))
}

#[tokio::test]
async fn is_asked_once_and_kept() {
    let place = folder();
    let made = repository();
    let cwd = place.join("repository");
    git(&place, &["clone", "-q", text(&made), "repository"]);
    let base = head(&cwd);
    commit(&cwd, "one.txt");
    let head = commit(&cwd, "two.txt");
    let althar = althar();
    for gone in [false, true] {
        if gone {
            // Gone from where it was: only what was kept can answer.
            fs::rename(&cwd, place.join("moved")).expect("moved");
        }
        assert_eq!(althar.count_between(&cwd, &base, &head).await, Ok(2));
        assert_eq!(
            althar.log_between(&cwd, &base, &head, "%s").await,
            Ok("Write one.txt\nWrite two.txt".to_owned())
        );
        assert!(althar.is_under(&cwd, &base, &head).await);
        assert!(!althar.is_under(&cwd, &head, &base).await);
    }
}

#[tokio::test]
async fn leaves_what_is_worked_out_from_it_sure() {
    let cwd = repository();
    let base = head(&cwd);
    let head = commit(&cwd, "one.txt");
    let (cwd, base, head) = (&cwd, &base, &head);
    let (_, on) = nowhere()
        .worked_out(|noting| async move {
            let althar = althar().noting(noting);
            althar.count_between(cwd, base, head).await?;
            althar.log_between(cwd, base, head, "%s").await?;
            Ok::<_, GitFailed>(althar.is_under(cwd, base, head).await)
        })
        .await
        .expect("answered");
    assert_eq!(on.unsure, None);
}

#[tokio::test]
async fn is_asked_again_where_a_name_could_move() {
    let cwd = repository();
    let base = head(&cwd);
    let althar = althar();
    commit(&cwd, "one.txt");
    assert_eq!(althar.count_between(&cwd, &base, "HEAD").await, Ok(1));
    commit(&cwd, "two.txt");
    assert_eq!(althar.count_between(&cwd, &base, "HEAD").await, Ok(2));
    assert!(althar.is_under(&cwd, &base, "HEAD").await);
}

#[tokio::test]
async fn a_commit_not_fetched_yet_is_under_nothing_and_is_asked_again() {
    let upstream = repository();
    let base = head(&upstream);
    let clone = folder();
    git(&clone, &["clone", "-q", text(&upstream), "."]);
    let later = commit(&upstream, "later.txt");
    let althar = althar();
    let (clone, base, later, git_of) = (&clone, &base, &later, &althar);
    let (under, on) = nowhere()
        .worked_out(|noting| async move {
            Ok::<_, GitFailed>(git_of.noting(noting).is_under(clone, base, later).await)
        })
        .await
        .expect("answered");
    assert!(!under);
    // What waited on git's failure isn't kept either.
    assert!(on.unsure.is_some());
    git(clone, &["fetch", "-q", "origin"]);
    assert!(althar.is_under(clone, base, later).await);
}

#[tokio::test]
async fn is_asked_again_where_the_history_is_shallow_and_kept_once_it_is_whole() {
    let upstream = repository();
    let base = head(&upstream);
    commit(&upstream, "one.txt");
    let head = commit(&upstream, "two.txt");
    let place = folder();
    let shallow = place.join("shallow");
    // As a URL, or git copies the whole history: a path on Windows starts with its drive.
    let path = text(&upstream).replace('\\', "/");
    let url = format!("file://{}{path}", if cfg!(windows) { "/" } else { "" });
    git(&place, &["clone", "-q", "--depth", "2", &url, "shallow"]);
    // Shallow: its first commit stands for its history, so it isn't kept.
    let cut = git(&shallow, &["rev-list", "--max-parents=0", "HEAD"]);
    let althar = althar();
    let (at, cut, tip, git_of) = (&shallow, &cut, &head, &althar);
    let (count, on) = nowhere()
        .worked_out(|noting| async move { git_of.noting(noting).count_between(at, cut, tip).await })
        .await
        .expect("answered");
    assert_eq!(count, 1);
    assert!(on.unsure.is_some());
    git(&shallow, &["fetch", "-q", "--unshallow", "origin"]);
    assert_eq!(althar.count_between(&shallow, &base, &head).await, Ok(2));
    // Whole now: kept, so the same comes with the repository gone.
    fs::rename(&shallow, place.join("moved")).expect("moved");
    assert_eq!(althar.count_between(&shallow, &base, &head).await, Ok(2));
}
