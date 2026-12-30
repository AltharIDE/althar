//! A task's worktree set up and torn down for real, with the person's shell.

use std::fs;
use std::time::Duration;

use althar_rt_place::setups::Torn;
use serde_json::{Value, json};

use crate::common::support::home::PROJECT;
use crate::yard::{FOLDER, TASK, Yard, put, runs, text, until};

/// Something a setup starts beside itself, neither of which ends when it is only asked to.
const STUBBORN: &str = "trap '' TERM HUP INT
(trap '' TERM HUP INT; while true; do sleep 1; done) &
echo $! > child
echo $$ > own
while true; do sleep 1; done";

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_worktree_is_set_up_once_whoever_asks_with_its_files_first() {
    let yard = Yard::new();
    put(&yard.repo.join(".env"), "NAME=one\n");
    let commands = [
        "cat .env >> ran.txt; echo \"$COMPOSE_PROJECT_NAME\" >> ran.txt",
        "cd /; echo out; echo errors >&2",
        "pwd >> ran.txt",
    ];
    yard.recorded(&[".env"], &commands, &[]);
    let launch = yard.launch().await;
    tokio::join!(launch.setups.ready(TASK), launch.setups.ready(TASK));
    launch.setups.ready(TASK).await;
    let ran = format!("NAME=one\nshop-pay\n{}\n", yard.tree.display());
    assert_eq!(text(&yard.tree.join("ran.txt")), ran);
    let kept = yard.kept();
    assert_eq!(
        (&kept["code"], &kept["timedOut"]),
        (&json!(0), &json!(false))
    );
    // Cloned where the disk can, as a Mac's does.
    let last = kept["last"].as_str().unwrap();
    let last = last.replacen("Cloned", "Copied", 1);
    assert_eq!(last, "Copied .env\nout\nerrors");
    let shown = yard.shown();
    assert_eq!(shown.len(), 1);
    let cloned = kept["last"].as_str().unwrap().starts_with("Cloned");
    let how = if cloned { "cloned" } else { "copied" };
    assert_eq!(shown[0][how], json!([".env"]));
    assert_eq!(shown[0]["ended"]["last"], kept["last"]);
    assert_eq!(yard.processes(), r#"[["exited"]]"#);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_that_fails_stops_there_and_its_lead_is_told() {
    let yard = Yard::new();
    let commands = ["echo one", "echo two; exit 3", "echo three > never.txt"];
    yard.recorded(&[], &commands, &[]);
    let launch = yard.launch().await;
    assert_eq!(launch.setups.told(TASK).await, None);
    launch.setups.ready(TASK).await;
    assert_eq!(yard.kept()["code"], 3);
    assert!(!yard.tree.join("never.txt").exists());
    let told = launch.setups.told(TASK).await.unwrap();
    assert!(
        told.contains("it failed with exit code 3. What it did"),
        "{told}"
    );
    assert!(told.contains("```\none\ntwo\n```"), "{told}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_that_runs_out_of_time_is_stopped_with_all_it_started() {
    let yard = Yard::new();
    yard.recorded(&[], &[STUBBORN], &[]);
    let launch = yard.launch_within(Some(Duration::from_secs(2))).await;
    launch.setups.ready(TASK).await;
    let kept = yard.kept();
    assert_eq!(
        (&kept["code"], &kept["timedOut"]),
        (&Value::Null, &json!(true))
    );
    for name in ["own", "child"] {
        assert!(!runs(yard.pid(name).await), "{name} still runs");
    }
    assert_eq!(yard.processes(), r#"[["killed"]]"#);
}

/// Stopped with Althar, it isn't said to have failed: its worktree is set up again as it is next wanted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_althar_stops_during_is_left_for_the_next_launch() {
    let yard = Yard::new();
    yard.recorded(&[], &[STUBBORN], &[]);
    let launch = yard.launch().await;
    launch.setups.begin(TASK);
    let pids = [yard.pid("own").await, yard.pid("child").await];
    launch.scope.close().await;
    assert!(!pids.into_iter().any(runs));
    // It says it began, so its folder is torn down should it go now.
    assert_eq!(yard.kept()["unfinished"], true);
    assert_eq!(yard.shown()[0]["ended"], Value::Null);
    // Asked again as Althar goes, it starts nothing.
    launch.setups.ready(TASK).await;
    assert_eq!(yard.shown().len(), 1);

    yard.recorded(&[], &["echo done"], &[]);
    let next = yard.launch().await;
    assert_eq!(yard.shown()[0]["ended"]["stopped"], true);
    next.setups.ready(TASK).await;
    assert_eq!(yard.kept()["last"], "done");
    let ended: Vec<_> = yard
        .shown()
        .iter()
        .map(|one| one["ended"]["stopped"].clone())
        .collect();
    assert_eq!(ended, [json!(true), json!(false)]);
}

/// So nothing it starts comes up once its folder is torn down.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_whose_folder_goes_is_stopped_first_and_what_it_started_is_undone() {
    let yard = Yard::new();
    yard.recorded(&[], &[STUBBORN], &["echo down >> went.txt"]);
    let launch = yard.launch().await;
    launch.setups.begin(TASK);
    let pids = [yard.pid("own").await, yard.pid("child").await];
    assert!(launch.setups.is_setting_up(FOLDER));
    // One that waits for it never begins either.
    launch.setups.begin(TASK);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let going = async {
        assert!(!pids.into_iter().any(runs));
        assert_eq!(launch.setups.tear_down(FOLDER).await, Torn::Down);
    };
    launch.setups.while_they_go([FOLDER], going).await;
    yard.home.background.settled().await;
    assert!(!launch.setups.is_setting_up(FOLDER));
    assert_eq!(text(&yard.tree.join("went.txt")), "down\n");
    let shown = yard.shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["ended"]["stopped"], true);
    assert_eq!(yard.processes(), r#"[["killed"],["exited"]]"#);
    // Staying after all, it is set up again as it is next wanted, and its lead is told nothing until then.
    assert_eq!(launch.setups.told(TASK).await, None);
    yard.recorded(&[], &["echo again"], &[]);
    launch.setups.ready(TASK).await;
    assert_eq!(yard.kept()["last"], "again");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_whose_task_settles_is_stopped_and_its_folder_torn_down_as_it_goes_later() {
    let yard = Yard::new();
    yard.recorded(&[], &[STUBBORN], &["echo down >> went.txt"]);
    let launch = yard.launch().await;
    launch.setups.begin(TASK);
    let pids = [yard.pid("own").await, yard.pid("child").await];
    launch.setups.stop_all(PROJECT, Some("another")).await;
    assert!(pids.into_iter().all(runs));
    launch.setups.stop_all(PROJECT, Some(TASK)).await;
    assert!(!pids.into_iter().any(runs));
    assert!(!yard.tree.join("went.txt").exists());
    launch.scope.close().await;
    let next = yard.launch().await;
    assert_eq!(next.setups.tear_down(FOLDER).await, Torn::Down);
    assert_eq!(text(&yard.tree.join("went.txt")), "down\n");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_with_nothing_to_run_says_nothing_and_an_asides_is_never_set_up() {
    let yard = Yard::new();
    yard.write("UPDATE tasks SET shelf = 'scratch'");
    let launch = yard.launch().await;
    launch.setups.ready(TASK).await;
    assert_eq!(yard.kept(), Value::Null);
    yard.write("UPDATE tasks SET shelf = NULL");
    launch.setups.ready(TASK).await;
    assert_eq!(yard.kept()["command"], Value::Null);
    assert!(yard.shown().is_empty());
}

fn set_up(yard: &Yard) {
    yard.write("UPDATE folders SET setup = '{\"command\":\"make\",\"code\":0}'");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_folder_is_torn_down_with_its_own_stack_and_one_that_fails_is_said() {
    let yard = Yard::new();
    let down = ["echo \"$COMPOSE_PROJECT_NAME\" >> went.txt"];
    yard.recorded(&[], &[], &down);
    let launch = yard.launch().await;
    // Never set up, there is nothing to undo.
    assert_eq!(launch.setups.tear_down(FOLDER).await, Torn::Down);
    assert!(!yard.tree.join("went.txt").exists());
    set_up(&yard);
    assert_eq!(launch.setups.tear_down(FOLDER).await, Torn::Down);
    assert_eq!(text(&yard.tree.join("went.txt")), "shop-pay\n");
    assert!(yard.notices().is_empty());

    // What it prints is said, but for what looks like a credential.
    fs::write(yard.tree.join("said"), "in use\nPASSWORD=made-up\n").unwrap();
    yard.recorded(&[], &[], &["cat said; exit 3"]);
    assert_eq!(launch.setups.tear_down(FOLDER).await, Torn::Down);
    let notices = yard.notices();
    assert_eq!(notices[0]["severity"], "warning");
    assert_eq!(
        notices[0]["details"],
        "cat said; exit 3\n\nin use\nPASSWORD=[REDACTED]"
    );
    // Deleted by hand, there is nowhere to run it.
    fs::remove_dir_all(&yard.tree).unwrap();
    assert_eq!(launch.setups.tear_down(FOLDER).await, Torn::Down);
    assert_eq!(yard.notices().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_teardown_out_of_time_lets_the_folder_go_and_one_althar_stops_during_does_not() {
    let yard = Yard::new();
    set_up(&yard);
    yard.recorded(&[], &[], &[STUBBORN]);
    let launch = yard.launch_within(Some(Duration::from_secs(2))).await;
    assert_eq!(launch.setups.tear_down(FOLDER).await, Torn::Down);
    assert!(!runs(yard.pid("child").await));
    let title = yard.notices()[0]["title"].as_str().unwrap().to_owned();
    assert!(title.contains("ran out of time and was stopped"), "{title}");

    fs::remove_file(yard.tree.join("child")).unwrap();
    let launch = yard.launch().await;
    let stopping = async {
        let child = yard.pid("child").await;
        launch.scope.close().await;
        child
    };
    let (torn, child) = tokio::join!(launch.setups.tear_down(FOLDER), stopping);
    assert_eq!(torn, Torn::Cut);
    until(|| (!runs(child)).then_some(())).await;
    assert_eq!(yard.notices().len(), 1);
}
