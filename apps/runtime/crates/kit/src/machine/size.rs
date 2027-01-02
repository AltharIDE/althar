//! How much there is of this computer, as Node says it (`os.cpus().length`, `os.totalmem()`): how many agents work at once
//! is worked out from it (packages/runtime/src/kit/machine/atOnce.ts).

use std::sync::OnceLock;

/// Its cores, and all its memory in bytes: none where it doesn't say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cores: usize,
    pub memory: u64,
}

impl Size {
    /// This computer's, read once.
    pub fn here() -> Self {
        static HERE: OnceLock<Size> = OnceLock::new();
        *HERE.get_or_init(|| Self {
            cores: cores(),
            memory: memory().unwrap_or(0),
        })
    }
}

#[cfg(unix)]
fn cores() -> usize {
    // SAFETY: it takes a number and gives one, and touches no memory of ours.
    usize::try_from(unsafe { libc::sysconf(libc::_SC_NPROCESSORS_ONLN) }).unwrap_or(1)
}

#[cfg(not(unix))]
fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

#[cfg(target_os = "linux")]
fn memory() -> Option<u64> {
    let said = std::fs::read_to_string("/proc/meminfo").ok()?;
    let total = said
        .lines()
        .find_map(|line| line.strip_prefix("MemTotal:"))?;
    let kilobytes: u64 = total.split_whitespace().next()?.parse().ok()?;
    Some(kilobytes * 1024)
}

#[cfg(target_os = "macos")]
fn memory() -> Option<u64> {
    let mut bytes = 0_u64;
    let mut size = size_of::<u64>();
    // SAFETY: the name ends in a nul, and the answer goes into a u64 whose size it is told.
    let failed = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&raw mut bytes).cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (failed == 0).then_some(bytes)
}

#[cfg(windows)]
fn memory() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut said = MEMORYSTATUSEX {
        dwLength: u32::try_from(size_of::<MEMORYSTATUSEX>()).ok()?,
        ..Default::default()
    };
    // SAFETY: it fills the struct it is given, whose size the struct says.
    let done = unsafe { GlobalMemoryStatusEx(&raw mut said) };
    (done != 0).then_some(said.ullTotalPhys)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn memory() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::Size;

    #[test]
    fn a_computer_has_some_of_both() {
        let here = Size::here();
        assert!(here.cores > 0);
        assert!(here.memory > 1 << 28, "{here:?}");
    }
}
