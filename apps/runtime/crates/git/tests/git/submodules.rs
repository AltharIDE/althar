//! What a checkout's submodules hold that goes with it (packages/runtime/tests/kit/git/submodules.test.ts).

use std::path::{Path, PathBuf};

use althar_git::sign_in::Target;

use crate::support::{Folder, althar, commit, folder, git, head, text, write};

/// Clones from a folder, as git won't in a submodule unless it is told to.
fn cloning(cwd: &Path, args: &[&str]) -> String {
    git(
        cwd,
        &[&["-c", "protocol.file.allow=always"][..], args].concat(),
    )
}

/// A project whose submodule `mid` has one of its own, `deep/inner`, which it has git ignore; and a worktree of it, with
/// none checked out.
fn project() -> (Folder, PathBuf) {
    let root = folder();
    for name in ["inner", "mid", "top"] {
        git(&root, &["init", "-q", "-b", "main", name]);
        commit(&root.join(name), "kept.md");
    }
    // The commit it is used at is on no branch: a tag alone names it, as a release's does.
    let inner = root.join("inner");
    commit(&inner, "released.md");
    git(&inner, &["tag", "v1"]);
    let (mid, top) = (root.join("mid"), root.join("top"));
    cloning(
        &mid,
        &["submodule", "add", "-q", text(&inner), "deep/inner"],
    );
    git(&inner, &["reset", "-q", "--hard", "HEAD~1"]);
    let ignore = ["config", "-f", ".gitmodules"];
    git(
        &mid,
        &[&ignore[..], &["submodule.deep/inner.ignore", "all"]].concat(),
    );
    git(&mid, &["add", "-A"]);
    git(&mid, &["commit", "-q", "-m", "Inner"]);
    cloning(&top, &["submodule", "add", "-q", text(&mid), "mid"]);
    git(&top, &["commit", "-q", "-m", "Mid"]);
    let task = root.join("task");
    git(&top, &["worktree", "add", "-q", "-b", "task", text(&task)]);
    (root, task)
}

#[tokio::test]
async fn files_in_submodules_are_the_checkouts_however_they_are_ignored() {
    let (_root, task) = project();
    let althar = althar();
    let whole = async || althar.uncommitted_whole(&task).await.expect("its files");
    assert_eq!(whole().await, [""; 0]);
    // Where one isn't checked out, git names nothing.
    write(&task.join("mid/notes/one.md"), "one\n");
    assert_eq!(althar.uncommitted_files(&task).await, Ok(Vec::new()));
    assert_eq!(whole().await, ["mid/notes/one.md"]);
    std::fs::remove_dir_all(task.join("mid/notes")).expect("removed");

    cloning(
        &task,
        &["submodule", "update", "-q", "--init", "--recursive"],
    );
    assert_eq!(whole().await, [""; 0]);
    write(&task.join("mid/deep/inner/new.md"), "new\n");
    write(&task.join("mid/deep/inner/kept.md"), "changed\n");
    write(&task.join("mid/new.md"), "new\n");
    write(&task.join("work.md"), "work\n");
    assert_eq!(
        althar.uncommitted_files(&task).await,
        Ok(vec!["work.md".to_owned()])
    );
    let all = [
        "mid/deep/inner/kept.md",
        "mid/deep/inner/new.md",
        "mid/new.md",
        "work.md",
    ];
    assert_eq!(whole().await, all);
    // Committed in it, it is at another commit than the one recorded, though its repository ignores it.
    git(&task.join("mid/deep/inner"), &["add", "-A"]);
    git(&task.join("mid/deep/inner"), &["commit", "-q", "-m", "In"]);
    assert_eq!(whole().await, ["mid/deep/inner", "mid/new.md", "work.md"]);
    // One git can't read says nothing is known of what is in it.
    write(&task.join("mid/deep/inner/.git"), "gitdir: nowhere\n");
    althar.uncommitted_whole(&task).await.expect_err("broken");
}

#[tokio::test]
async fn commits_no_remote_has_are_counted_in_each_submodule() {
    let (_root, task) = project();
    let althar = althar();
    let start = head(&task);
    let lost = async || {
        let lost = althar.commits_in_submodules(&task, Some(&start)).await;
        lost.expect("its commits")
    };
    assert_eq!(lost().await, 0);
    cloning(
        &task,
        &["submodule", "update", "-q", "--init", "--recursive"],
    );
    // Used at a commit no branch of the remote's has, which its repository recorded before the task.
    assert_eq!(lost().await, 0);
    let (mid, inner) = (task.join("mid"), task.join("mid/deep/inner"));
    commit(&inner, "one.md");
    commit(&inner, "two.md");
    git(&mid, &["switch", "-q", "-c", "work"]);
    commit(&mid, "three.md");
    git(&mid, &["switch", "-q", "--detach", "origin/main"]);
    assert_eq!(lost().await, 3);
    // A repository made there before it was added is its own folder's.
    let own = task.join("own");
    git(&task, &["init", "-q", "-b", "main", "own"]);
    commit(&own, "own.md");
    git(&task, &["-c", "advice.addEmbeddedRepo=false", "add", "own"]);
    assert_eq!(lost().await, 4);
    git(&mid, &["push", "-q", "origin", "work"]);
    assert_eq!(lost().await, 3);
    // Not checked out any more, its commits are kept still.
    git(&mid, &["submodule", "deinit", "-q", "-f", "deep/inner"]);
    assert_eq!(lost().await, 3);
}

#[tokio::test]
async fn a_branch_is_fetched_alone_not_the_submodule_that_moved_with_it() {
    let (root, _) = project();
    let (top, mid) = (root.join("top"), root.join("mid"));
    cloning(&root, &["clone", "-q", text(&top), "clone"]);
    cloning(
        &root.join("clone"),
        &["submodule", "update", "-q", "--init"],
    );
    commit(&mid, "since.md");
    cloning(&top.join("mid"), &["pull", "-q", "origin", "main"]);
    git(&top, &["commit", "-q", "-a", "-m", "Mid moved"]);
    std::fs::rename(&mid, root.join("gone")).expect("moved");
    let target = Target {
        url: text(&top).to_owned(),
        header: None,
    };
    let into = "refs/remotes/origin/main";
    let (althar, clone) = (althar(), root.join("clone"));
    let fetched = althar.fetched_into(&clone, &target, "main", into);
    assert_eq!(fetched.await, Ok(git(&top, &["rev-parse", "main"])));
}
