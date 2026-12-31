//! Althar's runtime, hosted by the app as Electron's main hosts it today (docs/plans/native/main.md, 1): started on the
//! Node the app ships, with the environment main gives it, its stdout and stderr kept in runtime.log, started again
//! after a crash (at most three times a minute), and asked to stop as the app quits, then killed if it hasn't after
//! 20 seconds.
//!
//! The two speak over one socket pair, the runtime's end on its fd 3, and nothing else: every frame on it says whose it
//! is ([`frames`]). Connection 0 carries what main and the runtime say over the utility process's parent port
//! ([`ToRuntime`], [`FromRuntime`]); each other is a window's connection to the API, opened with `open-window` and its
//! number, and served as a window ([`Runtime::connect_window`]). A window's connection has no socket or pipe with a
//! name that an agent, running as the same person, could find, take first or reach, and no secret to read: only the
//! app holds the pipe, and Node makes the runtime's end close on exec as it starts, so its children never have it. (The
//! command line's private socket gives only the weaker `socket` role, which a window can't work with.)
//!
//! In the app, each window's connection is a stream of its own ([`Runtime::connect`]), carrying frames as a workspace's
//! socket does, so the API's client reads it as any other: the shell passes each frame between it and the pipe
//! unread.
//!
//! A runtime started again after a crash is the one Electron's main starts: with the options as they are then (read
//! again for each launch), told again what the app last said of how things stand (the first screen drawn, the
//! language, being online, the meter, the account, the command line, the folder for tasks), and with every ask the
//! last one left unanswered answered as gone.
//!
//! The same host on every platform, over two seams. The pipe to the runtime is a socket pair on Unix and, on Windows, a
//! named pipe made for the launch, the runtime's end reaching Node as the C runtime's fd 3 as libuv passes it
//! (`STARTUPINFO`'s `lpReserved2`), which `std::process` can't give, so the shell starts it with `CreateProcessW`
//! itself, that handle and its outputs' alone inheritable ([`launch`]). A window's stream in the app is a socket pair
//! on Unix and a loopback connection of the app's own on Windows ([`stream`]).

mod control;
mod fetching;
pub mod frames;
mod host;
mod launch;
mod log;
pub(crate) mod proxy;
mod restarts;
mod stream;

use std::ffi::OsString;
use std::path::PathBuf;

pub use control::{Answer, FromRuntime, Hidden, Sealed, ToRuntime};
pub use host::{Runtime, Stopped};
pub use launch::{find_bundle, find_node, find_program};
pub use restarts::{AfterExit, RESTARTS_PER_MINUTE};
pub use stream::{Stream, end as end_stream};

/// What a runtime is started with: where Electron's main says today, in the same variables. The app gives the shell a way
/// to make them ([`Runtime::start`]), read again for each launch, as main reads the language, the folder for tasks and
/// the account's flag again for each.
#[derive(Clone, Debug)]
pub struct RuntimeOptions {
    /// The Node it runs on; else `ALTHAR_NODE`, else `node` on the PATH ([`find_node`]).
    pub node: Option<PathBuf>,
    /// Its bundle, `runtime.js`; else found ([`find_bundle`]).
    pub bundle: Option<PathBuf>,
    /// The runtime in Rust, run in the bundle's place (docs/plans/native/runtime.md); else found ([`find_program`]).
    pub program: Option<PathBuf>,
    /// The profile: the store, its secrets, everything Althar keeps.
    pub profile: PathBuf,
    /// Where new tasks' folders go by default, and the folder the person chose instead, if they did.
    pub worktrees: PathBuf,
    pub chosen_worktrees: Option<PathBuf>,
    /// The logs' folder, where runtime.log is kept.
    pub logs: PathBuf,
    /// Where V8's compiled code is kept between launches.
    pub compile_cache: PathBuf,
    pub app_version: String,
    /// The language the app chose, for what the runtime says to the person.
    pub locale: String,
    /// The language and country the person's system says ("en-GB"), which say how a time is written; none where it says
    /// none.
    pub language: Option<String>,
    /// Whether the person's Althar account is on, as its feature flag says.
    pub accounts: bool,
    /// More of the environment, after the rest: the end-to-end tests' fakes, say.
    pub env: Vec<(OsString, OsString)>,
}

/// Who a connection is: a window, or the app's own (`internal`), as main's own client is, for what needs the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Window,
    Internal,
}

/// What happens to the runtime, for the app to hear.
#[derive(Clone, Debug)]
pub enum RuntimeEvent {
    /// A runtime started: a new one after each exit, so each window connects again.
    Started { launch: u32, pid: u32 },
    /// It said something.
    Said(FromRuntime),
    /// It exited, with its code where it gave one, and what follows.
    Exited {
        launch: u32,
        code: Option<i32>,
        next: AfterExit,
    },
}
