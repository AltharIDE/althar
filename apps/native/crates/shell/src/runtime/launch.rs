//! Starting the runtime's process: the Node it runs on, its bundle, the environment Electron's main gives it today
//! (docs/plans/native/main.md, 1.2), and its end of the control channel on fd 3.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::{Child, Command, Stdio};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{PipeEnd, Spawned, control_pipe, spawn};

use super::RuntimeOptions;
use super::proxy::{System, found, runtime_env};
use crate::diagnostics::processes::{self, Ended};
use crate::resources;

/// The descriptor the runtime finds its end of the control channel on, after stdin, stdout and stderr
/// (apps/desktop/src/runtime/parent/pipeParent.ts).
#[cfg(unix)]
pub const CONTROL_FD: i32 = 3;

/// Keeps V8's young generation to 4 MB a half, the runtime's threads' too: Node 24's V8 lets each grow to 48 MB in all and
/// never gives it back, 60 MB with nothing running and more while tasks do (docs/research/native-gates.md). A newer
/// Node's V8 gives it back by itself.
const YOUNG: &str = "--max-semi-space-size=4";

/// What Node is called, on the PATH.
const NODE: &str = if cfg!(windows) { "node.exe" } else { "node" };

/// The Node the runtime runs on, and its agents' adapters with it: the one named, else the one a packaged app carries,
/// else `ALTHAR_NODE`, else, in development, `node` on the PATH.
pub fn find_node(named: Option<&Path>) -> io::Result<PathBuf> {
    if let Some(named) = named {
        return Ok(named.to_owned());
    }
    if let Some(node) = resources::node() {
        return Ok(node);
    }
    if let Some(node) = std::env::var_os("ALTHAR_NODE").filter(|node| !node.is_empty()) {
        return Ok(PathBuf::from(node));
    }
    std::env::var_os("PATH")
        .iter()
        .flat_map(std::env::split_paths)
        .map(|folder| folder.join(NODE))
        .find(|node| node.is_file())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "no Node to run Althar's runtime on: set ALTHAR_NODE",
            )
        })
}

/// The runtime's bundle (`dist/runtime/runtime.js`, built by apps/desktop's `vite.node.config.ts`): the one named, else
/// the one a packaged app carries, else `ALTHAR_RUNTIME`, else, in development, the desktop's build in this repository.
pub fn find_bundle(named: Option<&Path>) -> io::Result<PathBuf> {
    if let Some(named) = named {
        return Ok(named.to_owned());
    }
    if let Some(bundle) = resources::runtime() {
        return Ok(bundle);
    }
    if let Some(bundle) = std::env::var_os("ALTHAR_RUNTIME").filter(|bundle| !bundle.is_empty()) {
        return Ok(PathBuf::from(bundle));
    }
    let built = resources::or_built("runtime/runtime.js");
    if built.is_file() {
        return Ok(built);
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        "no runtime bundle: build apps/desktop, or set ALTHAR_RUNTIME",
    ))
}

/// The runtime in Rust, in place of the bundle on Node: the one named, else the one a packaged app carries alone, else, in
/// development, `ALTHAR_RUNTIME_PROGRAM` (`target/debug/althar-runtime`). None is the TypeScript's, which a packaged app
/// that carries it runs, the Rust beside it or not.
pub fn find_program(named: Option<&Path>) -> Option<PathBuf> {
    let said = || {
        let said = std::env::var_os("ALTHAR_RUNTIME_PROGRAM")?;
        (!crate::services::packaged() && !said.is_empty()).then(|| said.into())
    };
    named
        .map(Path::to_owned)
        .or_else(resources::program_alone)
        .or_else(said)
}

/// The bundle a launch goes by: the one it runs, or, where `program` runs in its place, the one whose folder the adapters'
/// packages are found from, which needn't be there.
pub fn bundle_of(program: Option<&Path>, named: Option<&Path>) -> io::Result<PathBuf> {
    match (find_bundle(named), program) {
        (Err(_), Some(_)) => Ok(resources::or_built("runtime/runtime.js")),
        (found, _) => found,
    }
}

/// How the runtime is started: what it is run by, Node or itself, what that is given before the bundle, and its whole environment.
#[derive(Debug)]
pub struct Launching {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
}

/// Node's options, which steer Node itself: none reaches the runtime from the person's environment. Electron's fuses
/// kept `NODE_OPTIONS` from it (ADR-033), and its code hosts were reached over Chromium's network, which read none of
/// Node's certificates or its proxy; here everything goes over Node's. `NODE_CHANNEL_FD` and `NODE_UNIQUE_ID` would have
/// Node take fd 3 for a parent of its own; others turn certificates off (`NODE_TLS_REJECT_UNAUTHORIZED`), load code
/// (`NODE_PATH`), or write what the runtime does to a file (`NODE_V8_COVERAGE`, `NODE_DEBUG`). Only the app's own say
/// (`RuntimeOptions::env`) sets one.
fn nodes_own(name: &OsStr, windows: bool) -> bool {
    let name = name.as_encoded_bytes();
    if windows {
        name.len() >= 5 && name[..5].eq_ignore_ascii_case(b"NODE_")
    } else {
        name.starts_with(b"NODE_")
    }
}

/// Whether two names are one variable's: Windows reads a variable's name whatever its case (`Path` is `PATH`), so two
/// spellings there are one variable, and both in an environment would leave which one a process reads to chance.
/// ASCII's case, as every name the app sets or takes away is ASCII's.
fn same_name(name: &OsStr, other: &str, windows: bool) -> bool {
    if windows {
        name.eq_ignore_ascii_case(other)
    } else {
        name == other
    }
}

/// Whether the runtime gives one of Node's back to what it starts, a terminal or a project's command, as the person had
/// it (apps/desktop's pipeParent.ts, `givenBack`): a company's certificates, a registry's token (`NODE_AUTH_TOKEN`), where
/// modules are (`NODE_PATH`). Not those that steered the runtime under Electron neither (`NODE_OPTIONS`), that name a
/// parent of Node's own, or that its own Node reads again on each call and would trust any server by.
fn given_back(name: &OsStr, windows: bool) -> bool {
    const KEPT: [&str; 4] = [
        "NODE_OPTIONS",
        "NODE_CHANNEL_FD",
        "NODE_UNIQUE_ID",
        "NODE_TLS_REJECT_UNAUTHORIZED",
    ];
    nodes_own(name, windows) && !KEPT.iter().any(|kept| same_name(name, kept, windows))
}

/// glibc's malloc keeps what is freed in the middle of its heap, under a page still in use: the runtime's launch
/// without a compile cache leaves the 40 MB V8 compiled its bundles in there for the rest of its life, and what it
/// reads and sends later more (docs/research/native-gates.md, "The runtime on Node"). From 32 KiB up, an allocation is
/// then a mapping of its own, given back as it is freed. Added to the person's own tunables unless they set this one,
/// and named for the runtime to give back to what it starts as they had it (pipeParent.ts, `givenBack`), so git,
/// agents and terminals run with the person's own.
const MALLOC_TUNABLE: &str = "glibc.malloc.mmap_threshold";
const MALLOC_FROM: &str = "32768";

/// The tunables the runtime's glibc reads, where they change: on Linux, the person's with the runtime's own.
fn tunables(theirs: Option<&str>) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let ours = format!("{MALLOC_TUNABLE}={MALLOC_FROM}");
    match theirs.filter(|theirs| !theirs.is_empty()) {
        None => Some(ours),
        Some(theirs)
            if theirs
                .split(':')
                .any(|one| one.split('=').next() == Some(MALLOC_TUNABLE)) =>
        {
            None
        }
        Some(theirs) => Some(format!("{theirs}:{ours}")),
    }
}

/// How the runtime is started, as Electron's main starts it: the person's environment (`inherited`) without Node's own
/// options, then what main gives it, the proxy the system says (`system`), and the app's own say last.
pub fn launching(
    options: &RuntimeOptions,
    node: &Path,
    bundle: &Path,
    program: Option<&Path>,
    inherited: &[(OsString, OsString)],
    system: Option<System>,
) -> Launching {
    launching_on(
        cfg!(windows),
        options,
        node,
        bundle,
        program,
        inherited,
        system,
    )
}

/// [`launching`], on Windows or not: there a variable's name is read whatever its case ([`same_name`]).
fn launching_on(
    windows: bool,
    options: &RuntimeOptions,
    node: &Path,
    bundle: &Path,
    program: Option<&Path>,
    inherited: &[(OsString, OsString)],
    system: Option<System>,
) -> Launching {
    let theirs = |name: &str| -> Option<String> {
        inherited
            .iter()
            .find(|(key, _)| same_name(key, name, windows))
            .and_then(|(_, value)| value.to_str().map(str::to_owned))
    };
    let proxy = runtime_env(&found(&theirs, system), &theirs);
    let path = |path: &Path| path.as_os_str().to_owned();
    let mut env: Vec<(OsString, OsString)> = inherited
        .iter()
        .filter(|(name, _)| !nodes_own(name, windows))
        .cloned()
        .collect();
    let mut set = |name: &str, value: Option<OsString>| {
        env.retain(|(key, _)| !same_name(key, name, windows));
        if let Some(value) = value {
            env.push((name.into(), value));
        }
    };
    set("ALTHAR_PROFILE", Some(path(&options.profile)));
    // Where new tasks' folders go: the default, and the folder the person chose, which the runtime checks as each is made.
    set("ALTHAR_WORKTREES", Some(path(&options.worktrees)));
    set(
        "ALTHAR_CHOSEN_WORKTREES",
        Some(
            options
                .chosen_worktrees
                .as_deref()
                .map(path)
                .unwrap_or_default(),
        ),
    );
    set(
        "ALTHAR_APP_VERSION",
        Some(options.app_version.clone().into()),
    );
    set("ALTHAR_LOCALE_IN_USE", Some(options.locale.clone().into()));
    set("ALTHAR_LOGS", Some(path(&options.logs)));
    set("ALTHAR_COMPILE_CACHE", Some(path(&options.compile_cache)));
    // The runtime logs when its thread ran late, packaged or not, so a slowness someone reports has its evidence.
    set("ALTHAR_LAG_LOG", Some("1".into()));
    // A development build of the app, unpackaged: its workspace takes a development build of the phone's app (ADR-119).
    // Said either way.
    set(
        "ALTHAR_DEVELOPMENT",
        Some(
            if crate::services::packaged() {
                "0"
            } else {
                "1"
            }
            .into(),
        ),
    );
    // Said either way, so nothing inherited turns the person's account on.
    set(
        "ALTHAR_ACCOUNTS",
        Some(if options.accounts { "1" } else { "0" }.into()),
    );
    // The Node the agents' adapters run on: the runtime's own.
    set("ALTHAR_NODE", Some(path(node)));
    // What the runtime in Rust is told, as the bundle finds it by itself: the folder the adapters' packages are found
    // from, the bundle's, and how the person writes a time, which an app a Mac's Finder opened has no `LANG` to say.
    set("ALTHAR_PACKAGES", bundle.parent().map(path));
    set(
        "ALTHAR_LANGUAGE",
        options.language.clone().map(OsString::from),
    );
    let tuned = tunables(theirs("GLIBC_TUNABLES").as_deref());
    if let Some(tuned) = &tuned {
        set("GLIBC_TUNABLES", Some(tuned.into()));
    }
    for (name, value) in &proxy.set {
        set(name, value.clone().map(OsString::from));
    }
    // The app started it, and nothing else that might have the same fd 3 did (pipeParent.ts, `pipeHere`): said here,
    // never inherited, and taken out of the runtime's environment as it is read.
    set("ALTHAR_PARENT", Some("pipe".into()));
    let mut give_back = serde_json::Map::new();
    for (name, value) in &proxy.give_back {
        give_back.insert((*name).to_owned(), value.clone().into());
    }
    for (name, value) in inherited {
        if given_back(name, windows)
            && let (Some(name), Some(value)) = (name.to_str(), value.to_str())
        {
            give_back.insert(name.to_owned(), value.into());
        }
    }
    if tuned.is_some() {
        give_back.insert("GLIBC_TUNABLES".into(), theirs("GLIBC_TUNABLES").into());
    }
    set(
        "ALTHAR_GIVE_BACK",
        Some(serde_json::Value::Object(give_back).to_string().into()),
    );
    for (name, value) in &options.env {
        env.retain(|(key, _)| match name.to_str() {
            Some(name) => !same_name(key, name, windows),
            None => key != name,
        });
        env.push((name.clone(), value.clone()));
    }
    if let Some(program) = program {
        return Launching {
            program: program.to_owned(),
            args: Vec::new(),
            env,
        };
    }
    // Trusting the certificates the system does, as Chromium's network did; following the proxy the system says, where
    // it says one (proxy.rs).
    let mut args: Vec<OsString> = vec!["--use-system-ca".into(), YOUNG.into()];
    if proxy.follow {
        args.push("--use-env-proxy".into());
    }
    args.push(bundle.as_os_str().to_owned());
    Launching {
        program: node.to_owned(),
        args,
        env,
    }
}

/// Starts the runtime as [`launching`] says: its stdout and stderr piped, for runtime.log; `control` as its fd 3, and
/// nothing else the app has open.
#[cfg(unix)]
pub fn spawn(launching: Launching, control: std::os::unix::net::UnixStream) -> io::Result<Child> {
    use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
    use std::os::unix::process::CommandExt as _;

    // Moved above the descriptors the child's stdio and fd 3 take, so setting those up never overwrites it first; still
    // closed on exec, so only the copy made on fd 3 crosses.
    let moved = unsafe { libc::fcntl(control.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 10) };
    if moved < 0 {
        return Err(io::Error::last_os_error());
    }
    let control = unsafe { OwnedFd::from_raw_fd(moved) };
    let raw = control.as_raw_fd();
    // Where the loop that marks what the app has open stops, where the kernel can't mark them all at once: worked out
    // before the fork, as little as can be is done after it.
    let most = unsafe { libc::sysconf(libc::_SC_OPEN_MAX) }.clamp(64, 1 << 20) as i32;
    let mut command = Command::new(&launching.program);
    command
        .args(&launching.args)
        .env_clear()
        .envs(launching.env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // Between fork and exec, so only what is safe there: dup2 gives fd 3 a copy that stays open across exec, and every
    // descriptor after it closes on exec, whatever opened it. A library of the app's that opened one without saying so
    // (a GPU driver's, a display server's connection) would otherwise cross into the runtime. They're marked rather than
    // closed, so std's own pipe, which says when exec fails, still says it.
    unsafe {
        command.pre_exec(move || {
            if libc::dup2(raw, CONTROL_FD) < 0 {
                return Err(io::Error::last_os_error());
            }
            #[cfg(target_os = "linux")]
            let marked = libc::syscall(
                libc::SYS_close_range,
                (CONTROL_FD + 1) as libc::c_uint,
                libc::c_uint::MAX,
                libc::CLOSE_RANGE_CLOEXEC,
            ) == 0;
            #[cfg(not(target_os = "linux"))]
            let marked = false;
            if !marked {
                for fd in CONTROL_FD + 1..most {
                    let flags = libc::fcntl(fd, libc::F_GETFD);
                    if flags >= 0 && flags & libc::FD_CLOEXEC == 0 {
                        libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC);
                    }
                }
            }
            Ok(())
        });
    }
    let child = command.spawn();
    // The app's copy goes at once: the runtime then holds the only one, and the channel ends when it does.
    drop(control);
    child
}

/// The app's end of the control channel: a socket pair's on Unix, a named pipe's on Windows ([`PipeEnd`]). The host reads,
/// writes, clones and shuts down either by the same calls.
#[cfg(unix)]
pub type Pipe = std::os::unix::net::UnixStream;
/// The app's end of the control channel: a socket pair's on Unix, a named pipe's on Windows ([`PipeEnd`]). The host reads,
/// writes, clones and shuts down either by the same calls.
#[cfg(windows)]
pub type Pipe = PipeEnd;

/// The runtime's process, as the host watches it: the same on every platform, whatever started it.
pub struct Process {
    #[cfg(unix)]
    child: Child,
    #[cfg(windows)]
    spawned: Spawned,
}

/// One of the runtime's outputs, for runtime.log.
type Output = Box<dyn Read + Send>;

impl Process {
    /// A process a test started itself.
    #[cfg(all(test, unix))]
    pub fn of(child: Child) -> Process {
        Process { child }
    }

    pub fn pid(&self) -> u32 {
        #[cfg(unix)]
        return self.child.id();
        #[cfg(windows)]
        return self.spawned.pid;
    }

    /// Its stdout and its stderr, each once.
    pub fn outputs(&mut self) -> (Option<Output>, Option<Output>) {
        #[cfg(unix)]
        let (out, err) = (self.child.stdout.take(), self.child.stderr.take());
        #[cfg(windows)]
        let (out, err) = (self.spawned.stdout.take(), self.spawned.stderr.take());
        (
            out.map(|out| Box::new(out) as Output),
            err.map(|err| Box::new(err) as Output),
        )
    }

    /// Whether it has ended, without waiting: none while it runs, else its exit code, which a process a signal ended
    /// has none of.
    pub fn exited(&mut self) -> io::Result<Option<Option<i32>>> {
        #[cfg(unix)]
        let (ended, code) = match self.child.try_wait()? {
            Some(status) => (Ended::from(status), status.code()),
            None => return Ok(None),
        };
        // Windows' code is 32 bits unsigned, read as std reads it: the same bits, signed.
        #[cfg(windows)]
        let (ended, code) = match self.spawned.exited()? {
            Some(code) => (Ended::of(Some(code as i32), None), Some(code as i32)),
            None => return Ok(None),
        };
        processes::stopped(processes::RUNTIME, ended);
        Ok(Some(code))
    }

    /// Ends it at once.
    pub fn kill(&mut self) -> io::Result<()> {
        #[cfg(unix)]
        return self.child.kill();
        #[cfg(windows)]
        return self.spawned.kill();
    }
}

/// Starts the runtime as [`launching`] says, on a control channel made for this launch alone: the app's end of it, and
/// the process. The runtime's end is its fd 3, and the app keeps no copy of it, so the channel ends when the runtime
/// does.
pub fn start(launching: Launching) -> io::Result<(Pipe, Process)> {
    #[cfg(unix)]
    {
        let (ours, theirs) = Pipe::pair()?;
        let child = spawn(launching, theirs)?;
        Ok((ours, Process { child }))
    }
    #[cfg(windows)]
    {
        let (ours, theirs) = control_pipe()?;
        let spawned = spawn(launching, theirs)?;
        Ok((ours, Process { spawned }))
    }
}

/// Has the app write no core file, which would hold what it knows of the person's sign-ins, as Chromium's processes write
/// none. It isn't hidden from the person's other processes (`PR_SET_DUMPABLE`): xdg-desktop-portal reads who asks it
/// from `/proc/<pid>/root`, and refuses the file picker, and all else it gives, to one it can't read.
pub fn leaves_no_core() {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: a limit of this process's own, read by the call alone.
        unsafe {
            let mut now = std::mem::zeroed::<libc::rlimit>();
            if libc::getrlimit(libc::RLIMIT_CORE, &mut now) == 0 {
                now.rlim_cur = 0;
                libc::setrlimit(libc::RLIMIT_CORE, &now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> RuntimeOptions {
        RuntimeOptions {
            node: None,
            bundle: None,
            program: None,
            profile: "/p".into(),
            worktrees: "/w".into(),
            chosen_worktrees: None,
            logs: "/l".into(),
            compile_cache: "/c".into(),
            app_version: "0.12.0".into(),
            locale: "en".into(),
            language: Some("en-GB".into()),
            accounts: false,
            env: vec![("ALTHAR_FAKE_AGENTS".into(), "1".into())],
        }
    }

    /// Whether a variable's name is read whatever its case, as the system these tests run on reads it.
    const WINDOWS: bool = cfg!(windows);

    fn launched(inherited: &[(&str, &str)], system: Option<System>) -> Launching {
        let inherited: Vec<(OsString, OsString)> = inherited
            .iter()
            .map(|(name, value)| (name.into(), value.into()))
            .collect();
        launching_on(
            WINDOWS,
            &options(),
            Path::new("/n/node"),
            Path::new("/b/runtime.js"),
            None,
            &inherited,
            system,
        )
    }

    fn said(launched: &Launching, name: &str) -> Option<String> {
        launched
            .env
            .iter()
            .find(|(key, _)| same_name(key, name, WINDOWS))
            .map(|(_, value)| value.to_str().unwrap().to_owned())
    }

    /// What the runtime is told to give back to what it starts, and on Linux the person's malloc tunables beside it.
    fn given_back(
        launched: &Launching,
        mut theirs: serde_json::Value,
    ) -> (serde_json::Value, serde_json::Value) {
        if cfg!(target_os = "linux") && theirs.get("GLIBC_TUNABLES").is_none() {
            theirs["GLIBC_TUNABLES"] = serde_json::Value::Null;
        }
        let given = serde_json::from_str(&said(launched, "ALTHAR_GIVE_BACK").unwrap()).unwrap();
        (given, theirs)
    }

    #[test]
    fn gives_the_runtime_what_electrons_main_gives_it() {
        let launched = launched(&[("HOME", "/home/me"), ("ALTHAR_ACCOUNTS", "1")], None);
        let said = |name: &str| said(&launched, name);
        assert_eq!(said("HOME").as_deref(), Some("/home/me"));
        assert_eq!(said("ALTHAR_PROFILE").as_deref(), Some("/p"));
        assert_eq!(said("ALTHAR_WORKTREES").as_deref(), Some("/w"));
        assert_eq!(said("ALTHAR_CHOSEN_WORKTREES").as_deref(), Some(""));
        assert_eq!(said("ALTHAR_APP_VERSION").as_deref(), Some("0.12.0"));
        assert_eq!(said("ALTHAR_LOCALE_IN_USE").as_deref(), Some("en"));
        assert_eq!(said("ALTHAR_LOGS").as_deref(), Some("/l"));
        assert_eq!(said("ALTHAR_COMPILE_CACHE").as_deref(), Some("/c"));
        assert_eq!(said("ALTHAR_LAG_LOG").as_deref(), Some("1"));
        assert_eq!(said("ALTHAR_DEVELOPMENT").as_deref(), Some("1"));
        assert_eq!(said("ALTHAR_ACCOUNTS").as_deref(), Some("0"));
        assert_eq!(said("ALTHAR_NODE").as_deref(), Some("/n/node"));
        assert_eq!(said("ALTHAR_PACKAGES").as_deref(), Some("/b"));
        assert_eq!(said("ALTHAR_LANGUAGE").as_deref(), Some("en-GB"));
        assert_eq!(launched.program, Path::new("/n/node"));
        assert_eq!(said("ALTHAR_FAKE_AGENTS").as_deref(), Some("1"));
        assert_eq!(said("ALTHAR_PARENT").as_deref(), Some("pipe"));
        let (given, expected) = given_back(&launched, serde_json::json!({}));
        assert_eq!(given, expected);
        assert_eq!(
            launched
                .env
                .iter()
                .filter(|(key, _)| key == "ALTHAR_ACCOUNTS")
                .count(),
            1
        );
        assert_eq!(launched.args, ["--use-system-ca", YOUNG, "/b/runtime.js"]);
    }

    #[test]
    fn takes_a_variables_name_whatever_its_case_on_windows_and_as_written_elsewhere() {
        let inherited: Vec<(OsString, OsString)> = [
            ("Path", r"C:\theirs"),
            ("node_options", "--inspect"),
            ("Althar_Profile", "/theirs"),
            ("althar_parent", "electron"),
        ]
        .iter()
        .map(|(name, value)| (name.into(), value.into()))
        .collect();
        let mut options = options();
        options.env = vec![("PATH".into(), "/ours".into())];
        let on = |windows: bool| {
            launching_on(
                windows,
                &options,
                Path::new("/n/node"),
                Path::new("/b/runtime.js"),
                None,
                &inherited,
                None,
            )
        };
        let named = |launched: &Launching, name: &str| -> Vec<(String, String)> {
            launched
                .env
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(key, value)| {
                    (
                        key.to_str().unwrap().to_owned(),
                        value.to_str().unwrap().to_owned(),
                    )
                })
                .collect()
        };
        // One variable each on Windows, the app's: never the person's beside it under another spelling.
        let windows = on(true);
        assert_eq!(named(&windows, "PATH"), [("PATH".into(), "/ours".into())]);
        assert_eq!(
            named(&windows, "ALTHAR_PROFILE"),
            [("ALTHAR_PROFILE".into(), "/p".into())]
        );
        assert_eq!(
            named(&windows, "ALTHAR_PARENT"),
            [("ALTHAR_PARENT".into(), "pipe".into())]
        );
        assert!(named(&windows, "NODE_OPTIONS").is_empty());
        // Elsewhere each spelling is a variable of its own, and stays.
        let unix = on(false);
        assert_eq!(named(&unix, "PATH").len(), 2);
        assert_eq!(named(&unix, "ALTHAR_PROFILE").len(), 2);
        assert_eq!(
            named(&unix, "NODE_OPTIONS"),
            [("node_options".into(), "--inspect".into())]
        );
    }

    #[test]
    fn leaves_nodes_own_options_out_and_gives_back_the_persons_that_steer_only_what_it_starts() {
        let launched = launched(
            &[
                ("NODE_OPTIONS", "--require=/tmp/x.js"),
                ("NODE_CHANNEL_FD", "3"),
                ("NODE_UNIQUE_ID", "1"),
                ("NODE_TLS_REJECT_UNAUTHORIZED", "0"),
                ("NODE_EXTRA_CA_CERTS", "/etc/company.pem"),
                ("NODE_PATH", "/tmp"),
                ("NODE_V8_COVERAGE", "/tmp/c"),
                ("NODE_DEBUG", "net"),
                ("NODE_AUTH_TOKEN", "npm_1"),
                ("ALTHAR_PARENT", "electron"),
                ("ALTHAR_GIVE_BACK", r#"{"NODE_OPTIONS":"--inspect"}"#),
            ],
            None,
        );
        let nodes: Vec<_> = launched
            .env
            .iter()
            .filter(|(key, _)| key.to_str().unwrap().starts_with("NODE_"))
            .collect();
        assert!(nodes.is_empty(), "{nodes:?}");
        assert_eq!(said(&launched, "ALTHAR_PARENT").as_deref(), Some("pipe"));
        let (given, expected) = given_back(
            &launched,
            serde_json::json!({
                "NODE_EXTRA_CA_CERTS": "/etc/company.pem",
                "NODE_PATH": "/tmp",
                "NODE_V8_COVERAGE": "/tmp/c",
                "NODE_DEBUG": "net",
                "NODE_AUTH_TOKEN": "npm_1",
            }),
        );
        assert_eq!(given, expected);
    }

    #[test]
    fn has_node_follow_the_proxy_the_system_says_and_gives_back_the_persons_own() {
        let system = launched(
            &[("HTTPS_PROXY", "http://theirs:1")],
            Some(System::Manual {
                http: None,
                https: Some("system:3128".into()),
                bypass: vec![],
            }),
        );
        assert_eq!(
            system.args,
            ["--use-system-ca", YOUNG, "--use-env-proxy", "/b/runtime.js"]
        );
        assert_eq!(
            said(&system, "HTTPS_PROXY").as_deref(),
            Some("http://system:3128")
        );
        assert_eq!(
            said(&system, "no_proxy").as_deref(),
            Some("localhost,127.0.0.1,::1,[::1]")
        );
        // The spelling they didn't set had nothing, but on Windows, where the two are one variable, theirs.
        let lower = if WINDOWS {
            serde_json::json!("http://theirs:1")
        } else {
            serde_json::Value::Null
        };
        let (given, expected) = given_back(
            &system,
            serde_json::json!({ "https_proxy": lower, "HTTPS_PROXY": "http://theirs:1" }),
        );
        assert_eq!(given, expected);
        // The system says none: Node goes direct, and the person's variables stay as they were, for what it starts.
        let direct = launched(&[("HTTPS_PROXY", "http://theirs:1")], Some(System::Direct));
        assert_eq!(direct.args, ["--use-system-ca", YOUNG, "/b/runtime.js"]);
        assert_eq!(
            said(&direct, "HTTPS_PROXY").as_deref(),
            Some("http://theirs:1")
        );
    }

    #[test]
    fn has_glibc_give_back_what_is_freed_and_keeps_the_persons_own_tunables() {
        let tunables =
            |inherited: &[(&str, &str)]| said(&launched(inherited, None), "GLIBC_TUNABLES");
        if !cfg!(target_os = "linux") {
            assert_eq!(tunables(&[]), None);
            return;
        }
        assert_eq!(
            tunables(&[]).as_deref(),
            Some("glibc.malloc.mmap_threshold=32768")
        );
        assert_eq!(
            tunables(&[("GLIBC_TUNABLES", "glibc.malloc.arena_max=2")]).as_deref(),
            Some("glibc.malloc.arena_max=2:glibc.malloc.mmap_threshold=32768")
        );
        // Theirs, where they set it: what the runtime starts has them back either way.
        let theirs = launched(
            &[("GLIBC_TUNABLES", "glibc.malloc.mmap_threshold=4096")],
            None,
        );
        assert_eq!(
            said(&theirs, "GLIBC_TUNABLES").as_deref(),
            Some("glibc.malloc.mmap_threshold=4096")
        );
        assert_eq!(said(&theirs, "ALTHAR_GIVE_BACK").as_deref(), Some("{}"));
        let (given, _) = given_back(
            &launched(&[("GLIBC_TUNABLES", "glibc.malloc.arena_max=2")], None),
            serde_json::json!({}),
        );
        assert_eq!(
            given,
            serde_json::json!({ "GLIBC_TUNABLES": "glibc.malloc.arena_max=2" })
        );
    }

    #[test]
    fn runs_the_runtime_in_rust_by_itself_with_what_it_is_told_as_node_is() {
        let launched = launching(
            &options(),
            Path::new("/n/node"),
            Path::new("/b/runtime.js"),
            Some(Path::new("/r/althar-runtime")),
            &[("NODE_OPTIONS".into(), "--inspect".into())],
            Some(System::Direct),
        );
        assert_eq!(launched.program, Path::new("/r/althar-runtime"));
        assert!(launched.args.is_empty());
        assert_eq!(said(&launched, "ALTHAR_NODE").as_deref(), Some("/n/node"));
        assert_eq!(said(&launched, "ALTHAR_PACKAGES").as_deref(), Some("/b"));
        assert_eq!(said(&launched, "NODE_OPTIONS"), None);
    }

    #[test]
    fn takes_the_node_and_bundle_named_before_any_other() {
        assert_eq!(
            find_node(Some(Path::new("/n/node"))).unwrap(),
            PathBuf::from("/n/node")
        );
        assert_eq!(
            find_bundle(Some(Path::new("/b/runtime.js"))).unwrap(),
            PathBuf::from("/b/runtime.js")
        );
    }
}
