//! A worktree's removal where git or the system stops halfway (packages/runtime/tests/workspace/worktrees/
//! worktreeRemoval.test.ts), and the room a folder needs.

use std::fs;
use std::path::PathBuf;

use althar_git::Git;
use althar_kit::errors::ErrorCode;
use althar_rt_place::worktrees::removal::{NotRemoved, remove_worktree};
use althar_rt_place::worktrees::room::{KEPT_FREE, Room, files_of};

use crate::stage::{Stage, althar, answering, ended, git, write};

struct Made {
    _stage: Stage,
    repo: PathBuf,
    copy: PathBuf,
}

fn worktree() -> Made {
    let stage = Stage::new();
    let (repo, copy) = (stage.root.join("repo"), stage.root.join("copy"));
    write(&repo.join("kept.txt"), "Keep this work.\n");
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "maintenance.auto", "false"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "Keep it"]);
    let at = copy.to_str().unwrap();
    git(&repo, &["worktree", "add", "-q", "-b", "task", at]);
    Made {
        _stage: stage,
        repo,
        copy,
    }
}

/// Answers each removal asked of git with the next of these, none run, and what happens as the first is asked.
fn refusing(says: &[&'static str], first: impl FnOnce() + Send + 'static) -> Git {
    let says = says.iter().map(|stderr| ended(128, "", stderr)).collect();
    answering(|args| args.contains(&"remove"), says, first)
}

fn listed(made: &Made) -> String {
    git(&made.repo, &["worktree", "list", "--porcelain"])
}

fn stderr(failed: NotRemoved) -> String {
    match failed {
        NotRemoved::Git(failed) => failed.stderr.clone(),
        NotRemoved::Folder(failed) => panic!("{failed}"),
    }
}

#[tokio::test]
async fn finishes_removing_a_busy_folder_git_had_found_to_be_the_worktree() {
    for refusal in [
        "Permission denied",
        "Resource busy",
        "Directory not empty",
        "is not a working tree",
    ] {
        let made = worktree();
        let asked = refusing(&["Permission denied", refusal], || {});
        remove_worktree(&asked, &made.repo, &made.copy)
            .await
            .unwrap();
        assert!(!made.copy.exists(), "{refusal}");
        assert!(!listed(&made).contains("copy"), "{refusal}");
        assert_eq!(
            git(&made.repo, &["show", "task:kept.txt"]),
            "Keep this work."
        );
        git(&made.repo, &["switch", "-q", "task"]);
    }
}

#[tokio::test]
async fn keeps_the_folder_of_one_locked_before_it_is_forced() {
    let made = worktree();
    let (repo, copy) = (made.repo.clone(), made.copy.clone());
    let lock = move || {
        let copy = copy.to_str().unwrap();
        let args = [
            "worktree",
            "lock",
            "--reason",
            "Permission denied while in use",
            copy,
        ];
        git(&repo, &args);
    };
    let asked = refusing(&["Permission denied"], lock);
    let failed = remove_worktree(&asked, &made.repo, &made.copy)
        .await
        .unwrap_err();
    assert!(stderr(failed).contains("locked working tree"));
    assert!(made.copy.join("kept.txt").exists());
    assert!(listed(&made).contains("locked Permission denied while in use"));
}

#[tokio::test]
async fn keeps_the_folder_where_git_never_said_it_was_its_worktree() {
    for refusal in [
        "not a git repository",
        "cannot remove a locked working tree: Permission denied",
        "is not a working tree",
    ] {
        let made = worktree();
        let asked = refusing(&[refusal, refusal], || {});
        let failed = remove_worktree(&asked, &made.repo, &made.copy)
            .await
            .unwrap_err();
        assert_eq!(stderr(failed), refusal);
        assert!(made.copy.join("kept.txt").exists());
    }
}

/// Another repository put in its place as git was asked: nothing the person could have meant to lose.
#[tokio::test]
async fn keeps_a_repository_of_its_own_at_the_place_of_a_worktree() {
    let made = worktree();
    let copy = made.copy.clone();
    let swap = move || {
        fs::rename(&copy, copy.with_extension("moved")).unwrap();
        write(&copy.join("mine.txt"), "the person’s own\n");
        git(&copy, &["init", "-q"]);
    };
    let asked = refusing(&["Permission denied", "is not a working tree"], swap);
    let failed = remove_worktree(&asked, &made.repo, &made.copy)
        .await
        .unwrap_err();
    assert_eq!(stderr(failed), "is not a working tree");
    assert!(made.copy.join("mine.txt").exists());
}

#[tokio::test]
async fn a_folder_is_refused_only_where_its_files_and_a_gigabyte_more_do_not_fit() {
    let made = worktree();
    let (althar, _) = althar();
    let size = files_of(&althar, &made.repo, "HEAD").await;
    assert_eq!(size, "Keep this work.\n".len() as u64);
    assert_eq!(files_of(&althar, &made.repo, "none").await, 0);
    let place = made.repo.join("not/made/yet");
    let ask = async |free: Option<u64>| {
        let repo = made.repo.clone();
        // Asked of the nearest folder that is there.
        let room = Room::read_by(move |path| free.filter(|_| path == repo));
        room.for_folder(&althar, &place, &made.repo, "HEAD").await
    };
    let needed = size + KEPT_FREE;
    assert!(ask(Some(needed)).await.is_ok());
    assert!(ask(None).await.is_ok());
    let refused = ask(Some(needed - 1)).await.map_err(|code| *code);
    let (free, needed) = ((needed - 1) as f64, needed as f64);
    assert_eq!(refused, Err(ErrorCode::NoRoom { free, needed }));
}
