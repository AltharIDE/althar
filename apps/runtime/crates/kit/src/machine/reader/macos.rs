//! A Mac's processes, from libproc, as the TypeScript's C reader read them (processReader.ts): each process this user
//! runs, with its parent, when it started, the CPU time it and the children it reaped used, and its memory footprint,
//! as Activity Monitor shows it. Node couldn't ask the kernel for a process's reaped children's time; here it is asked
//! directly, and no reader is built.

use std::collections::BTreeMap;

use super::{Listed, Listing};
use crate::clock::iso_of_millis;

/// Every process this user runs; none where the system won't list them.
pub(super) fn list() -> Option<Listing> {
    let pids = all_pids()?;
    let (numer, denom) = timebase();
    let mut processes = BTreeMap::new();
    for pid in pids {
        let Ok(listed_pid) = u32::try_from(pid) else {
            continue;
        };
        let Some(info) = bsd_info(pid) else { continue };
        let Some(usage) = usage(pid) else { continue };
        // In the processor's ticks on Apple silicon, nanoseconds on Intel: the timebase says which.
        let ticks = usage.ri_user_time
            + usage.ri_system_time
            + usage.ri_child_user_time
            + usage.ri_child_system_time;
        processes.insert(
            listed_pid,
            Listed {
                parent: info.pbi_ppid,
                cpu: ticks / denom * numer / 1_000_000,
                memory: usage.ri_phys_footprint,
                started: Some(started_in(&info)),
            },
        );
    }
    Some(Listing {
        processes,
        reaped: true,
    })
}

/// When the process started, in microseconds since the epoch.
pub(super) fn start_of(pid: u32) -> Option<u64> {
    let info = bsd_info(libc::pid_t::try_from(pid).ok()?)?;
    Some(started_in(&info))
}

fn started_in(info: &libc::proc_bsdinfo) -> u64 {
    info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec
}

/// When the process started, in whole seconds, as `ps -o lstart=` says it.
pub(super) fn started_at(pid: u32) -> Option<String> {
    let info = bsd_info(libc::pid_t::try_from(pid).ok()?)?;
    let millis = i64::try_from(info.pbi_start_tvsec)
        .ok()?
        .checked_mul(1000)?;
    Some(iso_of_millis(millis))
}

/// Every process there is now, by pid.
pub(super) fn pids() -> Vec<u32> {
    let pids = all_pids().unwrap_or_default().into_iter();
    pids.filter_map(|pid| u32::try_from(pid).ok()).collect()
}

fn all_pids() -> Option<Vec<libc::pid_t>> {
    // SAFETY: with no buffer, proc_listallpids only says how many pids there are.
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    let count = usize::try_from(count).ok().filter(|&count| count > 0)?;
    // Room for those started meanwhile.
    let room = count + 256;
    let mut pids: Vec<libc::pid_t> = vec![0; room];
    let bytes = libc::c_int::try_from(room * size_of::<libc::pid_t>()).ok()?;
    // SAFETY: the buffer holds `room` pids, `bytes` long, and lives across the call.
    let listed = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    pids.truncate(usize::try_from(listed).ok()?.min(room));
    Some(pids)
}

fn bsd_info(pid: libc::pid_t) -> Option<libc::proc_bsdinfo> {
    let size = libc::c_int::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
    // SAFETY: an all-zero proc_bsdinfo is a valid value of it, filled in below.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    // SAFETY: the buffer is one proc_bsdinfo, `size` long, and lives across the call.
    let read =
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size) };
    (read == size).then_some(info)
}

fn usage(pid: libc::pid_t) -> Option<libc::rusage_info_v2> {
    // SAFETY: an all-zero rusage_info_v2 is a valid value of it, filled in below.
    let mut usage: libc::rusage_info_v2 = unsafe { std::mem::zeroed() };
    // SAFETY: the buffer is one rusage_info_v2, the structure the V2 flavor fills, and lives across the call.
    let read = unsafe {
        libc::proc_pid_rusage(
            pid,
            libc::RUSAGE_INFO_V2,
            (&raw mut usage).cast::<libc::rusage_info_t>(),
        )
    };
    (read == 0).then_some(usage)
}

/// The timebase CPU times are counted in, as a fraction of a nanosecond: its numerator and denominator.
fn timebase() -> (u64, u64) {
    let mut base = Timebase { numer: 1, denom: 1 };
    // SAFETY: the structure lives across the call, which only fills it in.
    let read = unsafe { mach_timebase_info(&raw mut base) };
    if read != 0 || base.denom == 0 {
        return (1, 1);
    }
    (u64::from(base.numer), u64::from(base.denom))
}

/// `mach_timebase_info_data_t`. libc's own is deprecated for the mach2 crate; this one call isn't worth another
/// dependency.
#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    /// The kernel's timebase (`<mach/mach_time.h>`, in libSystem).
    fn mach_timebase_info(info: *mut Timebase) -> libc::c_int;
}
