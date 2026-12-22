//! The app's workers as a test has them (`WorkersHost`): each ask is noted, and waits until the test answers it; what
//! the app says of a setup or a sign-in, the test says.

#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::poll_fn;
use std::rc::{Rc, Weak};
use std::task::{Poll, Waker};

use althar_client::elsewhere::model::{
    CheckedAgent, SetupWorkspace, WorkerReachFound, WorkerReleaseState, WorkerSandbox, WorkerSetup,
    WorkerSetupAction, WorkerSignInEvent,
};
use althar_contract::transport::ssh::SshTarget;
use althar_window::shared::computers::worker_host::{HearsSignIn, SignInAct, WorkersHost};
use futures_lite::future::{BoxedLocal, FutureExt};

struct Slot<T> {
    answer: Option<T>,
    waker: Option<Waker>,
}

/// The asks of one kind, answered in the order they were made.
pub struct Asks<T>(RefCell<VecDeque<Rc<RefCell<Slot<T>>>>>);

impl<T> Default for Asks<T> {
    fn default() -> Asks<T> {
        Asks(RefCell::default())
    }
}

impl<T: 'static> Asks<T> {
    pub fn wait(&self) -> BoxedLocal<T> {
        let slot = Rc::new(RefCell::new(Slot {
            answer: None,
            waker: None,
        }));
        self.0.borrow_mut().push_back(slot.clone());
        poll_fn(move |context| {
            let mut slot = slot.borrow_mut();
            match slot.answer.take() {
                Some(answer) => Poll::Ready(answer),
                None => {
                    slot.waker = Some(context.waker().clone());
                    Poll::Pending
                }
            }
        })
        .boxed_local()
    }

    /// Answers the first ask still waiting.
    pub fn give(&self, answer: T) {
        let slot = self
            .0
            .borrow_mut()
            .pop_front()
            .expect("something was asked");
        let waker = {
            let mut slot = slot.borrow_mut();
            slot.answer = Some(answer);
            slot.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

#[derive(Default)]
pub struct FakeWorkers {
    pub release: Asks<Result<WorkerReleaseState, String>>,
    pub set_up: Asks<Result<(), String>>,
    pub agents: Asks<Result<Vec<CheckedAgent>, String>>,
    pub check: Asks<Result<Option<WorkerSandbox>, String>>,
    pub reach: Asks<Result<WorkerReachFound, String>>,
    pub sign_in: Asks<Result<(), String>>,
    /// Every ask, in order, in words.
    pub asked: RefCell<Vec<String>>,
    pub acts: RefCell<Vec<WorkerSetupAction>>,
    pub sign_in_acts: RefCell<Vec<SignInAct>>,
    setup: RefCell<Option<WorkerSetup>>,
    setup_heard: RefCell<Vec<Weak<dyn Fn()>>>,
    sign_in_heard: RefCell<Vec<Weak<HearsSignIn>>>,
}

impl FakeWorkers {
    pub fn new() -> Rc<FakeWorkers> {
        Rc::default()
    }

    /// The app says where the setup stands.
    pub fn tell(&self, setup: Option<WorkerSetup>) {
        *self.setup.borrow_mut() = setup;
        for told in self.setup_heard.borrow().iter().filter_map(Weak::upgrade) {
            told();
        }
    }

    /// The app says a step of the sign-in.
    pub fn say(&self, event: &WorkerSignInEvent) {
        for told in self.sign_in_heard.borrow().iter().filter_map(Weak::upgrade) {
            told(event);
        }
    }

    pub fn last_asked(&self) -> String {
        self.asked.borrow().last().cloned().unwrap_or_default()
    }

    fn note(&self, asked: String) {
        self.asked.borrow_mut().push(asked);
    }
}

impl WorkersHost for FakeWorkers {
    fn release(&self, fresh: bool) -> BoxedLocal<Result<WorkerReleaseState, String>> {
        self.note(format!("release {fresh}"));
        self.release.wait()
    }

    fn setup(&self) -> Option<WorkerSetup> {
        self.setup.borrow().clone()
    }

    fn hear_setup(&self, told: Weak<dyn Fn()>) {
        self.setup_heard.borrow_mut().push(told);
    }

    fn set_up(
        &self,
        target: SshTarget,
        here: bool,
        workspace: SetupWorkspace,
    ) -> BoxedLocal<Result<(), String>> {
        self.note(format!(
            "set up {} {:?} {here} {}",
            target.target, target.port, workspace.id
        ));
        self.set_up.wait()
    }

    fn act(&self, action: WorkerSetupAction) {
        self.acts.borrow_mut().push(action);
    }

    fn agents(&self, ssh: &str) -> BoxedLocal<Result<Vec<CheckedAgent>, String>> {
        self.note(format!("agents {ssh}"));
        self.agents.wait()
    }

    fn check(&self, ssh: &str) -> BoxedLocal<Result<Option<WorkerSandbox>, String>> {
        self.note(format!("check {ssh}"));
        self.check.wait()
    }

    fn reach(
        &self,
        ssh: &str,
        worker_id: &str,
        addresses: &[String],
    ) -> BoxedLocal<Result<WorkerReachFound, String>> {
        self.note(format!("reach {ssh} {worker_id} {}", addresses.join(",")));
        self.reach.wait()
    }

    fn sign_in(&self, ssh: &str, agent: &str, device: bool) -> BoxedLocal<Result<(), String>> {
        let way = if device { "device" } else { "browser" };
        self.note(format!("sign in {ssh} {agent} {way}"));
        self.sign_in.wait()
    }

    fn sign_in_act(&self, act: SignInAct) {
        self.sign_in_acts.borrow_mut().push(act);
    }

    fn hear_sign_in(&self, told: Weak<HearsSignIn>) {
        self.sign_in_heard.borrow_mut().push(told);
    }
}
