//! What a look for conflicts merges, and what a card says of it: the pull request's own branch, whatever its folder is on; why
//! its lead isn't asked, for as long as that stands and no longer; and a branch fetched to merge with before its task is held.

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use althar_connectors::model::CheckState;

use crate::conflicting::{OVER, STOPPED, opened};
use crate::opening::{BRANCH, Ready};
use crate::stage::{TASK, check, person};
use crate::support::home::PROJECT;
use crate::waiting::{commit, git};

const OFF: &str = "UPDATE tasks SET resolve_conflicts = 0";

fn elsewhere() -> String {
    format!("Its folder is on sams-idea now, not {BRANCH}.")
}

#[tokio::test]
async fn a_folder_on_another_branch_has_the_pull_requests_own_merged_and_no_lead_asked_in_it() {
    let (on, _) = opened().await;
    // One of theirs, from before the change: it merges cleanly.
    git(&on.work, &["switch", "-q", "-c", "sams-idea", "main"]);
    on.main_goes_on("theirs");
    on.sweep().await;
    assert_eq!(on.unsent().await, Some(elsewhere()));
    // Nor by the person's press.
    on.resolve_now().await;
    assert_eq!(on.unsent().await, Some(elsewhere()));
    git(&on.work, &["switch", "-q", BRANCH]);
    on.takes_main_in();
    git(&on.work, &["switch", "-q", "sams-idea"]);
    // Nor is what the folder is on said of the pull request.
    commit(&on.work, "b.txt", "a third way");
    on.sweep().await;
    assert_eq!(on.card().await, (None, None));
}

#[tokio::test]
async fn a_folder_in_the_middle_of_a_rebase_is_left_until_it_is_over() {
    let on = Ready::new().await;
    on.main_moved_on_here("theirs");
    let rebase = std::process::Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@t.test"])
        .args(["rebase", "main"])
        .current_dir(&on.work)
        .output()
        .unwrap();
    assert!(!rebase.status.success());
    on.sweep().await;
    let rebasing = "Its folder is in the middle of a rebase.";
    assert_eq!(on.unsent().await.as_deref(), Some(rebasing));
    git(&on.work, &["rebase", "--abort"]);
    on.sweep().await;
    // Its lead's now, whom nothing here asks.
    assert_eq!(on.card().await, (None, None));
}

#[tokio::test]
async fn why_the_persons_press_went_nowhere_goes_with_the_conflict_though_they_turned_it_off() {
    let (on, _) = opened().await;
    git(&on.work, &["switch", "-q", "-c", "sams-idea", "main"]);
    on.main_goes_on("theirs");
    on.stage.run(OFF);
    on.sweep().await;
    assert_eq!(on.card().await, (None, None));
    on.resolve_now().await;
    assert_eq!(on.unsent().await, Some(elsewhere()));
    on.sweep().await;
    assert_eq!(on.unsent().await, Some(elsewhere()));
    git(&on.work, &["switch", "-q", BRANCH]);
    on.takes_main_in();
    on.sweep().await;
    assert_eq!(on.card().await, (None, None));
}

#[tokio::test]
async fn turned_off_nothing_more_is_said_of_a_branch_merging_here() {
    let on = Ready::new().await;
    on.stage.run(STOPPED);
    on.main_moved_on_here("theirs");
    on.sweep().await;
    assert_eq!(on.unsent().await.as_deref(), Some("It’s stopped."));
    on.stage.run(OFF);
    on.sweep().await;
    assert_eq!(on.card().await, (None, None));
    on.stage.run(OVER);
}

#[tokio::test]
async fn a_branch_that_moves_as_the_host_is_asked_is_merged_as_the_host_has_it() {
    let moves: Arc<Mutex<Option<PathBuf>>> = Arc::default();
    let next = moves.clone();
    let on = Ready::hosted(move |options| {
        options.conflicts_of = Some(Arc::new(move |_| {
            let other = next.lock().unwrap().take()?;
            git(&other, &["push", "-q", "origin", "main"]);
            Some(true)
        }));
    })
    .await;
    on.open().await.unwrap();
    on.stage.home.background.settled().await;
    on.stage.run(STOPPED);
    let other = on.root.path().join("other");
    git(on.root.path(), &["clone", "-q", "remote.git", "other"]);
    commit(&other, "b.txt", "theirs");
    *moves.lock().unwrap() = Some(other);
    on.stage.changes.look_for_conflicts(PROJECT.to_owned());
    on.stage.home.background.settled().await;
    assert!(moves.lock().unwrap().is_none());
    assert_eq!(on.unsent().await.as_deref(), Some("It’s stopped."));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_that_hangs_keeps_nothing_of_the_tasks_waiting_nor_the_news_of_its_checks() {
    let away: Arc<Mutex<Option<String>>> = Arc::default();
    let where_now = away.clone();
    let on = Ready::hosted(move |options| {
        let kept = options.push_url.clone().unwrap();
        options.push_url = Some(Arc::new(move |path| {
            let now = where_now.lock().unwrap().clone();
            now.unwrap_or_else(|| kept(path))
        }));
    })
    .await;
    on.open().await.unwrap();
    on.stage.home.background.settled().await;
    // One that takes what is asked of it, and says nothing.
    let hangs = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = hangs.local_addr().unwrap();
    *away.lock().unwrap() = Some(format!("http://{at}/api.git"));
    let asked = Arc::new(AtomicUsize::new(0));
    let heard = asked.clone();
    let held = Arc::new(Mutex::new(Some(Vec::new())));
    let holds = held.clone();
    std::thread::spawn(move || {
        while let Ok((asking, _)) = hangs.accept() {
            // Let go of at once, once the test has seen what it came for.
            if let Some(held) = holds.lock().unwrap().as_mut() {
                held.push(asking);
            }
            heard.fetch_add(1, Ordering::SeqCst);
        }
    });
    on.stage.host.set_checks(2, &[check(CheckState::Running)]);
    on.stage.changes.look_for_conflicts(PROJECT.to_owned());
    while asked.load(Ordering::SeqCst) == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // What takes the task to itself goes at once.
    let link: String = on
        .stage
        .one("SELECT url FROM external_links WHERE state = 'open'");
    let stopping = on.stage.changes.stop_listening(person(), TASK, &link);
    let stopped = tokio::time::timeout(Duration::from_secs(10), stopping).await;
    stopped.expect("not held up").unwrap();
    let checks = "SELECT snapshot ->> '$.checks.outcome' FROM external_links WHERE state = 'open'";
    assert_eq!(on.stage.one::<String>(checks), "running");
    // The one that hung lets go: the look ends.
    drop(held.lock().unwrap().take());
    on.stage.home.background.settled().await;
}
