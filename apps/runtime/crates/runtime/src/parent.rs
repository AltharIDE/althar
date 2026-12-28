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
    //! On Windows the app hands an inherited handle as the C runtime's fd 3, a pipe Node opens by that number
    //! (apps/native/crates/shell/src/runtime/launch.rs). Taking it is to come with the runtime's Windows wave; until then
    //! this says there is none, so the program refuses to start rather than run with no app.

    use super::NoParent;

    /// The app's end of the pipe, as tokio reads and writes it.
    pub type Pipe = tokio::net::windows::named_pipe::NamedPipeClient;
    pub type Taken = std::os::windows::io::OwnedHandle;

    pub fn take() -> Result<Taken, NoParent> {
        Err(NoParent::NoPipe)
    }

    pub fn open(taken: Taken) -> Result<Pipe, NoParent> {
        use std::os::windows::io::IntoRawHandle;
        // SAFETY: the handle is owned, and given over whole; tokio asks that it be a named pipe opened for overlapped
        // work, which is what the app makes (`take`).
        Ok(unsafe { Pipe::from_raw_handle(taken.into_raw_handle()) }?)
    }
}

pub use end::{Pipe, open, take};

#[cfg(test)]
mod tests {
    use super::*;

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
