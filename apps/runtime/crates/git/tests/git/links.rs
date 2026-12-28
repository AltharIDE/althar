//! The link between a worktree and its repository, read from git's own files without git, the shapes real repositories
//! don't reach written by hand; and a command in one whose link broke (packages/runtime/tests/kit/git/worktreeLinks.test.ts).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use althar_git::worktree_links::{
    BrokenWhy, Link, OnBranch, Taken, link_broke, link_of, taken_from, worktree_at,
};
use futures_util::FutureExt as _;

use crate::support::{althar, folder, git, text, write};

/// A repository's main checkout at `root/main` with a record `name` of a worktree, its HEAD and its back-link.
fn recorded(root: &Path, name: &str, head: &str, back: Option<&str>) -> PathBuf {
    let record = root.join("main").join(".git").join("worktrees").join(name);
    write(&record.join("HEAD"), head);
    if let Some(back) = back {
        write(&record.join("gitdir"), back);
    }
    record
}

/// A folder whose `.git` names a git directory.
fn linked(folder: &Path, gitdir: &Path) {
    write(&folder.join(".git"), format!("gitdir: {}\n", text(gitdir)));
}

fn broken(why: BrokenWhy, gitdir: Option<&Path>) -> Link {
    Link::Broken {
        why,
        gitdir: gitdir.map(Path::to_owned),
    }
}

/// What repairing the folder would take, on this branch.
fn taken(folder: &Path, root: &Path, branch: &OnBranch) -> Option<Taken> {
    taken_from(folder, &link_of(folder), root, branch)
}

fn on(branch: &str) -> OnBranch {
    OnBranch::Named(branch.to_owned())
}

#[test]
fn reads_the_state_of_a_link() {
    let root = folder();
    assert_eq!(link_of(&root), Link::NotLinked);
    fs::create_dir(root.join(".git")).expect("a folder");
    assert_eq!(link_of(&root), Link::NotLinked);
    assert_eq!(link_of(&root.join("nowhere")), Link::Missing);
    // A .git file that names no git directory.
    let none = root.join("none");
    write(&none.join(".git"), "not a gitfile\n");
    assert_eq!(link_of(&none), broken(BrokenWhy::Gitfile, None));
    // One that isn't there.
    let lost = root.join("lost");
    linked(&lost, &root.join("gone"));
    let gone = root.join("gone");
    assert_eq!(link_of(&lost), broken(BrokenWhy::Gitdir, Some(&gone)));
    // A git directory with no back-link, as a submodule has.
    let module = root.join("modules").join("one");
    write(&module.join("HEAD"), "ref: refs/heads/main\n");
    linked(&root.join("sub"), &module);
    assert_eq!(link_of(&root.join("sub")), Link::Fine);
    // An empty back-link, or one that can't be read.
    let task = recorded(&root, "task", "ref: refs/heads/task\n", Some(""));
    linked(&root.join("task"), &task);
    let back = |record| broken(BrokenWhy::BackLink, Some(record));
    assert_eq!(link_of(&root.join("task")), back(&task));
    let other = recorded(&root, "other", "ref: refs/heads/other\n", None);
    fs::create_dir(other.join("gitdir")).expect("a folder");
    linked(&root.join("other"), &other);
    assert_eq!(link_of(&root.join("other")), back(&other));
    let words = [BrokenWhy::Gitfile, BrokenWhy::Gitdir, BrokenWhy::BackLink];
    assert_eq!(
        words.map(BrokenWhy::as_str),
        ["gitfile", "gitdir", "back_link"]
    );
}

#[test]
fn nothing_is_taken_where_the_main_checkout_isnt_a_repository() {
    let root = folder();
    let task = root.join("task");
    linked(&task, &root.join("nowhere"));
    let unknown = OnBranch::Unknown;
    assert_eq!(taken(&task, &root.join("gone"), &unknown), None);
    // A repository with no worktrees recorded.
    fs::create_dir_all(root.join("plain").join(".git")).expect("folders");
    assert_eq!(taken(&task, &root.join("plain"), &unknown), None);
    write(&root.join("main").join(".git"), "nothing here\n");
    assert_eq!(taken(&task, &root.join("main"), &unknown), None);
}

#[test]
fn reads_the_records_of_a_main_checkout_whose_git_is_a_file() {
    let root = folder();
    let common = root.join("store");
    let record = common.join("worktrees").join("task");
    write(&record.join("HEAD"), "ref: refs/heads/someone-else\n");
    let gone = root.join("gone").join(".git");
    write(&record.join("gitdir"), format!("{}\n", text(&gone)));
    write(&common.join("checkout").join("commondir"), "..\n");
    linked(&root.join("main"), &common.join("checkout"));
    let task = root.join("task");
    linked(&task, &record);
    let theirs = Some(Taken::Branch("someone-else".to_owned()));
    assert_eq!(taken(&task, &root.join("main"), &on("task")), theirs);
    // With no commondir, the git directory the file names is the common one.
    linked(&root.join("bare"), &common);
    assert_eq!(taken(&task, &root.join("bare"), &on("task")), theirs);
    assert_eq!(taken(&task, &root.join("bare"), &OnBranch::Never), theirs);
    // Its own, or not known: free.
    assert_eq!(taken(&task, &root.join("bare"), &on("someone-else")), None);
    assert_eq!(taken(&task, &root.join("bare"), &OnBranch::Unknown), None);
    // A place whose folder is there is another's.
    fs::create_dir(root.join("gone")).expect("a folder");
    let theirs = Some(Taken::Folder(root.join("gone")));
    assert_eq!(
        taken(&task, &root.join("bare"), &on("someone-else")),
        theirs
    );
}

#[test]
fn finds_no_record_for_a_folder_whose_git_names_none_or_an_unknown_one() {
    let root = folder();
    let kept = root.join("kept").join(".git");
    recorded(&root, "kept", "ref: refs/heads/kept\n", Some(text(&kept)));
    let task = root.join("task");
    write(&task.join(".git"), "garbled\n");
    assert_eq!(taken(&task, &root.join("main"), &on("task")), None);
    linked(&task, &root.join("old").join("worktrees").join("unknown"));
    assert_eq!(taken(&task, &root.join("main"), &on("task")), None);
}

#[test]
fn a_record_whose_back_link_is_empty_or_on_no_branch_is_free() {
    let root = folder();
    let old = root.join("old").join("worktrees");
    recorded(&root, "task", "ref: refs/heads/task\n", Some(""));
    let task = root.join("task");
    linked(&task, &old.join("task"));
    assert_eq!(taken(&task, &root.join("main"), &on("task")), None);
    let head = "0123456789abcdef0123456789abcdef01234567\n";
    let gone = root.join("gone").join(".git");
    recorded(&root, "review", head, Some(text(&gone)));
    let copy = root.join("review");
    linked(&copy, &old.join("review"));
    assert_eq!(taken(&copy, &root.join("main"), &OnBranch::Never), None);
}

#[test]
fn finds_the_nearest_worktree_and_none_above_where_it_looks() {
    let root = folder();
    let repo = root.join("repo");
    write(&repo.join(".git"), "gitdir: x\n");
    let deep = repo.join("a").join("b");
    fs::create_dir_all(&deep).expect("folders");
    assert_eq!(worktree_at(&deep, &root), Some(repo.clone()));
    let plain = root.join("plain");
    fs::create_dir_all(plain.join("c")).expect("folders");
    assert_eq!(worktree_at(&plain.join("c"), &plain), None);
    assert_eq!(worktree_at(&plain, &repo), None);
    assert_eq!(worktree_at(Path::new("/"), Path::new("/")), None);
}

#[test]
fn finds_no_worktree_outside_where_it_looks_a_folder_whose_name_starts_the_same_too() {
    let root = folder();
    let (trees, old) = (root.join("trees"), root.join("trees-old"));
    fs::create_dir_all(old.join("a")).expect("folders");
    write(&old.join(".git"), "gitdir: x\n");
    write(&root.join(".git"), "gitdir: x\n");
    assert_eq!(worktree_at(&old.join("a"), &trees), None);
    assert_eq!(worktree_at(&old, &trees), None);
    // A folder whose own name starts with two dots is in it.
    let task = trees.join("..task");
    write(&task.join(".git"), "gitdir: x\n");
    assert_eq!(worktree_at(&task, &trees), Some(task));
}

#[test]
fn heeds_gits_own_line_not_a_hosts_or_a_hooks() {
    assert!(link_broke(
        "fatal: not a git repository: /x/.git/worktrees/t\n"
    ));
    assert!(!link_broke("remote: fatal: not a git repository\n"));
    assert!(!link_broke("fatal: Authentication failed\n"));
}

#[tokio::test]
async fn a_command_asks_the_mender_of_its_folder_and_runs_once_more_only_where_it_mended_it() {
    let root = folder();
    let nowhere = root.join("nowhere");
    let task = root.join("task");
    linked(&task, &nowhere);
    let althar = althar();
    // Git's own line where no mender knows the folder.
    let failed = althar.git(&task, ["status"]).await.expect_err("broken");
    assert!(link_broke(&failed.stderr));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    let mending = althar.mending_under(
        &task,
        Arc::new(move |at, _| {
            kept.lock().expect("asked").push(at);
            async { false }.boxed()
        }),
    );
    althar.git(&task, ["status"]).await.expect_err("broken");
    assert_eq!(
        asked.lock().expect("asked").as_slice(),
        std::slice::from_ref(&task)
    );
    // A mender for the folders above: it puts this one's link right, and the command runs once more.
    let repository = root.join("repo");
    git(&root, &["init", "-q", "repo"]);
    let other = root.join("other");
    linked(&other, &nowhere);
    let right = repository.join(".git");
    let above = althar.mending_under(
        &root,
        Arc::new(move |at, _| {
            linked(&at, &right);
            async { true }.boxed()
        }),
    );
    let args = ["rev-parse", "--is-inside-git-dir"];
    assert_eq!(althar.git(&other, args).await, Ok("false".to_owned()));
    // Dropped, neither mends any more.
    drop((mending, above));
    linked(&other, &nowhere);
    althar.git(&other, args).await.expect_err("broken");
    assert_eq!(asked.lock().expect("asked").len(), 1);
}
