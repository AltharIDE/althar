//! Chromium's own sandbox round what a page runs, as Electron had it for every page: a page an agent opens is anyone's,
//! and what it breaks into in its renderer must find nothing of the person's there.
//!
//! On Linux Chromium makes it of user namespaces, which any process may usually have. Where it can't, Chromium doesn't
//! start at all rather than run without, so the helper looks first ([`usable`]): as root, which Chromium refuses to
//! sandbox; or where the system keeps namespaces from programs it doesn't know, as Ubuntu does (24.04 and later) unless
//! an AppArmor profile names them, which Althar's deb brings for the helper beside the app
//! (apps/native/scripts/package). There a page runs without it, as an AppImage of Electron's Althar did, and the helper
//! says so, for main.log.
//!
//! On macOS each subprocess shuts itself in as it starts, before CEF's framework is loaded, by the library CEF brings for
//! it ([`enter`]), under rules the browser's process hands it.
//!
//! On Windows the program that starts Chromium's processes must have the sandbox built in, which only CEF's own starter
//! does: the helper that ships is that starter, with this crate as its library.

use std::ffi::c_void;
use std::path::Path;

/// Whether Chromium can sandbox its processes here: tried as it does it, a user namespace with another namespace made in
/// it, in a child that does nothing else. Asked before any thread starts, as a fork carries only its own.
#[cfg(target_os = "linux")]
pub fn usable(_: &Path, _: *mut c_void) -> bool {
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

/// Whether CEF's download brought the library its subprocesses shut themselves in with.
#[cfg(target_os = "macos")]
pub fn usable(cef_dir: &Path, _: *mut c_void) -> bool {
    cef_dir.join(LIBRARY).is_file()
}

#[cfg(target_os = "macos")]
const LIBRARY: &str = "Chromium Embedded Framework.framework/Libraries/libcef_sandbox.dylib";

/// Shuts this process in, where it is a subprocess Chromium gave rules for: nothing else runs in one before. One that
/// can't be goes no further, as Chromium's own don't, rather than show a page outside it. It holds for as long as the
/// process lasts.
#[cfg(target_os = "macos")]
pub fn enter(cef_dir: &Path, args: &cef::MainArgs) -> Result<(), String> {
    use std::ffi::{c_char, c_int};

    let ruled =
        std::env::args_os().any(|arg| arg.to_string_lossy().starts_with("--seatbelt-client="));
    if !ruled {
        return Ok(());
    }
    type Initialize = unsafe extern "C" fn(c_int, *mut *mut c_char) -> *mut c_void;
    // SAFETY: CEF's own library, whose one function takes the program's arguments as `main` has them (cef_sandbox_mac.h),
    // called on the process's one thread.
    let context = unsafe {
        let library =
            libloading::Library::new(cef_dir.join(LIBRARY)).map_err(|why| why.to_string())?;
        let context = {
            let initialize = library
                .get::<Initialize>(b"cef_sandbox_initialize\0")
                .map_err(|why| why.to_string())?;
            initialize(args.argc, args.argv)
        };
        // Loaded for as long as the process lasts, as its context is.
        std::mem::forget(library);
        context
    };
    if context.is_null() {
        return Err("the system took none of its rules".into());
    }
    Ok(())
}

/// Has Chromium's rules let its processes read CEF, before it starts, in the browser's process alone. They let one read
/// the bundle of the program that started it, where Chrome has its framework; Althar's is fetched into the profile, so
/// that bundle is said to be CEF's folder, which holds all a page's processes read, and nothing of the person's. The
/// rules ask it of `NSBundle` (`base::apple::MainBundlePath`), and Chromium asks it for nothing else here: CEF names its
/// framework, its resources and its subprocesses by paths of their own.
#[cfg(target_os = "macos")]
pub fn let_in(cef_dir: &Path) {
    use std::os::unix::ffi::OsStrExt as _;
    use std::sync::OnceLock;

    use objc2::runtime::{AnyObject, Imp, Sel};
    use objc2::{class, msg_send, sel};

    type BundlePath = extern "C-unwind" fn(&AnyObject, Sel) -> *mut AnyObject;
    /// The folder, an `NSString` kept for as long as the process lasts, and what `NSBundle` had answered with.
    static SAID: OnceLock<(usize, Imp)> = OnceLock::new();

    extern "C-unwind" fn bundle_path(this: &AnyObject, selector: Sel) -> *mut AnyObject {
        let Some((folder, was)) = SAID.get() else {
            return std::ptr::null_mut();
        };
        // SAFETY: `NSBundle`'s own class method; and its own `bundlePath`, called as it was, for any other bundle.
        unsafe {
            let main: *const AnyObject = msg_send![class!(NSBundle), mainBundle];
            if std::ptr::eq(this, main) {
                return *folder as *mut AnyObject;
            }
            std::mem::transmute::<Imp, BundlePath>(*was)(this, selector)
        }
    }

    let (Ok(folder), Some(method)) = (
        std::ffi::CString::new(cef_dir.as_os_str().as_bytes()),
        class!(NSBundle).instance_method(sel!(bundlePath)),
    ) else {
        return;
    };
    // SAFETY: the string is made and kept; `bundle_path` takes and gives what `bundlePath` does, and is put in its place
    // on the process's one thread, once what it reads is there.
    unsafe {
        let folder: *mut AnyObject =
            msg_send![class!(NSString), stringWithUTF8String: folder.as_ptr()];
        let folder: *mut AnyObject = msg_send![folder, retain];
        if SAID.set((folder as usize, method.implementation())).is_ok() {
            method.set_implementation(std::mem::transmute::<BundlePath, Imp>(bundle_path));
        }
    }
}

/// Whether CEF's starter program started this one, with the sandbox it made. Cargo's own build of the helper has none.
#[cfg(windows)]
pub fn usable(_: &Path, made: *mut c_void) -> bool {
    !made.is_null()
}
