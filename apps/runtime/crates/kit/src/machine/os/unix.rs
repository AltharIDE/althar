//! Unix: a session of a process's own, its priority lowered for background work, signals sent to a process or its
//! group, and signals and errors named as Node names them, since what a command ended with is written as the TypeScript
//! wrote it.

use std::io;
use std::os::unix::process::CommandExt as _;
use std::process::Command;

/// How agents' work runs (`BACKGROUND` in process.ts): niceness 10, below what the person waits on, so the window and
/// every other app answer while agents build and test. What the process starts takes it from it.
pub(crate) const BACKGROUND_NICENESS: libc::c_int = 10;

/// Makes a command's pipes, or starts a program that stays, with no other of either on its way. A Mac makes a pipe first and
/// has it closed by an exec only after: a program started between the two holds the pipe as long as it runs, and what the
/// command prints, or is given, would end only as that program does. Elsewhere a pipe is closed by an exec from its first
/// moment, and nothing waits.
pub(crate) fn one_by_one<T>(makes: impl FnOnce() -> T) -> T {
    #[cfg(target_os = "macos")]
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    #[cfg(target_os = "macos")]
    let _turn = (TURN.lock()).unwrap_or_else(std::sync::PoisonError::into_inner);
    makes()
}

/// Starts the command in a session of its own, so it leads a process group a signal reaches as a whole, and has no
/// terminal to ask on, as Node's `detached` does. A command given this twice leads its session all the same.
pub(crate) fn lead_session(command: &mut Command) {
    // SAFETY: the closure runs in the child between fork and exec; it calls only setsid, getsid and getpid, which are
    // async-signal-safe, and allocates nothing.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 && libc::getsid(0) != libc::getpid() {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// Starts the command in a session of its own whose terminal is its input, so keys typed there reach what runs in front of
/// it, and it is told as the terminal goes: also where Althar was itself started deaf to that, as by `nohup`, which a
/// program hands on to those it starts.
pub(crate) fn lead_terminal(command: &mut Command) {
    // SAFETY: the closure runs in the child between fork and exec, its input in place; it calls only signal, setsid and
    // ioctl, which are system calls with no locks, and allocates nothing.
    unsafe {
        command.pre_exec(|| {
            // Those a system hasn't, or lets nobody change, say so and stay.
            for signal in 1..=64 {
                libc::signal(signal, libc::SIG_DFL);
            }
            rustix::process::setsid()?;
            Ok(rustix::process::ioctl_tiocsctty(rustix::stdio::stdin())?)
        });
    }
}

/// The program a process runs, by name, as node-pty asks each system: on Linux as it was started, so a login shell's with
/// its path; none where it can't be read.
#[cfg(target_os = "linux")]
pub(crate) fn program_of(pid: u32) -> Option<String> {
    let line = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let name = line.split(|&byte| byte == 0).next()?;
    (!name.is_empty()).then(|| String::from_utf8_lossy(name).into_owned())
}

/// The program a process runs, by the name the system keeps, its first 16 letters.
#[cfg(target_os = "macos")]
pub(crate) fn program_of(pid: u32) -> Option<String> {
    let info = zombies::info_of(pid)?;
    let name: Vec<u8> = info
        .pbi_comm
        .iter()
        .map(|&letter| letter.cast_unsigned())
        .collect();
    let name = name.split(|&byte| byte == 0).next()?;
    (!name.is_empty()).then(|| String::from_utf8_lossy(name).into_owned())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn program_of(_pid: u32) -> Option<String> {
    None
}

/// Lowers the command for background work before it runs, so everything it starts is lowered with it: niceness 10, and
/// on a Mac the background policy `taskpolicy -b` sets (throttled disk and CPU while the computer is busy). Where the
/// system won't, as a sandbox may forbid it, it runs as it would have.
pub(crate) fn lower(command: &mut Command) {
    // SAFETY: the closure runs in the child between fork and exec; it calls only setpriority, a system call with no
    // locks or allocation, and ignores what it answers.
    unsafe {
        command.pre_exec(|| {
            libc::setpriority(libc::PRIO_PROCESS, 0, BACKGROUND_NICENESS);
            #[cfg(target_os = "macos")]
            libc::setpriority(libc::PRIO_DARWIN_PROCESS, 0, libc::PRIO_DARWIN_BG);
            Ok(())
        });
    }
}

/// Has the command join a Linux group before it runs, so everything it starts is in it. Where the group can't be opened
/// or won't take it, it runs where it was.
#[cfg(target_os = "linux")]
pub(crate) fn joins(command: &mut Command, group: &std::path::Path) {
    use std::os::fd::AsRawFd as _;

    let Ok(members) = std::fs::OpenOptions::new()
        .write(true)
        .open(group.join("cgroup.procs"))
    else {
        return;
    };
    // SAFETY: the closure runs in the child between fork and exec; it calls only write, which is async-signal-safe, on a
    // file it holds open, and ignores what it answers. "0" is the process that writes it.
    unsafe {
        command.pre_exec(move || {
            libc::write(members.as_raw_fd(), c"0".as_ptr().cast(), 1);
            Ok(())
        });
    }
}

/// Hands the command a file as the descriptor `at`, past its own three.
pub(crate) fn passes_on(command: &mut Command, file: std::os::fd::OwnedFd, at: libc::c_int) {
    use std::os::fd::AsRawFd as _;

    // SAFETY: the closure runs in the child between fork and exec; it calls only dup2 and fcntl, which are
    // async-signal-safe, on a file it holds open: `at` is the child's own from here, and stays open past exec.
    unsafe {
        command.pre_exec(move || {
            let given = file.as_raw_fd();
            let done = if given == at {
                libc::fcntl(at, libc::F_SETFD, 0)
            } else {
                libc::dup2(given, at)
            };
            if done == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// A pid as the system takes it, for one that can be signalled: never 0 or 1, which as a group would be this process's
/// own or every process's.
pub(crate) fn signallable(pid: u32) -> Option<libc::pid_t> {
    libc::pid_t::try_from(pid).ok().filter(|&pid| pid > 1)
}

/// Whether anything of the process group `pid` leads still runs: a group outlives its leader. A process that has
/// exited but isn't reaped yet (a zombie) doesn't run, though a signal still finds it: a container's init can leave an
/// orphan unreaped for seconds, and a leader that is Althar's own child stays one until Althar has waited for it. So
/// where the system says, the group's members are read to tell.
pub(crate) fn group_alive(pid: u32) -> bool {
    let Some(group) = signallable(pid) else {
        return false;
    };
    // SAFETY: signal 0 checks only that the group exists and may be signalled; nothing is sent.
    if unsafe { libc::kill(-group, 0) } != 0 {
        return false;
    }
    zombies::group_runs(pid).unwrap_or(true)
}

/// Whether the process `pid` runs: as for a group, a zombie doesn't, where the system says.
pub(crate) fn process_alive(pid: u32) -> bool {
    let Some(process) = signallable(pid) else {
        return false;
    };
    // SAFETY: signal 0 checks only that the process exists and may be signalled; nothing is sent.
    let is_found = || unsafe { libc::kill(process, 0) } == 0;
    // Where nothing could be read of it, it may have been reaped since it was found: it is looked for again.
    is_found() && zombies::runs(pid).unwrap_or_else(is_found)
}

/// Whether process `pid` is of the group and the session these pids lead, or led.
pub(crate) fn is_of(pid: u32, group: u32, session: u32) -> bool {
    signallable(pid).is_some_and(|pid| {
        // SAFETY: getpgid and getsid only ask of a process, -1 for one that isn't there; they touch no memory of ours.
        let of = unsafe { (libc::getpgid(pid), libc::getsid(pid)) };
        (u32::try_from(of.0), u32::try_from(of.1)) == (Ok(group), Ok(session))
    })
}

/// Whether nothing is process `pid` any more. One Althar may not signal is something, another user's that took the number:
/// not the same as not running ([`process_alive`]), so what stops a group by its leader's number asks this.
pub(crate) fn process_gone(pid: u32) -> bool {
    let Some(process) = signallable(pid) else {
        return false;
    };
    // SAFETY: signal 0 checks only that the process exists and may be signalled; nothing is sent.
    let answer = unsafe { libc::kill(process, 0) };
    answer != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

/// Zombies told from running processes, from /proc.
#[cfg(target_os = "linux")]
mod zombies {
    /// Whether a process found runs; none where it can't be read.
    pub(super) fn runs(pid: u32) -> Option<bool> {
        stat_of(pid).map(|(state, _)| !dead(state))
    }

    /// Whether any member of a group found runs; none where /proc can't be read. Its leader running in it says so at
    /// once; only otherwise are the others read.
    pub(super) fn group_runs(group: u32) -> Option<bool> {
        if stat_of(group).is_some_and(|(state, of)| of == group && !dead(state)) {
            return Some(true);
        }
        let entries = std::fs::read_dir("/proc").ok()?;
        Some(entries.flatten().any(|entry| {
            let member = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<u32>().ok());
            member
                .and_then(stat_of)
                .is_some_and(|(state, of)| of == group && !dead(state))
        }))
    }

    /// A process's state and its group, from its /proc/<pid>/stat; none where it is gone.
    fn stat_of(pid: u32) -> Option<(u8, u32)> {
        state_and_group(&std::fs::read(format!("/proc/{pid}/stat")).ok()?)
    }

    /// The state and the group in a /proc stat: the third and fifth fields, read after the name's last bracket.
    pub(super) fn state_and_group(stat: &[u8]) -> Option<(u8, u32)> {
        let close = stat.iter().rposition(|&byte| byte == b')')?;
        let mut fields = stat.get(close + 2..)?.split(|&byte| byte == b' ');
        let state = *fields.next()?.first()?;
        let group = std::str::from_utf8(fields.nth(1)?).ok()?.parse().ok()?;
        Some((state, group))
    }

    /// A zombie, or one being torn down: it no longer runs.
    pub(super) fn dead(state: u8) -> bool {
        matches!(state, b'Z' | b'X' | b'x')
    }
}

/// Zombies told from running processes, from libproc. It reads only this user's processes, which every process
/// Althar starts is; of another user's it says nothing.
#[cfg(target_os = "macos")]
mod zombies {
    /// `SZOMB` (`<sys/proc.h>`).
    const ZOMBIE: u32 = 5;

    /// Whether a process found runs; none where it can't be read.
    pub(super) fn runs(pid: u32) -> Option<bool> {
        if let Some(info) = info_of(pid) {
            return Some(info.pbi_status != ZOMBIE);
        }
        // Not among the kernel's processes, though a signal still found it: a zombie.
        (std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)).then_some(false)
    }

    /// What the kernel keeps of a process; none where it can't be read, the system's last error saying why.
    pub(super) fn info_of(pid: u32) -> Option<libc::proc_bsdinfo> {
        let pid = libc::pid_t::try_from(pid).ok()?;
        let size = libc::c_int::try_from(size_of::<libc::proc_bsdinfo>()).ok()?;
        // SAFETY: an all-zero proc_bsdinfo is a valid value of it, filled in below.
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        // SAFETY: the buffer is one proc_bsdinfo, `size` long, and lives across the call.
        let read = unsafe {
            libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size)
        };
        (read == size).then_some(info)
    }

    /// Whether any member of a group found runs; none where the group can't be listed.
    pub(super) fn group_runs(group: u32) -> Option<bool> {
        let leader = libc::pid_t::try_from(group).ok()?;
        // SAFETY: with no buffer, proc_listpgrppids only says how many pids there are.
        let count = unsafe { libc::proc_listpgrppids(leader, std::ptr::null_mut(), 0) };
        // Room for those started meanwhile.
        let room = usize::try_from(count).ok()? + 16;
        let mut pids: Vec<libc::pid_t> = vec![0; room];
        let bytes = libc::c_int::try_from(room * size_of::<libc::pid_t>()).ok()?;
        // SAFETY: the buffer holds `room` pids, `bytes` long, and lives across the call.
        let listed = unsafe { libc::proc_listpgrppids(leader, pids.as_mut_ptr().cast(), bytes) };
        pids.truncate(usize::try_from(listed).ok()?.min(room));
        Some(
            pids.into_iter()
                .filter_map(|pid| u32::try_from(pid).ok())
                .any(|pid| runs(pid).unwrap_or(true)),
        )
    }
}

/// Elsewhere every process a signal finds counts as running.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod zombies {
    pub(super) fn runs(_pid: u32) -> Option<bool> {
        None
    }

    pub(super) fn group_runs(_group: u32) -> Option<bool> {
        None
    }
}

/// Sends the process group `pid` leads a signal; true where it reached one. A group already gone is fine.
pub(crate) fn signal_group(pid: u32, signal: libc::c_int) -> bool {
    signallable(pid).is_some_and(|pid| {
        // SAFETY: kill with a negative pid signals that process group; it touches no memory of ours.
        unsafe { libc::kill(-pid, signal) == 0 }
    })
}

/// Sends the process `pid` a signal; true where it reached it. One already gone is fine.
pub(crate) fn signal_process(pid: u32, signal: libc::c_int) -> bool {
    signallable(pid).is_some_and(|pid| {
        // SAFETY: kill signals that one process; it touches no memory of ours.
        unsafe { libc::kill(pid, signal) == 0 }
    })
}

/// A signal's name as Node gives it (`SIGTERM`), or `SIG` and its number for one Node has no name for.
pub(crate) fn signal_name(signal: libc::c_int) -> String {
    let named = [
        (libc::SIGHUP, "SIGHUP"),
        (libc::SIGINT, "SIGINT"),
        (libc::SIGQUIT, "SIGQUIT"),
        (libc::SIGILL, "SIGILL"),
        (libc::SIGTRAP, "SIGTRAP"),
        (libc::SIGABRT, "SIGABRT"),
        (libc::SIGBUS, "SIGBUS"),
        (libc::SIGFPE, "SIGFPE"),
        (libc::SIGKILL, "SIGKILL"),
        (libc::SIGUSR1, "SIGUSR1"),
        (libc::SIGSEGV, "SIGSEGV"),
        (libc::SIGUSR2, "SIGUSR2"),
        (libc::SIGPIPE, "SIGPIPE"),
        (libc::SIGALRM, "SIGALRM"),
        (libc::SIGTERM, "SIGTERM"),
        (libc::SIGCHLD, "SIGCHLD"),
        (libc::SIGCONT, "SIGCONT"),
        (libc::SIGSTOP, "SIGSTOP"),
        (libc::SIGTSTP, "SIGTSTP"),
        (libc::SIGTTIN, "SIGTTIN"),
        (libc::SIGTTOU, "SIGTTOU"),
        (libc::SIGURG, "SIGURG"),
        (libc::SIGXCPU, "SIGXCPU"),
        (libc::SIGXFSZ, "SIGXFSZ"),
        (libc::SIGVTALRM, "SIGVTALRM"),
        (libc::SIGPROF, "SIGPROF"),
        (libc::SIGWINCH, "SIGWINCH"),
        (libc::SIGIO, "SIGIO"),
        (libc::SIGSYS, "SIGSYS"),
        #[cfg(any(target_os = "linux", target_os = "android"))]
        (libc::SIGSTKFLT, "SIGSTKFLT"),
        #[cfg(any(target_os = "linux", target_os = "android"))]
        (libc::SIGPWR, "SIGPWR"),
        #[cfg(target_vendor = "apple")]
        (libc::SIGEMT, "SIGEMT"),
        #[cfg(target_vendor = "apple")]
        (libc::SIGINFO, "SIGINFO"),
    ];
    named
        .iter()
        .find(|(number, _)| *number == signal)
        .map_or_else(|| format!("SIG{signal}"), |(_, name)| (*name).to_owned())
}

/// An error's name as Node gives it for a command that couldn't start (`ENOENT`); none for one it would name otherwise.
pub(crate) fn error_name(errno: i32) -> Option<&'static str> {
    let named = [
        (libc::ENOENT, "ENOENT"),
        (libc::EACCES, "EACCES"),
        (libc::EPERM, "EPERM"),
        (libc::ENOTDIR, "ENOTDIR"),
        (libc::ENOEXEC, "ENOEXEC"),
        (libc::E2BIG, "E2BIG"),
        (libc::EAGAIN, "EAGAIN"),
        (libc::ENOMEM, "ENOMEM"),
        (libc::EMFILE, "EMFILE"),
        (libc::ENFILE, "ENFILE"),
        (libc::ELOOP, "ELOOP"),
        (libc::ENAMETOOLONG, "ENAMETOOLONG"),
        (libc::ETXTBSY, "ETXTBSY"),
        (libc::EISDIR, "EISDIR"),
        (libc::EINVAL, "EINVAL"),
        (libc::EIO, "EIO"),
    ];
    named
        .iter()
        .find(|(number, _)| *number == errno)
        .map(|(_, name)| *name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_signals_and_errors_as_node_does() {
        assert_eq!(signal_name(libc::SIGTERM), "SIGTERM");
        assert_eq!(signal_name(libc::SIGKILL), "SIGKILL");
        assert_eq!(signal_name(200), "SIG200");
        assert_eq!(error_name(libc::ENOENT), Some("ENOENT"));
        assert_eq!(error_name(libc::EACCES), Some("EACCES"));
        assert_eq!(error_name(0), None);
    }

    #[test]
    fn never_signals_this_process_or_every_one_as_a_group() {
        assert_eq!(signallable(0), None);
        assert_eq!(signallable(1), None);
        assert_eq!(signallable(u32::MAX), None);
        assert_eq!(signallable(42), Some(42));
        assert!(!group_alive(0));
        assert!(!signal_group(1, 0));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_a_processs_state_and_group_whatever_its_name_holds() {
        let stat = b"4242 (a) b (c) Z 1 4240 4240 0 -1 4194560";
        assert_eq!(zombies::state_and_group(stat), Some((b'Z', 4240)));
        assert!(zombies::dead(b'Z'));
        assert!(!zombies::dead(b'S'));
        assert_eq!(zombies::state_and_group(b"not a stat"), None);
        assert!(process_alive(std::process::id()));
        assert!(!process_gone(std::process::id()));
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_process_of_another_user_isn_t_gone() {
        let mut child = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let pid = child.id();
        // On a thread of its own, which the system lets be another user than the rest where this is root.
        let asked = std::thread::spawn(move || {
            // SAFETY: both only read or change this thread's own user.
            let root = unsafe { libc::geteuid() } == 0;
            if root {
                // SAFETY: as above.
                unsafe { libc::syscall(libc::SYS_setresuid, 65_534, 65_534, 65_534) };
            }
            // Else one of root's, where there is any to see.
            let pids = std::fs::read_dir("/proc").unwrap().flatten();
            let pids = pids.filter_map(|one| one.file_name().to_str()?.parse::<u32>().ok());
            let theirs = |pid: &u32| {
                // SAFETY: signal 0 sends nothing.
                signallable(*pid).is_some_and(|pid| unsafe { libc::kill(pid, 0) } != 0)
                    && std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
            };
            let one = if root {
                Some(pid)
            } else {
                pids.into_iter().find(theirs)
            };
            one.map(|pid| (process_alive(pid), process_gone(pid)))
        });
        let asked = asked.join().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(
            asked.is_none_or(|(alive, gone)| !alive && !gone),
            "{asked:?}"
        );
        assert!(process_gone(pid));
    }
}
