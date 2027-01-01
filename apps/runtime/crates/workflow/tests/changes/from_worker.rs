//! A task's work on its worker, brought into the workspace's copy and pushed from there
//! (packages/runtime/tests/workspace/workers/workerPush.test.ts).

use std::path::{Path, PathBuf};

#[cfg(unix)]
use althar_kit::errors::PushRefusal;
use althar_kit::errors::{ErrorCode, NotInWorkspaceWhy};
use althar_rt_read::board::board;
use althar_rt_store::Lane;
use althar_rt_workers::execution::NotPushed;
use althar_rt_workflow::failed::Failed;
use serde_json::Value;

use crate::merged::id;
use crate::push_left::{by_lead, turn};
use crate::pushing::{Pushed, code, head};
use crate::stage::{TASK, person};
use crate::support::home::PROJECT;
use crate::waiting::{commit, git};
use crate::workers::WORKER;

const LEFT: &str = "refs/althar/left/althar/round-up";
const TOOK: &str = "refs/remotes/althar-worker/althar/round-up";

/// Has a task placed on the worker, whose checkout of its work this gives.
async fn on_worker() -> (Pushed, PathBuf) {
    let on = Pushed::new().await;
    let there = placed(&on).await;
    (on, there)
}

async fn placed(on: &Pushed) -> PathBuf {
    on.stage.look().await;
    turn(&on.stage);
    on.stage.run(&format!(
        "INSERT INTO workflow_definitions (id, name, created_at) VALUES ('{definition}', 'by hand', '2026-11-02T08:00:00.000Z');
         INSERT INTO workflow_versions (id, definition_id, version, content_hash, definition, created_at)
           VALUES ('{version}', '{definition}', 1, '{hash}', '{{}}', '2026-11-02T08:00:00.000Z');
         INSERT INTO task_plans (id, project_id, task_id, workflow_version_id, state, parameters, proposed_by_actor_id, proposed_at, decided_at)
           SELECT '{plan}', project_id, id, '{version}', 'accepted', '{{\"workerId\":\"{WORKER}\"}}', created_by_actor_id, created_at, created_at
           FROM tasks WHERE id = '{TASK}'",
        hash = "5".repeat(64),
        definition = id("wdef", 7),
        version = id("wver", 7),
        plan = id("plan", 7),
    ));
    on.stage.workers.checks_out(&on.work)
}

/// What a ref is at; none where there is none.
fn has(at: &Path, named: &str) -> Option<String> {
    Some(git(at, &["rev-parse", "--verify", "-q", named])).filter(|at| !at.is_empty())
}

/// Commits outside every turn of the lead's, as the person does by hand.
fn by_hand(work: &Path, file: &str) -> String {
    commit(work, file, "by hand");
    head(work, "HEAD")
}

impl Pushed {
    /// Try again, as the card's press asks it.
    async fn tries_again(&self) -> Result<(), Failed> {
        let changes = &self.stage.changes;
        changes.push_from_worker(person(), TASK.to_owned()).await
    }

    async fn sends_left(&self) {
        self.stage.changes.push_now(PROJECT);
        self.stage.home.background.settled().await;
    }

    /// Why its lead's work isn't here, and since when its worker is away, as its card says them.
    async fn says(&self) -> [Option<String>; 2] {
        let read = self
            .stage
            .queries
            .read_cards(Lane::Interactive, |connection, reading| {
                board(connection, reading, PROJECT)
            });
        let board = serde_json::to_value(read.await.unwrap()).unwrap();
        let card = &board["tasks"][0];
        ["notInWorkspace", "notInWorkspaceAwaySince"]
            .map(|field| card.get(field).and_then(Value::as_str).map(str::to_owned))
    }
}

fn not_here(refused: Result<(), Failed>) -> (NotInWorkspaceWhy, String) {
    match code(refused) {
        ErrorCode::NotInWorkspace { why, name, said } => {
            assert_eq!(name, "hermes-box");
            (why, said.unwrap_or_default())
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn it_is_sent_with_nothing_to_the_host_and_what_the_copy_had_is_kept() {
    let (on, there) = on_worker().await;
    let work = on.work.as_path();
    commit(&there, "retry.txt", "twice");
    let retry = head(&there, "HEAD");
    // The workspace's copy, changed since on its own: a commit only here, one version staged and another in the file, a file staged
    // and then gone, and one git doesn't track where the worker's commit puts one.
    commit(work, "here.txt", "here only");
    let here = head(work, "HEAD");
    std::fs::write(work.join("a.txt"), "staged here").unwrap();
    std::fs::write(work.join("staged.txt"), "staged, then removed").unwrap();
    git(work, &["add", "a.txt", "staged.txt"]);
    std::fs::remove_file(work.join("staged.txt")).unwrap();
    std::fs::write(work.join("a.txt"), "edited here").unwrap();
    std::fs::write(work.join("retry.txt"), "untracked").unwrap();
    for _ in 0..2 {
        on.tries_again().await.unwrap();
        // Nothing went to the code host, and nothing here is taken to be published.
        assert_eq!(on.there(), on.first);
        assert_eq!(git(&on.remote, &["cat-file", "-t", &retry]), "");
        assert_eq!(has(work, "refs/althar/pushed/althar/round-up"), None);
        assert_eq!(head(work, "HEAD"), retry);
        assert_eq!(git(work, &["status", "--porcelain"]), "");
        assert_eq!(has(work, TOOK), Some(retry.clone()));
        // What it had of its own is kept, what was staged apart from its files.
        assert_eq!(has(work, &format!("{LEFT}/commits")), Some(here.clone()));
        let kept = |of: &str| git(work, &["show", &format!("{LEFT}/{of}")]);
        assert_eq!(kept("files:a.txt"), "edited here");
        assert_eq!(kept("files:retry.txt"), "untracked");
        assert_eq!(kept("files:staged.txt"), "");
        assert_eq!(kept("staged:a.txt"), "staged here");
        assert_eq!(kept("staged:staged.txt"), "staged, then removed");
    }
    let asked = on.stage.workers.asked.lock().unwrap().clone();
    assert_eq!(asked, [work.to_str().unwrap(), work.to_str().unwrap()]);
    assert_eq!(on.says().await, [None, None]);
}

#[tokio::test]
async fn a_branch_on_a_squash_merge_stays_on_it_and_takes_only_what_the_worker_adds() {
    let (on, there) = on_worker().await;
    let work = on.work.as_path();
    commit(&there, "load.txt", "honest");
    let honest = head(&there, "HEAD");
    on.tries_again().await.unwrap();
    assert_eq!(head(work, "HEAD"), honest);
    // Its pull request squash-merged, its branch starts again from the squash, its last commit made again on it.
    let tree = |of: &str| format!("{of}^{{tree}}");
    let squash = git(
        work,
        &[
            "commit-tree",
            &tree(&on.first),
            "-p",
            "main",
            "-m",
            "Its first (#1)",
        ],
    );
    let next = git(
        work,
        &["commit-tree", &tree(&honest), "-p", &squash, "-m", "Honest"],
    );
    git(work, &["reset", "-q", "--hard", &next]);
    // The worker, on the history before, sends what the workspace has already: nothing moves, and nothing is set aside.
    on.tries_again().await.unwrap();
    assert_eq!(head(work, "HEAD"), next);
    assert_eq!(has(work, &format!("{LEFT}/commits")), None);
    commit(&there, "update.txt", "waiting");
    let waiting = head(&there, "HEAD");
    // Git can't keep what the copy has first, its index for that taken by another: nothing moves, and the send isn't counted as taken.
    let index = [
        "rev-parse",
        "--path-format=absolute",
        "--git-path",
        "althar-left-files.lock",
    ];
    let lock = PathBuf::from(git(work, &index));
    std::fs::write(&lock, "").unwrap();
    let (why, said) = not_here(on.tries_again().await);
    assert_eq!(why, NotInWorkspaceWhy::Push);
    assert!(
        said.starts_with("It came from there, but this computer couldn’t take it in: what this computer’s copy has that isn’t committed couldn’t be kept, so it wasn’t moved ("),
        "{said}"
    );
    assert!(on.says().await[0].is_some());
    assert_eq!(head(work, "HEAD"), next);
    assert_eq!(has(work, &format!("{LEFT}/sent")), Some(waiting.clone()));
    assert_eq!(has(work, TOOK), Some(honest));
    std::fs::remove_file(lock).unwrap();
    // Only the worker's later commit comes, made again on the new history, with its words and files.
    on.tries_again().await.unwrap();
    assert_eq!(head(work, "HEAD~1"), next);
    assert_eq!(head(work, &tree("HEAD")), head(&there, &tree("HEAD")));
    let words = |at: &Path| git(at, &["log", "-1", "--format=%s"]);
    assert_eq!(words(work), words(&there));
    assert_eq!(git(work, &["status", "--porcelain"]), "");
    assert_eq!(has(work, &format!("{LEFT}/commits")), None);
    assert_eq!(on.says().await, [None, None]);
}

#[tokio::test]
async fn commits_that_don_t_go_cleanly_on_the_branch_here_leave_it_where_it_was() {
    let (on, there) = on_worker().await;
    let work = on.work.as_path();
    commit(&there, "c.txt", "three");
    on.tries_again().await.unwrap();
    // The branch made again here with another line where the worker's next commit has one.
    std::fs::write(work.join("c.txt"), "made again").unwrap();
    git(work, &["commit", "-qa", "--amend", "-m", "Made again"]);
    let again = head(work, "HEAD");
    commit(&there, "c.txt", "four");
    let (why, said) = not_here(on.tries_again().await);
    assert_eq!(why, NotInWorkspaceWhy::Push);
    let ends = "its newer commits don’t go cleanly onto the branch here, so the branch stayed where it was.";
    assert!(said.ends_with(ends), "{said}");
    assert_eq!(head(work, "HEAD"), again);
}

#[tokio::test]
async fn what_the_lead_left_there_goes_up_by_itself_and_nothing_committed_here_by_hand_meanwhile() {
    let (on, there) = on_worker().await;
    let left = by_lead(&there, "c.txt", "three");
    let mine = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let (work, keeps) = (on.work.clone(), mine.clone());
    on.stage.workers.as_it_sends(move || {
        *keeps.lock().unwrap() = by_hand(&work, "mine.txt");
    });
    on.sends_left().await;
    assert_eq!(on.there(), left);
    on.is_kept(&left);
    // Theirs is kept here, as anything the worker's copy doesn't have is.
    let mine = mine.lock().unwrap().clone();
    assert_eq!(has(&on.work, &format!("{LEFT}/commits")), Some(mine));
}

#[tokio::test]
async fn why_a_send_failed_is_on_the_card_until_one_comes_and_one_away_comes_by_itself() {
    let (on, there) = on_worker().await;
    commit(&there, "c.txt", "three");
    let sent = head(&there, "HEAD");
    let workers = &on.stage.workers;
    workers.fails(NotPushed::Refused, "fatal: bad object HEAD");
    let refused = (NotInWorkspaceWhy::Push, "fatal: bad object HEAD".to_owned());
    assert_eq!(not_here(on.tries_again().await), refused);
    let [says, away] = on.says().await;
    assert!(says.unwrap().contains("fatal: bad object HEAD"));
    assert_eq!(away, None);
    // Refused so, nothing of it is pushed or merged either, and it isn't tried again by itself.
    assert_eq!(not_here(on.push(&on.first).await), refused);
    workers.clears();
    on.stage.later(6).await;
    assert_eq!(head(&on.work, "HEAD"), on.first);

    workers.fails(NotPushed::Away, "hermes-box isn’t connected.");
    assert_eq!(not_here(on.tries_again().await).0, NotInWorkspaceWhy::Kept);
    let [says, away] = on.says().await;
    let words = "hermes-box isn’t connected. The lead’s work there comes in once it’s back.";
    assert_eq!(says.as_deref(), Some(words));
    // Since it was first found away, however often it is asked since.
    on.stage.later(6).await;
    not_here(on.tries_again().await);
    assert!(away.is_some());
    assert_eq!(on.says().await[1], away);
    assert_eq!(head(&on.work, "HEAD"), on.first);
    workers.clears();
    on.stage.later(6).await;
    assert_eq!(head(&on.work, "HEAD"), sent);
    assert_eq!(on.there(), on.first);
    assert_eq!(on.says().await, [None, None]);
}

/// The remote at an address a worker may push to, a folder of its own.
#[cfg(unix)]
#[tokio::test]
async fn its_branch_goes_up_from_the_folder_its_worker_keeps_or_from_here_where_that_can_t_reach_its_host()
 {
    let on = Pushed::pushed_at(|remote| format!("file://{remote}")).await;
    let there = placed(&on).await;
    let workers = &on.stage.workers;
    let next = async |words: &str| {
        commit(&there, "c.txt", words);
        on.tries_again().await.unwrap();
        head(&on.work, "HEAD")
    };
    let pushes = || std::mem::take(&mut *workers.pushes.lock().unwrap());
    // Its worker keeps no folder: it goes up from here.
    let seen = next("three").await;
    on.push(&seen).await.unwrap();
    assert_eq!(on.there(), seen);
    assert!(pushes().is_empty());
    *workers.keeps.lock().unwrap() = true;
    let seen = next("four").await;
    on.push(&seen).await.unwrap();
    assert_eq!(on.there(), seen);
    on.is_kept(&seen);
    let kept = has(&on.work, "refs/althar/pushed/althar/round-up");
    assert_eq!(kept.as_ref(), Some(&seen));
    let pushed = pushes().pop().unwrap();
    assert_eq!(
        (pushed.commit, pushed.branch),
        (seen.clone(), "althar/round-up".to_owned())
    );
    assert_eq!((pushed.header, pushed.lease), (None, None));
    // Refused there for what it pushed, nothing goes up from here behind it, in the host's own words.
    let refused = next("five").await;
    workers.refuses_pushes("remote: error: GH006: Protected branch update failed");
    let Failed::Push(why) = on.push(&refused).await.unwrap_err() else {
        panic!("a push that was refused")
    };
    assert_eq!(why.why, PushRefusal::Protected);
    assert_eq!(on.there(), seen);
    // Not signed in there, with nothing lent, or with no way to the host: the same commit goes up from here.
    for said in [
        "fatal: could not read Username for 'https://github.test'",
        "fatal: unable to access 'https://github.test/': Could not resolve host: github.test",
        "Host key verification failed.",
    ] {
        workers.refuses_pushes(said);
        let seen = next(said).await;
        on.push(&seen).await.unwrap();
        assert_eq!(on.there(), seen);
        assert_eq!(pushes().last().unwrap().commit, seen);
    }
}
