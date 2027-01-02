//! A tree on Unix: the process group its root leads, in a session of its own.

use std::io;
use std::os::fd::OwnedFd;
use std::process::{Child, Command};

use super::{TreeOptions, TreeSignal};
use crate::machine::os::unix::{
    group_alive, lead_session, lower, one_by_one, passes_on, signal_group,
};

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

/// Hands the command a file of this process's as its descriptor 3, for a shell that waits on it, say; this process's own
/// end of it is closed with the command.
pub fn hand_over(command: &mut Command, file: OwnedFd) {
    passes_on(command, file, 3);
}

/// Starts the command leading a session of its own, lowered first where it is background work.
pub(super) fn spawn(command: &mut Command, options: &TreeOptions) -> io::Result<(Child, Reach)> {
    lead_session(command);
    if options.background {
        lower(command);
    }
    #[cfg(target_os = "linux")]
    if let Some(group) = &options.cgroup {
        crate::machine::os::unix::joins(command, group);
    }
    Ok((one_by_one(|| command.spawn())?, Reach))
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::os::fd::{AsRawFd as _, FromRawFd as _};
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    /// The moment a Mac's pipe is open to every program started, held long enough for one to start in it. One that doesn't
    /// wait for its turn holds the pipe as long as it runs; a tree's does, and holds none of it.
    #[test]
    fn one_started_as_a_pipe_is_made_holds_none_of_it() {
        let (half_made, hears) = mpsc::channel();
        let starts = std::thread::spawn(move || {
            hears.recv().unwrap();
            let mut command = Command::new("/bin/sleep");
            command.arg("60");
            spawn(&mut command, &TreeOptions::default()).unwrap().0
        });
        let (mut unwaited, read, write) = one_by_one(|| {
            let mut ends = [0; 2];
            // SAFETY: pipe writes the two descriptors, ours alone from here.
            assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0);
            half_made.send(()).unwrap();
            let unwaited = Command::new("/bin/sleep").arg("60").spawn().unwrap();
            std::thread::sleep(Duration::from_millis(500));
            let [read, write] = ends.map(|end| {
                // SAFETY: a descriptor just made, ours, and owned once.
                unsafe { OwnedFd::from_raw_fd(end) }
            });
            for end in [&read, &write] {
                rustix::io::fcntl_setfd(end, rustix::io::FdFlags::CLOEXEC).unwrap();
            }
            (unwaited, read, write)
        });
        let mut started = starts.join().unwrap();
        drop(write);
        let ends_within = |milliseconds| {
            let mut ends = libc::pollfd {
                fd: read.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one live pollfd, of a descriptor held open.
            unsafe { libc::poll(&raw mut ends, 1, milliseconds) == 1 }
        };
        let held = !ends_within(300);
        unwaited.kill().unwrap();
        unwaited.wait().unwrap();
        let ended = ends_within(2_000);
        started.kill().unwrap();
        started.wait().unwrap();
        assert!(held, "one started in that moment holds the pipe");
        assert!(ended, "the tree's holds it too");
    }
}
