//! Crash reports from this launch (apps/desktop/src/main/diagnostics/crashes.ts): once the preferences and the install
//! are read, from a release build, while their own switch is on and DO_NOT_TRACK isn't set. Their first: a native crash
//! since the last launch, once each. Then the app's own panics, and what the runtime couldn't handle, each masked as
//! Report a problem masks.
//!
//! Electron's Crashpad wrote a minidump of each native crash and Althar said only that it happened, when, and in which
//! process. The native app writes no minidump: a crash leaves a marker instead (`Crashpad/native/<id>.crash`, naming
//! the process), written by a signal handler as it goes, which the next launch says exactly as it said a minidump.
//! Electron's own minidumps, where Althar ran under Electron in the same folder, are still read and said once.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use super::crash_reports::{CrashReports, MOST_A_LAUNCH, NATIVE_FOLDER, Thrown, new_crashes};
use super::logs::MainLog;
use super::mask::MaskOptions;

/// Who the person is on this computer, and the computer, as a report hides them: their home (`ALTHAR_CODE_HOME` where
/// the build honours test hooks), their name, and this computer's.
pub fn mask_here(test_hooks: bool) -> MaskOptions {
    let env = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
    let home = test_hooks
        .then(|| env("ALTHAR_CODE_HOME"))
        .flatten()
        .or_else(|| Some(std::env::home_dir()?.to_string_lossy().into_owned()))
        .unwrap_or_default();
    MaskOptions {
        home,
        user: user_name(),
        device: host_name(),
        names: Vec::new(),
    }
}

/// The person's name on this computer, as Node's `userInfo().username` says it.
fn user_name() -> Option<String> {
    #[cfg(unix)]
    {
        // SAFETY: getpwuid returns a pointer into static storage, or null; its name is NUL-terminated.
        unsafe {
            let entry = libc::getpwuid(libc::getuid());
            if !entry.is_null() && !(*entry).pw_name.is_null() {
                return Some(
                    std::ffi::CStr::from_ptr((*entry).pw_name)
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
}

/// This computer's name, as Node's `hostname()` says it.
pub fn host_name() -> Option<String> {
    #[cfg(unix)]
    {
        let mut name = [0u8; 256];
        // SAFETY: the buffer is as long as said; gethostname NUL-terminates what fits.
        if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } == 0 {
            let end = name
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(name.len());
            return Some(String::from_utf8_lossy(&name[..end]).into_owned());
        }
        None
    }
    #[cfg(not(unix))]
    {
        std::env::var("COMPUTERNAME").ok()
    }
}

/// The reports this launch sends, once they are started: what panics before then is logged alone.
static REPORTS: OnceLock<CrashReports> = OnceLock::new();

/// Says each native crash since the last launch, and sends what fails from here on.
pub fn start(reports: CrashReports, crash_dumps: PathBuf, profile: PathBuf) {
    let sending = reports.clone();
    let _ = REPORTS.set(reports);
    let _ = std::thread::Builder::new()
        .name("althar-native-crashes".into())
        .spawn(move || {
            for crash in new_crashes(&crash_dumps, &profile) {
                sending.native(&crash.process, crash.at);
            }
            for (thrown, at, kept) in unsaid(&crash_dumps.join(NATIVE_FOLDER)) {
                sending.panicked(&thrown, Some(at), forget(kept));
            }
        });
}

/// The most places a panic's stack says, the nearest first.
const DEEPEST: usize = 40;

/// Where the program is now, a line for each place, as V8 writes a stack, which a crash report reads: by function, file
/// and line where the program carries its symbols, as a development build does, and by how far into the program or
/// library it is where it doesn't, which that same build's symbols can name.
fn stack_here() -> String {
    let mut lines = Vec::new();
    backtrace::trace(|frame| {
        let at = frame.ip() as usize;
        let mut named = false;
        backtrace::resolve_frame(frame, |symbol| {
            let (Some(name), Some(file), Some(line)) =
                (symbol.name(), symbol.filename(), symbol.lineno())
            else {
                return;
            };
            named = true;
            let column = symbol.colno().unwrap_or(1);
            lines.push(format!(
                "    at {name:#} ({}:{line}:{column})",
                file.display()
            ));
        });
        if !named {
            let (module, base) = module_of(frame);
            lines.push(format!("    at {module}+{:#x}", at.saturating_sub(base)));
        }
        lines.len() < DEEPEST
    });
    // What says the panic comes first, and isn't where it was.
    if let Some(began) = (lines.iter()).rposition(|line| line.contains("rust_begin_unwind")) {
        lines.drain(..=began);
    }
    lines.join("\n")
}

/// The program or library a frame is in, by its file's name, and where it was loaded.
fn module_of(frame: &backtrace::Frame) -> (String, usize) {
    #[cfg(unix)]
    {
        // SAFETY: `dladdr` fills the struct where it knows the address, and names a file that stays loaded.
        unsafe {
            let mut info: libc::Dl_info = std::mem::zeroed();
            if libc::dladdr(frame.ip().cast_const(), &mut info) != 0 && !info.dli_fname.is_null() {
                let file = std::ffi::CStr::from_ptr(info.dli_fname).to_string_lossy();
                let name = file.rsplit('/').next().unwrap_or_default().to_owned();
                return (name, info.dli_fbase as usize);
            }
        }
        ("unknown".to_owned(), 0)
    }
    #[cfg(not(unix))]
    {
        let base = frame.module_base_address().map_or(0, |base| base as usize);
        (
            module_named(base).unwrap_or_else(|| "unknown".to_owned()),
            base,
        )
    }
}

/// The file name of the program or library loaded at `base`: a module's handle is where it is loaded.
#[cfg(windows)]
fn module_named(base: usize) -> Option<String> {
    use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
    if base == 0 {
        return None;
    }
    let mut path = [0_u16; 1024];
    // SAFETY: it writes at most the length it is given, and only reads the handle.
    let length = unsafe { GetModuleFileNameW(base as _, path.as_mut_ptr(), path.len() as u32) };
    let path = String::from_utf16_lossy(path.get(..length as usize)?);
    let name = path.rsplit('\\').next()?;
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(not(any(unix, windows)))]
fn module_named(_: usize) -> Option<String> {
    None
}

/// A panic's message, where it was, and how it came there.
fn panic_thrown(info: &std::panic::PanicHookInfo<'_>) -> Thrown {
    let payload = info.payload();
    let said = payload
        .downcast_ref::<&str>()
        .map(|said| (*said).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "Box<dyn Any>".to_owned());
    let at = info
        .location()
        .map(|at| format!(" (at {}:{}:{})", at.file(), at.line(), at.column()))
        .unwrap_or_default();
    Thrown {
        name: "panic".to_owned(),
        message: format!("{said}{at}"),
        stack: stack_here(),
    }
}

/// A panic on the disk until its report went, so one Althar ends with, or that couldn't go, is said by the next launch: as
/// main.log has it, masked before it leaves as any report is.
fn keep(folder: &Path, thrown: &Thrown) -> Option<PathBuf> {
    let path = folder.join(format!("{}.panic", uuid::Uuid::new_v4()));
    let said = serde_json::json!({ "message": thrown.message, "stack": thrown.stack });
    std::fs::create_dir_all(folder).ok()?;
    std::fs::write(&path, said.to_string()).ok()?;
    Some(path)
}

fn forget(kept: PathBuf) -> Box<dyn FnOnce() + Send> {
    Box::new(move || {
        let _ = std::fs::remove_file(kept);
    })
}

/// The panics earlier launches kept whose reports never went, the latest first, as many as a launch sends; older ones go.
fn unsaid(folder: &Path) -> Vec<(Thrown, SystemTime, PathBuf)> {
    // What this launch keeps is its own to send.
    let ours = KEPT.lock().unwrap_or_else(|held| held.into_inner());
    let mut found: Vec<(SystemTime, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|kind| kind == "panic"))
        .filter(|entry| !ours.contains(&entry.path()))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    drop(ours);
    found.sort();
    found.reverse();
    let mut said = Vec::new();
    for (at, path) in found {
        let read = std::fs::read(&path).ok();
        let read = read.and_then(|read| serde_json::from_slice::<serde_json::Value>(&read).ok());
        let text = |key: &str| Some(read.as_ref()?.get(key)?.as_str()?.to_owned());
        match (text("message"), text("stack")) {
            (Some(message), Some(stack)) if said.len() < MOST_A_LAUNCH => {
                let name = "panic".to_owned();
                said.push((
                    Thrown {
                        name,
                        message,
                        stack,
                    },
                    at,
                    path,
                ));
            }
            _ => forget(path)(),
        }
    }
    said
}

/// The panics this launch kept.
static KEPT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Watches the app's own panics: each one into main.log, as Electron's main kept an uncaught error, onto the disk under
/// `crash_dumps` while the person's switch is on, and, once crash reports are started, sent. What Rust does with a panic stays as it was.
pub fn watch_panics(log: MainLog, crash_dumps: &Path) {
    let folder = crash_dumps.join(NATIVE_FOLDER);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thrown = panic_thrown(info);
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_owned();
        log.error(
            "Uncaught in the main process",
            &[
                ("error", thrown.message.clone().into()),
                ("thread", thread.into()),
                ("stack", thrown.stack.clone().into()),
            ],
        );
        log.file.flush(std::time::Duration::from_millis(500));
        // Before they start, whether the person has them on isn't read yet: the next launch knows.
        let reports = REPORTS.get();
        let kept = reports
            .is_none_or(CrashReports::allowed)
            .then(|| keep(&folder, &thrown))
            .flatten();
        if let (Some(kept), Ok(mut all)) = (&kept, KEPT.try_lock()) {
            all.push(kept.clone());
        }
        if let Some(reports) = reports {
            let done = kept.map_or_else(|| Box::new(|| {}) as Box<dyn FnOnce() + Send>, forget);
            reports.panicked(&thrown, None, done);
        }
        before(info);
    }));
}

/// Leaves a marker for each native crash of this process, for the next launch to say (unix: a fatal signal's handler
/// writes it, then hands the signal on to what handled it before; Windows: the filter the system calls with an exception
/// nothing handled, which then goes on to the filter before it and to Windows' own report). An abort on Windows ends the
/// process with no filter called: a panic that aborts is said by `watch_panics` first.
pub fn watch_native_crashes(crash_dumps: &Path) {
    native::watch(&crash_dumps.join(NATIVE_FOLDER));
}

#[cfg(windows)]
mod native {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_WRITE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CREATE_ALWAYS, CreateFileW, FILE_ATTRIBUTE_NORMAL, WriteFile,
    };
    use windows_sys::Win32::System::Diagnostics::Debug::{
        EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, LPTOP_LEVEL_EXCEPTION_FILTER,
        SetUnhandledExceptionFilter,
    };

    /// Where this launch's marker goes, made before any crash, so the filter only opens and writes.
    static MARKER: OnceLock<Vec<u16>> = OnceLock::new();
    static BEFORE: OnceLock<LPTOP_LEVEL_EXCEPTION_FILTER> = OnceLock::new();

    unsafe extern "system" fn crashed(exception: *const EXCEPTION_POINTERS) -> i32 {
        if let Some(path) = MARKER.get() {
            // SAFETY: the path is NUL-terminated and lives as long as the process; the handle is this function's own.
            unsafe {
                let file = CreateFileW(
                    path.as_ptr(),
                    GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    CREATE_ALWAYS,
                    FILE_ATTRIBUTE_NORMAL,
                    std::ptr::null_mut(),
                );
                if file != INVALID_HANDLE_VALUE {
                    let said = b"main\n";
                    let mut written = 0;
                    WriteFile(
                        file,
                        said.as_ptr(),
                        said.len() as u32,
                        &mut written,
                        std::ptr::null_mut(),
                    );
                    CloseHandle(file);
                }
            }
        }
        match BEFORE.get().copied().flatten() {
            // SAFETY: the filter the system had, given what the system gave this one.
            Some(before) => unsafe { before(exception) },
            None => EXCEPTION_CONTINUE_SEARCH,
        }
    }

    pub fn watch(folder: &Path) {
        if std::fs::create_dir_all(folder).is_err() {
            return;
        }
        let path = folder.join(format!("{}.crash", uuid::Uuid::new_v4()));
        let path = path.as_os_str().encode_wide().chain([0]).collect();
        if MARKER.set(path).is_err() {
            return;
        }
        // SAFETY: `crashed` is a filter as the system calls one, and lives as long as the process.
        let _ = BEFORE.set(unsafe { SetUnhandledExceptionFilter(Some(crashed)) });
    }
}

#[cfg(unix)]
mod native {
    use std::ffi::CString;
    use std::path::Path;
    use std::sync::OnceLock;

    /// Where this launch's marker goes, made before any crash, so the handler only opens and writes.
    static MARKER: OnceLock<CString> = OnceLock::new();
    const SIGNALS: [libc::c_int; 5] = [
        libc::SIGSEGV,
        libc::SIGBUS,
        libc::SIGILL,
        libc::SIGFPE,
        libc::SIGABRT,
    ];
    /// What handled each signal before, put back as the marker is written: read before this handler is installed.
    static BEFORE: OnceLock<[Option<libc::sigaction>; 5]> = OnceLock::new();

    extern "C" fn crashed(
        signal: libc::c_int,
        _info: *mut libc::siginfo_t,
        _context: *mut libc::c_void,
    ) {
        if let Some(path) = MARKER.get() {
            // SAFETY: open, write and close are async-signal-safe; the path was made before.
            unsafe {
                let fd = libc::open(
                    path.as_ptr(),
                    libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC,
                    0o600,
                );
                if fd >= 0 {
                    let said = b"main\n";
                    let _ = libc::write(fd, said.as_ptr().cast(), said.len());
                    libc::close(fd);
                }
            }
        }
        // What handled it before handles it now: a fault happens again as this returns, an abort raises again.
        let before = SIGNALS
            .iter()
            .position(|one| *one == signal)
            .and_then(|at| BEFORE.get().and_then(|before| before[at]));
        // SAFETY: sigaction and signal are async-signal-safe.
        unsafe {
            match before {
                Some(before) => {
                    libc::sigaction(signal, &before, std::ptr::null_mut());
                }
                None => {
                    libc::signal(signal, libc::SIG_DFL);
                }
            }
        }
    }

    pub fn watch(folder: &Path) {
        if std::fs::create_dir_all(folder).is_err() {
            return;
        }
        let path = folder.join(format!("{}.crash", uuid::Uuid::new_v4()));
        let Ok(path) = CString::new(path.to_string_lossy().into_owned()) else {
            return;
        };
        if MARKER.set(path).is_err() {
            return;
        }
        let mut before: [Option<libc::sigaction>; 5] = [None; 5];
        for (at, signal) in SIGNALS.iter().enumerate() {
            // SAFETY: a zeroed sigaction is valid for sigaction to fill.
            unsafe {
                let mut was: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(*signal, std::ptr::null(), &mut was) == 0 {
                    before[at] = Some(was);
                }
            }
        }
        let _ = BEFORE.set(before);
        for signal in SIGNALS {
            // SAFETY: a zeroed sigaction is valid; the handler only does async-signal-safe work.
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = crashed as *const () as libc::sighandler_t;
                action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
                libc::sigemptyset(&mut action.sa_mask);
                libc::sigaction(signal, &action, std::ptr::null_mut());
            }
        }
    }
}

/// The reports, where they started.
pub fn reports() -> Option<&'static CrashReports> {
    REPORTS.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_the_person_s_home_and_name_and_this_computer() {
        let mask = mask_here(false);
        assert!(!mask.home.is_empty());
        assert!(mask.device.is_some());
    }

    #[test]
    fn says_a_panic_by_its_message_and_where_it_was() {
        let caught = std::sync::Arc::new(std::sync::Mutex::new(None));
        let kept = caught.clone();
        let before = std::panic::take_hook();
        // The hook is the whole process's: another test's panic, meant there, isn't this one's.
        let this = std::thread::current().id();
        std::panic::set_hook(Box::new(move |info| {
            if std::thread::current().id() == this {
                *kept.lock().unwrap() = Some(panic_thrown(info))
            }
        }));
        let _ = std::panic::catch_unwind(|| panic!("the store went away"));
        std::panic::set_hook(before);
        let thrown = caught.lock().unwrap().clone().unwrap();
        assert_eq!(thrown.name, "panic");
        let lines: Vec<&str> = thrown.stack.lines().collect();
        assert!((1..=DEEPEST).contains(&lines.len()), "{lines:?}");
        assert!(
            lines.iter().all(|line| line.starts_with("    at ")),
            "{lines:?}"
        );
        assert!(
            thrown.message.starts_with("the store went away (at "),
            "{}",
            thrown.message
        );
        assert!(thrown.message.contains("crashes.rs:"));
    }

    #[test]
    fn leaves_a_marker_the_next_launch_says_once_when_a_process_crashes() {
        let folder = tempfile::tempdir().unwrap();
        let profile = tempfile::tempdir().unwrap();
        // A crashing child, as the app would be: its marker written by the handler, its death handed on.
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "diagnostics::crashes::tests::crashes_when_told",
                "--nocapture",
            ])
            .env("ALTHAR_TEST_CRASH_INTO", folder.path())
            .output()
            .unwrap();
        assert!(!child.status.success());
        let crashes = new_crashes(folder.path(), profile.path());
        assert_eq!(
            crashes.len(),
            1,
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        assert_eq!(crashes[0].process, "main");
        assert!(new_crashes(folder.path(), profile.path()).is_empty());
    }

    #[test]
    fn keeps_a_panic_until_its_report_went_and_the_next_launch_reads_one_that_didnt() {
        let folder = tempfile::tempdir().unwrap();
        let thrown = Thrown {
            name: "panic".into(),
            message: "the store went away (at store.rs:1:1)".into(),
            stack: "    at althar-native+0x10".into(),
        };
        let kept = keep(folder.path(), &thrown).unwrap();
        std::fs::write(folder.path().join("half.panic"), "{").unwrap();
        std::fs::write(folder.path().join("other.crash"), "main").unwrap();
        let mut said = unsaid(folder.path());
        assert_eq!(said.len(), 1);
        let (read, _, path) = said.remove(0);
        assert_eq!((read, &path), (thrown, &kept));
        // Not gone, it is there for the launch after; gone, it isn't, nor what can't be read.
        assert_eq!(unsaid(folder.path()).len(), 1);
        forget(path)();
        assert!(unsaid(folder.path()).is_empty());
        let left = std::fs::read_dir(folder.path()).unwrap().count();
        assert_eq!(left, 1);
    }

    /// Crashes, where the test above runs it.
    #[test]
    fn crashes_when_told() {
        let Some(folder) = std::env::var_os("ALTHAR_TEST_CRASH_INTO") else {
            return;
        };
        watch_native_crashes(Path::new(&folder));
        #[cfg(unix)]
        std::process::abort();
        // An abort calls no filter on Windows: a write to an address the process hasn't is a crash as one happens.
        #[cfg(windows)]
        // SAFETY: none: it crashes, as it is told to.
        unsafe {
            std::ptr::without_provenance_mut::<u8>(8).write_volatile(1);
        }
    }
}
