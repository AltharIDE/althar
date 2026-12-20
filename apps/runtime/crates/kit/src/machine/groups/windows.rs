//! A tree on Windows: a Job Object of its own that kills everything in it once nothing holds it, as the keeper's job
//! did (keeper.ts's `Run`): the command started suspended, with a hidden console of its own, put in its job (and, for
//! background work, inside its worker's shared job first) before it runs a single instruction, then let run.

use std::io;
use std::os::windows::io::AsRawHandle as _;
use std::os::windows::process::CommandExt as _;
use std::process::{Child, Command};

use windows_sys::Win32::System::Threading::{CREATE_NEW_CONSOLE, CREATE_SUSPENDED};

use super::{TreeOptions, TreeSignal, owner_of};
use crate::machine::os::windows::{
    HIDDEN, Job, lower, process_alive, resume, terminate, terminate_pid,
};

/// What reaches a tree: its job, or, for one an earlier launch recorded, its root alone.
pub(super) enum Reach {
    Job {
        job: Job,
        /// The worker's shared job it is weighed in, held while the tree is.
        _owner: Option<Job>,
    },
    Recorded,
}

impl Reach {
    pub(super) fn recorded(_pid: u32) -> Self {
        Self::Recorded
    }

    /// Whether anything of the tree runs: a process of its job, or its root.
    pub(super) fn alive(&self, pid: u32) -> bool {
        match self {
            Self::Job { job, .. } => job.active() > 0,
            Self::Recorded => process_alive(pid),
        }
    }

    /// Kills the tree: Windows has no TERM to send from outside, so either signal kills it.
    pub(super) fn signal(&self, pid: u32, _signal: TreeSignal) {
        match self {
            Self::Job { job, .. } => job.terminate(),
            Self::Recorded => terminate_pid(pid),
        }
    }
}

/// Starts the command suspended in a job of its own, with a hidden console of its own, then lets it run.
pub(super) fn spawn(command: &mut Command, options: &TreeOptions) -> io::Result<(Child, Reach)> {
    // A console of its own, created hidden, for everything it starts to share: a process with none, as under
    // CREATE_NO_WINDOW, would have each console program it starts open a window, unless that program asked to be hidden.
    command
        .creation_flags(CREATE_SUSPENDED | CREATE_NEW_CONSOLE)
        .show_window(HIDDEN);
    let job = Job::killing_on_close()?;
    let mut owner = if options.background {
        Job::weighed(owner_of(options))
    } else {
        None
    };
    let mut child = command.spawn()?;
    let grouped = owner
        .as_ref()
        .is_some_and(|owner| owner.assign(child.as_raw_handle()).is_ok());
    if !grouped {
        owner = None;
    }
    if let Err(refused) = job.assign(child.as_raw_handle()) {
        kill(&mut child);
        if !grouped {
            return Err(refused);
        }
        // The worker's job wouldn't take the command's own inside it, and the first child never ran: once more, with
        // only its own job.
        owner = None;
        child = command.spawn()?;
        if let Err(refused) = job.assign(child.as_raw_handle()) {
            kill(&mut child);
            return Err(refused);
        }
    }
    if options.background {
        lower(child.as_raw_handle());
    }
    if let Err(refused) = resume(&child) {
        kill(&mut child);
        return Err(refused);
    }
    Ok((child, Reach::Job { job, _owner: owner }))
}

/// Kills a child that never ran, and reaps it.
fn kill(child: &mut Child) {
    terminate(child.as_raw_handle());
    let _ = child.wait();
}
