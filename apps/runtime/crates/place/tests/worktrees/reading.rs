//! What is read of a worktree at its edges: too large, no file at all, or half told (packages/runtime/tests/workspace/
//! worktrees/{diffs,fileBytes,code}.test.ts).

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use althar_kit::clock::SystemClock;
use althar_kit::errors::{DocumentRefusedWhy, ErrorCode};
use althar_rt_place::worktrees::code::{CodeRoot, CodeRoots, read_code_image};
use althar_rt_place::worktrees::diffs::{changed_files, file_diff};
use althar_rt_place::worktrees::file_bytes::{HeldFiles, PieceAsked, blob_piece};
use althar_rt_store::ReadError;
use althar_wire::generated::ChangedFileStatus;

use crate::stage::{Stage, althar, answering, ended, git, write};

fn repository() -> (Stage, PathBuf) {
    let stage = Stage::new();
    let repo = stage.root.join("repo");
    write(&repo.join("README.md"), "# Meridian\n");
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "maintenance.auto", "false"]);
    commit(&repo);
    (stage, repo)
}

fn commit(repo: &Path) {
    git(repo, &["add", "-A"]);
    let args = ["-c", "core.compression=0", "commit", "-q", "-m", "Files"];
    git(repo, &args);
}

/// A file of so many bytes, none written.
fn sized(path: &Path, bytes: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    File::create(path).unwrap().set_len(bytes).unwrap();
}

#[tokio::test]
async fn a_diff_that_leaves_out_a_files_size_is_refused_whole() {
    let (_stage, repo) = repository();
    let half = ":100644 100644 1234567 0000000 M\0README.md\0";
    let half = answering(
        |args| args.contains(&"--raw"),
        vec![ended(0, half, "")],
        || {},
    );
    let failed = changed_files(&half, &repo, "HEAD").await.unwrap_err();
    assert!(failed.to_string().contains("README.md"), "{failed}");
}

#[tokio::test]
async fn a_staged_permission_change_is_listed_with_no_lines() {
    let (_stage, repo) = repository();
    git(&repo, &["config", "core.filemode", "false"]);
    git(&repo, &["update-index", "--chmod=+x", "README.md"]);
    let (althar, _) = althar();
    let files = changed_files(&althar, &repo, "HEAD").await.unwrap();
    let [file] = files.as_slice() else {
        panic!("{files:?}");
    };
    assert_eq!(
        (file.path.as_str(), file.add.0, file.del.0),
        ("README.md", 0.0, 0.0)
    );
    assert!(file.uncommitted && file.status == ChangedFileStatus::Modified);
}

/// A named pipe answers a read only once something writes to it.
#[tokio::test]
async fn a_named_pipe_is_no_new_file_and_is_never_waited_on() {
    let (_stage, repo) = repository();
    let made = Command::new("mkfifo").arg(repo.join("pipe.txt")).status();
    assert!(made.unwrap().success());
    let (althar, _) = althar();
    assert_eq!(changed_files(&althar, &repo, "HEAD").await.unwrap(), []);
    let failed = file_diff(&althar, &repo, "HEAD", "pipe.txt", None).await;
    assert!(matches!(failed, Err(ReadError::NotFound { .. })));
}

#[tokio::test]
async fn a_file_too_large_for_git_to_give_is_refused_by_name() {
    let (_stage, repo) = repository();
    sized(&repo.join("huge.mp4"), 64 * 1024 * 1024 + 1);
    commit(&repo);
    let (althar, _) = althar();
    let held = HeldFiles::new(Arc::new(SystemClock));
    let asked = PieceAsked {
        offset: 0,
        length: 10,
        version: None,
    };
    let failed = blob_piece(&althar, &held, &repo, "HEAD", "huge.mp4", &asked).await;
    let Err(ReadError::Coded(code)) = failed else {
        panic!("{failed:?}");
    };
    let why = DocumentRefusedWhy::TooLarge;
    assert_eq!(*code, ErrorCode::DocumentRefused { why });
}

#[tokio::test]
async fn a_picture_too_large_or_that_is_a_folder_is_not_there() {
    let (_stage, repo) = repository();
    sized(&repo.join("LARGE.PNG"), 8 * 1024 * 1024 + 1);
    write(
        &repo.join("folder.png/inside.txt"),
        "a folder whose name ends in .png",
    );
    write(&repo.join("mark.png"), "a picture");
    commit(&repo);
    let (althar, _) = althar();
    for (in_task, commit) in [(true, None), (false, Some("HEAD".to_owned()))] {
        let root = CodeRoot {
            slug: "web".to_owned(),
            name: "web".to_owned(),
            branch: "main".to_owned(),
            path: repo.clone(),
            commit,
            base: None,
            within: None,
            seen: Vec::new(),
            editor: repo.clone(),
        };
        let place = CodeRoots {
            in_task,
            roots: vec![root],
        };
        for file in ["LARGE.PNG", "folder.png"] {
            let read = read_code_image(&althar, &place, file).await;
            assert!(matches!(read, Err(ReadError::NotFound { .. })), "{file}");
        }
        let read = read_code_image(&althar, &place, "mark.png").await.unwrap();
        assert_eq!(read.image.unwrap().r#type, "image/png");
    }
}
