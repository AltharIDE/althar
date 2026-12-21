//! The screens' models on a store of the fake workspace (althar-store's `testing`): what Home, a board and a
//! conversation show, and a message pressed in the composer, shown at once as on its way, let go as the workspace's own
//! arrives, and taken back where the workspace refuses it, its words given back to the field
//! (`apps/desktop/tests/renderer/data/…` and the composer's send, as the renderer's tests have them).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use althar_client::{Failed, HERE, Sender, Workspace, code_words};
use althar_contract::{ApiError, ErrorCode, ErrorCodeNotFound};
use althar_store::sync::{Driver, GATHER, Options, Pages};
use althar_store::testing::{ChangeOptions, FakeWorkspace, TestRuntime};
use althar_store::wire::CollectionKey;
use althar_window::models::{
    Composer, Row, Rows, Who, board_view, board_wants, home_view, home_wants, task_of_thread,
    thread_view, title_of,
};
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::Value;

fn none() -> ChangeOptions {
    ChangeOptions::default()
}

/// What the fake does with a command it is sent: says the message in its thread, naming the command, or refuses it.
#[derive(Clone)]
struct FakeSender {
    fake: FakeWorkspace,
    refuse: Rc<RefCell<bool>>,
    sent: Rc<RefCell<Vec<(String, Value)>>>,
}

impl Sender for FakeSender {
    fn command(&self, tag: &'static str, payload: Value) -> BoxedLocal<Result<(), Failed>> {
        let me = self.clone();
        async move {
            me.sent.borrow_mut().push((tag.to_owned(), payload.clone()));
            if *me.refuse.borrow() {
                return Err(Failed::of(ApiError::coded(
                    ErrorCode::NotFound(ErrorCodeNotFound::default()),
                    "Not found.",
                )));
            }
            let thread = payload["threadId"].as_str().unwrap_or_default();
            let body = payload["body"].as_str().unwrap_or_default();
            let command = payload["commandId"].as_str().unwrap_or_default();
            me.fake.say(thread, body, ChangeOptions::command(command));
            Ok(())
        }
        .boxed_local()
    }
}

struct Opened {
    fake: FakeWorkspace,
    runtime: TestRuntime,
    workspace: Workspace,
    sender: FakeSender,
    project_id: String,
    task_id: String,
    thread_id: String,
}

fn opened() -> Opened {
    let fake = FakeWorkspace::new();
    let project_id = fake.add_project("Kestrel", none());
    let task_id = fake.add_task(&project_id, "Smaller Althar in memory", none());
    let thread_id = fake.thread_of(&task_id);
    fake.say(&thread_id, "first", none());
    fake.say(&thread_id, "second", none());
    fake.deliver();
    let runtime = TestRuntime::new();
    let options = Options {
        pages: Pages {
            items: Some(100),
            ..Pages::default()
        },
        ..Options::default()
    };
    let driver = runtime.at_once(Driver::open(fake.clone(), runtime.runtime(), options));
    let sender = FakeSender {
        fake: fake.clone(),
        refuse: Rc::default(),
        sent: Rc::default(),
    };
    let workspace = Workspace::new(
        HERE,
        driver,
        sender.clone(),
        althar_client::testing::FakeCalls::new().calls(),
        runtime.runtime(),
    );
    Opened {
        fake,
        runtime,
        workspace,
        sender,
        project_id,
        task_id,
        thread_id,
    }
}

/// Runs the store until it reads nothing and the fake has nothing more to send.
fn idle(opened: &Opened) {
    let mut quiet = 0;
    for _ in 0..2_000 {
        opened.runtime.run();
        let busy = opened.workspace.synced().busy();
        if busy.gathering {
            quiet = 0;
            opened.runtime.adjust(GATHER);
        } else if !busy.reading && opened.fake.drained() {
            quiet += 1;
            if quiet >= 8 {
                return;
            }
        } else {
            quiet = 0;
        }
        opened.runtime.adjust(1);
    }
    panic!("the store never settled");
}

fn hold(opened: &Opened, keys: Vec<CollectionKey>) {
    for key in keys {
        opened.runtime.start(opened.workspace.synced().hold(key));
    }
    idle(opened);
}

fn rows_made(opened: &Opened, made: &mut Rows) -> Arc<Vec<Row>> {
    let synced = opened.workspace.synced();
    let snapshot = synced.snapshot();
    let store = synced.store();
    let thread = store.screens().thread(&opened.thread_id).read(&snapshot);
    let pressed = store.screens().presses_held().read(&snapshot);
    thread_view(&thread, None, &pressed, made).rows
}

fn rows(opened: &Opened) -> Arc<Vec<Row>> {
    rows_made(opened, &mut Rows::default())
}

fn texts(rows: &[Row]) -> Vec<(&str, bool)> {
    rows.iter()
        .map(|row| (row.text.as_str(), row.pending))
        .collect()
}

#[test]
fn home_lists_the_projects_and_their_tasks_once_read() {
    let opened = opened();
    let before = home_view(
        &opened
            .workspace
            .synced()
            .store()
            .screens()
            .home()
            .read(&opened.workspace.synced().snapshot()),
        &opened.workspace.synced().snapshot(),
    );
    assert!(!before.ready, "nothing is read before it is held");
    hold(&opened, home_wants(&opened.workspace.synced().snapshot()));
    // Once the projects are read, each one's open tasks are wanted too.
    hold(&opened, home_wants(&opened.workspace.synced().snapshot()));
    let snapshot = opened.workspace.synced().snapshot();
    let home = opened
        .workspace
        .synced()
        .store()
        .screens()
        .home()
        .read(&snapshot);
    let view = home_view(&home, &snapshot);
    assert!(view.ready);
    assert_eq!(view.projects.len(), 1);
    assert_eq!(view.projects[0].name, "Kestrel");
    assert_eq!(view.projects[0].id, opened.project_id);
}

#[test]
fn a_board_lists_its_open_tasks_by_title() {
    let opened = opened();
    hold(&opened, board_wants(&opened.project_id));
    let snapshot = opened.workspace.synced().snapshot();
    let board = opened
        .workspace
        .synced()
        .store()
        .screens()
        .board(&opened.project_id)
        .read(&snapshot);
    let view = board_view(&opened.project_id, &board, &snapshot);
    assert!(view.ready && !view.missing);
    assert_eq!(view.name.as_deref(), Some("Kestrel"));
    let titles: Vec<&str> = view.open.iter().map(|task| task.title.as_str()).collect();
    assert_eq!(titles, ["Smaller Althar in memory"]);
    assert_eq!(view.open[0].thread_id, opened.thread_id);
}

#[test]
fn a_conversation_shows_its_items_as_text_and_its_title() {
    let opened = opened();
    hold(
        &opened,
        vec![CollectionKey::items(opened.thread_id.clone())],
    );
    let rows = rows(&opened);
    assert_eq!(texts(&rows), [("first", false), ("second", false)]);
    assert!(rows.iter().all(|row| row.who == Who::You));
}

#[test]
fn a_message_shows_at_once_as_on_its_way_then_as_the_workspaces_own() {
    let opened = opened();
    hold(
        &opened,
        vec![CollectionKey::items(opened.thread_id.clone())],
    );
    let snapshot = opened.workspace.synced().snapshot();
    let thread = opened
        .workspace
        .synced()
        .store()
        .screens()
        .thread(&opened.thread_id)
        .read(&snapshot);
    let last = thread_view(&thread, None, &Default::default(), &mut Rows::default()).last_sequence;
    let mut composer = Composer::default();
    composer.insert("  hello  ");
    let (press, body) = composer
        .send(&opened.thread_id, last)
        .expect("something to send");
    assert_eq!(body, "hello");
    assert_eq!(composer.text(), "", "the field empties as it is pressed");
    let sending = opened.workspace.press(press);
    // Shown before anything is sent.
    assert_eq!(
        texts(&rows(&opened)),
        [("first", false), ("second", false), ("hello", true)]
    );
    assert!(opened.sender.sent.borrow().is_empty());
    let sent = opened.runtime.start(sending);
    idle(&opened);
    assert!(sent.is_done());
    assert_eq!(sent.take().map_err(|failed| failed.words()), Ok(()));
    let (tag, payload) = opened.sender.sent.borrow()[0].clone();
    assert_eq!(tag, "Send");
    assert_eq!(payload["body"], "hello");
    assert_eq!(payload["disposition"], "interrupt_and_continue");
    // On its way until the workspace's own message, named by the command, arrives and takes its place.
    assert_eq!(
        texts(&rows(&opened)),
        [("first", false), ("second", false), ("hello", true)]
    );
    opened.fake.deliver();
    idle(&opened);
    assert_eq!(
        texts(&rows(&opened)),
        [("first", false), ("second", false), ("hello", false)]
    );
    assert!(opened.workspace.synced().snapshot().presses.is_empty());
}

#[test]
fn a_message_the_workspace_refuses_is_taken_back_and_its_words_returned() {
    let opened = opened();
    hold(
        &opened,
        vec![CollectionKey::items(opened.thread_id.clone())],
    );
    *opened.sender.refuse.borrow_mut() = true;
    let mut composer = Composer::default();
    composer.insert("hello");
    let (press, body) = composer
        .send(&opened.thread_id, 2.0)
        .expect("something to send");
    let sent = opened.runtime.start(opened.workspace.press(press));
    idle(&opened);
    let failed = sent.take().expect_err("refused");
    assert_eq!(texts(&rows(&opened)), [("first", false), ("second", false)]);
    composer.given_back(&body, &failed.words());
    assert_eq!(composer.text(), "hello");
    // Said by its code, in the person's words, never by the workspace's message.
    let said = code_words(&ErrorCode::NotFound(ErrorCodeNotFound::default()));
    assert_eq!(composer.failed(), said.as_deref());
    assert_ne!(composer.failed(), Some("Not found."));
}

#[test]
fn a_message_given_back_goes_after_what_was_written_since() {
    // The renderer's `withQueued`: a blank field takes it as it was; else it follows, a blank line between.
    let mut composer = Composer::default();
    composer.given_back("hello", "Althar’s runtime didn’t answer.");
    assert_eq!(composer.text(), "hello");
    let mut composer = Composer::default();
    composer.insert("and then  \n");
    composer.given_back("hello", "why");
    assert_eq!(composer.text(), "and then\n\nhello");
    assert_eq!(composer.failed(), Some("why"));
    // Writing again clears why.
    composer.insert("!");
    assert_eq!(composer.failed(), None);
}

#[test]
fn nothing_written_sends_nothing() {
    let mut composer = Composer::default();
    composer.insert("   \n ");
    assert!(composer.send("thr_1", 0.0).is_none());
}

#[test]
fn each_row_is_made_once_while_its_item_is_the_same() {
    let opened = opened();
    hold(
        &opened,
        vec![CollectionKey::items(opened.thread_id.clone())],
    );
    let mut made = Rows::default();
    let before = rows_made(&opened, &mut made);
    opened.fake.say(&opened.thread_id, "third", none());
    opened.fake.deliver();
    idle(&opened);
    let after = rows_made(&opened, &mut made);
    assert_eq!(
        texts(&after),
        [("first", false), ("second", false), ("third", false)]
    );
    // The rows of the items that didn't change are the very ones made before.
    assert!(Arc::ptr_eq(&before[0], &after[0]));
    assert!(Arc::ptr_eq(&before[1], &after[1]));
}

#[test]
fn a_conversations_title_is_its_tasks_from_its_card() {
    let opened = opened();
    hold(&opened, board_wants(&opened.project_id));
    let snapshot = opened.workspace.synced().snapshot();
    let task = task_of_thread(&opened.thread_id, &snapshot.cards);
    assert_eq!(task.as_deref(), Some(opened.task_id.as_str()));
    let cards = opened
        .workspace
        .synced()
        .store()
        .screens()
        .cards_by_id(std::slice::from_ref(&opened.task_id))
        .read(&snapshot);
    let title = cards[0].as_deref().and_then(title_of);
    assert_eq!(title.as_deref(), Some("Smaller Althar in memory"));
    // Read again with nothing moved, the selector gives the very same: a screen makes nothing again.
    let again = opened
        .workspace
        .synced()
        .store()
        .screens()
        .cards_by_id(std::slice::from_ref(&opened.task_id))
        .read(&opened.workspace.synced().snapshot());
    assert!(Arc::ptr_eq(&cards, &again));
}
