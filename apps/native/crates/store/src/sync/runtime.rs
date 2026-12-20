//! What the driver runs on, which the client gives it: its clock, and where its tasks run. The app gives it its own
//! executor and timers; a test, a clock it steps and an executor it runs to a stop (testing/runtime.rs).

use std::rc::Rc;

use futures_lite::future::BoxedLocal;

/// The time, and waits on it.
pub trait Clock {
    /// Now, in milliseconds.
    fn now(&self) -> u64;
    /// Done once so many milliseconds have passed; at once for none.
    fn sleep(&self, ms: u64) -> BoxedLocal<()>;
}

/// Where the driver's tasks run: on the client's own thread, each to its end. A task given isn't run before `spawn`
/// returns.
pub trait Spawn {
    fn spawn(&self, task: BoxedLocal<()>);
}

/// The clock and the executor, together.
#[derive(Clone)]
pub struct Runtime {
    pub clock: Rc<dyn Clock>,
    pub spawn: Rc<dyn Spawn>,
}
