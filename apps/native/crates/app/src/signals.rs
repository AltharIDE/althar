//! Asked to stop from outside the window: the app stops its runtime as it does when the person quits, then quits.
//!
//! - **Unix**: a signal (SIGTERM, SIGINT, or SIGHUP as the terminal it ran in closes) is Quit, as Electron has it: it asks
//!   first where that would stop work, and the same signal a second time ends it at once. A system that shuts down sends it
//!   too, and ends what is left a while after, which no question holds back. The handler only writes a byte to a pipe,
//!   which is all a signal handler may safely do; a thread reads it and says so on a channel the app's own thread hears.
//! - **Windows** has no signals. Where the app has a console (a test's), Ctrl+C, Ctrl+Break and the console closing
//!   come to a handler the system calls on a thread of its own, which says so on the same channel. Windows ending the
//!   session (signing out, shutting down, restarting) comes to every top-level window: one of the app's own, never
//!   shown, on a thread of its own, hears it and says so too, and holds the system back while the app quits.

/// Why the app is asked to stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code, reason = "each system asks in ways of its own")]
pub enum Asked {
    /// By a signal: as the person quits.
    ToQuit,
    /// By the console it runs in, or a program that ends it (an installer, `taskkill`): it asks nothing.
    ToStop,
    /// The session ends, and every process with it.
    SessionEnds,
}

#[cfg(unix)]
mod unix {
    use std::sync::atomic::{AtomicI32, Ordering};

    use super::Asked;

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
    pub fn stopping() -> std::io::Result<async_channel::Receiver<Asked>> {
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
                // Heard once: the next is the system's own, which ends the process.
                action.sa_flags = libc::SA_RESTART | libc::SA_RESETHAND;
                libc::sigemptyset(&mut action.sa_mask);
                if libc::sigaction(signal, &action, std::ptr::null_mut()) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
        }
        let (said, heard) = async_channel::unbounded();
        std::thread::Builder::new()
            .name("althar-signals".into())
            .spawn(move || {
                let mut byte = 0u8;
                loop {
                    // SAFETY: reads one byte into `byte`.
                    let read = unsafe { libc::read(read, (&mut byte as *mut u8).cast(), 1) };
                    if read == 1 {
                        let _ = said.try_send(Asked::ToQuit);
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

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT, SetConsoleCtrlHandler,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW,
        WM_CLOSE, WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW,
    };
    use windows_sys::core::BOOL;

    use super::Asked;

    /// Where the handler says the app was asked to stop.
    static SAID: OnceLock<async_channel::Sender<Asked>> = OnceLock::new();

    /// How long the console's closing waits for the app to quit: the system ends the process once the handler
    /// returns, and after five seconds whether it has or not.
    const CLOSING: Duration = Duration::from_secs(4);

    /// Called by the system on a thread it makes for the call, so it may do what any thread may.
    unsafe extern "system" fn heard(event: u32) -> BOOL {
        match event {
            CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT => {
                if let Some(said) = SAID.get() {
                    let _ = said.try_send(Asked::ToStop);
                }
                // The process ends as this returns from the console's closing: the app is given what time there is
                // to stop its runtime and quit, which ends the process first.
                if event == CTRL_CLOSE_EVENT {
                    std::thread::sleep(CLOSING);
                }
                // Handled: the system's own handler, which ends the process at once, isn't called.
                1
            }
            // Signing out and shutting down come here only to a service (`session` hears them for the app); anything
            // else is the next handler's.
            _ => 0,
        }
    }

    /// The channel said on once the console or the session's end asks the app to stop, after which the app does what it
    /// does to quit.
    pub fn stopping() -> std::io::Result<async_channel::Receiver<Asked>> {
        let (said, hearing) = async_channel::bounded(1);
        if SAID.set(said).is_err() {
            return Err(std::io::Error::other("already hearing the console"));
        }
        std::thread::Builder::new()
            .name("althar-session".into())
            .spawn(|| {
                if let Err(error) = hear_session() {
                    eprintln!("Althar can't hear the session end: {error}");
                }
            })?;
        // The session is heard whether or not there is a console to hear.
        // SAFETY: `heard` is a handler as the system calls one, and lives as long as the process.
        unsafe { SetConsoleCtrlHandler(Some(heard), 1) };
        Ok(hearing)
    }

    /// The class and name of the window that hears the session end.
    const SESSION: windows_sys::core::PCWSTR = windows_sys::core::w!("AltharSession");

    /// The session's end, as each top-level window is asked and then told of it. Asked, it may end: Althar holds nothing
    /// a person would lose, as its tasks go on from where they were. Told, the app quits, and the system waits for this
    /// to return before it ends the process, up to its own five seconds.
    unsafe extern "system" fn session(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match message {
            WM_QUERYENDSESSION => 1,
            WM_ENDSESSION => {
                if w != 0 {
                    if let Some(said) = SAID.get() {
                        let _ = said.try_send(Asked::SessionEnds);
                    }
                    std::thread::sleep(CLOSING);
                }
                0
            }
            // Nobody sees this window to close it: what closes it is a program asking Althar to end, as `taskkill` and
            // an installer do, each picking a window of the process for itself. The window stays until the process goes.
            WM_CLOSE => {
                if let Some(said) = SAID.get() {
                    let _ = said.try_send(Asked::ToStop);
                }
                0
            }
            // SAFETY: the arguments are the system's own.
            _ => unsafe { DefWindowProcW(window, message, w, l) },
        }
    }

    /// Makes the window that hears the session end, and runs its messages for as long as the process lives. A
    /// message-only window wouldn't do: the system tells the session's end to top-level windows alone.
    fn hear_session() -> std::io::Result<()> {
        // SAFETY: the class's name and procedure live as long as the process, and the calls are made on the one thread
        // that owns the window.
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(session),
                hInstance: instance,
                lpszClassName: SESSION,
                ..std::mem::zeroed()
            };
            if RegisterClassW(&class) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            let window = CreateWindowExW(
                0,
                SESSION,
                SESSION,
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            if window.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use windows::stopping;
