//! Windows' processes, from a Toolhelp snapshot (each pid and its parent's) and each process opened as little as
//! Windows allows (`PROCESS_QUERY_LIMITED_INFORMATION`) for when it started, its CPU time and its working set. A
//! process's time there is its own only: Windows doesn't add its children's.

use std::collections::BTreeMap;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION;

use super::{Listed, Listing};
use crate::clock::iso_of_millis;
use crate::machine::os::windows::{Opened, millis_of_ticks, size_of_u32};
use crate::machine::terminal::Named;

/// Every process; one Windows won't open, as its own or another user's elevated ones, with no times, memory or start.
pub(super) fn list() -> Option<Listing> {
    let mut processes = BTreeMap::new();
    for (pid, parent, _) in snapshot()? {
        let opened = Opened::pid(pid, PROCESS_QUERY_LIMITED_INFORMATION);
        let times = opened.as_ref().and_then(Opened::times);
        let memory = opened.as_ref().and_then(working_set).unwrap_or(0);
        processes.insert(
            pid,
            Listed {
                parent,
                // 100 ns ticks, to milliseconds.
                cpu: times.map_or(0, |(_, kernel, user)| (kernel + user) / 10_000),
                memory,
                started: times.map(|(created, _, _)| created),
            },
        );
    }
    Some(Listing {
        processes,
        reaped: false,
    })
}

/// When the process started, in 100 ns ticks since 1601.
pub(super) fn start_of(pid: u32) -> Option<u64> {
    let (created, _, _) = Opened::pid(pid, PROCESS_QUERY_LIMITED_INFORMATION)?.times()?;
    Some(created)
}

/// When the process started, to the millisecond, as the keeper wrote .NET's `Process.StartTime` in UTC (`fff`).
pub(super) fn started_at(pid: u32) -> Option<String> {
    Some(iso_of_millis(millis_of_ticks(start_of(pid)?)))
}

/// Every process by name, with when it started where Windows says.
pub(super) fn named() -> Option<Vec<Named>> {
    let named = |(pid, parent, name)| {
        let opened = Opened::pid(pid, PROCESS_QUERY_LIMITED_INFORMATION);
        let times = opened.as_ref().and_then(Opened::times);
        Named {
            pid,
            parent,
            started: times.map_or(0, |(created, _, _)| created),
            name,
        }
    };
    Some(snapshot()?.into_iter().map(named).collect())
}

/// Each process's pid, its parent's and its program's name, as a snapshot sees them.
fn snapshot() -> Option<Vec<(u32, u32, String)>> {
    // SAFETY: a snapshot of every process; the handle it gives is ours, closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return None;
    }
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of_u32::<PROCESSENTRY32W>(),
        ..Default::default()
    };
    let mut listed = Vec::new();
    // SAFETY: the snapshot is open, and `entry` is a PROCESSENTRY32W with its size set, living across each call.
    let mut more = unsafe { Process32FirstW(snapshot, &raw mut entry) } != 0;
    while more {
        let name = entry.szExeFile.iter().take_while(|&&letter| letter != 0);
        let name: Vec<u16> = name.copied().collect();
        let name = String::from_utf16_lossy(&name);
        listed.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &raw mut entry) } != 0;
    }
    // SAFETY: the snapshot's handle is ours, and closed only here.
    unsafe { CloseHandle(snapshot) };
    Some(listed)
}

fn working_set(process: &Opened) -> Option<u64> {
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size_of_u32::<PROCESS_MEMORY_COUNTERS>(),
        ..Default::default()
    };
    // SAFETY: the process is open while it is borrowed, and the counters, their size set, live across the call.
    let read = unsafe { K32GetProcessMemoryInfo(process.handle(), &raw mut counters, counters.cb) };
    (read != 0).then(|| u64::try_from(counters.WorkingSetSize).unwrap_or(u64::MAX))
}
