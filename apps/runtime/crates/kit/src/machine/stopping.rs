//! How Althar stops processes it doesn't run itself (kit/machine/stopping.ts): what its agents left running in the
//! background, and what settled work left. Claude Code runs a background command in a shell that leads a process group
//! of its own; stopping the command ends that shell, and what the shell started, a dev server, Storybook or
//! `vp preview`, runs on under launchd in the shell's old group. So each process is stopped with the group it leads:
//! asked to stop, then killed, and only while it is still the one that was listed. On Windows, which has no groups and nothing to ask with from outside, each is killed.

use std::time::Duration;

use tokio::time::Instant;

use super::reader::{Listing, start_of};

/// How long a process asked to stop has before it is killed.
pub const GRACE: Duration = Duration::from_secs(3);

/// How long a kill is given.
const KILLED: Duration = Duration::from_secs(1);

/// How often the stop looks whether they have gone.
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// A process as it was seen: its pid, and when it started, as a later process given its pid is none of what is stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub pid: u32,
    /// In a listing's units; none where it couldn't be read, and its pid alone tells it.
    pub started: Option<u64>,
}

impl Seen {
    /// The process with this pid now.
    pub fn now(pid: u32) -> Self {
        let started = start_of(pid);
        Self { pid, started }
    }

    /// The process with this pid in a listing.
    pub fn in_listing(listing: &Listing, pid: u32) -> Self {
        let started = (listing.processes.get(&pid)).and_then(|listed| listed.started);
        Self { pid, started }
    }

    /// Whether its pid is still its own: one that has gone keeps its group's, which no later process is given while any of
    /// the group runs.
    fn is_still(self) -> bool {
        match (self.started, start_of(self.pid)) {
            (Some(was), Some(now)) => was == now,
            _ => true,
        }
    }

    fn signal(self, kill: bool) {
        if self.is_still() {
            platform::signal(self.pid, kill);
        }
    }

    fn runs(self) -> bool {
        platform::alive(self.pid) && self.is_still()
    }
}

/// Stops processes: each, and the group it leads, asked to stop (TERM), then those still running killed once `grace`
/// is up. Those that outlived that. The waits are in real time: they are about the computer's processes.
pub async fn stop_processes(seen: &[Seen], grace: Duration) -> Vec<u32> {
    if seen.is_empty() {
        return Vec::new();
    }
    for one in seen {
        one.signal(false);
    }
    let asked = survivors(seen, grace).await;
    for one in &asked {
        one.signal(true);
    }
    let outlived = survivors(&asked, KILLED).await;
    outlived.into_iter().map(|one| one.pid).collect()
}

/// Waits for each to end, up to `limit`; those still running.
async fn survivors(seen: &[Seen], limit: Duration) -> Vec<Seen> {
    let until = Instant::now() + limit;
    let mut left: Vec<Seen> = (seen.iter().copied()).filter(|one| one.runs()).collect();
    while !left.is_empty() && Instant::now() < until {
        tokio::time::sleep(LOOK_EVERY).await;
        left.retain(|one| one.runs());
    }
    left
}

#[cfg(unix)]
mod platform {
    use crate::machine::os::unix::{group_alive, process_alive, signal_group, signal_process};

    /// Whether a process runs, or the group it led does: a shell's group outlives it.
    pub(super) fn alive(pid: u32) -> bool {
        process_alive(pid) || group_alive(pid)
    }

    /// Sends a process, and the group it leads where it leads one, TERM or KILL; one gone already is fine.
    pub(super) fn signal(pid: u32, kill: bool) {
        let signal = if kill { libc::SIGKILL } else { libc::SIGTERM };
        signal_group(pid, signal);
        signal_process(pid, signal);
    }
}

#[cfg(windows)]
mod platform {
    use crate::machine::os::windows::{process_alive, terminate_pid};

    pub(super) fn alive(pid: u32) -> bool {
        process_alive(pid)
    }

    /// Kills it, asked or not: Windows can't ask a process to stop from outside.
    pub(super) fn signal(pid: u32, _kill: bool) {
        terminate_pid(pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn has_nothing_to_stop_for_no_processes() {
        assert!(stop_processes(&[], GRACE).await.is_empty());
    }
}
