//! What the view models' tests stand on: a workspace in small (the store's `FakeWorkspace`, its calls answered as each
//! test says by `FakeCalls`), on a runtime the test steps, and a scope that counts how often its view was told.

#![allow(dead_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use althar_client::testing::FakeCalls;
use althar_client::{Failed, HERE, Sender, Workspace};
use althar_store::sync::{Driver, Options};
use althar_store::testing::{FakeWorkspace, TestRuntime};
use althar_window::model::Scope;
use futures_lite::future::{BoxedLocal, FutureExt};
use serde_json::Value;

/// A workspace's commands sent through the fake calls, as the store's presses send them.
#[derive(Clone)]
pub struct ThroughCalls(pub FakeCalls);

impl Sender for ThroughCalls {
    fn command(&self, tag: &'static str, payload: Value) -> BoxedLocal<Result<(), Failed>> {
        use althar_client::CallPort;
        let calls = self.0.clone();
        async move {
            calls
                .request(tag, payload, althar_contract::Lane::Immediate)
                .await
                .map(|_| ())
        }
        .boxed_local()
    }
}

/// A workspace opened on the fake, its calls answered by `calls`.
pub struct Opened {
    pub fake: FakeWorkspace,
    pub calls: FakeCalls,
    pub runtime: TestRuntime,
    pub workspace: Rc<Workspace>,
    pub scope: Scope,
    /// How many times a model on `scope` told its view it changed.
    pub told: Rc<Cell<u64>>,
}

pub fn opened() -> Opened {
    opened_on(FakeWorkspace::new())
}

pub fn opened_on(fake: FakeWorkspace) -> Opened {
    opened_as(HERE, fake)
}

/// The workspace `id`, as one of several an app has open.
pub fn opened_as(id: &str, fake: FakeWorkspace) -> Opened {
    let calls = FakeCalls::new();
    let runtime = TestRuntime::new();
    let driver = runtime.at_once(Driver::open(
        fake.clone(),
        runtime.runtime(),
        Options::default(),
    ));
    let workspace = Rc::new(Workspace::new(
        id,
        driver,
        ThroughCalls(calls.clone()),
        calls.calls(),
        runtime.runtime(),
    ));
    let (scope, told) = Scope::counted(runtime.runtime());
    Opened {
        fake,
        calls,
        runtime,
        workspace,
        scope,
        told,
    }
}

/// What a test notes as it goes.
pub type Log = Rc<RefCell<Vec<String>>>;
