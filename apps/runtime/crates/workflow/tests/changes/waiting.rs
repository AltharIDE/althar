//! What waited for a pull request of its task's that merged has it, in its own branch and never over its lead's work.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::merged::{id, stage};
use crate::settling::in_repository;
use crate::stage::{LINK, Stage};
use crate::support::home::PROJECT;

const WAITS: &str = "waits_for) VALUES ('ws_00000000000000000000000000000001'";
const WAITING: &str = "SELECT waits_for FROM folders WHERE branch = 'althar/receipts'";
const HAS_IT: &str = "PR #1 merged: althar/receipts has main in now, and waits no more.";
const CONFLICTS: &str = "PR #1 merged: althar/receipts waits no more, but bringing main in conflicts; its lead brings it in.";
const NOT: &str = "PR #1 merged: althar/receipts waits no more, but bringing main in didn’t work; its lead brings it in.";

pub fn git(folder: &Path, args: &[&str]) -> String {
    let ended = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@althar.test"])
        .args([
            "-c",
            "protocol.file.allow=always",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(folder)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    String::from_utf8(ended.stdout).unwrap().trim().to_owned()
}

pub fn commit(folder: &Path, file: &str, words: &str) {
    std::fs::write(folder.join(file), words).unwrap();
    git(folder, &["add", "-A"]);
    // Two alike of the same second would be one commit.
    let message = format!("{words} in {}", folder.display());
    git(folder, &["commit", "-q", "-m", &message]);
}

/// A repository with a branch cut from its main, main gone on in `main`'s words on the origin, the branch in `its`.
pub fn cut(root: &Path, main: &str, its: &str) -> PathBuf {
    let (origin, work) = (root.join("origin"), root.join("clone"));
    std::fs::create_dir(&origin).unwrap();
    git(&origin, &["init", "-q", "-b", "main"]);
    commit(&origin, "a.txt", "one");
    git(root, &["clone", "-q", "origin", "clone"]);
    git(&work, &["switch", "-q", "-c", "althar/receipts"]);
    commit(&work, "b.txt", its);
    commit(&origin, "b.txt", main);
    work
}

/// A folder whose branch waits for #1, which `main` and `its` words are written beside, #1 about to merge.
struct Waiter {
    stage: Stage,
    work: PathBuf,
    _root: tempfile::TempDir,
}

impl Waiter {
    async fn of(main: &str, its: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let work = cut(root.path(), main, its);
        let path = work.to_str().unwrap();
        let stage = stage(WAITS, path).await;
        in_repository(&stage, path);
        // Not on its own branch yet as its folder has it, it isn't in main either way: its task stays open.
        stage.run("UPDATE folders SET branched_at = created_at");
        stage.look().await;
        Self {
            stage,
            work,
            _root: root,
        }
    }

    async fn merges(&self) {
        self.stage.host.merge_by_hand(1);
        self.stage.look().await;
    }

    /// #1 is listened to no more, and what waited for it does still, with nothing said of it.
    fn waits(&self, why: &str) {
        let listening = format!("SELECT listening FROM external_links WHERE id = '{LINK}'");
        assert_eq!(self.stage.one::<i64>(&listening), 0, "{why}");
        assert!(
            self.stage.one::<Option<String>>(WAITING).is_some(),
            "{why}: {:?}",
            self.stage.lines()
        );
        let said = "bringing main in";
        assert!(!self.stage.lines().iter().any(|line| line.contains(said)));
    }

    /// It waits no more, which its thread says once.
    fn over(&self, said: &str) {
        let lines = self.stage.lines();
        let status = git(&self.work, &["status"]);
        let waiting = self.stage.one::<Option<String>>(WAITING);
        assert_eq!(waiting, None, "{lines:?} {status}");
        assert_eq!(
            lines.iter().filter(|line| *line == said).count(),
            1,
            "{lines:?}"
        );
        let kept = "SELECT count(*) FROM observations WHERE kind = 'wait_kept'";
        assert_eq!(self.stage.one::<i64>(kept), 0);
    }

    fn has_main(&self) -> bool {
        std::fs::read_to_string(self.work.join("c.txt")).is_ok_and(|words| words == "beside")
    }
}

/// One whose main went on in a file of its own.
async fn beside() -> Waiter {
    let waiter = Waiter::of("two", "two").await;
    commit(&waiter.work.join("../origin"), "c.txt", "beside");
    waiter
}

#[tokio::test]
async fn what_waited_for_one_merged_has_it_and_a_conflict_touches_none_of_its_files() {
    let waiter = beside().await;
    waiter.merges().await;
    waiter.over(HAS_IT);
    assert!(waiter.has_main());

    let waiter = Waiter::of("two", "three").await;
    let before = git(&waiter.work, &["rev-parse", "HEAD"]);
    waiter.merges().await;
    waiter.over(CONFLICTS);
    assert_eq!(git(&waiter.work, &["rev-parse", "HEAD"]), before);
    assert_eq!(git(&waiter.work, &["status", "--porcelain"]), "");
    // No merge was begun in it, to be left there by a stop: git keeps where one began.
    assert!(!waiter.work.join(".git/ORIG_HEAD").exists());
}

#[tokio::test]
async fn a_folder_on_another_branch_than_its_own_is_left_as_it_is() {
    let switched = beside().await;
    git(&switched.work, &["switch", "-q", "-c", "mine", "main"]);
    let left = beside().await;
    left.stage
        .run("UPDATE folders SET state = 'away' WHERE branch = 'althar/receipts'");
    for waiter in [switched, left] {
        let heads = ["for-each-ref", "refs/heads"];
        let before = git(&waiter.work, &heads);
        waiter.merges().await;
        waiter.over(NOT);
        assert_eq!(git(&waiter.work, &heads), before);
        assert!(!waiter.has_main());
    }
}

/// A turn of the lead's, under way.
fn lead_turn() -> String {
    format!(
        "INSERT INTO turn_deliveries (id, project_id, thread_id, provider_session_id, controller_generation, state, requested_at)
           VALUES ('{}', '{PROJECT}', '{}', '{}', 1, 'delivered', '2026-11-02T08:00:00.000Z')",
        id("turn", 1),
        id("thr", 1),
        id("sess", 1),
    )
}

#[tokio::test]
async fn it_waits_while_its_lead_works_in_it_and_has_it_once_that_is_over() {
    type On = fn(&Waiter);
    let cases: [(&str, On, On); 4] = [
        (
            "changes not committed",
            |waiter| std::fs::write(waiter.work.join("a.txt"), "being written").unwrap(),
            |waiter| {
                let words = std::fs::read_to_string(waiter.work.join("a.txt")).unwrap();
                assert_eq!(words, "being written");
                git(&waiter.work, &["commit", "-qam", "written"]);
            },
        ),
        (
            "a rebase",
            |waiter| {
                commit(&waiter.work, "d.txt", "four");
                let env = "sequence.editor=sed -i.bak -e 's/^pick/edit/'";
                git(&waiter.work, &["-c", env, "rebase", "-q", "-i", "main"]);
                assert!(waiter.work.join(".git/rebase-merge").exists());
            },
            |waiter| {
                git(
                    &waiter.work,
                    &["-c", "core.editor=true", "rebase", "--continue"],
                );
                git(
                    &waiter.work,
                    &["-c", "core.editor=true", "rebase", "--continue"],
                );
            },
        ),
        (
            "the index held by another git",
            |waiter| std::fs::write(waiter.work.join(".git/index.lock"), "").unwrap(),
            |waiter| std::fs::remove_file(waiter.work.join(".git/index.lock")).unwrap(),
        ),
        (
            "a file of the person's in the way",
            |waiter| std::fs::write(waiter.work.join("c.txt"), "the person’s").unwrap(),
            |waiter| {
                let words = std::fs::read_to_string(waiter.work.join("c.txt")).unwrap();
                assert_eq!(words, "the person’s");
                std::fs::remove_file(waiter.work.join("c.txt")).unwrap();
            },
        ),
    ];
    for (why, begins, ends) in cases {
        let waiter = beside().await;
        begins(&waiter);
        waiter.merges().await;
        waiter.stage.turn().await;
        waiter.waits(why);
        ends(&waiter);
        waiter.stage.turn().await;
        waiter.over(HAS_IT);
        assert!(waiter.has_main(), "{why}");
    }

    let waiter = beside().await;
    waiter.stage.run(&lead_turn());
    waiter.merges().await;
    waiter.waits("a turn of its lead’s");
    let ends = "UPDATE turn_deliveries SET ended_at = '2026-11-02T09:00:00.000Z'";
    waiter.stage.run(ends);
    waiter.stage.turn().await;
    waiter.over(HAS_IT);
}

/// A wait that isn't let go says why, once, after a few turns: never for a turn of its lead's, which its card shows.
#[tokio::test]
async fn a_wait_that_goes_on_says_why_once() {
    type On = fn(&Waiter);
    let cases: [(&str, On); 3] = [
        ("a.txt isn’t committed", |waiter| {
            std::fs::write(waiter.work.join("a.txt"), "being written").unwrap();
        }),
        ("a merge is under way in its folder", |waiter| {
            std::fs::write(waiter.work.join("b.txt"), "two").unwrap();
            git(&waiter.work, &["fetch", "-q", "origin", "main"]);
            git(&waiter.work, &["merge", "-q", "--no-commit", "origin/main"]);
        }),
        ("c.txt is in the way, not in git", |waiter| {
            std::fs::write(waiter.work.join("c.txt"), "the person’s").unwrap();
        }),
    ];
    for (why, begins) in cases {
        let waiter = beside().await;
        begins(&waiter);
        let said = || {
            let lines = waiter.stage.lines();
            let said = lines.into_iter().filter(|line| line.contains("in yet"));
            said.collect::<Vec<_>>()
        };
        waiter.merges().await;
        waiter.stage.turn().await;
        waiter.stage.turn().await;
        assert_eq!(said(), Vec::<String>::new(), "{why}");
        for _ in 0..4 {
            waiter.stage.turn().await;
        }
        let says = format!(
            "PR #1 merged, but althar/receipts can’t take main in yet: {why}. It comes in by itself once that is over."
        );
        assert_eq!(said(), [says]);
        waiter.waits(why);
    }

    let waiter = beside().await;
    waiter.stage.run(&lead_turn());
    waiter.merges().await;
    for _ in 0..6 {
        waiter.stage.turn().await;
    }
    assert!(
        !waiter
            .stage
            .lines()
            .iter()
            .any(|line| line.contains("in yet"))
    );
}

#[tokio::test]
async fn a_merge_its_lead_is_in_is_its_own_until_it_ends() {
    let waiter = Waiter::of("two", "three").await;
    let work = &waiter.work;
    git(work, &["fetch", "-q", "origin", "main"]);
    git(work, &["merge", "-q", "origin/main"]);
    std::fs::write(work.join("b.txt"), "both, by its lead").unwrap();
    git(work, &["add", "-A"]);
    let theirs = git(work, &["rev-parse", "MERGE_HEAD"]);
    waiter.merges().await;
    waiter.waits("its lead’s merge");
    assert_eq!(git(work, &["rev-parse", "MERGE_HEAD"]), theirs);
    let kept = std::fs::read_to_string(work.join("b.txt")).unwrap();
    assert_eq!(kept, "both, by its lead");
    git(work, &["commit", "-qm", "both"]);
    waiter.stage.turn().await;
    waiter.over(HAS_IT);
}

/// A stop as git merges: the merge is seen through, so nothing is left for the next launch to take for the lead's.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_merge_begun_is_seen_through_though_althar_stops() {
    let waiter = beside().await;
    // Git writes the file it merges in slowly.
    let begun = waiter.work.join(".git/begun");
    let slowly = "touch .git/begun; sleep 1; cat";
    git(&waiter.work, &["config", "filter.slow.smudge", slowly]);
    let attributes = waiter.work.join(".git/info/attributes");
    std::fs::write(attributes, "c.txt filter=slow\n").unwrap();
    waiter.stage.host.merge_by_hand(1);
    let stops = async {
        while !begun.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        waiter.stage.home.scope.close().await;
    };
    let both = async { tokio::join!(waiter.stage.look(), stops) };
    let within = std::time::Duration::from_secs(30);
    tokio::time::timeout(within, both).await.expect("it stops");
    assert!(!waiter.work.join(".git/MERGE_HEAD").exists());
    assert_eq!(git(&waiter.work, &["status", "--porcelain"]), "");
    assert!(waiter.has_main());
}
