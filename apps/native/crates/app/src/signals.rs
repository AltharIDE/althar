//! Asked to stop from outside the window: the app stops its runtime as it does when the person quits, then quits.
//!
//! - **Unix**: a signal (SIGTERM, SIGINT, or SIGHUP as the terminal it ran in closes). The handler only writes a byte
//!   to a pipe, which is all a signal handler may safely do; a thread reads it and says so on a channel the app's own
//!   thread hears.
//! - **Windows** has no signals. Where the app has a console (run from a terminal, or by a test), Ctrl+C, Ctrl+Break
//!   and the console closing come to a handler the system calls on a thread of its own, which says so on the same
//!   channel. Windows ending the session (signing out, shutting down) comes to a window, as `WM_QUERYENDSESSION`, not
//!   here: nothing hears it yet, so the app is ended as it stands, and its runtime stops itself as their pipe closes.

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

#[cfg(windows)]
mod windows {
    use std::sync::OnceLock;
    use std::time::Duration;

    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, SetConsoleCtrlHandler,
    };
    use windows_sys::core::BOOL;

    /// Where the handler says the app was asked to stop.
    static SAID: OnceLock<async_channel::Sender<()>> = OnceLock::new();

    /// How long the console's closing waits for the app to quit: the system ends the process once the handler
    /// returns, and after five seconds whether it has or not.
    const CLOSING: Duration = Duration::from_secs(4);

    /// Called by the system on a thread it makes for the call, so it may do what any thread may.
    unsafe extern "system" fn heard(event: u32) -> BOOL {
        match event {
            CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT => {
                if let Some(said) = SAID.get() {
                    let _ = said.try_send(());
                }
                // The process ends as this returns from the console's closing: the app is given what time there is
                // to stop its runtime and quit, which ends the process first.
                if event == CTRL_CLOSE_EVENT {
                    std::thread::sleep(CLOSING);
                }
                // Handled: the system's own handler, which ends the process at once, isn't called.
                1
            }
            // Signing out and shutting down come here only to a service; anything else is the next handler's.
            _ => 0,
        }
    }

    /// The channel said on once the console asks the app to stop, after which the app does what it does to quit.
    pub fn stopping() -> std::io::Result<async_channel::Receiver<()>> {
        let (said, hearing) = async_channel::bounded(1);
        if SAID.set(said).is_err() {
            return Err(std::io::Error::other("already hearing the console"));
        }
        // SAFETY: `heard` is a handler as the system calls one, and lives as long as the process.
        if unsafe { SetConsoleCtrlHandler(Some(heard), 1) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(hearing)
    }
}

#[cfg(windows)]
pub use windows::stopping;
