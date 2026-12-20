//! Windows: Job Objects, the keeper's work done here (provider-adapters/src/processes/keeper.ts, which this replaces): a
//! job that kills everything in it once nothing holds it, a process put in one before it runs a single instruction and
//! then let run, a worker's shared job weighed below the person's work, and errors named as Node names them.

use std::io;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle, RawHandle};
use std::os::windows::process::ChildExt as _;
use std::process::Child;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_BAD_EXE_FORMAT, ERROR_DIRECTORY, ERROR_FILE_NOT_FOUND,
    ERROR_INVALID_NAME, ERROR_PATH_NOT_FOUND, FILETIME, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE,
    JOB_OBJECT_CPU_RATE_CONTROL_WEIGHT_BASED, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_CPU_RATE_CONTROL_INFORMATION,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicAccountingInformation,
    JobObjectCpuRateControlInformation, JobObjectExtendedLimitInformation,
    QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, ResumeThread, SetPriorityClass, TerminateProcess,
    WaitForSingleObject,
};

/// The exit code a process killed from outside is given, as libuv's `TerminateProcess(handle, 1)` gives it.
pub(crate) const KILLED: u32 = 1;

/// A window shown hidden (`SW_HIDE`), for the console a tree's processes share.
pub(crate) const HIDDEN: u16 = 0;

/// A Job Object Althar holds.
pub(crate) struct Job(OwnedHandle);

impl Job {
    /// A job of its own that kills everything in it once the last handle to it closes: when Althar stops it, and when
    /// Althar itself goes, however it goes.
    pub(crate) fn killing_on_close() -> io::Result<Self> {
        let job = Self::create(None)?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the job handle is open, and the pointer and length are of the extended limit structure this class
        // takes, which lives across the call.
        let set = unsafe {
            SetInformationJobObject(
                job.handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_u32::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>(),
            )
        };
        if set == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    /// A job of its own that reaches everything in it, to stop it, and lets what is left run when the last handle to it
    /// closes, as a Unix group's leftovers run on.
    pub(crate) fn reaching() -> io::Result<Self> {
        Self::create(None)
    }

    /// The job every background command of one worker shares (the keeper's `Resources`), named by its owner, with a CPU
    /// weight below the person's work: work-conserving, not a cap, so an idle computer still gives it every core. None
    /// where the weight can't be set, which leaves the command its own job and its lower priority.
    pub(crate) fn weighed(owner: &str) -> Option<Self> {
        let job = Self::create(Some(&format!("Local\\Althar.Worker.{owner}"))).ok()?;
        let mut cpu = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
            ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE
                | JOB_OBJECT_CPU_RATE_CONTROL_WEIGHT_BASED,
            ..Default::default()
        };
        cpu.Anonymous.Weight = 1;
        // SAFETY: the job handle is open, and the pointer and length are of the CPU rate structure this class takes,
        // which lives across the call.
        let set = unsafe {
            SetInformationJobObject(
                job.handle(),
                JobObjectCpuRateControlInformation,
                (&raw const cpu).cast(),
                size_of_u32::<JOBOBJECT_CPU_RATE_CONTROL_INFORMATION>(),
            )
        };
        (set != 0).then_some(job)
    }

    fn create(name: Option<&str>) -> io::Result<Self> {
        let wide = name.map(wide);
        let name = wide.as_ref().map_or(std::ptr::null(), |name| name.as_ptr());
        // SAFETY: no security attributes, and the name, where there is one, is a NUL-terminated UTF-16 string that
        // lives across the call.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), name) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the handle was just opened for us and nothing else owns it.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
    }

    fn handle(&self) -> HANDLE {
        self.0.as_raw_handle()
    }

    /// Puts a process in the job; what it starts from then on is in the job too.
    pub(crate) fn assign(&self, process: RawHandle) -> io::Result<()> {
        // SAFETY: both handles are open for the length of the call.
        if unsafe { AssignProcessToJobObject(self.handle(), process) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// How many processes in the job still run; none where the job can't be read.
    pub(crate) fn active(&self) -> u32 {
        let mut accounting = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // SAFETY: the job handle is open, and the pointer and length are of the accounting structure this class
        // fills, which lives across the call.
        let read = unsafe {
            QueryInformationJobObject(
                self.handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut accounting).cast(),
                size_of_u32::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>(),
                std::ptr::null_mut(),
            )
        };
        if read == 0 {
            0
        } else {
            accounting.ActiveProcesses
        }
    }

    /// Kills every process in the job; a job already empty is fine.
    pub(crate) fn terminate(&self) {
        // SAFETY: the job handle is open for the length of the call.
        unsafe { TerminateJobObject(self.handle(), KILLED) };
    }
}

/// Lets a process started suspended (`CREATE_SUSPENDED`) run: its one thread resumed.
pub(crate) fn resume(child: &Child) -> io::Result<()> {
    // SAFETY: the main thread's handle is open while the child is held.
    if unsafe { ResumeThread(child.main_thread_handle().as_raw_handle()) } == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Sets a process below what the person waits on (`BELOW_NORMAL_PRIORITY_CLASS`), which what it starts takes from it.
pub(crate) fn lower(process: RawHandle) {
    // SAFETY: the handle is open for the length of the call; where the class can't be set, it runs as it was.
    unsafe { SetPriorityClass(process, BELOW_NORMAL_PRIORITY_CLASS) };
}

/// Kills a process by its handle; one already gone keeps the code it exited with.
pub(crate) fn terminate(process: RawHandle) {
    // SAFETY: the handle is open for the length of the call.
    unsafe { TerminateProcess(process, KILLED) };
}

/// Whether a process the handle is of has exited.
pub(crate) fn exited(process: RawHandle) -> bool {
    // SAFETY: the handle is open for the length of the call; a wait of no time only looks.
    unsafe { WaitForSingleObject(process, 0) == WAIT_OBJECT_0 }
}

/// A process opened by its pid with `access`, closed when dropped; none where it is gone or can't be opened.
pub(crate) struct Opened(HANDLE);

impl Opened {
    pub(crate) fn pid(pid: u32, access: u32) -> Option<Self> {
        // SAFETY: OpenProcess takes plain values and returns a handle we own, or null.
        let handle = unsafe { OpenProcess(access, 0, pid) };
        (!handle.is_null()).then_some(Self(handle))
    }

    pub(crate) fn handle(&self) -> HANDLE {
        self.0
    }

    /// When the process started, its kernel time and its user time, as Windows counts them: 100 ns since 1601.
    pub(crate) fn times(&self) -> Option<(u64, u64, u64)> {
        let mut created = FILETIME::default();
        let mut ended = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: the handle is open, and each pointer is to a FILETIME that lives across the call.
        let read = unsafe {
            GetProcessTimes(
                self.0,
                &raw mut created,
                &raw mut ended,
                &raw mut kernel,
                &raw mut user,
            )
        };
        (read != 0).then(|| (ticks(created), ticks(kernel), ticks(user)))
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: the handle is ours, open, and closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

/// Whether the process `pid` runs.
pub(crate) fn process_alive(pid: u32) -> bool {
    Opened::pid(pid, PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION).is_some_and(
        |process| {
            // SAFETY: the handle is open while `process` is held; a wait of no time only looks.
            unsafe { WaitForSingleObject(process.handle(), 0) == WAIT_TIMEOUT }
        },
    )
}

/// Kills the process `pid`; one already gone is fine.
pub(crate) fn terminate_pid(pid: u32) {
    if let Some(process) = Opened::pid(pid, PROCESS_TERMINATE) {
        terminate(process.handle());
    }
}

/// A FILETIME as one number.
pub(crate) fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// Milliseconds since the Unix epoch of a time in Windows' ticks (100 ns since 1601), its part of a millisecond cut
/// off, as .NET's `fff` writes it.
pub(crate) fn millis_of_ticks(ticks: u64) -> i64 {
    /// Milliseconds from 1601 to 1970.
    const EPOCH: i64 = 11_644_473_600_000;
    i64::try_from(ticks / 10_000).unwrap_or(i64::MAX) - EPOCH
}

/// An error's name as Node (libuv) gives it for a command that couldn't start (`ENOENT`); none for one it would name
/// otherwise.
pub(crate) fn error_name(code: i32) -> Option<&'static str> {
    match u32::try_from(code).ok()? {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_INVALID_NAME | ERROR_DIRECTORY => {
            Some("ENOENT")
        }
        ERROR_ACCESS_DENIED => Some("EPERM"),
        ERROR_BAD_EXE_FORMAT => Some("EFTYPE"),
        // ERROR_ELEVATION_REQUIRED
        740 => Some("EACCES"),
        // ERROR_NOT_ENOUGH_MEMORY, ERROR_OUTOFMEMORY
        8 | 14 => Some("ENOMEM"),
        _ => None,
    }
}

/// A string as Windows' wide functions take it: UTF-16, ending in NUL.
pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A structure's size as Windows' functions take it.
pub(crate) fn size_of_u32<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_start_as_dotnet_writes_it() {
        // 2026-10-19T10:00:00.123Z, and 4567 ticks more: cut off, not rounded.
        let at = (1_792_404_000_123_i64 + 11_644_473_600_000) as u64 * 10_000 + 4_567;
        assert_eq!(millis_of_ticks(at), 1_792_404_000_123);
        assert_eq!(error_name(2), Some("ENOENT"));
        assert_eq!(error_name(5), Some("EPERM"));
    }
}
