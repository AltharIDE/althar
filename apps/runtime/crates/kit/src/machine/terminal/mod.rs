//! A shell in a pseudo-terminal of its own, as node-pty starts one for the TypeScript (workspace/launches/terminals.ts):
//! what it prints, what is typed to it, its size, what runs in front of it, and how it ends.
//!
//! None outlives whoever holds it. Let go of, or where Althar itself is killed, the terminal's end here closes, and the
//! system hangs up the shell and what runs in front of it: SIGHUP on Unix, a console's closing on Windows. So Althar's end
//! is never passed on to what Althar starts, on Linux from the moment it is opened.
//!
//! It is read only as fast as whoever holds it reads: what isn't read yet holds the shell as it prints, and nothing here
//! keeps it.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

use futures_util::future::BoxFuture;
use tokio::io::{AsyncRead, AsyncWrite};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

/// A shell to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Starts {
    /// The program: a path, or a name looked for on the `PATH` it is given.
    pub program: OsString,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
    /// Its whole environment.
    pub env: BTreeMap<OsString, OsString>,
    pub cols: u16,
    pub rows: u16,
}

/// A terminal's size, and what is seen of what runs in it.
pub trait Screen: Send + Sync {
    /// Gives it a new size; one that ended keeps its own.
    fn resize(&self, cols: u16, rows: u16);
    /// The program in front, as the system names it; none where that can't be said, as on Windows
    /// ([`programs_in`]).
    fn front(&self) -> Option<String>;
    /// The shell's own name, where it runs elsewhere and only its terminal knows it.
    fn shell(&self) -> Option<String> {
        None
    }
}

/// How a shell ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exit {
    /// Its exit code; 0 where a signal ended it, as node-pty has it.
    pub code: i64,
    pub signalled: bool,
}

/// The shell's process.
pub trait Shell: Send {
    /// How it ended, once it has.
    fn ended(&mut self) -> BoxFuture<'_, Exit>;
    /// Asks it to go, as a terminal's closing does. Called while the terminal is still held, as it says what runs in front.
    fn hang_up(&mut self);
    /// Once it has ended, and what ran in front as it was asked to go has too: a program may mind no hang-up (`nohup`, a
    /// server that reads its settings again on one), and would go on with no terminal, in a folder that goes.
    fn gone(&mut self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            self.ended().await;
        })
    }
    /// Has it go, and what ran in front as it was asked to.
    fn kill(&mut self);
}

/// A terminal open, with its shell started.
pub struct Terminal {
    pub pid: u32,
    /// What it prints, until nothing holds the terminal any more.
    pub output: Box<dyn AsyncRead + Send + Unpin>,
    /// What is typed to it.
    pub input: Box<dyn AsyncWrite + Send + Unpin>,
    pub screen: Box<dyn Screen>,
    pub shell: Box<dyn Shell>,
}

/// Opens a terminal and starts its shell. It waits on the computer, and must be called within a tokio runtime.
pub fn open(starts: &Starts) -> io::Result<Terminal> {
    platform::open(starts)
}

/// The program each of `shells` runs, by its pid, where its terminal can't say (Windows): the last it started that still
/// runs. It waits on the computer. None where the processes can't be read.
pub fn programs_in(shells: &[u32]) -> Option<BTreeMap<u32, String>> {
    let listed = super::reader::named_processes()?;
    Some(programs_of(&listed, shells))
}

/// Whether a terminal here says what runs in front of its shell.
pub const SAYS_FRONT: bool = cfg!(unix);

/// A process as Windows lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub pid: u32,
    pub parent: u32,
    /// When it started, in the system's units; 0 where it won't say.
    pub started: u64,
    pub name: String,
}

/// Of the processes listed, the last each of `shells` started: never what draws its console, nor one that started before
/// it, whose parent's pid it took.
pub fn programs_of(listed: &[Named], shells: &[u32]) -> BTreeMap<u32, String> {
    let draws = |name: &str| {
        let name = name.to_ascii_lowercase();
        name == "conhost.exe" || name == "openconsole.exe"
    };
    let last = |shell: u32| {
        let born = listed.iter().find(|one| one.pid == shell);
        let born = born.map_or(0, |shell| shell.started);
        let its = |one: &&Named| one.parent == shell && one.started >= born && !draws(&one.name);
        let last = listed.iter().filter(its).max_by_key(|one| one.started)?;
        Some((shell, last.name.clone()))
    };
    shells.iter().copied().filter_map(last).collect()
}
