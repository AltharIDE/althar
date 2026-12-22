//! Chromium's own sandbox round what a page runs, as Electron had it for every page: a page an agent opens is anyone's,
//! and what it breaks into in its renderer must find nothing of the person's there.
//!
//! On Linux Chromium makes it of user namespaces, which any process may usually have. Where it can't, Chromium doesn't
//! start at all rather than run without, so the helper looks first ([`usable`]): as root, which Chromium refuses to
//! sandbox; or where the system keeps namespaces from programs it doesn't know, as Ubuntu does (24.04 and later) unless
//! an AppArmor profile names them, which Althar's deb brings for the helper beside the app
//! (apps/native/scripts/package). There a page runs without it, as an AppImage of Electron's Althar did, and the helper
//! says so, for main.log.

/// Whether Chromium can sandbox its processes here: tried as it does it, a user namespace with another namespace made in
/// it, in a child that does nothing else. Asked before any thread starts, as a fork carries only its own.
#[cfg(target_os = "linux")]
pub fn usable() -> bool {
    // SAFETY: a fork of a process with one thread; the child calls only what is async-signal-safe and leaves at once.
    unsafe {
        if libc::geteuid() == 0 {
            return false;
        }
        let child = libc::fork();
        if child < 0 {
            return false;
        }
        if child == 0 {
            // Ubuntu lets the first be made and takes everything it allows away: the second tells.
            let made = libc::unshare(libc::CLONE_NEWUSER) == 0
                && libc::unshare(libc::CLONE_NEWPID | libc::CLONE_NEWNET) == 0;
            libc::_exit(i32::from(!made));
        }
        let mut status = 0;
        loop {
            let waited = libc::waitpid(child, &mut status, 0);
            if waited == child {
                return libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0;
            }
            if waited < 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
                return false;
            }
        }
    }
}

/// macOS and Windows: not yet (`althar_web`'s documentation says what each needs).
#[cfg(not(target_os = "linux"))]
pub fn usable() -> bool {
    false
}
