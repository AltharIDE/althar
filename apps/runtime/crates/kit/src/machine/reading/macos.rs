//! A Mac, from the system itself: the cores' time and memory's pages from Mach, swap and how memory stands from `sysctl`, a
//! process's environment from the arguments the kernel keeps of it, as the TypeScript's C reader read them
//! (processReader.ts).

use std::ffi::CStr;
use std::sync::OnceLock;

use super::{Cores, Memory, MemoryLevel, Swap, value_among};
use crate::machine::size::Size;

/// Every core's time so far, added up by the kernel, in its ticks. They are counted in 32 bits, so on many cores they start
/// again after some weeks: one reading then falls behind the one before it, and measures nothing.
pub(super) fn cores() -> Option<Cores> {
    let mut said = libc::host_cpu_load_info {
        cpu_ticks: [0; libc::CPU_STATE_MAX as usize],
    };
    let mut count = libc::HOST_CPU_LOAD_INFO_COUNT;
    // SAFETY: the structure is what this flavor fills, `count` is its size as Mach counts it, and both live across the call.
    let failed = unsafe {
        libc::host_statistics64(
            host(),
            libc::HOST_CPU_LOAD_INFO,
            (&raw mut said).cast(),
            &raw mut count,
        )
    };
    if failed != 0 {
        return None;
    }
    let of = |state: libc::c_int| {
        let state = usize::try_from(state).unwrap_or(0);
        said.cpu_ticks.get(state).copied().map_or(0.0, f64::from)
    };
    let busy = of(libc::CPU_STATE_USER) + of(libc::CPU_STATE_NICE) + of(libc::CPU_STATE_SYSTEM);
    Some(Cores {
        busy,
        total: busy + of(libc::CPU_STATE_IDLE),
        count: u32::try_from(Size::here().cores).unwrap_or(1),
    })
}

/// Memory in use as Activity Monitor counts it: what apps hold, less what may be purged, what is wired, and what the
/// compressor holds.
pub(super) fn memory() -> Option<Memory> {
    // SAFETY: an all-zero vm_statistics64 is a valid value of it, filled in below.
    let mut said: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: the structure is what this flavor fills, `count` is its size as Mach counts it, and both live across the call.
    let failed = unsafe {
        libc::host_statistics64(
            host(),
            libc::HOST_VM_INFO64,
            (&raw mut said).cast(),
            &raw mut count,
        )
    };
    if failed != 0 {
        return None;
    }
    // SAFETY: sysconf reads a constant of the system; it touches no memory of ours.
    let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
    let held = said
        .internal_page_count
        .saturating_sub(said.purgeable_count);
    let pages =
        u64::from(held) + u64::from(said.wire_count) + u64::from(said.compressor_page_count);
    let total = Size::here().memory;
    Some(Memory {
        used: pages.saturating_mul(page).min(total) as f64,
        total: total as f64,
    })
}

/// The swap files it has made, as it needed them: none on one that has swapped nothing out.
pub(super) fn swap() -> Option<Swap> {
    let none = libc::xsw_usage {
        xsu_total: 0,
        xsu_avail: 0,
        xsu_used: 0,
        xsu_pagesize: 0,
        xsu_encrypted: 0,
    };
    let said = asked(c"vm.swapusage", none)?;
    Swap::of(said.xsu_used, said.xsu_total)
}

/// How macOS says its memory stands.
pub(super) fn level() -> Option<MemoryLevel> {
    match asked(c"kern.memorystatus_vm_pressure_level", 0_i32)? {
        1 => Some(MemoryLevel::Normal),
        2 => Some(MemoryLevel::Warning),
        4 => Some(MemoryLevel::Critical),
        _ => None,
    }
}

pub(super) fn value(pid: u32, name: &str) -> Option<String> {
    let mut which = [
        libc::CTL_KERN,
        libc::KERN_PROCARGS2,
        libc::c_int::try_from(pid).ok()?,
    ];
    let mut kept = vec![0_u8; most_arguments()];
    let mut size = kept.len();
    // SAFETY: the buffer is `size` long, the name is three numbers, and all of them live across the call.
    let failed = unsafe {
        libc::sysctl(
            which.as_mut_ptr(),
            3,
            kept.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if failed != 0 {
        return None;
    }
    value_in_arguments(kept.get(..size)?, name)
}

/// A variable's value in what the kernel keeps of a process: how many arguments it has, the path it was started from, the
/// padding after it, each argument, then its environment, up to the first empty entry.
fn value_in_arguments(kept: &[u8], name: &str) -> Option<String> {
    let (count, rest) = kept.split_first_chunk::<4>()?;
    let count = usize::try_from(i32::from_ne_bytes(*count)).ok()?;
    let path = rest.iter().position(|&byte| byte == 0)?;
    let rest = rest.get(path..)?;
    let begins = rest.iter().position(|&byte| byte != 0)?;
    let entries = rest.get(begins..)?.split(|&byte| byte == 0).skip(count);
    value_among(entries.take_while(|entry| !entry.is_empty()), name)
}

/// The most the kernel keeps of a process's arguments and environment.
fn most_arguments() -> usize {
    static MOST: OnceLock<usize> = OnceLock::new();
    *MOST.get_or_init(|| {
        let said = asked(c"kern.argmax", 0_i32).and_then(|most| usize::try_from(most).ok());
        said.filter(|&most| most > 0).unwrap_or(1 << 20)
    })
}

/// What the kernel says by a name, of a kind that holds plain numbers alone; none where it won't, or says another kind.
fn asked<T: Copy>(name: &CStr, mut said: T) -> Option<T> {
    let mut size = size_of::<T>();
    // SAFETY: the name ends in a nul, and the answer goes into `said`, whose size it is told.
    let failed = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&raw mut said).cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (failed == 0 && size == size_of::<T>()).then_some(said)
}

/// This computer, as Mach is asked of it. Asked once: each asking holds the port once more.
fn host() -> libc::mach_port_t {
    static HOST: OnceLock<libc::mach_port_t> = OnceLock::new();
    // SAFETY: it takes nothing and gives a port that stays ours.
    *HOST.get_or_init(|| unsafe { mach_host_self() })
}

unsafe extern "C" {
    /// This computer's port (`<mach/mach_init.h>`, in libSystem). libc's own is deprecated for the mach2 crate; this one call
    /// isn't worth another dependency.
    fn mach_host_self() -> libc::mach_port_t;
}

#[cfg(test)]
mod tests {
    use super::value_in_arguments;

    #[test]
    fn reads_whose_work_a_process_is_after_its_arguments_never_from_them() {
        let kept = |count: i32, rest: &str| {
            let mut kept = count.to_ne_bytes().to_vec();
            kept.extend_from_slice(rest.as_bytes());
            value_in_arguments(&kept, "ALTHAR_WORK")
        };
        let grep = "/bin/grep\0\0\0\0grep\0ALTHAR_WORK=task:other\0PATH=/bin\0ALTHAR_WORK=task:t1\0\0ptr=\0";
        assert_eq!(kept(2, grep).as_deref(), Some("task:t1"));
        assert_eq!(kept(1, "/bin/sh\0sh\0HOME=/h\0"), None);
        // What the kernel keeps after the environment isn't of it.
        assert_eq!(
            kept(1, "/bin/sh\0sh\0HOME=/h\0\0ALTHAR_WORK=task:t1\0"),
            None
        );
        assert_eq!(kept(1, "/bin/sh"), None);
    }
}
