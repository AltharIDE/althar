//! A worktree's removal, whole or not at all (packages/runtime/tests/workspace/worktrees/
//! worktreeRemoval.test.ts), and the room a folder needs.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use althar_kit::errors::ErrorCode;
use althar_rt_place::worktrees::removal::{Stayed, aside_of, finish_asides, remove_worktree};
use althar_rt_place::worktrees::room::{KEPT_FREE, Room, files_of};

use crate::stage::{Stage, althar, answering, git, write};

struct Made {
    stage: Stage,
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
    Made { stage, repo, copy }
}

fn listed(made: &Made) -> String {
    git(&made.repo, &["worktree", "list", "--porcelain"])
}

fn stderr(failed: Stayed) -> String {
    match failed {
        Stayed::Git(failed) => failed.stderr.clone(),
        Stayed::Left(failed) => panic!("{failed}"),
    }
}

/// Git would delete what it can where the folder is, and forget the rest.
#[tokio::test]
async fn git_is_asked_to_forget_one_only_once_its_folder_went() {
    let made = worktree();
    write(&made.copy.join("generated.log"), "a build’s\n");
    let copy = made.copy.clone();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let saw = seen.clone();
    let looking = answering(
        move |args| {
            if args.contains(&"remove") {
                saw.lock().unwrap().push(copy.exists());
            }
            false
        },
        vec![],
    );
    remove_worktree(&looking, &made.repo, &made.copy)
        .await
        .unwrap();
    assert_eq!(*seen.lock().unwrap(), [false]);
    assert!(!made.copy.exists() && !aside_of(&made.copy).exists());
    assert!(!listed(&made).contains("copy"));
    git(&made.repo, &["switch", "-q", "task"]);
    assert_eq!(
        git(&made.repo, &["show", "task:kept.txt"]),
        "Keep this work."
    );
}

/// Root deletes anything: held by a run as an ordinary user.
#[tokio::test]
async fn one_not_all_deleted_frees_its_branch_and_the_rest_goes_later() {
    let made = worktree();
    let (althar, _) = althar();
    let task = made.stage.root.join("trees/project/task");
    let tree = task.join("repo");
    let at = tree.to_str().unwrap();
    git(&made.repo, &["worktree", "add", "-q", "-b", "other", at]);
    write(&tree.join("held/kept.txt"), "kept\n");
    let writable = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    writable(&tree.join("held"), 0o555);
    remove_worktree(&althar, &made.repo, &tree).await.unwrap();
    assert!(!tree.exists());
    git(&made.repo, &["switch", "-q", "other"]);
    let aside = aside_of(&tree);
    if aside.exists() {
        writable(&aside.join("held"), 0o755);
    } else {
        write(&aside.join("held/kept.txt"), "kept\n");
    }
    // Nothing else beside it goes with it.
    write(&task.join("report.md"), "theirs\n");
    write(&task.join("notes.althar-removed/a.md"), "theirs\n");
    finish_asides(&made.stage.root.join("trees")).await;
    let left = fs::read_dir(&task).unwrap();
    let mut left: Vec<_> = left.map(|entry| entry.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, ["notes.althar-removed", "report.md"]);
}

#[tokio::test]
async fn keeps_a_locked_one() {
    let made = worktree();
    let (althar, _) = althar();
    let copy = made.copy.to_str().unwrap();
    let reason = "Permission denied; resource busy";
    git(&made.repo, &["worktree", "lock", "--reason", reason, copy]);
    let failed = remove_worktree(&althar, &made.repo, &made.copy).await;
    assert!(stderr(failed.unwrap_err()).contains("locked working tree"));
    assert!(made.copy.join("kept.txt").exists());
    assert!(listed(&made).contains("locked Permission denied; resource busy"));
}

/// Another repository put in a worktree's place, and another repository's worktree: nothing the person could have meant to
/// lose.
#[tokio::test]
async fn keeps_what_is_not_the_repositorys_worktree() {
    let (made, other) = (worktree(), worktree());
    let (althar, _) = althar();
    let failed = remove_worktree(&althar, &made.repo, &other.copy).await;
    assert!(stderr(failed.unwrap_err()).contains("is not a working tree"));
    assert!(other.copy.join("kept.txt").exists());

    fs::rename(&made.copy, made.copy.with_extension("moved")).unwrap();
    write(&made.copy.join("mine.txt"), "the person’s own\n");
    git(&made.copy, &["init", "-q"]);
    let failed = remove_worktree(&althar, &made.repo, &made.copy).await;
    stderr(failed.unwrap_err());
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
