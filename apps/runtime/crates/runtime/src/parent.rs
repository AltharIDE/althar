//! The runtime's end of the pipe the app starts it with (parent/pipeParent.ts, `pipeHere` and `pipeOn`): fd 3, after
//! stdin, stdout and stderr, and only where the app says it did. Nothing else is taken for the app: a runtime started
//! any other way refuses to start, whatever its fd 3 is, rather than speak to it.

/// The descriptor the app hands the runtime its end of their pipe on.
pub const PARENT_FD: i32 = 3;

/// Why there is no app to serve.
#[derive(Debug, thiserror::Error)]
pub enum NoParent {
    /// The app didn't say it started this (`ALTHAR_PARENT`).
    #[error("Not started by Electron or the native app: no parent to serve")]
    NotStartedByIt,
    /// The descriptor isn't what the app hands a runtime.
    #[error("The native app's pipe isn't on fd {PARENT_FD}")]
    NoPipe,
    #[error("The native app's pipe couldn't be read: {0}")]
    Unusable(#[from] std::io::Error),
}

/// Whether the app says it started this, by what `ALTHAR_PARENT` was.
pub fn started_by_app(parent: Option<&str>) -> Result<(), NoParent> {
    match parent {
        Some("pipe") => Ok(()),
        _ => Err(NoParent::NotStartedByIt),
    }
}

#[cfg(unix)]
mod end {
    use std::os::fd::{FromRawFd, OwnedFd};
    use std::os::unix::net::UnixStream;

    use rustix::fs::{FileType, fstat};
    use rustix::io::{FdFlags, fcntl_setfd};

    use super::{NoParent, PARENT_FD};

    /// The app's end of the pipe, as tokio reads and writes it.
    pub type Pipe = tokio::net::UnixStream;

    /// Takes the app's pipe on fd 3: one end of a socket pair, which no program the runtime starts inherits.
    ///
    /// Called once, as the program starts, before it opens anything: fd 3 is then the app's, or nobody's.
    pub fn take() -> Result<UnixStream, NoParent> {
        // SAFETY: nothing in this process has opened a descriptor yet, so whatever fd 3 is came from whoever started it
        // and nothing else here owns it; where it isn't open at all, only `fstat` below is asked of it, which says so.
        let fd = unsafe { OwnedFd::from_raw_fd(PARENT_FD) };
        let is_socket =
            fstat(&fd).is_ok_and(|stat| FileType::from_raw_mode(stat.st_mode) == FileType::Socket);
        if !is_socket {
            // Not ours to close, whatever it is.
            std::mem::forget(fd);
            return Err(NoParent::NoPipe);
        }
        fcntl_setfd(&fd, FdFlags::CLOEXEC).map_err(std::io::Error::from)?;
        let stream = UnixStream::from(fd);
        stream.set_nonblocking(true)?;
        Ok(stream)
    }

    /// The pipe for tokio, from within its runtime.
    pub fn open(taken: UnixStream) -> Result<Pipe, NoParent> {
        Ok(tokio::net::UnixStream::from_std(taken)?)
    }
}

#[cfg(windows)]
mod end {
    //! On Windows the app hands its pipe as the C runtime's fd 3: a handle inherited, listed in the table a C program's
    //! descriptors are made from (`STARTUPINFO`'s `lpReserved2`: how many there are, a byte of flags for each, then a
    //! handle for each; apps/native/crates/shell/src/runtime/launch/windows.rs). It is read from there, as the C
    //! runtime ends a program that asks it for a descriptor that isn't open.

    use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle, RawHandle};

    use windows_sys::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
    use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType};
    use windows_sys::Win32::System::Threading::{GetStartupInfoW, STARTUPINFOW};

    use super::{NoParent, PARENT_FD, handle_in};

    /// The app's end of the pipe, as tokio reads and writes it.
    pub type Pipe = tokio::net::windows::named_pipe::NamedPipeClient;

    /// Takes the app's pipe on fd 3, which no program the runtime starts inherits.
    ///
    /// Called once, as the program starts, before it opens anything.
    pub fn take() -> Result<OwnedHandle, NoParent> {
        // SAFETY: zeroed is a valid STARTUPINFOW, which the call fills in with what this process was started with.
        let started = unsafe {
            let mut started: STARTUPINFOW = std::mem::zeroed();
            GetStartupInfoW(&mut started);
            started
        };
        if started.lpReserved2.is_null() {
            return Err(NoParent::NoPipe);
        }
        // SAFETY: Windows keeps the table it was given, of the length it says, for as long as the process lives.
        let table = unsafe {
            std::slice::from_raw_parts(started.lpReserved2, usize::from(started.cbReserved2))
        };
        let descriptor = usize::try_from(PARENT_FD).map_err(|_| NoParent::NoPipe)?;
        let handle = handle_in(table, descriptor).ok_or(NoParent::NoPipe)? as HANDLE;
        // SAFETY: asks what a handle is, which says it is nothing known where it isn't one.
        if unsafe { GetFileType(handle) } != FILE_TYPE_PIPE {
            return Err(NoParent::NoPipe);
        }
        // SAFETY: the app's end of the pipe, handed over whole, which nothing else in this process has touched.
        let taken = unsafe { OwnedHandle::from_raw_handle(handle as RawHandle) };
        // SAFETY: the handle just taken.
        if unsafe { SetHandleInformation(taken.as_raw_handle() as HANDLE, HANDLE_FLAG_INHERIT, 0) }
            == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        Ok(taken)
    }

    /// The pipe for tokio, from within its runtime.
    pub fn open(taken: OwnedHandle) -> Result<Pipe, NoParent> {
        // SAFETY: the handle is owned, and given over whole; tokio asks that it be a named pipe opened for overlapped
        // work, which is what the app makes (`control_pipe`).
        Ok(unsafe { Pipe::from_raw_handle(taken.into_raw_handle()) }?)
    }
}

/// The handle a C program's table of descriptors has for one, where it is open: how many there are as a C `int`, a byte of
/// flags for each, then a handle for each, wherever that falls.
#[cfg(any(windows, test))]
fn handle_in(table: &[u8], descriptor: usize) -> Option<usize> {
    const OPEN: u8 = 0x01;
    const HANDLE: usize = size_of::<usize>();
    let (count, rest) = table.split_first_chunk()?;
    let count = usize::try_from(i32::from_ne_bytes(*count)).ok()?;
    let (flags, handles) = rest.split_at_checked(count)?;
    if flags.get(descriptor)? & OPEN == 0 {
        return None;
    }
    let at = descriptor.checked_mul(HANDLE)?;
    let handle = handles.get(at..)?.first_chunk()?;
    Some(usize::from_ne_bytes(*handle))
}

pub use end::{Pipe, open, take};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_apps_pipe_from_the_table_of_descriptors_a_program_is_started_with() {
        let table = |open: &[u8]| -> Vec<u8> {
            let mut table = i32::try_from(open.len()).unwrap().to_ne_bytes().to_vec();
            table.extend(open);
            table.extend((0..open.len()).flat_map(|at| (0x100 + at).to_ne_bytes()));
            table
        };
        // As the app writes it: stdin a device, the others pipes.
        let whole = table(&[0x41, 0x09, 0x09, 0x09]);
        assert_eq!(handle_in(&whole, 3), Some(0x103));
        assert_eq!(handle_in(&table(&[0x41, 0x09, 0x09, 0x08]), 3), None);
        assert_eq!(handle_in(&table(&[0x41, 0x09, 0x09]), 3), None);
        assert_eq!(handle_in(&whole[..whole.len() - 1], 3), None);
        assert_eq!(handle_in(&(-1i32).to_ne_bytes(), 3), None);
        assert_eq!(handle_in(&[], 3), None);
    }

    #[test]
    fn serves_no_one_but_the_app() {
        assert!(started_by_app(Some("pipe")).is_ok());
        for other in [None, Some(""), Some("electron")] {
            assert_eq!(
                started_by_app(other).unwrap_err().to_string(),
                "Not started by Electron or the native app: no parent to serve"
            );
        }
    }
}
