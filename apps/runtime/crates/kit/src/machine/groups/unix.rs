//! A tree on Unix: the process group its root leads, in a session of its own.

use std::io;
use std::process::{Child, Command};

use super::{TreeOptions, TreeSignal};
use crate::machine::os::unix::{group_alive, lead_session, lower, signal_group};

/// The group a tree's root leads, by its pid: nothing more is held.
pub(super) struct Reach;

impl Reach {
    pub(super) fn recorded(_pid: u32) -> Self {
        Self
    }

    pub(super) fn alive(&self, pid: u32) -> bool {
        group_alive(pid)
    }

    pub(super) fn signal(&self, pid: u32, signal: TreeSignal) {
        let signal = match signal {
            TreeSignal::Term => libc::SIGTERM,
            TreeSignal::Kill => libc::SIGKILL,
        };
        // The group has already gone: fine.
        signal_group(pid, signal);
    }
}

/// Starts the command leading a session of its own, lowered first where it is background work.
pub(super) fn spawn(command: &mut Command, options: &TreeOptions) -> io::Result<(Child, Reach)> {
    lead_session(command);
    if options.background {
        lower(command);
    }
    Ok((command.spawn()?, Reach))
}
