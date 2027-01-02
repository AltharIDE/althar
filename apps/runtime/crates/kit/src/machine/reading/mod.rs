//! How hard this computer works, read as each system says it (kit/machine/machine.ts): every core's time so far, memory in
//! use as the person's own monitor counts it, without what is kept as cache, swap, how a Mac says its memory stands, and what
//! waits to run. On Linux from /proc; on a Mac and on Windows from the system itself, where the TypeScript starts `vm_stat`,
//! `sysctl` and PowerShell for it. Whose work a process is, as its environment says it, is read here too (`marks_of`).
//!
//! Each read blocks this thread for as long as the system takes to answer, the listing of processes most of it: call it from
//! a thread that may wait, never one that answers the person.

use std::collections::BTreeMap;

use super::pressure::{Cores, Memory, MemoryLevel, PressureReading};
use super::reader::{Listing, list_processes};
use super::size::Size;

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
pub use linux::{cores_of_stat, memory_of_meminfo, swap_of_meminfo};

/// Swap, or Windows' page files: in use and all of it, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swap {
    pub used: u64,
    pub total: u64,
}

impl Swap {
    /// None where there is no swap, which a system says as a total of nothing.
    pub fn of(used: u64, total: u64) -> Option<Self> {
        (total > 0).then_some(Self {
            used: used.min(total),
            total,
        })
    }
}

/// This computer as it stood at a moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    /// When it was read, in milliseconds since the epoch.
    pub at: i64,
    pub cores: Cores,
    pub memory: Memory,
    /// None where the computer has none, or doesn't say.
    pub swap: Option<Swap>,
    /// None where the system doesn't say: anywhere but a Mac.
    pub level: Option<MemoryLevel>,
    /// Every process; none where they can't be listed. Not read on Windows, as the TypeScript doesn't: no process there says
    /// whose work it is once it has left its tree, so a part of Althar's work would pass for the whole of it.
    pub listing: Option<Listing>,
}

impl Reading {
    /// Whether each process's time counts what the children it has reaped used.
    pub fn reaped(&self) -> bool {
        self.listing.as_ref().is_some_and(|listing| listing.reaped)
    }
}

/// This computer as it is now. `lean` reads only what the parts of the CPU are measured from, the cores' time and the
/// processes, and leaves memory, swap and how memory stands unread: nothing, and none.
pub fn read_machine(at: i64, lean: bool) -> Reading {
    let cores = cores();
    let listing = if cfg!(windows) {
        None
    } else {
        list_processes()
    };
    if lean {
        return Reading {
            at,
            cores,
            memory: Memory {
                used: 0.0,
                total: 0.0,
            },
            swap: None,
            level: None,
            listing,
        };
    }
    // The meter draws all there is where the system doesn't say what is used: what keeps agents waiting never reads that.
    let memory = platform::memory().unwrap_or(Memory {
        used: 0.0,
        total: Size::here().memory as f64,
    });
    Reading {
        at,
        cores,
        memory,
        swap: platform::swap(),
        level: platform::level(),
        listing,
    }
}

/// How hard it works alone, for what keeps agents waiting: no process is read for it.
pub fn read_pressure(at: i64) -> PressureReading {
    let cores = cores();
    PressureReading {
        at,
        cores,
        memory: platform::memory(),
        level: platform::level(),
        contention: waiting().map(|waiting| waiting / f64::from(cores.count.max(1))),
    }
}

/// Whose work each of `pids` carries in its environment under `name`, for those that carry one: none on Windows, which
/// lets no process read another's.
pub fn marks_of(pids: &[u32], name: &str) -> BTreeMap<u32, String> {
    let mark = |&pid: &u32| Some((pid, platform::value(pid, name)?));
    pids.iter().filter_map(mark).collect()
}

fn cores() -> Cores {
    // Counters that can't be read never move, which says nothing of how hard it works.
    platform::cores().unwrap_or(Cores {
        busy: 0.0,
        total: 0.0,
        count: u32::try_from(Size::here().cores).unwrap_or(1),
    })
}

/// How many wait to run or run, on average over the last minute; none on Windows, which doesn't say.
fn waiting() -> Option<f64> {
    #[cfg(unix)]
    {
        let mut average = 0.0_f64;
        // SAFETY: it writes at most the one average it is told there is room for.
        let read = unsafe { libc::getloadavg(&raw mut average, 1) };
        (read == 1).then_some(average)
    }
    #[cfg(not(unix))]
    None
}

/// What a variable is set to, from an entry that sets it, `NAME=value`: none where it is set to nothing, or holds a space.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn value_of(entry: &[u8], name: &str) -> Option<String> {
    let value = entry.strip_prefix(name.as_bytes())?.strip_prefix(b"=")?;
    let value = String::from_utf8_lossy(value);
    (!value.is_empty() && !value.contains(char::is_whitespace)).then(|| value.into_owned())
}

/// The first of `entries` that sets `name`, read ([`value_of`]).
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn value_among<'a>(mut entries: impl Iterator<Item = &'a [u8]>, name: &str) -> Option<String> {
    let sets = |entry: &&[u8]| {
        let rest = entry.strip_prefix(name.as_bytes());
        rest.is_some_and(|rest| rest.starts_with(b"="))
    };
    value_of(entries.find(sets)?, name)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    use super::{Cores, Memory, MemoryLevel, Swap};

    pub(super) fn cores() -> Option<Cores> {
        None
    }

    pub(super) fn memory() -> Option<Memory> {
        None
    }

    pub(super) fn swap() -> Option<Swap> {
        None
    }

    pub(super) fn level() -> Option<MemoryLevel> {
        None
    }

    pub(super) fn value(_pid: u32, _name: &str) -> Option<String> {
        None
    }
}
