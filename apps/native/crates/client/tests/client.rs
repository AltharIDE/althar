//! The client's parts on the store's fake workspace and a clock the tests step (althar-store's `testing`), and on a
//! connection whose workspace is played here: a command tried once more where no answer came, and never where the
//! workspace answered or the workspace is elsewhere; one that never left taken back; a client taken only for the launch
//! running; a workspace's store opened once, however often it is asked, and each change told.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use althar_client::calls::{RETRY_AFTER, retrying};
use althar_client::{
    Commands, Connected, Failed, HERE, Press, Read, ReadKey, Sender, Standing, Workspace,
    Workspaces,
};
use althar_contract::transport::Connection;
use althar_contract::{
    ApiError, Client, Disposition, ErrorCode, ErrorCodeTurnInProgress, Handshake, Lane,
    SendPayload, calls, wire,
};
use althar_store::store::{Edit, Made};
use althar_store::sync::{Driver, GATHER, Options};
use althar_store::testing::{ChangeOptions, FakeWorkspace, TestRuntime};
use althar_store::wire::{CollectionKey, KeptObject, ObjectKind};
use futures_lite::future::{BoxedLocal, FutureExt, block_on};
use serde_json::{Value, json};

/// A client of a workspace that said it was ready, and nothing more: its driver is gone, so a call on it gets no
/// answer, as one on a connection that closed under it.
fn client() -> Client {
    let ready = wire::encode_json(&json!([0])).unwrap();
    let mut frame = (ready.len() as u32).to_be_bytes().to_vec();
    frame.extend(ready);
    let reader = futures_lite::io::Cursor::new(frame);
    let (connection, driver, _) = block_on(Connection::open(
        reader,
        futures_lite::io::sink(),
        Handshake::Trusted,
    ))
    .expect("the workspace said it was ready");
    drop(driver);
    Client::unchecked(connection)
}

fn busy() -> Failed {
    Failed::of(ApiError::coded(
        ErrorCode::TurnInProgress(ErrorCodeTurnInProgress::default()),
        "busy",
    ))
}

/// What a command's send answers.
type Sent = BoxedLocal<Result<(), Failed>>;

/// Sends as `answers` says, one answer a try, counting the tries.
fn sends(answers: Vec<Result<(), Failed>>) -> (Rc<Cell<usize>>, impl Fn(Value) -> Sent + 'static) {
    let tries = Rc::new(Cell::new(0));
    let counted = tries.clone();
    let answers = Rc::new(RefCell::new(answers));
    (tries, move |_payload| {
        counted.set(counted.get() + 1);
        let answer = answers.borrow_mut().remove(0);
        async move { answer }.boxed_local()
    })
}

#[test]
fn a_command_with_no_answer_is_tried_once_more_a_moment_later_on_this_computers_runtime() {
    let runtime = TestRuntime::new();
    let clock = runtime.runtime().clock;
    let (tries, send) = sends(vec![Err(Failed::of(ApiError::connection_closed())), Ok(())]);
    let sent = runtime.start(retrying(clock, true, json!({}), send));
    runtime.run();
    assert_eq!(tries.get(), 1);
    runtime.adjust(RETRY_AFTER - 1);
    assert_eq!(tries.get(), 1, "not before its moment");
    runtime.adjust(1);
    assert_eq!(tries.get(), 2);
    assert!(sent.take().is_ok());
}

#[test]
fn a_command_the_workspace_refused_or_one_elsewhere_is_sent_once() {
    let runtime = TestRuntime::new();
    let (tries, send) = sends(vec![Err(busy())]);
    let sent = runtime.start(retrying(runtime.runtime().clock, true, json!({}), send));
    runtime.adjust(RETRY_AFTER * 2);
    assert_eq!(tries.get(), 1);
    assert!(sent.take().unwrap_err().answered());
    let (tries, send) = sends(vec![Err(Failed::of(ApiError::connection_closed()))]);
    let sent = runtime.start(retrying(runtime.runtime().clock, false, json!({}), send));
    runtime.adjust(RETRY_AFTER * 2);
    assert_eq!(
        tries.get(),
        1,
        "a workspace elsewhere is sent each command once"
    );
    assert!(!sent.take().unwrap_err().answered());
}

#[test]
fn a_command_with_no_connection_open_is_refused_as_never_sent_after_its_second_try() {
    let runtime = TestRuntime::new();
    let commands = Commands {
        connected: Connected::default(),
        clock: runtime.runtime().clock,
        retry: true,
    };
    let sent = runtime.start(commands.command("Send", json!({ "commandId": "cmd_1" })));
    runtime.adjust(RETRY_AFTER);
    let failed = sent.take().expect_err("nothing to send it on");
    assert!(!failed.answered());
    assert!(
        althar_store::wire::Failure::refusal(&failed)
            .unwrap()
            .took_nothing()
    );
}

#[test]
fn a_command_on_a_connection_that_closed_under_it_is_tried_again_on_the_one_open_by_then() {
    let runtime = TestRuntime::new();
    let connected = Connected::default();
    connected.launched(1);
    connected.take(1, client());
    let commands = Commands {
        connected: connected.clone(),
        clock: runtime.runtime().clock,
        retry: true,
    };
    let sent = runtime.start(commands.command("Send", json!({ "commandId": "cmd_1" })));
    runtime.run();
    // The runtime restarted meanwhile: none is open when it is tried again, and it never left this time.
    connected.exited(1);
    runtime.adjust(RETRY_AFTER);
    let failed = sent.take().expect_err("no answer either time");
    assert!(
        althar_store::wire::Failure::refusal(&failed)
            .unwrap()
            .took_nothing()
    );
}

#[test]
fn takes_a_client_only_for_the_launch_running_and_lets_go_only_the_one_that_ended() {
    let connected = Connected::default();
    assert_eq!(connected.take(1, client()), None, "no launch runs");
    connected.launched(1);
    let first = connected.take(1, client()).expect("its launch runs");
    assert!(connected.is_open());
    // A second launch: the first one's client goes, and one opened on the first is never taken again.
    connected.launched(2);
    assert!(!connected.is_open());
    assert_eq!(connected.take(1, client()), None);
    let second = connected.take(2, client()).expect("its launch runs");
    assert!(
        !connected.ended(first),
        "an earlier connection ending lets go of nothing"
    );
    assert!(connected.is_open());
    assert!(connected.ended(second));
    assert!(!connected.is_open());
    connected.take(2, client());
    connected.exited(1);
    assert!(
        connected.is_open(),
        "another launch's end lets go of nothing"
    );
    connected.exited(2);
    assert!(!connected.is_open());
}

#[test]
fn opens_a_workspaces_store_once_and_tells_each_change() {
    let runtime = TestRuntime::new();
    let workspaces = Workspaces::new();
    let told = Rc::new(RefCell::new(Vec::new()));
    let telling = told.clone();
    workspaces.subscribe(move |id| telling.borrow_mut().push(id.to_owned()));
    workspaces.add(HERE, true);
    assert_eq!(
        workspaces.standing(HERE),
        Some(Standing::Opening { stage: None })
    );
    workspaces.set_standing(HERE, Standing::Connected);
    workspaces.set_standing(HERE, Standing::Connected);
    assert_eq!(*told.borrow(), [HERE, HERE], "told once for each change");
    let open = || {
        let workspaces = workspaces.clone();
        let store = runtime.runtime();
        runtime.start(async move { workspaces.open(HERE, store, Options::default()).await })
    };
    let (first, second) = (open(), open());
    assert!(!workspaces.opened("elsewhere"));
    runtime.run();
    assert!(first.take().is_some());
    assert!(second.take().is_none(), "opened once");
    assert!(workspaces.workspace(HERE).is_some());
    let again = open();
    runtime.run();
    assert!(again.take().is_none(), "nor again once open");
    assert_eq!(told.borrow().len(), 3, "and its store opening told");
}

#[test]
fn a_press_that_never_left_is_taken_back() {
    let fake = FakeWorkspace::new();
    let project = fake.add_project("Kestrel", ChangeOptions::default());
    let task = fake.add_task(
        &project,
        "Smaller Althar in memory",
        ChangeOptions::default(),
    );
    let thread = fake.thread_of(&task);
    fake.say(&thread, "first", ChangeOptions::default());
    fake.deliver();
    let runtime = TestRuntime::new();
    let driver = runtime.at_once(Driver::open(
        fake.clone(),
        runtime.runtime(),
        Options::default(),
    ));
    let workspace = Workspace::new(
        HERE,
        driver,
        Commands {
            connected: Connected::default(),
            clock: runtime.runtime().clock,
            retry: true,
        },
        althar_client::testing::FakeCalls::new().calls(),
        runtime.runtime(),
    );
    runtime.start(
        workspace
            .synced()
            .hold(CollectionKey::items(thread.clone())),
    );
    runtime.adjust(GATHER);
    fake.deliver();
    runtime.adjust(GATHER);
    let press = Press::<calls::Send>::new(
        |command_id| SendPayload {
            body: "hello".into(),
            command_id: command_id.to_owned(),
            disposition: Disposition::InterruptAndContinue,
            thread_id: thread.clone(),
            canvas_comments: None,
            comments: None,
            dictated: None,
            files: None,
            images: None,
            extra: Default::default(),
        },
        |command_id| vec![on_its_way(&thread, command_id)],
    );
    let id = press.command_id().to_owned();
    let sent = runtime.start(workspace.press(press));
    let shown = |id: &str| {
        workspace
            .synced()
            .snapshot()
            .items
            .get(&thread)
            .is_some_and(|items| items.contains_key(id))
    };
    assert!(shown(&id), "shown at once");
    runtime.adjust(RETRY_AFTER);
    let failed = sent.take().expect_err("nothing to send it on");
    assert!(!failed.answered());
    assert!(!shown(&id), "taken back: the workspace took nothing");
    assert!(workspace.synced().snapshot().presses.is_empty());
}

fn on_its_way(thread: &str, command_id: &str) -> Edit {
    let made = Arc::new(
        KeptObject::from_json(json!({
            "kind": "item", "id": command_id, "threadId": thread, "at": 0,
            "item": { "id": command_id, "kind": "user_message", "sequence": 9, "agentId": null, "createdAt": "",
                      "content": { "text": "hello", "links": [], "pictures": [], "files": [] }, "input": null },
        }))
        .unwrap(),
    );
    Edit::new(ObjectKind::Item, command_id, move |_| Some(made.clone()))
        .made(Made::As(Arc::new(|_: &KeptObject| false)))
}

#[test]
fn what_failed_while_a_workspace_was_away_is_read_again_once_it_is_back() {
    let runtime = TestRuntime::new();
    let workspaces = Workspaces::new();
    workspaces.add("elsewhere", false);
    let opening = {
        let (workspaces, store) = (workspaces.clone(), runtime.runtime());
        runtime.start(async move {
            workspaces
                .open("elsewhere", store, Options::default())
                .await
        })
    };
    runtime.run();
    let workspace = opening.take().expect("opened");
    let away = Rc::new(Cell::new(true));
    let read = {
        let away = away.clone();
        Read::<u32>::new(ReadKey::new("home"), move |_, _| {
            let answer = match away.get() {
                true => Err(Failed::unsent(althar_contract::ApiError::request_failed(
                    "away",
                ))),
                false => Ok(7),
            };
            async move { answer }.boxed_local()
        })
    };
    workspaces.set_standing("elsewhere", Standing::Reconnecting);
    let told = Rc::new(RefCell::new(Vec::new()));
    let home = {
        let (told, reads) = (told.clone(), workspace.reads().clone());
        let read = read.compared();
        (workspace.reads()).watch(&read, true, move || {
            told.borrow_mut().push(reads.reading_failed())
        })
    };
    runtime.run();
    assert!(home.failed().is_some());
    told.borrow_mut().clear();
    workspace.reads().refetch_failed(Lane::Immediate);
    runtime.run();
    assert_eq!(
        *told.borrow(),
        [true, false],
        "Try again is busy while it is read, and not once it failed as before"
    );
    away.set(false);
    runtime.run();
    assert!(home.failed().is_some(), "nothing reads it again by itself");
    workspaces.set_standing("elsewhere", Standing::Connected);
    runtime.run();
    assert!(home.failed().is_none());
    assert_eq!(home.data().as_deref(), Some(&7));
    // One hidden as the workspace came back is read as it shows.
    away.set(true);
    workspace
        .reads()
        .refetch(&ReadKey::new("home"), Lane::Immediate);
    runtime.run();
    assert!(home.failed().is_some());
    home.set_shown(false);
    away.set(false);
    workspace.reads().refetch_failed(Lane::Immediate);
    runtime.run();
    assert!(home.failed().is_some());
    home.set_shown(true);
    runtime.run();
    assert!(home.failed().is_none());
}
