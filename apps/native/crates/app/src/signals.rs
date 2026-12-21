//! Asked to stop by a signal (SIGTERM, SIGINT, or SIGHUP as the terminal it ran in closes): the app stops its runtime
//! as it does when the person quits, then quits.
//! The handler only writes a byte to a pipe, which is all a signal handler may safely do; a thread reads it and says so
//! on a channel the app's own thread hears.

#[cfg(unix)]
mod unix {
    use std::sync::atomic::{AtomicI32, Ordering};

    /// The pipe's writing end, for the handler.
    static WRITE: AtomicI32 = AtomicI32::new(-1);

    extern "C" fn heard(_: libc::c_int) {
        let fd = WRITE.load(Ordering::Relaxed);
        if fd >= 0 {
            let byte = 1u8;
            // SAFETY: write(2) is async-signal-safe, and the byte outlives the call.
            unsafe { libc::write(fd, (&byte as *const u8).cast(), 1) };
        }
    }

    /// The channel said on once a stop signal comes, after which the app does what it does to quit.
    pub fn stopping() -> std::io::Result<async_channel::Receiver<()>> {
        let mut fds = [0; 2];
        // SAFETY: `fds` has room for both ends.
        if unsafe { libc::pipe(fds.as_mut_ptr()) } < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // Neither end goes to a child: set on each, as macOS has no `pipe2`. A child another thread spawns between the
        // two calls would hold a pipe it never reads or writes, and nothing worse.
        for fd in fds {
            // SAFETY: `fd` is an end the call above opened.
            if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        let [read, write] = fds;
        WRITE.store(write, Ordering::Relaxed);
        for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
            // SAFETY: `heard` does only what a handler may.
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = heard as *const () as usize;
                action.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut action.sa_mask);
                if libc::sigaction(signal, &action, std::ptr::null_mut()) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
        }
        let (said, heard) = async_channel::bounded(1);
        std::thread::Builder::new()
            .name("althar-signals".into())
            .spawn(move || {
                let mut byte = 0u8;
                loop {
                    // SAFETY: reads one byte into `byte`.
                    let read = unsafe { libc::read(read, (&mut byte as *mut u8).cast(), 1) };
                    if read == 1 {
                        let _ = said.try_send(());
                    } else if read < 0
                        && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted
                    {
                        continue;
                    } else {
                        break;
                    }
                }
            })?;
        Ok(heard)
    }
}

#[cfg(unix)]
pub use unix::stopping;
