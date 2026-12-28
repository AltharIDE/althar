//! How Althar stops processes it doesn't run itself (kit/machine/stopping.ts): what its agents left running in the
//! background, and what settled work left. Claude Code runs a background command in a shell that leads a process group
//! of its own; stopping the command ends that shell, and what the shell started, a dev server, Storybook or
//! `vp preview`, runs on under launchd in the shell's old group. So each process is stopped with the group it leads:
//! asked to stop, then killed. On Windows, which has no groups and nothing to ask with from outside, each is killed.

use std::time::Duration;

use tokio::time::Instant;

/// How long a process asked to stop has before it is killed.
pub const GRACE: Duration = Duration::from_secs(3);

/// How long a kill is given.
const KILLED: Duration = Duration::from_secs(1);

/// How often the stop looks whether they have gone.
const LOOK_EVERY: Duration = Duration::from_millis(50);

/// Stops processes: each, and the group it leads, asked to stop (TERM), then those still running killed once `grace`
/// is up. Those that outlived that. The waits are in real time: they are about the computer's processes.
pub async fn stop_processes(pids: &[u32], grace: Duration) -> Vec<u32> {
    if pids.is_empty() {
        return Vec::new();
    }
    for &pid in pids {
        platform::signal(pid, false);
    }
    let asked = survivors(pids, grace).await;
    for &pid in &asked {
        platform::signal(pid, true);
    }
    survivors(&asked, KILLED).await
}

/// Waits for each to end, up to `limit`; those still running.
async fn survivors(pids: &[u32], limit: Duration) -> Vec<u32> {
    let until = Instant::now() + limit;
    let mut left: Vec<u32> = pids
        .iter()
        .copied()
        .filter(|&pid| platform::alive(pid))
        .collect();
    while !left.is_empty() && Instant::now() < until {
        tokio::time::sleep(LOOK_EVERY).await;
        left.retain(|&pid| platform::alive(pid));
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
