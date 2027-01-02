//! The computer's processes, read the cheapest way each system has (kit/machine/machine.ts and processReader.ts):
//! every process with its parent, when it started, the CPU time it has used and the memory it holds. On Linux from
//! /proc; on a Mac from libproc, which the TypeScript asked of a small C reader it built at first use; on Windows from a
//! Toolhelp snapshot and each process's times. A process's CPU time counts what the children it has reaped used too,
//! where the system says it (Linux and macOS, `reaped`), so work that started and ended between two readings isn't lost.
//!
//! `started_at` writes when a process started exactly as the TypeScript writes it, so a process record one runtime
//! wrote is recognised by the other: on Linux and macOS whole seconds, as `new Date(ps -o lstart=).toISOString()`
//! gives them (`ps` adds the start after boot, cut to seconds, to the boot time in whole seconds); on Windows to the
//! millisecond, as the keeper's .NET `Process.StartTime` wrote it.
//!
//! Each read blocks this thread for as long as the system takes to answer, a few milliseconds for a listing of
//! hundreds: call it from a thread that may wait, never one that answers the person.

use std::collections::BTreeMap;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as platform;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as platform;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as platform;

#[cfg(target_os = "linux")]
pub use linux::listed_of_stat;

/// A process in a listing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed {
    /// Its parent's pid, as the system says it: Windows keeps a parent's pid after the parent has gone.
    pub parent: u32,
    /// The CPU time it has used so far, in milliseconds, with its reaped children's where the listing says `reaped`.
    pub cpu: u64,
    /// The memory it holds, in bytes: what is resident on Linux, its footprint on a Mac (as Activity Monitor shows it),
    /// its working set on Windows.
    pub memory: u64,
    /// When it started, in the listing's own units (ticks after boot on Linux, microseconds since the epoch on a Mac,
    /// 100 ns since 1601 on Windows), only to tell it from a later process given the same pid; none where it can't be
    /// read.
    pub started: Option<u64>,
}

/// Every process the system lists, by pid.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub processes: BTreeMap<u32, Listed>,
    /// Whether each process's CPU time counts what the children it has reaped used: two listings that differ in it
    /// can't be measured between.
    pub reaped: bool,
}

/// Every process as it is now; none where they can't be listed. On a Mac only this user's processes, as the system
/// lets a process read; on Windows every process, those it can't open with no times, memory or start.
pub fn list_processes() -> Option<Listing> {
    platform::list()
}

/// Every process by name, which only Windows' terminals need, as they can't say what runs in them; none elsewhere, or
/// where they can't be listed.
pub(crate) fn named_processes() -> Option<Vec<super::terminal::Named>> {
    #[cfg(windows)]
    let named = platform::named();
    #[cfg(not(windows))]
    let named = None;
    named
}

/// Whether any process of the group `group` still runs in the session `session` leads, or led: one that has exited doesn't,
/// nor does a group of that number in another session.
#[cfg(unix)]
pub(crate) fn is_left_in(group: u32, session: u32) -> bool {
    use super::os::unix::{group_alive, is_of, process_alive};

    // Asked first, as the rest looks at every process.
    let is_left = |pid: u32| is_of(pid, group, session) && process_alive(pid);
    group_alive(group) && platform::pids().into_iter().any(is_left)
}

/// When the system says process `pid` started, as the TypeScript writes it (see the module); none where it can't
/// say, as for a process that has gone. On a Mac only for this user's processes, which every process Althar starts is.
pub fn started_at(pid: u32) -> Option<String> {
    platform::started_at(pid)
}

/// When process `pid` started, in the units a listing says it in (`Listed::started`); none where it can't be read, as of one
/// that has gone.
pub fn start_of(pid: u32) -> Option<u64> {
    platform::start_of(pid)
}

/// Whether process `pid` runs. One that has exited but isn't reaped yet (a zombie) doesn't, where the system says
/// (Linux, and this user's processes on a Mac), though a signal still finds it.
pub fn runs(pid: u32) -> bool {
    #[cfg(unix)]
    let runs = super::os::unix::process_alive(pid);
    #[cfg(windows)]
    let runs = super::os::windows::process_alive(pid);
    runs
}

/// Whether nothing is process `pid` any more, not even one of another user, which Althar may not signal. Never said on
/// Windows, where one that can't be opened says nothing of why.
pub fn is_gone(pid: u32) -> bool {
    #[cfg(unix)]
    let gone = super::os::unix::process_gone(pid);
    #[cfg(windows)]
    let gone = {
        let _ = pid;
        false
    };
    gone
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    pub(super) fn list() -> Option<super::Listing> {
        None
    }

    pub(super) fn started_at(_pid: u32) -> Option<String> {
        None
    }

    pub(super) fn start_of(_pid: u32) -> Option<u64> {
        None
    }
}
