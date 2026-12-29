//! The files of a turn, kept before it and after and put back, in real repositories
//! (packages/runtime/tests/sessions/turns/turnSnapshots.test.ts, case for case).

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use althar_git::Git;
use althar_kit::errors::UndoRefusedWhy;
use althar_record::json::Json;
use althar_rt_sessions::turns::snapshots::{
    self, RestoreError, RestorePlan, TurnSnapshot, plan_restore, roll_back_restore, take_snapshot,
};
use tempfile::TempDir;

use common::place::git;
use common::repositories::{make, run_git};

const RECOVERY: &str = "refs/althar/test/recovery";

async fn apply_restore(git: &Git, plan: &RestorePlan) -> Result<(), RestoreError> {
    snapshots::apply_restore(git, plan, async { Ok(()) }).await
}

struct Repository {
    folder: TempDir,
    git: Git,
}

impl Repository {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let steps = r#"[["git","init","-q","-b","main"],["git","config","core.autocrlf","false"],
            ["write","README.md","Checkout\n"],["git","add","-A"],["git","commit","-q","-m","Start"]]"#;
        make(folder.path(), &Json::parse(steps).unwrap());
        Self { folder, git: git() }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.folder.path().join(path)
    }

    fn cwd(&self) -> &Path {
        self.folder.path()
    }

    fn write(&self, path: &str, words: impl AsRef<[u8]>) {
        fs::write(self.at(path), words).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.at(path)).unwrap()
    }

    fn run(&self, args: &[&str]) -> String {
        run_git(self.cwd(), args)
    }

    async fn snapshot(&self, when: &str) -> TurnSnapshot {
        let at = format!("refs/althar/test/{when}");
        take_snapshot(&self.git, self.cwd(), &at, &[])
            .await
            .unwrap()
    }

    async fn plan(
        &self,
        before: &TurnSnapshot,
        after: &TurnSnapshot,
        only: Option<&[String]>,
    ) -> Result<RestorePlan, RestoreError> {
        plan_restore(&self.git, self.cwd(), (before, after), RECOVERY, only).await
    }

    /// A turn that writes the README, and its plan.
    async fn a_turn(&self) -> (TurnSnapshot, TurnSnapshot) {
        let before = self.snapshot("before").await;
        self.write("README.md", "Agent");
        (before, self.snapshot("after").await)
    }

    /// What was put back of a turn that wrote the README.
    async fn restored(&self) -> RestorePlan {
        let (before, after) = self.a_turn().await;
        let plan = self.plan(&before, &after, None).await.unwrap();
        apply_restore(&self.git, &plan).await.unwrap();
        plan
    }
}

#[track_caller]
fn refused<T: std::fmt::Debug>(given: Result<T, RestoreError>, why: UndoRefusedWhy) {
    match given {
        Err(RestoreError::Refused(said, _)) => assert_eq!(said, why),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn restores_edits_additions_deletions_and_binary_files_and_leaves_other_work_and_history() {
    let on = Repository::new();
    on.write("deleted.txt", "keep me");
    on.write("binary", [0, 1, 255]);
    on.run(&["add", "."]);
    on.run(&["commit", "-qm", "Before"]);
    // A file already changed at the boundary belongs in what is kept too.
    on.write("README.md", "The person’s uncommitted work\n");
    let before = on.snapshot("before").await;
    on.write("README.md", "Agent’s change\n");
    on.write("new.txt", "new");
    on.write("binary", [0, 128]);
    fs::remove_file(on.at("deleted.txt")).unwrap();
    on.run(&["add", "."]);
    on.run(&["commit", "-qm", "Agent turn"]);
    let after = on.snapshot("after").await;
    on.write("unrelated.txt", "Written afterwards");
    let plan = on.plan(&before, &after, None).await.unwrap();
    apply_restore(&on.git, &plan).await.unwrap();
    assert_eq!(on.read("README.md"), "The person’s uncommitted work\n");
    assert_eq!(on.read("deleted.txt"), "keep me");
    assert_eq!(fs::read(on.at("binary")).unwrap(), [0, 1, 255]);
    assert!(!on.at("new.txt").exists());
    assert_eq!(on.read("unrelated.txt"), "Written afterwards");
    assert_eq!(on.run(&["rev-parse", "HEAD"]), after.head);
    assert_eq!(on.run(&["diff", "--cached"]), "");
    roll_back_restore(&on.git, &plan).await.unwrap();
    assert_eq!(on.read("README.md"), "Agent’s change\n");
    assert_eq!(on.read("new.txt"), "new");
}

#[tokio::test]
async fn refuses_later_edits_before_any_file_changes() {
    let on = Repository::new();
    let before = on.snapshot("before").await;
    on.write("README.md", "Agent");
    on.write("added", "Agent");
    let after = on.snapshot("after").await;
    on.write("README.md", "Manual edit afterwards");
    let plan = on.plan(&before, &after, None).await;
    refused(plan, UndoRefusedWhy::Edited);
    assert_eq!(on.read("README.md"), "Manual edit afterwards");
    assert_eq!(on.read("added"), "Agent");
}

#[tokio::test]
async fn never_writes_over_what_is_staged_nor_onto_another_branch() {
    let on = Repository::new();
    let (before, after) = on.a_turn().await;
    on.run(&["add", "README.md"]);
    let staged = on.plan(&before, &after, None).await;
    refused(staged, UndoRefusedWhy::Staged);
    on.run(&["reset", "-q"]);
    on.run(&["switch", "-qc", "other"]);
    let elsewhere = on.plan(&before, &after, None).await;
    refused(elsewhere, UndoRefusedWhy::BranchChanged);
}

#[cfg(unix)]
#[tokio::test]
async fn checks_again_before_it_writes_and_refuses_a_folder_that_became_a_link() {
    let on = Repository::new();
    fs::create_dir(on.at("folder")).unwrap();
    on.write("folder/file", "Before");
    let before = on.snapshot("before").await;
    on.write("folder/file", "After");
    let after = on.snapshot("after").await;
    let plan = on.plan(&before, &after, None).await.unwrap();
    let outside = Repository::new();
    outside.write("file", "Outside");
    fs::remove_dir_all(on.at("folder")).unwrap();
    std::os::unix::fs::symlink(outside.cwd(), on.at("folder")).unwrap();
    let applied = apply_restore(&on.git, &plan).await;
    refused(applied, UndoRefusedWhy::FolderChanged);
    assert_eq!(outside.read("file"), "Outside");
}

#[tokio::test]
async fn keeps_a_later_edit_where_an_interrupted_undo_cannot_safely_go_back() {
    let on = Repository::new();
    let plan = on.restored().await;
    on.write("README.md", "Manual edit after the interrupted undo");
    let back = roll_back_restore(&on.git, &plan).await;
    refused(back, UndoRefusedWhy::InterruptedFiles);
    let now = on.read("README.md");
    assert_eq!(now, "Manual edit after the interrupted undo");
    let kept = format!("{}:README.md", plan.recovery.at);
    assert_eq!(on.run(&["show", &kept]), "Agent");
}

#[tokio::test]
async fn never_goes_back_once_the_branch_or_the_commit_moved_and_keeps_what_was_saved() {
    let on = Repository::new();
    let plan = on.restored().await;
    on.run(&["switch", "-qc", "another-branch"]);
    let elsewhere = roll_back_restore(&on.git, &plan).await;
    refused(elsewhere, UndoRefusedWhy::InterruptedBranch);
    on.run(&["switch", "-q", "-"]);
    on.write("new-commit.txt", "Later commit");
    on.run(&["add", "new-commit.txt"]);
    on.run(&["commit", "-qm", "Later commit"]);
    let later = roll_back_restore(&on.git, &plan).await;
    refused(later, UndoRefusedWhy::InterruptedBranch);
    let kept = format!("{}:README.md", plan.recovery.at);
    assert_eq!(on.run(&["show", &kept]), "Agent");
    assert_eq!(on.read("new-commit.txt"), "Later commit");
}

#[tokio::test]
async fn refuses_paths_that_name_no_file_inside() {
    let on = Repository::new();
    let (before, after) = on.a_turn().await;
    for path in [".", "..", "../outside.txt"] {
        let given = on.plan(&before, &after, Some(&[path.to_owned()])).await;
        // Git itself refuses some paths outside, before the folder is looked at.
        match given {
            Err(RestoreError::Git(_)) if path != "." => {}
            other => refused(other, UndoRefusedWhy::Outside),
        }
    }
    assert_eq!(on.read("README.md"), "Agent");
}

#[tokio::test]
async fn keeps_an_ignored_file_that_came_back_after_the_turn_deleted_it() {
    let on = Repository::new();
    on.write("local.txt", "Before the turn");
    let before = on.snapshot("before").await;
    fs::remove_file(on.at("local.txt")).unwrap();
    on.write(".gitignore", "local.txt\n");
    let after = on.snapshot("after").await;
    on.write("local.txt", "Manual contents after the turn");
    let plan = on.plan(&before, &after, None).await;
    refused(plan, UndoRefusedWhy::FileChanged);
    assert_eq!(on.read("local.txt"), "Manual contents after the turn");
    assert_eq!(on.read(".gitignore"), "local.txt\n");
}

#[tokio::test]
async fn leaves_a_file_ignored_before_the_turn_though_the_turn_took_it_out_of_the_rules() {
    let on = Repository::new();
    fs::create_dir_all(on.at("app/cache")).unwrap();
    on.write(".gitignore", ".env\n");
    on.write("app/.gitignore", "cache/\n");
    on.run(&["add", "."]);
    on.run(&["commit", "-qm", "Ignores"]);
    on.write(".env", "the person’s own");
    on.write("app/cache/kept", "built before");
    let before = on.snapshot("before").await;
    on.write(".gitignore", "");
    fs::remove_file(on.at("app/.gitignore")).unwrap();
    on.write("new.txt", "new");
    let after = on.snapshot("after").await;
    let mut plan = on.plan(&before, &after, None).await.unwrap();
    plan.paths.sort();
    assert_eq!(plan.paths, [".gitignore", "app/.gitignore", "new.txt"]);
    apply_restore(&on.git, &plan).await.unwrap();
    assert_eq!(on.read(".env"), "the person’s own");
    assert_eq!(on.read("app/cache/kept"), "built before");
    assert_eq!(on.read(".gitignore"), ".env\n");
    assert!(!on.at("new.txt").exists());
}

#[tokio::test]
async fn a_file_that_rules_another_part_put_back_ignore_goes_back_and_forth_all_the_same() {
    let on = Repository::new();
    on.write(".gitignore", "out.txt\n");
    on.run(&["add", "."]);
    on.run(&["commit", "-qm", "Ignores"]);
    let first = on.snapshot("first").await;
    on.write(".gitignore", "");
    let second = on.snapshot("second").await;
    on.write("out.txt", "made by the second turn");
    let third = on.snapshot("third").await;
    let part = async |before: &TurnSnapshot, path: &str, n: usize| {
        let (recovery, only) = (format!("{RECOVERY}/{n}"), [path.to_owned()]);
        let between = (before, &third);
        let plan = plan_restore(&on.git, on.cwd(), between, &recovery, Some(&only));
        plan.await.unwrap()
    };
    let rules = part(&first, ".gitignore", 0).await;
    let made = part(&second, "out.txt", 1).await;
    apply_restore(&on.git, &rules).await.unwrap();
    apply_restore(&on.git, &made).await.unwrap();
    assert!(!on.at("out.txt").exists());
    roll_back_restore(&on.git, &made).await.unwrap();
    roll_back_restore(&on.git, &rules).await.unwrap();
    assert_eq!(on.read("out.txt"), "made by the second turn");
    assert_eq!(on.read(".gitignore"), "");
}

#[cfg(unix)]
#[tokio::test]
async fn keeps_who_may_read_a_file_it_writes() {
    use std::os::unix::fs::PermissionsExt as _;
    let on = Repository::new();
    for (path, mode) in [("private.txt", 0o600), ("run.sh", 0o750)] {
        on.write(path, "before");
        fs::set_permissions(on.at(path), fs::Permissions::from_mode(mode)).unwrap();
    }
    let before = on.snapshot("before").await;
    on.write("private.txt", "after");
    on.write("run.sh", "after");
    let after = on.snapshot("after").await;
    let plan = on.plan(&before, &after, None).await.unwrap();
    apply_restore(&on.git, &plan).await.unwrap();
    let mode = |path| fs::metadata(on.at(path)).unwrap().permissions().mode() & 0o777;
    assert_eq!(on.read("private.txt"), "before");
    assert_eq!((mode("private.txt"), mode("run.sh")), (0o600, 0o750));
}

/// Only Linux keeps a name that isn't UTF-8 as it is.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn refuses_a_file_whose_name_it_cannot_read() {
    use std::os::unix::ffi::OsStrExt as _;
    let on = Repository::new();
    let before = on.snapshot("before").await;
    let name = on.cwd().join(std::ffi::OsStr::from_bytes(b"caf\xe9"));
    fs::write(&name, "Agent").unwrap();
    let after = on.snapshot("after").await;
    refused(
        on.plan(&before, &after, None).await,
        UndoRefusedWhy::Unchecked,
    );
    assert!(name.exists());
}

#[tokio::test]
async fn keeps_a_folder_that_took_a_files_place() {
    let on = Repository::new();
    let (before, after) = on.a_turn().await;
    fs::remove_file(on.at("README.md")).unwrap();
    fs::create_dir(on.at("README.md")).unwrap();
    on.write("README.md/note.txt", "Manual contents");
    let plan = on.plan(&before, &after, None).await;
    refused(plan, UndoRefusedWhy::FileChanged);
    assert_eq!(on.read("README.md/note.txt"), "Manual contents");
}

#[tokio::test]
async fn never_puts_a_link_back_even_where_a_plain_file_is_now() {
    let on = Repository::new();
    on.write("link", "README.md");
    on.run(&["add", "link"]);
    let blob = on.run(&["rev-parse", ":link"]);
    // The link as git keeps it, so a system that makes none has the case too.
    let entry = format!("120000,{blob},link");
    on.run(&["update-index", "--cacheinfo", &entry]);
    let tree = on.run(&["write-tree"]);
    let commit = on.run(&[
        "commit-tree",
        &tree,
        "-p",
        "HEAD",
        "-m",
        "Old link checkpoint",
    ]);
    let at = "refs/althar/test/before".to_owned();
    on.run(&["update-ref", &at, &commit]);
    let before = TurnSnapshot {
        at,
        head: on.run(&["rev-parse", "HEAD"]),
        branch: on.run(&["rev-parse", "--symbolic-full-name", "HEAD"]),
    };
    on.run(&["reset", "-q", "HEAD", "--", "link"]);
    on.write("link", "Plain file after the turn");
    let after = on.snapshot("after").await;
    let plan = on.plan(&before, &after, None).await;
    refused(plan, UndoRefusedWhy::Link);
    assert_eq!(on.read("link"), "Plain file after the turn");
    assert_eq!(on.run(&["diff", "--cached"]), "");
}

#[tokio::test]
async fn more_files_than_one_command_takes_all_go_back() {
    let on = Repository::new();
    let before = on.snapshot("before").await;
    for n in 0..230 {
        on.write(&format!("file {n}.txt"), "Agent");
    }
    let after = on.snapshot("after").await;
    let plan = on.plan(&before, &after, None).await.unwrap();
    assert_eq!(plan.paths.len(), 230);
    apply_restore(&on.git, &plan).await.unwrap();
    assert!(!on.at("file 0.txt").exists() && !on.at("file 229.txt").exists());
    roll_back_restore(&on.git, &plan).await.unwrap();
    assert_eq!(on.read("file 229.txt"), "Agent");
}
