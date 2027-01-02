//! What keeps the store current with its workspace: the port a client gives it (`Workspace`), how it reads what screens
//! hold, gathered (`Loader`), and the driver that watches the feed, holds what screens hold and sends presses (`Driver`).
//! Time and tasks are the client's (`Clock`, `Spawn`), so a test steps them.

mod driver;
mod loader;
mod runtime;
mod tasks;
mod workspace;

pub use driver::{AGAIN, Driver, KEEP_AFTER, KEPT_UNHELD, LET_GO, Options};
pub use loader::{Busy, GATHER, Loader, Pages, ReadFailed, ask_of};
pub use runtime::{Clock, Runtime, Spawn};
pub use tasks::{Task, Tasks};
pub use workspace::{
    GetCollectionsInput, ThroughCalls, Watch, WatchFromInput, Workspace, WorkspaceCalls,
    workspace_of,
};
