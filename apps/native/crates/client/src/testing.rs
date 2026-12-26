//! What the tests of a window's view models stand on, beside the store's own (`althar_store::testing`): a workspace's
//! calls answered as the test says ([`FakeCalls`]), each by its name, its payload and answer as JSON, at once or when
//! the test lets it ([`FakeCalls::hold`]), and every call made, kept for the test to read.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use althar_contract::{ApiError, Call, ConnectionInfo, ErrorCode, Lane};
use futures_lite::future::{BoxedLocal, FutureExt};
use serde::Serialize;
use serde_json::Value;

use crate::api::{CallPort, Calls};
use crate::connected::Answers;
use crate::errors::Failed;

/// A call the fake was made, as it was given.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub tag: String,
    pub payload: Value,
    pub lane: Lane,
}

type Answering = Rc<dyn Fn(&Value) -> Result<Value, Failed>>;

#[derive(Default)]
struct Inner {
    answers: HashMap<String, Answering>,
    /// Calls held until the test lets them answer, by name, each in the order it was made.
    held: HashMap<String, VecDeque<Rc<Slot>>>,
    holding: HashMap<String, bool>,
    made: Vec<Made>,
    info: Option<Arc<ConnectionInfo>>,
    by_key: Option<Answers>,
}

/// A workspace's calls, as a test answers them. Clones are the same.
#[derive(Clone, Default)]
pub struct FakeCalls {
    inner: Rc<RefCell<Inner>>,
}

impl FakeCalls {
    pub fn new() -> FakeCalls {
        FakeCalls::default()
    }

    /// It is another computer's workspace, which said `info` as this window connected.
    pub fn connected(&self, info: ConnectionInfo) {
        self.inner.borrow_mut().info = Some(Arc::new(info));
    }

    /// It takes a permission's answer another way than by its call, as one paired over HTTPS does.
    pub fn answered_by(&self, answers: Answers) {
        self.inner.borrow_mut().by_key = Some(answers);
    }

    /// The calls a view model is given.
    pub fn calls(&self) -> Calls {
        Calls::new(self.clone())
    }

    /// Answers each call of `tag` with what `answer` makes of its payload. A call of a name with no answer fails as
    /// one the workspace doesn't know.
    pub fn answer(&self, tag: &str, answer: impl Fn(&Value) -> Result<Value, Failed> + 'static) {
        self.inner
            .borrow_mut()
            .answers
            .insert(tag.to_owned(), Rc::new(answer));
    }

    /// Answers each call of `C` with `answer`, whatever it is given.
    pub fn answer_with<C: Call>(&self, answer: impl Serialize) {
        let value = serde_json::to_value(answer).expect("an answer writes as JSON");
        self.answer(C::RULES.tag, move |_| Ok(value.clone()));
    }

    /// Answers each call of `tag` with nothing, as a command does.
    pub fn accept(&self, tag: &str) {
        self.answer(tag, |_| Ok(Value::Null));
    }

    /// Refuses each call of `tag` with `code`, as the workspace refuses it.
    pub fn refuse(&self, tag: &str, code: ErrorCode) {
        self.answer(tag, move |_| {
            Err(Failed::of(ApiError::coded(code.clone(), "Refused.")))
        });
    }

    /// From now, holds each call of `tag` until the test lets it answer (`let_go`), as a slow read is.
    pub fn hold(&self, tag: &str) {
        self.inner.borrow_mut().holding.insert(tag.to_owned(), true);
    }

    /// Lets the earliest call of `tag` held answer, as its answer says; whether one was held.
    pub fn let_go(&self, tag: &str) -> bool {
        let slot = {
            let mut inner = self.inner.borrow_mut();
            inner.held.get_mut(tag).and_then(VecDeque::pop_front)
        };
        let Some(slot) = slot else { return false };
        let answer = self.answering(tag);
        slot.fill(answer(&slot.payload));
        true
    }

    /// Lets the latest call of `tag` held answer, as its answer says, before the earlier ones: one that arrives late is
    /// the one let go after it; whether one was held.
    pub fn let_go_last(&self, tag: &str) -> bool {
        let slot = {
            let mut inner = self.inner.borrow_mut();
            inner.held.get_mut(tag).and_then(VecDeque::pop_back)
        };
        let Some(slot) = slot else { return false };
        let answer = self.answering(tag);
        slot.fill(answer(&slot.payload));
        true
    }

    /// Lets the earliest call of `tag` held fail as one that got no answer.
    pub fn lose(&self, tag: &str) -> bool {
        let slot = {
            let mut inner = self.inner.borrow_mut();
            inner.held.get_mut(tag).and_then(VecDeque::pop_front)
        };
        let Some(slot) = slot else { return false };
        slot.fill(Err(Failed::of(ApiError::connection_closed())));
        true
    }

    /// How many calls of `tag` are held.
    pub fn held(&self, tag: &str) -> usize {
        self.inner.borrow().held.get(tag).map_or(0, VecDeque::len)
    }

    /// Every call made, in order.
    pub fn made(&self) -> Vec<Made> {
        self.inner.borrow().made.clone()
    }

    /// The calls of `tag` made, each's payload.
    pub fn made_of(&self, tag: &str) -> Vec<Value> {
        self.inner
            .borrow()
            .made
            .iter()
            .filter(|made| made.tag == tag)
            .map(|made| made.payload.clone())
            .collect()
    }

    fn answering(&self, tag: &str) -> Answering {
        self.inner
            .borrow()
            .answers
            .get(tag)
            .cloned()
            .unwrap_or_else(|| {
                let tag = tag.to_owned();
                Rc::new(move |_| {
                    Err(Failed::of(ApiError::request_failed(format!(
                        "the fake has no answer for {tag}"
                    ))))
                })
            })
    }
}

impl CallPort for FakeCalls {
    fn client(&self) -> Option<althar_contract::Client> {
        None
    }

    fn info(&self) -> Option<Arc<ConnectionInfo>> {
        self.inner.borrow().info.clone()
    }

    fn answers(&self) -> Option<Answers> {
        self.inner.borrow().by_key.clone()
    }

    fn request(
        &self,
        tag: &'static str,
        payload: Value,
        lane: Lane,
    ) -> BoxedLocal<Result<Value, Failed>> {
        let holding = {
            let mut inner = self.inner.borrow_mut();
            inner.made.push(Made {
                tag: tag.to_owned(),
                payload: payload.clone(),
                lane,
            });
            inner.holding.get(tag).copied().unwrap_or(false)
        };
        if holding {
            let slot = Rc::new(Slot {
                payload,
                answer: RefCell::new(None),
                waker: RefCell::new(None),
            });
            self.inner
                .borrow_mut()
                .held
                .entry(tag.to_owned())
                .or_default()
                .push_back(slot.clone());
            return Waiting(slot).boxed_local();
        }
        let answer = self.answering(tag);
        let answered = answer(&payload);
        async move { answered }.boxed_local()
    }
}

/// A call held, and its answer once the test lets it.
struct Slot {
    payload: Value,
    answer: RefCell<Option<Result<Value, Failed>>>,
    waker: RefCell<Option<Waker>>,
}

impl Slot {
    fn fill(&self, answer: Result<Value, Failed>) {
        *self.answer.borrow_mut() = Some(answer);
        if let Some(waker) = self.waker.borrow_mut().take() {
            waker.wake();
        }
    }
}

struct Waiting(Rc<Slot>);

impl Future for Waiting {
    type Output = Result<Value, Failed>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        if let Some(answer) = self.0.answer.borrow_mut().take() {
            return Poll::Ready(answer);
        }
        *self.0.waker.borrow_mut() = Some(context.waker().clone());
        Poll::Pending
    }
}
