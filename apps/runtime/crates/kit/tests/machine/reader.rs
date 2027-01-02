//! The computer's processes, read (machine.test.ts, processReader.test.ts, processTrees.test.ts): each with its parent,
//! its start, its CPU time and its memory, and a process's start written exactly as the TypeScript writes it, so a
//! process record one runtime wrote is recognised by the other.

use std::process::Command;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::time::Duration;

use althar_kit::machine::reader::{list_processes, runs, started_at};
use althar_kit::machine::reading::{read_machine, read_pressure};
use althar_kit::machine::tree::{tree_cpu_of, tree_members_of};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use althar_kit::machine::{reading::marks_of, work::WORK};

#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::support::until;

/// A child that runs for a few seconds.
fn sleeping() -> std::process::Child {
    #[cfg(unix)]
    let mut command = Command::new("sleep");
    #[cfg(unix)]
    command.arg("10");
    #[cfg(windows)]
    let mut command = Command::new("powershell.exe");
    #[cfg(windows)]
    command.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "Start-Sleep 10",
    ]);
    command.spawn().expect("a child started")
}

fn done(mut child: std::process::Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn lists_this_process_with_its_parent_its_start_and_its_memory() {
    let listing = list_processes().expect("a listing");
    let own = listing
        .processes
        .get(&std::process::id())
        .expect("this process");
    #[cfg(unix)]
    assert_eq!(own.parent, std::os::unix::process::parent_id());
    assert!(listing.processes.contains_key(&own.parent));
    assert!(own.started.is_some());
    assert!(own.memory > 0);
    // Linux and macOS count the time of the children a process reaped with its own; Windows doesn't.
    assert_eq!(listing.reaped, cfg!(unix));
}

#[test]
fn finds_a_child_in_this_processs_tree() {
    let child = sleeping();
    let listing = list_processes().expect("a listing");
    let members = tree_members_of(&listing, std::process::id()).expect("this process's tree");
    assert!(members.contains_key(&std::process::id()));
    assert!(members.contains_key(&child.id()));
    assert!(tree_cpu_of(&listing, std::process::id()).is_some());
    assert_eq!(tree_members_of(&listing, u32::MAX), None);
    done(child);
}

#[test]
fn says_nothing_of_a_process_that_is_not_there() {
    assert!(!runs(u32::MAX));
    assert_eq!(started_at(u32::MAX), None);
    assert!(runs(std::process::id()));
}

/// The time of what a process started, worked and reaped counts with its own, so work between two readings isn't lost.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn counts_the_time_of_the_children_it_reaped_with_its_own() {
    let own = || {
        list_processes()
            .and_then(|listing| {
                listing
                    .processes
                    .get(&std::process::id())
                    .map(|own| own.cpu)
            })
            .unwrap_or(0)
    };
    let before = own();
    let worked = Command::new("sh")
        .args(["-c", "yes > /dev/null & p=$!; sleep 0.6; kill $p; wait $p"])
        .stderr(std::process::Stdio::null())
        .status()
        .expect("it ran");
    assert!(!worked.success());
    let after = own();
    // The child worked and ended; this process waited on it.
    assert!(after - before >= 150, "{before} ms, then {after} ms");
}

/// When `ps -o lstart=` says a process started, read as the TypeScript reads it (`new Date(…).toISOString()`), in UTC.
#[cfg(unix)]
fn ps_started(pid: u32) -> Option<String> {
    let out = Command::new("ps")
        .args(["-o", "lstart=", "-p", &pid.to_string()])
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if text.is_empty() {
        return None;
    }
    let civil = jiff::fmt::strtime::parse("%a %b %d %H:%M:%S %Y", &text)
        .ok()?
        .to_datetime()
        .ok()?;
    let millis = civil
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .ok()?
        .timestamp()
        .as_millisecond();
    Some(althar_kit::clock::iso_of_millis(millis))
}

#[cfg(unix)]
#[test]
fn writes_a_start_as_ps_says_it_for_this_process_a_fresh_child_and_the_others() {
    let child = sleeping();
    let mut pids = vec![std::process::id(), child.id()];
    // On Linux every process /proc lists, too; on a Mac only this user's can be read.
    if cfg!(target_os = "linux") {
        pids.extend(
            list_processes()
                .expect("a listing")
                .processes
                .keys()
                .copied()
                .take(300),
        );
    }
    let mut compared = 0;
    for pid in pids {
        let (Some(ours), Some(theirs)) = (started_at(pid), ps_started(pid)) else {
            continue;
        };
        assert_eq!(ours, theirs, "the start of {pid}");
        assert!(ours.ends_with(".000Z"), "{ours}");
        compared += 1;
    }
    assert!(compared >= 2, "compared {compared}");
    done(child);
}

#[cfg(windows)]
#[test]
fn writes_a_start_as_dotnet_says_it() {
    let child = sleeping();
    for pid in [std::process::id(), child.id()] {
        let script = format!(
            "(Get-Process -Id {pid}).StartTime.ToUniversalTime().ToString(\"yyyy-MM-dd'T'HH:mm:ss.fff'Z'\", \
             [Globalization.CultureInfo]::InvariantCulture)"
        );
        let out = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .expect("PowerShell ran");
        let theirs = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        assert_eq!(started_at(pid), Some(theirs), "the start of {pid}");
    }
    done(child);
}

/// Whose work a process is, as this computer gives its environment (`reads whose work a process is from its environment`,
/// machine.test.ts).
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn reads_whose_work_a_process_is_from_its_environment() {
    let mut child = Command::new("sleep");
    let child = child.arg("10").env(WORK, "task:t1").spawn();
    let child = child.expect("a child started");
    let marks = || marks_of(&[child.id(), std::process::id(), u32::MAX], WORK);
    // Linux goes on with whoever started it a moment before it has put the new program's environment in its place.
    until(Duration::from_secs(10), || !marks().is_empty()).await;
    let marks = marks();
    assert_eq!(
        marks.into_iter().collect::<Vec<_>>(),
        [(child.id(), "task:t1".to_owned())]
    );
    done(child);
}

/// How hard this computer works, every part in bounds, and its counters going on (machine.test.ts).
#[test]
fn reads_this_computer_as_it_is() {
    let reading = read_machine(7, false);
    assert_eq!(reading.at, 7);
    assert!(reading.cores.count > 0);
    assert!(reading.cores.total > 0.0);
    assert!((0.0..=reading.cores.total).contains(&reading.cores.busy));
    assert!(reading.memory.used > 0.0);
    assert!(reading.memory.used <= reading.memory.total);
    // Whether it has swap is the computer's own: where it does, what is in use is part of it.
    if let Some(swap) = reading.swap {
        assert!(swap.total > 0 && swap.used <= swap.total);
    }
    let own = std::process::id();
    let listed = (reading.listing).is_some_and(|listing| listing.processes.contains_key(&own));
    assert_eq!(listed, cfg!(unix));
    assert_eq!(reading.level.is_some(), cfg!(target_os = "macos"));

    let lean = read_machine(8, true);
    assert_eq!(
        (lean.memory.total, lean.swap, lean.level),
        (0.0, None, None)
    );
    assert!(lean.cores.total >= reading.cores.total);

    let pressure = read_pressure(9);
    assert_eq!(
        pressure.memory.map(|memory| memory.total),
        Some(reading.memory.total)
    );
    assert_eq!(pressure.contention.is_some(), cfg!(unix));
}

/// One that has exited runs no more, in the moment it is reaped too.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn what_exited_is_never_said_to_run_again_as_it_is_reaped() {
    for _ in 0..300 {
        let mut child = Command::new("true").spawn().expect("a child started");
        let pid = child.id();
        while runs(pid) {
            std::thread::yield_now();
        }
        let reaping = std::thread::spawn(move || child.wait());
        while !reaping.is_finished() {
            assert!(!runs(pid), "{pid} ran again");
        }
        reaping.join().unwrap().unwrap();
    }
}
