//! A setup a task's lead records, kept in its repository's place or not, and the files it names brought to its folder.

use althar_record::Writing;
use althar_rt_place::projects::setup::Recorded;
use althar_rt_place::setups::again::NotSetUp;
use althar_rt_place::setups::recording::{Given, Kept, Recording};
use althar_rt_store::ActError;
use serde_json::{Value, json};

use crate::common::instance;
use crate::yard::{TASK, Yard, put, text, until};

fn given(copy: &[&str], commands: &[&str]) -> Given {
    let all = |lines: &[&str]| lines.iter().map(|&line| line.to_owned()).collect();
    Given {
        copy: all(copy),
        commands: all(commands),
        ..Given::default()
    }
}

async fn keep(yard: &Yard, recording: &Recording, may: bool) -> Kept {
    let (recording, by) = (recording.clone(), instance().system_id);
    let write = move |writing: &Writing<'_>| -> Result<Kept, ActError> {
        recording.keep(writing, &by, |_: Option<&Recorded>| may)
    };
    yard.home.ledger.write(None, write).await.unwrap()
}

fn recorded(yard: &Yard) -> Value {
    let kept = "SELECT recorded_setup FROM repository_bindings";
    let kept: Option<String> = (yard.home.beside)
        .query_row(kept, [], |row| row.get(0))
        .unwrap();
    kept.map_or(Value::Null, |kept| serde_json::from_str(&kept).unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn is_kept_only_where_it_may_be_and_never_as_the_leads_where_it_is_the_persons() {
    let yard = Yard::new();
    let launch = yard.launch().await;
    let setups = &launch.setups;
    let mine = setups.recording(TASK, given(&[" ./.env "], &[" make ", ""]));
    let mine = mine.await.unwrap();
    assert_eq!(keep(&yard, &mine, false).await, Kept::Waits);
    assert_eq!(recorded(&yard), Value::Null);
    assert_eq!(keep(&yard, &mine, true).await, Kept::Recorded);
    let kept = recorded(&yard);
    assert_eq!(kept["copy"], json!([".env"]));
    assert_eq!(kept["commands"], json!(["make"]));
    assert_eq!(kept["taskId"], TASK);
    assert_eq!(kept.get("teardown"), None);
    // The person's own, which says just that.
    yard.recorded(&[".env"], &["make"], &[]);
    assert_eq!(keep(&yard, &mine, true).await, Kept::Theirs);
    assert_eq!(recorded(&yard)["taskId"], Value::Null);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn from_the_persons_checkout_is_refused() {
    let yard = Yard::new();
    yard.write("UPDATE folders SET kind = 'checkout'");
    let launch = yard.launch().await;
    let why = launch.setups.recording(TASK, given(&[], &["make"])).await;
    let Err(NotSetUp::Refused(why)) = why else {
        panic!("it was read: {why:?}");
    };
    assert!(why.starts_with("The task works Local"), "{why}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn has_its_files_brought_and_nothing_the_folder_has_is_touched() {
    let yard = Yard::new();
    put(&yard.repo.join(".env"), "NAME=theirs\n");
    put(&yard.repo.join("local.json"), "{}\n");
    put(&yard.tree.join("local.json"), "mine\n");
    let launch = yard.launch().await;
    let files = [".env", "local.json"].map(str::to_owned).to_vec();
    let agreed = |name: &str| vec![(name.to_owned(), files.clone())];
    // One of a repository the task hasn't is passed over.
    launch.setups.bring_agreed(TASK, agreed("another"));
    launch.setups.bring_agreed(TASK, agreed("The repo"));
    let brought = yard.tree.join(".env");
    until(|| brought.exists().then_some(())).await;
    yard.home.background.settled().await;
    assert_eq!(text(&brought), "NAME=theirs\n");
    assert_eq!(text(&yard.tree.join("local.json")), "mine\n");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn again_a_setup_is_stopped_with_all_it_started_as_althar_stops() {
    let yard = Yard::new();
    let line = "sleep 600 & echo $! > child; echo $$ > own; wait";
    yard.recorded(&[], &[line], &[]);
    let launch = yard.launch().await;
    let asked = launch.setups.install_for_lead(TASK, None);
    let stops = async {
        let started = (yard.pid("own").await, yard.pid("child").await);
        launch.scope.close().await;
        started
    };
    let (asked, (own, child)) = tokio::join!(asked, stops);
    asked.unwrap_err();
    assert!(!crate::yard::runs(own) && !crate::yard::runs(child));
}
