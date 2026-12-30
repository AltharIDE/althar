//! Linux's processes, from /proc: each process's /proc/<pid>/stat, and the boot time /proc/stat gives.

use std::collections::BTreeMap;
use std::fs;

use super::{Listed, Listing};
use crate::clock::iso_of_millis;

/// Every process in /proc, read at once; none where there is no /proc.
pub(super) fn list() -> Option<Listing> {
    let (page, ticks) = (page_size(), ticks_per_second());
    let mut processes = BTreeMap::new();
    for pid in pids() {
        // One that has ended since the folder was read is left out.
        let Ok(stat) = fs::read(format!("/proc/{pid}/stat")) else {
            continue;
        };
        if let Some(listed) = listed_of_stat(&String::from_utf8_lossy(&stat), page, ticks) {
            processes.insert(pid, listed);
        }
    }
    (!processes.is_empty()).then_some(Listing {
        processes,
        reaped: true,
    })
}

/// Every process there is now, by pid.
pub(super) fn pids() -> Vec<u32> {
    let entries = fs::read_dir("/proc").into_iter().flatten().flatten();
    entries
        .filter_map(|entry| entry.file_name().to_str().and_then(pid_of))
        .collect()
}

/// When the process started, in ticks after boot.
pub(super) fn start_of(pid: u32) -> Option<u64> {
    let stat = fs::read(format!("/proc/{pid}/stat")).ok()?;
    let stat = String::from_utf8_lossy(&stat);
    listed_of_stat(&stat, page_size(), ticks_per_second())?.started
}

/// When the process started, in whole seconds, as `ps -o lstart=` says it: the boot time /proc/stat gives, in whole
/// seconds, and the ticks after boot /proc/<pid>/stat gives, cut to whole seconds.
pub(super) fn started_at(pid: u32) -> Option<String> {
    let started = start_of(pid)?;
    let booted = boot_time()?;
    let seconds = booted.checked_add(i64::try_from(started / ticks_per_second()).ok()?)?;
    Some(iso_of_millis(seconds.checked_mul(1000)?))
}

/// A process from its /proc/<pid>/stat: its parent, its CPU time with its reaped children's, what it has resident in
/// pages of `page` bytes, and when it started after boot, in ticks of which there are `ticks` a second. None where it
/// isn't one. The name in brackets may hold anything, brackets and spaces too, so the fields are read after its last
/// bracket.
pub fn listed_of_stat(text: &str, page: u64, ticks: u64) -> Option<Listed> {
    let close = text.rfind(')')?;
    let fields: Vec<&str> = text.get(close + 2..)?.trim().split(' ').collect();
    // From the state, the third field: the parent is the fourth, the CPU times the 14th to 17th, the start the 22nd,
    // resident pages the 24th.
    let field = |n: usize| {
        fields
            .get(n - 3)
            .and_then(|field| field.parse::<i64>().ok())
    };
    let unsigned = |n: usize| field(n).map(|value| u64::try_from(value).unwrap_or(0));
    let parent = u32::try_from(field(4)?).ok()?;
    let time = [14, 15, 16, 17]
        .into_iter()
        .map(unsigned)
        .sum::<Option<u64>>()?;
    let started = unsigned(22)?;
    let resident = unsigned(24)?;
    Some(Listed {
        parent,
        cpu: time.saturating_mul(1000) / ticks.max(1),
        memory: resident.saturating_mul(page),
        started: Some(started),
    })
}

fn pid_of(name: &str) -> Option<u32> {
    name.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| name.parse().ok())
        .flatten()
}

/// The boot time, in whole seconds since the epoch, as /proc/stat's `btime` says it.
fn boot_time() -> Option<i64> {
    let stat = fs::read_to_string("/proc/stat").ok()?;
    stat.lines()
        .find_map(|line| line.strip_prefix("btime "))
        .and_then(|value| value.trim().parse().ok())
}

/// The clock ticks a second /proc counts time in: 100 on every kernel Althar runs on.
fn ticks_per_second() -> u64 {
    // SAFETY: sysconf reads a constant of the system; it touches no memory of ours.
    u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) })
        .ok()
        .filter(|&ticks| ticks > 0)
        .unwrap_or(100)
}

fn page_size() -> u64 {
    // SAFETY: sysconf reads a constant of the system; it touches no memory of ours.
    u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) })
        .ok()
        .filter(|&size| size > 0)
        .unwrap_or(4096)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_process_from_its_stat_its_reaped_childrens_time_with_its_own_whatever_its_name_holds()
     {
        // pid (name) state ppid pgrp session tty tpgid flags minflt cminflt majflt cmajflt utime stime cutime cstime …
        // starttime vsize rss
        let stat = "4242 (node (a) b) S 1 4242 4242 0 -1 4194560 100 0 0 0 250 50 1200 300 20 0 11 0 98765 1000000 2048 rest";
        assert_eq!(
            listed_of_stat(stat, 4096, 100),
            Some(Listed {
                parent: 1,
                cpu: (250 + 50 + 1200 + 300) * 10,
                memory: 2048 * 4096,
                started: Some(98_765)
            })
        );
        assert_eq!(listed_of_stat("not a stat", 4096, 100), None);
        assert_eq!(listed_of_stat("1 (x) S", 4096, 100), None);
    }

    #[test]
    fn lists_this_process_with_its_parent() {
        let listing = list().expect("a listing");
        let own = listing
            .processes
            .get(&std::process::id())
            .expect("this process");
        assert_eq!(own.parent, std::os::unix::process::parent_id());
        assert!(own.memory > 0);
        assert!(listing.reaped);
    }

    #[test]
    fn says_nothing_of_a_process_that_is_not_there() {
        assert_eq!(started_at(u32::MAX), None);
        assert_eq!(pid_of("self"), None);
        assert_eq!(pid_of("+12"), None);
        assert_eq!(pid_of("12"), Some(12));
    }
}
