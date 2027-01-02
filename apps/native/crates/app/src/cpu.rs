//! The CPU this process has taken, on every thread, for the driver's `idle`.

use std::time::Duration;

/// How much CPU this process has taken so far, its own and the system's for it.
#[cfg(unix)]
pub fn spent() -> Duration {
    // SAFETY: `getrusage` fills the struct it is given.
    let used = unsafe {
        let mut used = std::mem::zeroed::<libc::rusage>();
        libc::getrusage(libc::RUSAGE_SELF, &mut used);
        used
    };
    let of = |time: libc::timeval| {
        Duration::from_secs(time.tv_sec as u64) + Duration::from_micros(time.tv_usec as u64)
    };
    of(used.ru_utime) + of(used.ru_stime)
}

/// How much CPU this process has taken so far, its own and the system's for it.
#[cfg(windows)]
pub fn spent() -> Duration {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let none = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let mut times = [none; 4];
    let [made, ended, kernel, user] = &mut times;
    // SAFETY: the process is this one, and each time has its own place.
    let read = unsafe { GetProcessTimes(GetCurrentProcess(), made, ended, kernel, user) };
    if read == 0 {
        return Duration::ZERO;
    }
    let of = |time: FILETIME| {
        let ticks = u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
        Duration::from_nanos(ticks * 100)
    };
    of(times[2]) + of(times[3])
}
