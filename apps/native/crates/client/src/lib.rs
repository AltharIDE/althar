//! What the app knows of the workspaces it is connected to (docs/plans/native.md, "The data layer"), with no GPUI, so
//! the window and the shell's own parts (the tray's counts, notifications, menus) read the same stores:
//!
//! - [`Workspaces`]: every workspace the app is connected to, by its id, each with how its connection stands
//!   ([`Standing`]) and, once opened, its store ([`Workspace`]). This computer's is one of them ([`HERE`]); a workspace
//!   elsewhere is another, with a connection of its own.
//! - [`Workspace`]: one workspace's store, kept current by the store's driver ([`Synced`]), and where its commands go
//!   ([`Sender`]), reached only through a press ([`Press`]).
//! - [`calls`]: the store's calls and a workspace's commands over the API's client on a workspace's connection
//!   ([`Connected`]), which is swapped as that connection is made again.
//! - [`errors`]: what a client says of a refusal, by its code, in the person's language ([`Failed`]).
//! - [`api`]: any call a screen makes beside the store's own ([`Calls`]); [`reads`]: what it reads beside the store,
//!   each by its key, kept current by the feed ([`Reads`]); [`pressing`]: a press on what isn't the store's
//!   ([`Presses`]).
//! - [`computer`]: tasks' use of this computer, a port the shell answers.
//! - [`dictation`]: dictation on this computer, a port the shell answers.
//!
//! Data flows one way: the workspace's feed moves the store, the store says it moved, whoever reads it reads its
//! selectors; a press goes back through the store, which shows it at once and holds it until the change that names
//! its command arrives.

pub mod api;
pub mod calls;
pub mod code_words;
pub mod computer;
pub mod connected;
pub mod dictation;
pub mod elsewhere;
pub mod errors;
pub mod kept;
pub mod limits;
pub mod live;
pub mod press;
pub mod pressing;
pub mod reads;
#[cfg(feature = "testing")]
pub mod testing;
pub mod workspace;
pub mod workspaces;

pub use api::{CallPort, Calls, can_call, goal_set_by, sets_goals};
pub use calls::{Commands, ContractCalls};
pub use code_words::code_words;
pub use connected::Connected;
pub use errors::{Failed, error_words, refusal_of};
pub use live::{Hearing, LiveLane};
pub use press::{Press, command_id, new_project_id};
pub use pressing::{PressOrder, Pressed, Presses};
pub use reads::{Read, ReadKey, Reads};
pub use workspace::{Listener, Sender, Synced, Workspace};
pub use workspaces::{HERE, NotMoved, Standing, Stop, Workspaces};
