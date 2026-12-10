use std::{fs, path::Path, sync::Mutex};

use crate::wire::AgentWorkerCapacity;

const MIB: u64 = 1024 * 1024;

fn memory_available(meminfo: &str) -> Option<u64> {
    memory_field(meminfo, "MemAvailable:")
}

fn memory_total(meminfo: &str) -> Option<u64> {
    memory_field(meminfo, "MemTotal:")
}

fn memory_field(meminfo: &str, name: &str) -> Option<u64> {
    meminfo.lines().find_map(|line| {
        let value = line.strip_prefix(name)?;
        let mut words = value.split_ascii_whitespace();
        let kib = words.next()?.parse::<u64>().ok()?;
        (words.next()? == "kB").then_some(kib.saturating_mul(1024))
    })
}

/// Use the smaller of Linux's available RAM and the worker's cgroup budgets.
fn memory_limit(host: u64, cgroups: &Path, membership: &str) -> u64 {
    let Some(group) = membership
        .lines()
        .find_map(|line| line.strip_prefix("0::/"))
    else {
        return host;
    };
    let path = Path::new(group);
    if path
        .components()
        .any(|piece| !matches!(piece, std::path::Component::Normal(_)))
    {
        return host;
    }
    let mut free = host;
    for relative in path.ancestors() {
        let scope = cgroups.join(relative);
        let numeric = |name: &str| {
            fs::read_to_string(scope.join(name))
                .ok()?
                .trim()
                .parse::<u64>()
                .ok()
        };
        if let (Some(maximum), Some(current)) = (numeric("memory.max"), numeric("memory.current")) {
            free = free.min(maximum.saturating_sub(current));
        }
    }
    free
}

/// All the memory runs may use, free or not: the machine's, or the smallest cgroup budget above the worker's.
fn memory_budget(host: u64, cgroups: &Path, membership: &str) -> u64 {
    let Some(group) = membership
        .lines()
        .find_map(|line| line.strip_prefix("0::/"))
    else {
        return host;
    };
    let path = Path::new(group);
    if path
        .components()
        .any(|piece| !matches!(piece, std::path::Component::Normal(_)))
    {
        return host;
    }
    path.ancestors()
        .filter_map(|relative| {
            fs::read_to_string(cgroups.join(relative).join("memory.max"))
                .ok()?
                .trim()
                .parse::<u64>()
                .ok()
        })
        .fold(host, u64::min)
}

/// The time all its CPUs spent since boot, from the first line of `/proc/stat`: busy, and in all, in ticks.
fn cpu_times(stat: &str) -> Option<(u64, u64)> {
    let mut fields = stat.lines().next()?.split_whitespace();
    if fields.next()? != "cpu" {
        return None;
    }
    let ticks = fields
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    // user nice system idle iowait irq softirq steal; guest time is already counted in user and nice.
    let total: u64 = ticks.iter().take(8).sum();
    let idle = ticks.get(3)? + ticks.get(4).copied().unwrap_or(0);
    Some((total.saturating_sub(idle), total))
}

/// How busy its CPUs were between two readings, 0 to 100; none where no time passed between them.
fn cpu_percent(was: (u64, u64), now: (u64, u64)) -> Option<u32> {
    let total = now.1.checked_sub(was.1).filter(|total| *total > 0)?;
    let busy = now.0.saturating_sub(was.0).min(total);
    u32::try_from(busy * 100 / total).ok()
}

/// The last reading of its CPUs' times, which the next report measures from.
static CPU_LAST: Mutex<Option<(u64, u64)>> = Mutex::new(None);

/// How busy its CPUs were since its last report: none on its first, before it has a reading to measure from.
fn cpu_since_last() -> Option<u32> {
    let now = cpu_times(&fs::read_to_string("/proc/stat").ok()?)?;
    let mut last = CPU_LAST
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let was = last.replace(now)?;
    cpu_percent(was, now)
}

pub(crate) fn worker_capacity(root: &Path) -> Option<AgentWorkerCapacity> {
    let architecture = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return None,
    };
    let cpu_cores = u32::try_from(std::thread::available_parallelism().ok()?.get()).ok()?;
    let meminfo = fs::read_to_string("/proc/meminfo").ok()?;
    let host = memory_available(&meminfo)?;
    let membership = fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
    let usable_memory = memory_limit(host, Path::new("/sys/fs/cgroup"), &membership);
    let total_memory = memory_total(&meminfo)
        .map(|total| memory_budget(total, Path::new("/sys/fs/cgroup"), &membership))
        .unwrap_or(0);
    let disk = rustix::fs::statvfs(root).ok()?;
    let free_disk = disk.f_bavail.saturating_mul(disk.f_frsize);
    let mib = |bytes: u64| u32::try_from(bytes / MIB).unwrap_or(u32::MAX);
    Some(AgentWorkerCapacity {
        platform: "linux".into(),
        architecture: architecture.into(),
        cpu_cores,
        free_memory_mib: mib(usable_memory),
        free_disk_mib: mib(free_disk),
        total_memory_mib: mib(total_memory),
        cpu_percent: cpu_since_last(),
        // Runs go side by side, a home's beside another's: no login is held for one.
        account_reserved: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_measurement_is_constrained_by_the_parent_cgroup() -> std::io::Result<()> {
        assert_eq!(
            memory_available("MemFree: 99999 kB\nMemAvailable: 250 kB\n"),
            Some(256000)
        );
        assert_eq!(memory_available("MemAvailable: 10 Gb"), None);
        assert_eq!(
            memory_total("MemTotal: 1000 kB\nMemAvailable: 250 kB\n"),
            Some(1024000)
        );
        let root = tempfile::tempdir()?;
        fs::create_dir_all(root.path().join("user/app"))?;
        fs::write(root.path().join("user/app/memory.max"), "max")?;
        assert_eq!(memory_limit(9000, root.path(), "0::/user/app"), 9000);
        fs::write(root.path().join("user/memory.max"), "1024\n")?;
        fs::write(root.path().join("user/memory.current"), "256\n")?;
        assert_eq!(memory_limit(9000, root.path(), "0::/user/app"), 768);
        assert_eq!(memory_limit(300, root.path(), "0::/user/app"), 300);
        assert_eq!(memory_budget(9000, root.path(), "0::/user/app"), 1024);
        assert_eq!(memory_budget(512, root.path(), "0::/user/app"), 512);
        assert_eq!(memory_budget(9000, root.path(), ""), 9000);
        Ok(())
    }

    #[test]
    fn cpu_use_is_measured_between_two_readings() {
        let stat = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 100 0 50 800 50 0 0 0 0 0\n";
        assert_eq!(cpu_times(stat), Some((150, 1000)));
        assert_eq!(cpu_times("intr 1 2 3\n"), None);
        assert_eq!(cpu_times(""), None);
        assert_eq!(cpu_percent((150, 1000), (450, 1400)), Some(75));
        assert_eq!(cpu_percent((150, 1000), (150, 1400)), Some(0));
        // No time between them, or a clock gone back: nothing to say.
        assert_eq!(cpu_percent((150, 1000), (150, 1000)), None);
        assert_eq!(cpu_percent((150, 1000), (100, 900)), None);
        // Busy past all the time between: no more than all of it.
        assert_eq!(cpu_percent((0, 1000), (900, 1100)), Some(100));
    }

    #[test]
    fn successive_reports_carry_cpu_use_and_memory_from_this_machine() {
        let root = tempfile::tempdir().expect("a folder");
        // The first report may have no reading to measure from; each after it measures from the one before.
        let _first = worker_capacity(root.path()).expect("a report");
        std::thread::sleep(std::time::Duration::from_millis(30));
        let second = worker_capacity(root.path()).expect("a report");
        let third = worker_capacity(root.path()).expect("a report");
        for report in [&second, &third] {
            assert!(report.total_memory_mib > 0);
            assert!(report.free_memory_mib <= report.total_memory_mib);
            if let Some(percent) = report.cpu_percent {
                assert!(percent <= 100);
            }
        }
        // A report beside it elsewhere may have just read the CPUs: within a moment, one measures some time.
        let measured = (0..50).find_map(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            worker_capacity(root.path()).and_then(|report| report.cpu_percent)
        });
        assert!(measured.is_some_and(|percent| percent <= 100));
    }
}
