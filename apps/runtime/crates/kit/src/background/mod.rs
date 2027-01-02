//! Background work by name, and what it is made of (packages/runtime/src/kit/background): the registry every loop and
//! fork starts through, the queues and listeners that wake loops where it sees them, the scope work runs in, one-at-a-time
//! locks by key, the lag watchdog, and what a launch waits for.

mod keyed_lock;
mod lag;
mod latch;
mod listeners;
mod queue;
mod registry;
mod scope;
mod startup;
mod tries;
mod until;

pub use keyed_lock::KeyedLock;
pub use lag::{
    LATE, Lag, LagOptions, ReadLag, SAMPLE, SLOW_CALL, lag_logged, lag_of, slow_call, watch_lag,
};
pub use latch::Latch;
pub use listeners::{Listeners, Listening};
pub use queue::{Closed, Queue};
pub use registry::{
    Background, Exit, FINISHES_WITHIN, First, Late, Loop, Outcome, TickError, Work, WorkInfo,
    contained, panic_said,
};
pub use scope::{Over, Scope};
pub use startup::{AfterOpen, Opener, after_open, startup};
pub use tries::Tries;
pub use until::{SLEPT_THROUGH, Waited};
