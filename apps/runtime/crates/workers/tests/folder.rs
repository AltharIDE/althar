//! A task's checkout sent to a worker as a git bundle, and what the worker did to it landed here
//! (packages/runtime/tests/api/workerWorkspace/workerFolder.test.ts): the worker's side played by git itself.

#[allow(dead_code, reason = "the git crate's own, of which these use some")]
#[path = "../../git/tests/git/support.rs"]
mod support;

use std::fs;
use std::path::Path;

use althar_rt_workers::folder::{
    From, GitState, Limits, Prepared, Sent, accept_patch, changes_in, held_commits, keep_aside,
    prepare_folder, prepare_refs,
};
use althar_rt_workers::runs::checkout::{Contents, MOST_BUNDLE};
use althar_rt_workers::runs::files::Ref;
use althar_rt_workers::runs::received::Part;
use futures_util::StreamExt;
use support::{Folder, althar, folder, git, repository};

const SNAPSHOT: &str = "refs/althar/worker-snapshot";
const HEAD: &str = "refs/althar/worker-head";

async fn read(contents: &Contents) -> Vec<u8> {
    let mut read = Vec::new();
    let mut chunks = contents();
    while let Some(chunk) = chunks.next().await {
        read.extend_from_slice(&chunk.unwrap());
    }
    read
}

fn write(folder: &Path, name: &str, text: &str) {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A worker's checkout, made of what was sent it.
struct Worker {
    here: Folder,
    base: GitState,
}

impl Worker {
    fn empty() -> Folder {
        let here = folder();
        git(&here, &["init", "--quiet", "-b", "main"]);
        here
    }

    async fn takes(here: Folder, sent: &Prepared) -> Self {
        let bundle = here.join(".git/sent.bundle");
        fs::write(&bundle, read(&sent.checkout.contents).await).unwrap();
        let refspec = format!("+{SNAPSHOT}:{SNAPSHOT}");
        git(
            &here,
            &["fetch", "--quiet", bundle.to_str().unwrap(), &refspec],
        );
        git(
            &here,
            &["checkout", "--quiet", "--detach", &sent.checkout.head],
        );
        git(&here, &["read-tree", "-u", "--reset", SNAPSHOT]);
        git(&here, &["read-tree", &sent.checkout.head]);
        let base = GitState {
            head: sent.checkout.head.clone(),
            tree: sent.tree.clone(),
            workspace: None,
        };
        Self { here, base }
    }

    /// What it sends back of its changes since its base, as apps/worker does.
    async fn sends(&self, from_head: bool) -> Back {
        let head = git(&self.here, &["rev-parse", "HEAD"]);
        let tree = althar().tree_of(&self.here).await.unwrap();
        let from = if from_head {
            format!("{head}^{{tree}}")
        } else {
            self.base.tree.clone()
        };
        let diff = ["diff", "--binary", "--full-index", "--no-renames"];
        let patch = [diff.as_slice(), &[&from, &tree]].concat();
        let patch = althar().exactly(&self.here, patch).await.unwrap();
        let commits = if head == self.base.head {
            Vec::new()
        } else {
            let bundle = self.here.join(".git/back.bundle");
            git(&self.here, &["update-ref", HEAD, &head]);
            let not = format!("^{}", self.base.head);
            git(
                &self.here,
                &["bundle", "create", bundle.to_str().unwrap(), HEAD, &not],
            );
            fs::read(bundle).unwrap()
        };
        Back {
            head,
            tree,
            patch: Part::holding(patch.as_bytes()).unwrap(),
            commits: Part::holding(&commits).unwrap(),
            from_head,
        }
    }
}

struct Back {
    head: String,
    tree: String,
    patch: Part,
    commits: Part,
    from_head: bool,
}

impl Back {
    fn sent(&self) -> Sent<'_> {
        Sent {
            head: &self.head,
            tree: &self.tree,
            patch: &self.patch,
            commits: &self.commits,
            from_head: self.from_head,
        }
    }
}

fn whole() -> Limits {
    Limits::whole(MOST_BUNDLE)
}

async fn lands(home: &Path, base: &GitState, back: &Back) -> Result<String, String> {
    let landed = accept_patch(&althar(), home, base, back.sent(), &|| true).await;
    landed.map_err(|error| error.reason.clone().unwrap_or_else(|| error.stderr.clone()))
}

#[tokio::test]
async fn a_checkout_goes_whole_and_the_workers_own_commit_and_later_edits_come_back() {
    let home = repository();
    write(&home, "kept.txt", "one\n");
    git(&home, &["add", "."]);
    git(&home, &["commit", "--quiet", "-m", "kept"]);
    write(&home, "kept.txt", "one\nuncommitted\n");
    write(&home, "new.txt", "new\n");
    git(&home, &["add", "new.txt"]);
    let status = git(&home, &["status", "--porcelain"]);
    let sent = prepare_folder(&althar(), &home, &whole(), true, None)
        .await
        .unwrap();
    assert!(!sent.is_thin && sent.checkout.staged.is_some());
    assert_eq!(
        sent.range(2, 4).unwrap(),
        read(&sent.checkout.contents).await[2..6]
    );
    // Nothing of the task's own moved.
    assert_eq!(git(&home, &["status", "--porcelain"]), status);
    assert!(git(&home, &["for-each-ref", "refs/althar/worker-snapshot"]).is_empty());
    let worker = Worker::takes(Worker::empty(), &sent).await;
    assert_eq!(
        fs::read_to_string(worker.here.join("new.txt")).unwrap(),
        "new\n"
    );
    git(&worker.here, &["add", "."]);
    git(&worker.here, &["commit", "--quiet", "-m", "the lead's own"]);
    write(&worker.here, "later.txt", "later\n");
    fs::remove_file(worker.here.join("new.txt")).unwrap();
    let back = worker.sends(true).await;
    let landed = lands(&home, &worker.base, &back).await.unwrap();
    assert_eq!(landed, back.tree);
    assert_eq!(git(&home, &["rev-parse", "HEAD"]), back.head);
    assert_eq!(
        git(&home, &["log", "-1", "--format=%an %s"]),
        "Test the lead's own"
    );
    assert_eq!(
        fs::read_to_string(home.join("later.txt")).unwrap(),
        "later\n"
    );
    assert!(!home.join("new.txt").exists());
    // The same again: its checkout isn't where the changes start any more.
    let again = lands(&home, &worker.base, &back).await.unwrap_err();
    assert!(again.contains("moved to another commit"), "{again}");
    // And from where it landed, what comes next.
    let base = GitState {
        head: back.head,
        tree: back.tree,
        workspace: Some(landed),
    };
    let worker = Worker {
        base: base.clone(),
        ..worker
    };
    write(&worker.here, "later.txt", "later still\n");
    let next = worker.sends(false).await;
    lands(&home, &base, &next).await.unwrap();
    assert_eq!(
        fs::read_to_string(home.join("later.txt")).unwrap(),
        "later still\n"
    );
    let git = althar();
    assert!(
        changes_in(&git, &home, &base.tree, &next.tree, &next.tree)
            .await
            .unwrap()
    );
    assert!(
        !changes_in(&git, &home, &base.tree, &next.tree, &base.tree)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn a_worker_that_keeps_the_history_gets_only_what_its_copy_lacks() {
    let home = repository();
    write(&home, "large.txt", &"many words ".repeat(20_000));
    let first = prepare_folder(&althar(), &home, &whole(), false, None)
        .await
        .unwrap();
    let worker = Worker::takes(Worker::empty(), &first).await;
    let basis = first.checkout.basis.clone().unwrap();
    // Made alike there, it keeps the files it was sent.
    let made = prepare_folder(&althar(), &worker.here, &whole(), false, None)
        .await
        .unwrap();
    assert_eq!(made.checkout.basis.as_ref(), Some(&basis));
    write(&home, "small.txt", "a little\n");
    let limits = Limits {
        keeps: true,
        known: vec![
            first.checkout.head.clone(),
            basis,
            "f".repeat(40),
            "--no".to_owned(),
        ],
        ..whole()
    };
    let second = prepare_folder(&althar(), &home, &limits, false, None)
        .await
        .unwrap();
    assert!(
        second.is_thin && second.checkout.size < 1500,
        "{}",
        second.checkout.size
    );
    let worker = Worker::takes(worker.here, &second).await;
    assert_eq!(
        fs::read_to_string(worker.here.join("small.txt")).unwrap(),
        "a little\n"
    );
    // What the host has goes from there: nothing at all, or what it lacks.
    git(&home, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let from = From {
        url: "https://host/a.git".to_owned(),
        name: "origin".to_owned(),
        header: None,
    };
    let limits = Limits {
        remote: Some(from),
        fetches: true,
        ..whole()
    };
    let ahead = prepare_folder(&althar(), &home, &limits, false, None)
        .await
        .unwrap();
    let remote = ahead.checkout.remote.unwrap();
    assert_eq!(remote.have, [ahead.checkout.head]);
    git(&home, &["clean", "-fdq"]);
    let nothing = prepare_folder(&althar(), &home, &limits, true, None)
        .await
        .unwrap();
    assert_eq!(nothing.checkout.size, 0);
    assert!(read(&nothing.checkout.contents).await.is_empty());
}

#[tokio::test]
async fn a_send_too_large_says_what_makes_it_so() {
    let home = repository();
    let refusal = async |most: u64, keeps: bool| {
        let limits = Limits {
            keeps,
            ..Limits::whole(most)
        };
        let refused = prepare_folder(&althar(), &home, &limits, false, None).await;
        refused.unwrap_err().reason.clone().unwrap()
    };
    let old = refusal(10, false).await;
    assert!(old.ends_with("later sends carry only what’s new."), "{old}");
    assert!(
        refusal(10, true)
            .await
            .ends_with("Run this task on the workspace instead.")
    );
    // Nothing git can make smaller.
    let noise: String = (0..20_000_u64)
        .map(|one| format!("{:x}", one.wrapping_mul(0x9e37_79b9_7f4a_7c15)))
        .collect();
    write(&home, "video.bin", &noise);
    let new = refusal(1000, true).await;
    assert!(
        new.contains("Most of it is video.bin (") && new.contains("add it to .gitignore"),
        "{new}"
    );
    git(&home, &["add", "video.bin"]);
    git(&home, &["commit", "--quiet", "-m", "video"]);
    write(&home, "video.bin", &noise.chars().rev().collect::<String>());
    let limits = Limits {
        keeps: true,
        known: vec![git(&home, &["rev-parse", "HEAD"])],
        ..Limits::whole(1000)
    };
    let refused = prepare_folder(&althar(), &home, &limits, false, None)
        .await
        .unwrap_err();
    let tracked = refused.reason.clone().unwrap();
    assert!(
        tracked.contains("undo it with git restore video.bin"),
        "{tracked}"
    );
}

#[tokio::test]
async fn nothing_lands_where_the_checkout_here_changed_or_what_came_isnt_as_said() {
    let home = repository();
    let sent = prepare_folder(&althar(), &home, &whole(), false, None)
        .await
        .unwrap();
    let worker = Worker::takes(Worker::empty(), &sent).await;
    write(&worker.here, "a.txt", "theirs\n");
    let back = worker.sends(false).await;
    write(&home, "mine.txt", "mine\n");
    let refused = lands(&home, &worker.base, &back).await.unwrap_err();
    assert!(
        refused.contains("changed on the workspace (mine.txt)"),
        "{refused}"
    );
    assert!(!home.join("a.txt").exists());
    // Beside it instead, where nothing is lost.
    let at = "refs/althar/kept/war_1";
    keep_aside(&althar(), &home, &worker.base, back.sent(), at)
        .await
        .unwrap();
    assert_eq!(git(&home, &["show", &format!("{at}:a.txt")]), "theirs");
    assert!(!home.join("a.txt").exists());
    fs::remove_file(home.join("mine.txt")).unwrap();
    let git_of = althar();
    let gone = accept_patch(&git_of, &home, &worker.base, back.sent(), &|| false).await;
    assert!(
        gone.unwrap_err()
            .reason
            .as_ref()
            .unwrap()
            .contains("no longer owns this run")
    );
    let wrong = Back {
        tree: sent.tree.clone(),
        ..worker.sends(false).await
    };
    let refused = lands(&home, &worker.base, &wrong).await.unwrap_err();
    assert_eq!(
        refused,
        "The worker’s patch does not match its reported checkout."
    );
    let unsent = Back {
        patch: Part::default(),
        ..worker.sends(false).await
    };
    let refused = lands(&home, &worker.base, &unsent).await.unwrap_err();
    assert_eq!(refused, "The worker reported a new tree without a patch.");
    // A head it never sent, nor the workspace holds.
    git(&worker.here, &["add", "."]);
    git(&worker.here, &["commit", "--quiet", "-m", "theirs"]);
    let committed = worker.sends(true).await;
    let unsent = Back {
        commits: Part::default(),
        ..committed
    };
    assert!(lands(&home, &worker.base, &unsent).await.is_err());
    assert!(!home.join("a.txt").exists());
    lands(&home, &worker.base, &worker.sends(true).await)
        .await
        .unwrap();
    assert!(home.join("a.txt").exists());
}

#[tokio::test]
async fn what_the_workspace_ignores_is_taken_as_the_worker_has_it_and_left_out_of_its_own_tree() {
    let home = repository();
    write(&home, ".git/info/exclude", "drawn/\n");
    write(&home, "drawn/a.txt", "here\n");
    write(&home, "drawn/b.txt", "here\n");
    let sent = prepare_folder(&althar(), &home, &whole(), false, None)
        .await
        .unwrap();
    let worker = Worker::takes(Worker::empty(), &sent).await;
    write(&worker.here, "drawn/a.txt", "there\n");
    write(&worker.here, "work.txt", "work\n");
    let back = worker.sends(false).await;
    let landed = lands(&home, &worker.base, &back).await.unwrap();
    assert_ne!(landed, back.tree);
    assert_eq!(
        fs::read_to_string(home.join("drawn/a.txt")).unwrap(),
        "there\n"
    );
    assert_eq!(
        fs::read_to_string(home.join("drawn/b.txt")).unwrap(),
        "here\n"
    );
    // From there on, one it knows is restored first.
    let base = GitState {
        head: back.head,
        tree: back.tree,
        workspace: Some(landed),
    };
    write(&home, "drawn/a.txt", "edited here\n");
    let worker = Worker {
        base: base.clone(),
        ..worker
    };
    write(&worker.here, "drawn/a.txt", "there again\n");
    lands(&home, &base, &worker.sends(false).await)
        .await
        .unwrap();
    assert_eq!(
        fs::read_to_string(home.join("drawn/a.txt")).unwrap(),
        "there again\n"
    );
}

#[tokio::test]
async fn names_that_differ_only_by_case_are_refused_before_anything_is_written_on_a_disk_that_folds_them()
 {
    let home = repository();
    git(&home, &["config", "core.ignorecase", "true"]);
    let sent = prepare_folder(&althar(), &home, &whole(), false, None)
        .await
        .unwrap();
    let worker = Worker::takes(Worker::empty(), &sent).await;
    // By git alone, as a disk that folds cases can't hold the two.
    let blob = git(&worker.here, &["hash-object", "-w", "README.md"]);
    for name in ["notes.md", "Notes.md"] {
        let entry = format!("100644,{blob},{name}");
        git(
            &worker.here,
            &["update-index", "--add", "--cacheinfo", &entry],
        );
    }
    let tree = git(&worker.here, &["write-tree"]);
    let patch = git(
        &worker.here,
        &["diff", "--binary", "--full-index", &worker.base.tree, &tree],
    );
    let back = Back {
        head: worker.base.head.clone(),
        tree,
        patch: Part::holding(format!("{patch}\n").as_bytes()).unwrap(),
        commits: Part::default(),
        from_head: false,
    };
    let refused = lands(&home, &worker.base, &back).await.unwrap_err();
    assert!(
        refused.contains("differ only by case, Notes.md and notes.md"),
        "{refused}"
    );
    assert!(!home.join("notes.md").exists());
}

#[tokio::test]
async fn refs_go_thin_against_what_the_checkout_holds_and_ones_gone_are_left_out() {
    let home = repository();
    let main = git(&home, &["rev-parse", "HEAD"]);
    let first = prepare_folder(&althar(), &home, &whole(), false, None)
        .await
        .unwrap();
    let there = Worker::takes(Worker::empty(), &first).await.here;
    write(&home, "b.txt", "b\n");
    git(&home, &["add", "."]);
    git(&home, &["commit", "--quiet", "-m", "newer"]);
    let newer = git(&home, &["rev-parse", "HEAD"]);
    let named = |name: &str, commit: &str| Ref {
        name: name.to_owned(),
        commit: commit.to_owned(),
    };
    let refs = [
        named("refs/remotes/origin/main", &newer),
        named("refs/remotes/origin/old", &main),
        named("refs/remotes/origin/gone", &"f".repeat(40)),
    ];
    let have = [main.clone()];
    let (sent, bundle) = prepare_refs(&althar(), &home, &refs, &have).await.unwrap();
    assert_eq!(sent, refs[..2]);
    let file = there.join(".git/refs.bundle");
    fs::write(&file, read(&bundle.contents).await).unwrap();
    git(
        &there,
        &[
            "fetch",
            "--quiet",
            file.to_str().unwrap(),
            "refs/remotes/origin/main:refs/got",
        ],
    );
    assert_eq!(git(&there, &["rev-parse", "refs/got"]), newer);
    // What it holds already still goes, as its tip alone.
    let held = [named("refs/remotes/origin/main", &newer)];
    let known = [newer.clone()];
    let (_, bundle) = prepare_refs(&althar(), &home, &held, &known).await.unwrap();
    assert!(bundle.size > 0);
    let gone = prepare_refs(&althar(), &home, &refs[2..], &have)
        .await
        .unwrap_err();
    assert!(
        gone.reason
            .as_ref()
            .unwrap()
            .contains("no longer has refs/remotes/origin/gone")
    );
    // The project's main first among what is held.
    git(&home, &["update-ref", "refs/remotes/origin/main", &main]);
    git(
        &home,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    assert_eq!(held_commits(&althar(), &home).await, [main, newer]);
}
