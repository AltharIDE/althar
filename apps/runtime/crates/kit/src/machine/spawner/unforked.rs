//! A command started on Linux or a Mac without a fork of the whole runtime. The standard library starts one that way itself,
//! but for one that is to lead a session, or is looked for on a `PATH` of its own: every git command is both, what lists the
//! ports an agent's servers listen on is the second, and each fork copied the runtime's page tables and had its threads fault
//! their memory back in.

use std::collections::BTreeMap;
use std::ffi::{CString, OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd as _, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use super::Command;
use super::unix::Running;
use crate::machine::os::unix::one_by_one;

/// Starts it, with a pipe to its input and from each output; none where it can't be started so, and then nothing was: the
/// standard library's way starts it, or says why not.
pub(super) fn start(command: &Command) -> Option<Running> {
    let env: BTreeMap<&OsString, &OsString> = command
        .env
        .iter()
        .map(|(name, value)| (name, value))
        .collect();
    let path = env.iter().find(|(name, _)| **name == "PATH");
    let program = found(&command.command, path.map(|(_, path)| path.as_os_str()))?;
    let args = std::iter::once(command.command.as_os_str())
        .chain(command.args.iter().map(OsString::as_os_str));
    let args = Words::of(args.map(|arg| arg.as_bytes().to_vec()))?;
    let env = Words::of(
        env.iter()
            .map(|(name, value)| [name.as_bytes(), b"=", value.as_bytes()].concat()),
    )?;
    let cwd = command.cwd.as_deref().map(c_path).transpose().ok()?;
    // Named from the folder it runs in: systems differ on which folder that is.
    if cwd.is_some() && !program.is_absolute() {
        return None;
    }
    let program = c_path(&program).ok()?;

    let pipes = one_by_one(|| Ok::<_, io::Error>([io::pipe()?, io::pipe()?, io::pipe()?]));
    let [(stdin, ours), (out, stdout), (err, stderr)] = pipes.ok()?;
    let given = [stdin.as_raw_fd(), stdout.as_raw_fd(), stderr.as_raw_fd()];
    // This process started with one of its own three closed: a pipe took its number, which the copies below would write over.
    if given.iter().any(|fd| *fd <= libc::STDERR_FILENO) {
        return None;
    }
    let (actions, how) = (
        Actions::new(&given, cwd.as_deref())?,
        How::new(command.detached)?,
    );
    let mut pid: libc::pid_t = 0;
    // SAFETY: the program, the arguments and the environment are C strings, the two lists of them ended by a null, and they, the
    // actions and the attributes, each set up, live across the call, which writes `pid` alone.
    let failed = unsafe {
        libc::posix_spawn(
            &raw mut pid,
            program.as_ptr(),
            &raw const actions.0,
            &raw const how.0,
            args.pointers.as_ptr(),
            env.pointers.as_ptr(),
        )
    };
    if failed != 0 {
        return None;
    }
    let file = |end: OwnedFd| Some(File::from(end));
    Some(Running {
        pid: u32::try_from(pid).ok()?,
        stdin: file(ours.into()),
        stdout: file(out.into()),
        stderr: file(err.into()),
    })
}

/// The program a name is: itself where it is a path, else the first on the `PATH` it is given that may be run. None where
/// none is, or the search would go through a folder named from the one it runs in.
fn found(command: &OsStr, path: Option<&OsStr>) -> Option<PathBuf> {
    if command.as_bytes().contains(&b'/') {
        return Some(command.into());
    }
    for folder in std::env::split_paths(path?) {
        if !folder.is_absolute() {
            return None;
        }
        let program = folder.join(command);
        if program.is_file() && may_be_run(&program) {
            return Some(program);
        }
    }
    None
}

fn may_be_run(program: &Path) -> bool {
    // SAFETY: access reads the path alone, a C string that lives across the call.
    c_path(program).is_ok_and(|path| unsafe { libc::access(path.as_ptr(), libc::X_OK) } == 0)
}

fn c_path(path: &Path) -> Result<CString, std::ffi::NulError> {
    CString::new(path.as_os_str().as_bytes())
}

/// C strings, and the list of them as the system takes one, ended by a null.
struct Words {
    _words: Vec<CString>,
    pointers: Vec<*mut libc::c_char>,
}

impl Words {
    fn of(words: impl Iterator<Item = Vec<u8>>) -> Option<Self> {
        let words: Vec<CString> = words.map(CString::new).collect::<Result<_, _>>().ok()?;
        let pointers = words.iter().map(|word| word.as_ptr().cast_mut());
        let pointers = pointers.chain([null_mut()]).collect();
        Some(Self {
            _words: words,
            pointers,
        })
    }
}

/// What is done in the process before the program is run: its three descriptors, and the folder it runs in.
struct Actions(libc::posix_spawn_file_actions_t);

impl Actions {
    fn new(given: &[RawFd; 3], cwd: Option<&std::ffi::CStr>) -> Option<Self> {
        // SAFETY: an all-zero value is set up by `init` before anything reads it.
        let mut actions = unsafe { std::mem::zeroed() };
        // SAFETY: as above; it writes `actions` alone.
        if unsafe { libc::posix_spawn_file_actions_init(&raw mut actions) } != 0 {
            return None;
        }
        let mut actions = Self(actions);
        for (at, fd) in (0..).zip(given) {
            // SAFETY: the actions are set up, and both numbers are only kept in them.
            if unsafe { libc::posix_spawn_file_actions_adddup2(&raw mut actions.0, *fd, at) } != 0 {
                return None;
            }
        }
        if let Some(cwd) = cwd {
            // SAFETY: the actions are set up; the path, a C string, is copied into them.
            let added = unsafe {
                libc::posix_spawn_file_actions_addchdir_np(&raw mut actions.0, cwd.as_ptr())
            };
            if added != 0 {
                return None;
            }
        }
        Some(actions)
    }
}

impl Drop for Actions {
    fn drop(&mut self) {
        // SAFETY: set up by `new`, and let go of only here.
        unsafe { libc::posix_spawn_file_actions_destroy(&raw mut self.0) };
    }
}

/// In a session of its own (macOS 10.15's spawn.h), which the libc crate doesn't name there.
#[cfg(target_os = "macos")]
const SETSID: libc::c_int = 0x0400;
#[cfg(target_os = "linux")]
const SETSID: libc::c_int = libc::POSIX_SPAWN_SETSID as libc::c_int;

/// Nothing held open but what is given. A Mac has no pipe closed by an exec from its first moment, so one another thread is
/// just making would else stay open in the command, and never end for who reads it.
#[cfg(target_os = "macos")]
const NOTHING_ELSE: libc::c_int = libc::POSIX_SPAWN_CLOEXEC_DEFAULT;
#[cfg(target_os = "linux")]
const NOTHING_ELSE: libc::c_int = 0;

/// How the process is made: in a session of its own where it is to lead one, hearing every signal, and ended by a pipe
/// nobody reads, as the standard library has it.
struct How(libc::posix_spawnattr_t);

impl How {
    fn new(leads_session: bool) -> Option<Self> {
        // SAFETY: an all-zero value is set up by `init` before anything reads it.
        let mut how = unsafe { std::mem::zeroed() };
        // SAFETY: as above; it writes `how` alone.
        if unsafe { libc::posix_spawnattr_init(&raw mut how) } != 0 {
            return None;
        }
        let mut how = Self(how);
        // SAFETY: an all-zero set is a valid value of it, emptied below.
        let (mut none, mut pipe): (libc::sigset_t, libc::sigset_t) = unsafe { std::mem::zeroed() };
        let flags = libc::POSIX_SPAWN_SETSIGMASK
            | libc::POSIX_SPAWN_SETSIGDEF
            | NOTHING_ELSE
            | if leads_session { SETSID } else { 0 };
        let flags = libc::c_short::try_from(flags).ok()?;
        // SAFETY: each writes the set or the attributes it is given alone, all of them set up and alive.
        let done = unsafe {
            [
                libc::sigemptyset(&raw mut none),
                libc::sigemptyset(&raw mut pipe),
                libc::sigaddset(&raw mut pipe, libc::SIGPIPE),
                libc::posix_spawnattr_setsigmask(&raw mut how.0, &raw const none),
                libc::posix_spawnattr_setsigdefault(&raw mut how.0, &raw const pipe),
                libc::posix_spawnattr_setflags(&raw mut how.0, flags),
            ]
        };
        (done == [0; 6]).then_some(how)
    }
}

impl Drop for How {
    fn drop(&mut self) {
        // SAFETY: set up by `new`, and let go of only here.
        unsafe { libc::posix_spawnattr_destroy(&raw mut self.0) };
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::super::unix::{forked, run, run_as};
    use super::super::{Control, Ended};
    use super::*;

    fn shell(script: &str, path: &str) -> Command {
        let env = [("PATH", "/nowhere"), ("PATH", path), ("SAID", "é")];
        Command {
            env: env.map(|(name, value)| (name.into(), value.into())).into(),
            detached: true,
            ..Command::new("sh").args(["-c", script, "named"])
        }
    }

    /// As it ends, and as it ends started by a fork.
    fn both(command: &Command) -> (Ended, Ended) {
        let control = Control::default();
        (
            run(command, &Control::default()),
            run_as(command, &control, forked),
        )
    }

    /// The group and the session of one that waits for its input, and its own pid.
    fn led(command: &Command) -> [libc::pid_t; 3] {
        let started = start(command).expect("started with no fork");
        let pid = libc::pid_t::try_from(started.pid).unwrap();
        // SAFETY: both read the process table alone, of this thread's own child, which isn't reaped.
        let led = unsafe { [libc::getpgid(pid), libc::getsid(pid), pid] };
        drop(started);
        // SAFETY: this thread's own child, reaped once; it isn't asked how it ended.
        assert_eq!(unsafe { libc::waitpid(pid, null_mut(), 0) }, pid);
        led
    }

    #[test]
    fn one_named_on_its_own_path_leads_a_session_where_it_is_to() {
        let leads = shell("read line", "/nowhere/either:/usr/bin:/bin");
        let [group, session, pid] = led(&leads);
        assert_eq!([group, session], [pid; 2]);

        let [group, session, _] = led(&Command {
            detached: false,
            ..leads
        });
        // SAFETY: both read this process's own, and take nothing.
        assert_eq!([group, session], unsafe {
            [libc::getpgrp(), libc::getsid(0)]
        });
    }

    #[test]
    fn one_hears_and_says_all_as_a_fork_has_it() {
        let folder = tempfile::tempdir().unwrap();
        let script = r#"cat; pwd; echo "$0 $SAID"; sh -c "kill -PIPE \$\$"; echo $?; echo wrong >&2; exit 4"#;
        for detached in [true, false] {
            let command = Command {
                cwd: Some(folder.path().into()),
                input: Some(b"read\n".to_vec()),
                detached,
                ..shell(script, "/nowhere/either:/usr/bin:/bin")
            };
            let (ended, forked) = both(&command);
            assert_eq!(ended, forked);
            assert_eq!(ended.code, Some(4));
            assert!(ended.stdout.starts_with("read\n"));
            // The pipe's signal, which a runtime is deaf to, ends what it starts.
            assert!(ended.stdout.ends_with("named é\n141\n"));
            assert_eq!(ended.stderr, "wrong\n");
        }
    }

    /// What another thread is making meanwhile is none of it.
    #[test]
    fn one_holds_nothing_open_but_its_own() {
        let (read, write) = io::pipe().unwrap();
        // SAFETY: a descriptor this test holds open; the copy is closed by an exec, as the pipe is.
        let copy = unsafe { libc::fcntl(write.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 200) };
        assert!(copy >= 200);
        if cfg!(target_os = "macos") {
            // As a pipe is for the moment between its making and its flag.
            // SAFETY: the copy is this test's own.
            assert_eq!(unsafe { libc::fcntl(copy, libc::F_SETFD, 0) }, 0);
        }
        let script = format!("if [ -e /dev/fd/{copy} ]; then echo held; fi");
        let ended = run(&shell(&script, "/usr/bin:/bin"), &Control::default());
        // SAFETY: as above, and closed once.
        unsafe { libc::close(copy) };
        drop(read);
        assert_eq!((ended.code, ended.stdout.as_str()), (Some(0), ""));
    }

    /// What a start costs a runtime that holds memory, each way, with its threads at work on it: run by hand, for the numbers.
    #[test]
    #[ignore = "measures, by hand"]
    fn what_a_start_costs() {
        use std::hint::black_box;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::{Duration, Instant};

        const PAGE: usize = 4096;
        let path = std::env::var("PATH").unwrap();
        let git = Command {
            args: vec!["--version".into()],
            command: "git".into(),
            ..shell("", &path)
        };
        for megabytes in [0, 200] {
            for (way, by) in [
                ("no fork", super::super::unix::start as fn(&Command) -> _),
                ("a fork", forked),
            ] {
                let over = AtomicBool::new(false);
                let (mut starts, mut whole) = (Vec::new(), Vec::new());
                let mut slowest = Duration::ZERO;
                std::thread::scope(|scope| {
                    let at_work = scope.spawn(|| {
                        let mut held = vec![1_u8; megabytes * 1024 * 1024 + PAGE];
                        let mut slowest = Duration::ZERO;
                        while !over.load(Ordering::Relaxed) {
                            let from = Instant::now();
                            for page in held.chunks_mut(PAGE) {
                                page[0] = page[0].wrapping_add(1);
                            }
                            slowest = slowest.max(from.elapsed());
                            black_box(&held);
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        slowest
                    });
                    std::thread::sleep(Duration::from_millis(300));
                    for _ in 0..200 {
                        let from = Instant::now();
                        let ended = run_as(&git, &Control::default(), |command| {
                            let started = by(command);
                            starts.push(from.elapsed());
                            started
                        });
                        whole.push(from.elapsed());
                        assert_eq!(ended.code, Some(0));
                    }
                    over.store(true, Ordering::Relaxed);
                    slowest = at_work.join().unwrap();
                });
                starts.sort();
                whole.sort();
                println!(
                    "{megabytes} MB held, {way}: started in {:?}, over in {:?}, a round of its memory in {slowest:?} at most",
                    starts[starts.len() / 2],
                    whole[whole.len() / 2],
                );
            }
        }
    }

    #[test]
    fn one_that_cant_be_started_so_ends_as_a_fork_has_it() {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str, mode: u32, holds: &str| {
            let path = folder.path().join(name);
            std::fs::write(&path, holds).unwrap();
            std::fs::set_permissions(&path, PermissionsExt::from_mode(mode)).unwrap();
        };
        at("bare", 0o755, "echo bare");
        at("locked", 0o644, "#!/bin/sh\n");
        at("lost", 0o755, "#!/no/such/shell\n");
        let path = format!("{}:/usr/bin:/bin", folder.path().display());
        let named = |name: &str| Command {
            command: name.into(),
            args: Vec::new(),
            ..shell("", &path)
        };
        let elsewhere = Command {
            cwd: Some(folder.path().join("gone")),
            ..shell("exit 0", &path)
        };
        let beside = Command {
            cwd: Some(folder.path().into()),
            env: vec![("PATH".into(), ".:/usr/bin:/bin".into())],
            ..named("bare")
        };
        let said = |command: &Command| {
            let (ended, forked) = both(command);
            assert_eq!(ended, forked, "{:?}", command.command);
            ended
        };
        for command in [named("bare"), beside] {
            assert!(start(&command).is_none());
            let _ = said(&command);
        }
        for command in [named("locked"), named("lost"), named("none"), elsewhere] {
            assert!(said(&command).error.is_some(), "{:?}", command.command);
        }
    }
}
