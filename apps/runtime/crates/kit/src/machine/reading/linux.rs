//! Linux, from /proc: the cores' time from /proc/stat, memory and swap from /proc/meminfo, a process's environment from
//! /proc/<pid>/environ.

use std::fs;

use super::{Cores, Memory, MemoryLevel, Swap, value_among};

pub(super) fn cores() -> Option<Cores> {
    cores_of_stat(&fs::read_to_string("/proc/stat").ok()?)
}

pub(super) fn memory() -> Option<Memory> {
    memory_of_meminfo(&fs::read_to_string("/proc/meminfo").ok()?)
}

pub(super) fn swap() -> Option<Swap> {
    swap_of_meminfo(&fs::read_to_string("/proc/meminfo").ok()?)
}

/// Linux doesn't say how its memory stands.
pub(super) fn level() -> Option<MemoryLevel> {
    None
}

pub(super) fn value(pid: u32, name: &str) -> Option<String> {
    let environ = fs::read(format!("/proc/{pid}/environ")).ok()?;
    value_among(environ.split(|&byte| byte == 0), name)
}

/// Every core's time so far, added up, in the kernel's ticks: `cpu0 user nice system idle iowait irq …`, a line each. Busy is
/// as Node counts it: neither what waits for the disk nor what the kernel does for interrupts later.
pub fn cores_of_stat(text: &str) -> Option<Cores> {
    let mut cores = Cores {
        busy: 0.0,
        total: 0.0,
        count: 0,
    };
    for line in text.lines() {
        let Some(core) = line.strip_prefix("cpu") else {
            continue;
        };
        // The first line, `cpu` alone, is of all of them.
        if !core.starts_with(|first: char| first.is_ascii_digit()) {
            continue;
        }
        let times: Vec<f64> = core
            .split_whitespace()
            .skip(1)
            .map_while(|time| time.parse().ok())
            .collect();
        let &[user, nice, system, idle, _, irq, ..] = &times[..] else {
            continue;
        };
        let busy = user + nice + system + irq;
        cores.busy += busy;
        cores.total += busy + idle;
        cores.count += 1;
    }
    (cores.count > 0).then_some(cores)
}

/// Memory in use and all of it: all of it less what is available. None where it doesn't say both.
pub fn memory_of_meminfo(text: &str) -> Option<Memory> {
    let (total, available) = (bytes(text, "MemTotal")?, bytes(text, "MemAvailable")?);
    Some(Memory {
        used: total.saturating_sub(available) as f64,
        total: total as f64,
    })
}

/// Swap: all of it less what is free. None where there is none, or it doesn't say both.
pub fn swap_of_meminfo(text: &str) -> Option<Swap> {
    let (total, free) = (bytes(text, "SwapTotal")?, bytes(text, "SwapFree")?);
    Swap::of(total.saturating_sub(free), total)
}

/// What /proc/meminfo's line of `name` says, `MemTotal:  16318252 kB`, in bytes.
fn bytes(text: &str, name: &str) -> Option<u64> {
    let said = |line: &str| {
        let said = line.strip_prefix(name)?.strip_prefix(':')?;
        said.trim().strip_suffix(" kB")?.parse::<u64>().ok()
    };
    text.lines().find_map(said)?.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KIB: u64 = 1024;

    #[test]
    fn adds_up_every_cores_time_busy_and_all_of_it() {
        let stat = "cpu  30 2 4 300 9 6 1 0 0 0\ncpu0 10 1 2 100 4 3 1 0 0 0\ncpu1 20 1 2 200 5 3 0 0 0 0\nintr 5 6\nbtime 1\n";
        let cores = Cores {
            busy: 42.0,
            total: 342.0,
            count: 2,
        };
        assert_eq!(cores_of_stat(stat), Some(cores));
        assert_eq!(cores_of_stat("cpu  1 2 3 4 5 6\n"), None);
        assert_eq!(cores_of_stat(""), None);
    }

    #[test]
    fn counts_memory_in_use_as_all_of_it_less_what_is_available() {
        let said = "MemTotal:       16318252 kB\nMemFree:          200000 kB\nMemAvailable:    8159126 kB\n";
        let memory = Memory {
            used: ((16_318_252 - 8_159_126) * KIB) as f64,
            total: (16_318_252 * KIB) as f64,
        };
        assert_eq!(memory_of_meminfo(said), Some(memory));
        assert_eq!(memory_of_meminfo("MemTotal: 1 kB\n"), None);
    }

    #[test]
    fn counts_swap_in_use_as_all_of_it_less_what_is_free_none_where_there_is_no_swap() {
        let said = |total: u64, free: u64| {
            let swap = format!("SwapTotal:  {total} kB\nSwapFree:   {free} kB\n");
            swap_of_meminfo(&format!(
                "MemTotal: 16318252 kB\nSwapCached: 1024 kB\n{swap}"
            ))
        };
        let swap = |used: u64, total: u64| Some(Swap { used, total });
        assert_eq!(
            said(8_388_604, 6_291_452),
            swap(2_097_152 * KIB, 8_388_604 * KIB)
        );
        assert_eq!(said(8_388_604, 8_388_604), swap(0, 8_388_604 * KIB));
        assert_eq!(said(0, 0), None);
        assert_eq!(swap_of_meminfo("SwapTotal: 1024 kB\n"), None);
        assert_eq!(swap_of_meminfo(""), None);
    }

    #[test]
    fn reads_whose_work_a_process_is_from_its_environment() {
        let value = |environ: &'static str| {
            value_among(environ.as_bytes().split(|&byte| byte == 0), "ALTHAR_WORK")
        };
        let set = value("PATH=/bin\0ALTHAR_WORK=task:t1\0HOME=/h\0");
        assert_eq!(set.as_deref(), Some("task:t1"));
        assert_eq!(value("PATH=/bin\0ALTHAR_WORKS=task:t1\0"), None);
        assert_eq!(value("ALTHAR_WORK=\0"), None);
        assert_eq!(value("ALTHAR_WORK=task t1\0"), None);
    }
}
