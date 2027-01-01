//! A command started on Linux in a session of its own without a fork of the whole runtime. The standard library starts one that
//! way itself, but for one that is to lead a session, or is looked for on a `PATH` of its own: both are so for every git
//! command, and each fork copied the runtime's page tables and had its threads fault their memory back in.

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
    let program = c_path(&program).ok()?;

    let (stdin, ours) = io::pipe().ok()?;
    let (out, stdout) = io::pipe().ok()?;
    let (err, stderr) = io::pipe().ok()?;
    let given = [stdin.as_raw_fd(), stdout.as_raw_fd(), stderr.as_raw_fd()];
    // This process started with one of its own three closed: a pipe took its number, which the copies below would write over.
    if given.iter().any(|fd| *fd <= libc::STDERR_FILENO) {
        return None;
    }
    let (actions, how) = (Actions::new(&given, cwd.as_deref())?, How::new()?);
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

/// How the process is made: in a session of its own, hearing every signal, and ended by a pipe nobody reads, as the standard
/// library has it.
struct How(libc::posix_spawnattr_t);

impl How {
    fn new() -> Option<Self> {
        // SAFETY: an all-zero value is set up by `init` before anything reads it.
        let mut how = unsafe { std::mem::zeroed() };
        // SAFETY: as above; it writes `how` alone.
        if unsafe { libc::posix_spawnattr_init(&raw mut how) } != 0 {
            return None;
        }
        let mut how = Self(how);
        // SAFETY: an all-zero set is a valid value of it, emptied below.
        let (mut none, mut pipe): (libc::sigset_t, libc::sigset_t) = unsafe { std::mem::zeroed() };
        let flags = libc::POSIX_SPAWN_SETSID
            | libc::c_short::try_from(libc::POSIX_SPAWN_SETSIGMASK | libc::POSIX_SPAWN_SETSIGDEF)
                .ok()?;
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
    use std::io::Read as _;
    use std::os::unix::fs::PermissionsExt;

    use super::super::unix::run;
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

    /// As it ends, and as it would have ended started by a fork.
    fn both(command: &Command) -> (Ended, Ended) {
        let forked = Command {
            detached: false,
            ..command.clone()
        };
        (
            run(command, &Control::default()),
            run(&forked, &Control::default()),
        )
    }

    #[test]
    fn one_named_on_its_own_path_leads_a_session_and_hears_and_says_all() {
        let folder = tempfile::tempdir().unwrap();
        let script = r#"cat; pwd; echo "$0 $SAID" $(cut -d' ' -f1,5,6 /proc/$$/stat) $$; grep -E 'Sig(Blk|Ign)' /proc/self/status; ls /proc/self/fd | wc -l >&2; exit 4"#;
        let command = Command {
            cwd: Some(folder.path().into()),
            input: Some(b"read\n".to_vec()),
            ..shell(script, "/nowhere/either:/usr/bin:/bin")
        };
        let started = start(&command).expect("started with no fork");
        let mut said = String::new();
        drop(started.stdin);
        started.stdout.unwrap().read_to_string(&mut said).unwrap();
        // Its process, its group and its session are one.
        let line = said
            .lines()
            .find(|line| line.starts_with("named é"))
            .unwrap();
        let ids: Vec<&str> = line.split(' ').skip(2).collect();
        assert_eq!(ids, [started.pid.to_string().as_str(); 4]);
        let mut status = 0;
        let pid = libc::pid_t::try_from(started.pid).unwrap();
        // SAFETY: this thread's own child, reaped once.
        assert_eq!(unsafe { libc::waitpid(pid, &raw mut status, 0) }, pid);

        let (ended, forked) = both(&command);
        assert_eq!((ended.code, &ended.stderr), (Some(4), &forked.stderr));
        let but_ids = |said: &str| -> Vec<String> {
            let lines = said.lines().filter(|line| !line.starts_with("named"));
            lines.map(str::to_owned).collect()
        };
        assert_eq!(but_ids(&ended.stdout), but_ids(&forked.stdout));
        assert!(ended.stdout.starts_with("read\n"));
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
