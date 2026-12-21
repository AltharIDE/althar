//! What a workspace says needs the person, heard on this computer while a window on it is open (Electron's
//! apps/desktop/tests/main/workspaces/workspaceAttention.test.ts): through one connection of its own, closed with its last
//! window, and taken out of the count where it drops. The workspace's end is played here.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use althar_client::elsewhere::attention::{
    AttentionPort, Heard, HomeAttentionEvents, WorkspaceAttention,
};
use althar_client::elsewhere::cancel::Cancel;
use althar_contract::HeardAttention;
use althar_store::testing::TestRuntime;
use futures_lite::Stream;
use futures_lite::future::BoxedLocal;
use serde_json::json;

fn said(value: serde_json::Value) -> HeardAttention {
    serde_json::from_value(value).unwrap()
}

/// What a workspace says over a connection: what the test gives it, until it fails or is dropped.
#[derive(Default)]
struct Line {
    queue: VecDeque<Result<HeardAttention, String>>,
    waker: Option<Waker>,
    closed: bool,
}

struct Said(Rc<RefCell<Line>>);

impl Stream for Said {
    type Item = Result<HeardAttention, String>;

    fn poll_next(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let mut line = self.0.borrow_mut();
        match line.queue.pop_front() {
            Some(next) => Poll::Ready(Some(next)),
            None => {
                line.waker = Some(context.waker().clone());
                Poll::Pending
            }
        }
    }
}

impl Drop for Said {
    fn drop(&mut self) {
        self.0.borrow_mut().closed = true;
    }
}

/// A workspace saying what the test gives it over each connection opened to it.
/// An opening held until the test lets it go.
#[derive(Default)]
struct Hold {
    released: Cell<bool>,
    waker: RefCell<Option<Waker>>,
}

#[derive(Default)]
struct There {
    opened: Cell<usize>,
    lines: RefCell<Vec<Rc<RefCell<Line>>>>,
    /// Refuses to open, with these words.
    refuse: RefCell<Option<String>>,
    /// Holds the opening until the test lets it go.
    hold: RefCell<Option<Rc<Hold>>>,
}

impl There {
    fn say(&self, event: HeardAttention) {
        for line in self.lines.borrow().iter() {
            let mut line = line.borrow_mut();
            line.queue.push_back(Ok(event.clone()));
            if let Some(waker) = line.waker.take() {
                waker.wake();
            }
        }
    }
}

impl AttentionPort for There {
    fn open(&self, _workspace_id: &str, _cancel: Cancel) -> BoxedLocal<Result<Heard, String>> {
        self.opened.set(self.opened.get() + 1);
        if let Some(reason) = self.refuse.borrow().clone() {
            return Box::pin(async move { Err(reason) });
        }
        let line = Rc::new(RefCell::new(Line::default()));
        self.lines.borrow_mut().push(line.clone());
        let hold = self.hold.borrow().clone();
        Box::pin(async move {
            if let Some(hold) = hold {
                std::future::poll_fn(|context| {
                    if hold.released.get() {
                        return Poll::Ready(());
                    }
                    *hold.waker.borrow_mut() = Some(context.waker().clone());
                    Poll::Pending
                })
                .await;
            }
            Ok(Box::pin(Said(line)) as Heard)
        })
    }
}

#[derive(Default)]
struct Told {
    heard: RefCell<Vec<(String, HeardAttention)>>,
    gone: RefCell<Vec<String>>,
    failed: RefCell<Vec<String>>,
}

impl HomeAttentionEvents for Told {
    fn heard(&self, workspace_id: &str, event: &HeardAttention) {
        self.heard
            .borrow_mut()
            .push((workspace_id.to_owned(), event.clone()));
    }
    fn gone(&self, workspace_id: &str) {
        self.gone.borrow_mut().push(workspace_id.to_owned());
    }
    fn failed(&self, workspace_id: &str, _reason: &str) {
        self.failed.borrow_mut().push(workspace_id.to_owned());
    }
}

fn setup() -> (TestRuntime, Rc<There>, Rc<Told>, Rc<WorkspaceAttention>) {
    let runtime = TestRuntime::new();
    let there = Rc::new(There::default());
    let at = Rc::new(Told::default());
    let attention = WorkspaceAttention::new(there.clone(), at.clone(), runtime.runtime());
    (runtime, there, at, attention)
}

#[test]
fn is_heard_through_one_connection_a_workspace_however_many_of_its_windows_connect_and_stops_with_its_last_window()
 {
    let (runtime, there, at, attention) = setup();
    attention.watch("home_1");
    attention.watch("home_1");
    let nudge = said(json!({
        "_tag": "Nudge", "kind": "call", "key": "k", "title": "kestrel",
        "body": "Codex asks to run tests", "threadId": "thr_1",
    }));
    runtime.run();
    there.say(said(json!({ "_tag": "Waiting", "count": 2 })));
    there.say(nudge.clone());
    runtime.run();
    assert_eq!(
        *at.heard.borrow(),
        vec![
            (
                "home_1".to_owned(),
                said(json!({ "_tag": "Waiting", "count": 2 }))
            ),
            ("home_1".to_owned(), nudge),
        ]
    );
    assert_eq!(there.opened.get(), 1);
    // Its last window closes: it isn't heard, and what it said waits is taken out of the count.
    attention.forget("home_1");
    runtime.run();
    assert_eq!(*at.gone.borrow(), vec!["home_1"]);
    assert!(there.lines.borrow()[0].borrow().closed);
    there.say(said(json!({ "_tag": "Waiting", "count": 5 })));
    attention.forget("home_1");
    runtime.run();
    assert_eq!(*at.gone.borrow(), vec!["home_1"]);
    assert_eq!(at.heard.borrow().len(), 2);
    // A window on it again: heard again, on a new connection.
    attention.watch("home_1");
    runtime.run();
    assert_eq!(there.opened.get(), 2);
}

#[test]
fn takes_a_workspace_that_cant_be_reached_out_of_the_count_and_hears_it_again_once_a_window_on_it_connects()
 {
    let (runtime, there, at, attention) = setup();
    *there.refuse.borrow_mut() = Some("No window is connected to this workspace.".into());
    attention.watch("home_2");
    runtime.run();
    assert_eq!(*at.failed.borrow(), vec!["home_2"]);
    assert_eq!(*at.gone.borrow(), vec!["home_2"]);
    attention.watch("home_2");
    runtime.run();
    assert_eq!(there.opened.get(), 2);
    attention.stop();
}

#[test]
fn closes_a_connection_that_opens_after_its_workspace_was_forgotten() {
    let (runtime, there, at, attention) = setup();
    let hold = Rc::new(Hold::default());
    *there.hold.borrow_mut() = Some(hold.clone());
    attention.watch("home_3");
    runtime.run();
    attention.forget("home_3");
    // It opens now.
    hold.released.set(true);
    hold.waker
        .borrow_mut()
        .take()
        .expect("the opening waits")
        .wake();
    runtime.run();
    assert!(there.lines.borrow()[0].borrow().closed);
    assert!(at.heard.borrow().is_empty());
}
