//! Windows, from the system itself: every core's time, its memory and its page files.

use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::ProcessStatus::{ENUM_PAGE_FILE_INFORMATION, K32EnumPageFilesW};
use windows_sys::Win32::System::SystemInformation::{
    GetSystemInfo, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
};
use windows_sys::Win32::System::Threading::GetSystemTimes;

use super::{Cores, Memory, MemoryLevel, Swap};
use crate::machine::os::windows::size_of_u32;
use crate::machine::size::Size;

/// Every core's time so far, added up, in 100 ns. The kernel's time counts what it idled.
pub(super) fn cores() -> Option<Cores> {
    let mut times = [FILETIME::default(); 3];
    let [idle, kernel, user] = &mut times;
    // SAFETY: each is a FILETIME that lives across the call.
    let read = unsafe { GetSystemTimes(idle, kernel, user) };
    if read == 0 {
        return None;
    }
    let [idle, kernel, user] = times
        .map(|time| (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) as f64);
    let total = kernel + user;
    Some(Cores {
        busy: total - idle,
        total,
        count: u32::try_from(Size::here().cores).unwrap_or(1),
    })
}

/// What isn't there for the asking, which leaves out what it keeps as cache.
pub(super) fn memory() -> Option<Memory> {
    let mut said = MEMORYSTATUSEX {
        dwLength: size_of_u32::<MEMORYSTATUSEX>(),
        ..Default::default()
    };
    // SAFETY: it fills the struct it is given, whose size the struct says.
    let read = unsafe { GlobalMemoryStatusEx(&raw mut said) };
    (read != 0).then(|| Memory {
        used: said.ullTotalPhys.saturating_sub(said.ullAvailPhys) as f64,
        total: said.ullTotalPhys as f64,
    })
}

/// Its page files, added up; none where it keeps none.
pub(super) fn swap() -> Option<Swap> {
    /// The pages in use and all there are, as each file adds its own.
    #[derive(Default)]
    struct Pages {
        used: u64,
        total: u64,
    }

    unsafe extern "system" fn add(
        pages: *mut core::ffi::c_void,
        file: *mut ENUM_PAGE_FILE_INFORMATION,
        _name: windows_sys::core::PCWSTR,
    ) -> windows_sys::core::BOOL {
        // SAFETY: it is called, with what is given below and a page file's own numbers, only while `swap` waits for it.
        if let (Some(pages), Some(file)) =
            unsafe { (pages.cast::<Pages>().as_mut(), file.as_ref()) }
        {
            pages.used += file.TotalInUse as u64;
            pages.total += file.TotalSize as u64;
        }
        1
    }

    let mut pages = Pages::default();
    // SAFETY: `pages` lives across the call, which alone calls `add`, before it returns.
    let read = unsafe { K32EnumPageFilesW(Some(add), (&raw mut pages).cast()) };
    if read == 0 {
        return None;
    }
    let mut system = SYSTEM_INFO::default();
    // SAFETY: it fills the struct it is given.
    unsafe { GetSystemInfo(&raw mut system) };
    let page = u64::from(system.dwPageSize);
    Swap::of(pages.used * page, pages.total * page)
}

/// Windows doesn't say how its memory stands.
pub(super) fn level() -> Option<MemoryLevel> {
    None
}

/// Nor does it let a process read another's environment.
pub(super) fn value(_pid: u32, _name: &str) -> Option<String> {
    None
}
