//! A command's run on Unix: started on its lane's thread (in a session of its own where it is detached), its input
//! written and its outputs read in one loop over poll(2), and its root's exit waited for. Stopped, its group, or it
//! alone, is sent TERM, and once its root has exited what its descendants still hold of its output is let go.
//!
//! Its root is reaped only by this thread, and only with the stop's lock held, so a stop never signals a pid the
//! system has given to another process since.

use std::fs::File;
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsRawFd as _, OwnedFd, RawFd};
use std::os::unix::process::ExitStatusExt as _;
use std::process::{ExitStatus, Stdio};

use super::{CHUNK, Collected, Command, Control, Ended, Output};
use crate::machine::os::unix::{
    lead_session, one_by_one, signal_group, signal_name, signal_process,
};

pub(super) use crate::machine::os::unix::error_name;

/// How often a command stopped looks for its root's exit, while what it started still holds its output, and one that
/// can't be waited for looks.
const STOPPED_LOOK_MS: libc::c_int = 10;

/// A running command's process, as a stop reaches it.
pub(super) struct Target {
    pid: u32,
    /// It leads a group of its own, which a stop reaches as a whole.
    group: bool,
    /// Its root has been reaped: its pid may be another's now, and nothing is sent to it.
    reaped: bool,
    /// Wakes its runner.
    wake: PipeWriter,
}

impl Target {
    /// Sends TERM, to its group where it leads one (or to it alone where the group is gone), and wakes its runner.
    pub(super) fn stop(&mut self) {
        if !self.reaped && !(self.group && signal_group(self.pid, libc::SIGTERM)) {
            signal_process(self.pid, libc::SIGTERM);
        }
        // A full pipe has woken it already.
        let _ = (&self.wake).write(&[1]);
    }
}

/// A command's process, its root, until this thread reaps it: let go of, it runs on.
pub(super) struct Running {
    pub(super) pid: u32,
    /// Its input, and what it writes, until each is closed.
    pub(super) stdin: Option<File>,
    pub(super) stdout: Option<File>,
    pub(super) stderr: Option<File>,
}

impl Running {
    /// How its root ended, reaped by this, which waits for that where `options` don't say otherwise; none while it runs.
    fn reaped(&self, options: libc::c_int) -> io::Result<Option<ExitStatus>> {
        let pid = libc::pid_t::try_from(self.pid).map_err(io::Error::other)?;
        let mut status = 0;
        loop {
            // SAFETY: waitpid writes `status` alone, and the pid is this thread's own child, unreaped.
            match unsafe { libc::waitpid(pid, &raw mut status, options) } {
                0 => return Ok(None),
                reaped if reaped > 0 => return Ok(Some(ExitStatus::from_raw(status))),
                _ => {
                    let error = io::Error::last_os_error();
                    if error.kind() != io::ErrorKind::Interrupted {
                        return Err(error);
                    }
                }
            }
        }
    }
}

/// Starts a command, each of its three a pipe: with no fork where that can be.
pub(super) fn start(command: &Command) -> io::Result<Running> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(running) = super::unforked::start(command) {
        return Ok(running);
    }
    forked(command)
}

/// Starts it as the standard library does, which forks for most that a runtime starts.
pub(super) fn forked(command: &Command) -> io::Result<Running> {
    let mut process = std::process::Command::new(&command.command);
    process
        .args(&command.args)
        .env_clear()
        .envs(command.env.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(cwd) = &command.cwd {
        process.current_dir(cwd);
    }
    if command.detached {
        lead_session(&mut process);
    }
    let mut child = one_by_one(|| process.spawn())?;
    Ok(Running {
        pid: child.id(),
        stdin: child.stdin.take().map(|end| OwnedFd::from(end).into()),
        stdout: child.stdout.take().map(|end| OwnedFd::from(end).into()),
        stderr: child.stderr.take().map(|end| OwnedFd::from(end).into()),
    })
}

/// Runs a command to its end on this thread.
pub(super) fn run(command: &Command, control: &Control) -> Ended {
    run_as(command, control, start)
}

/// As above, started the way given.
pub(super) fn run_as(
    command: &Command,
    control: &Control,
    start: impl FnOnce(&Command) -> io::Result<Running>,
) -> Ended {
    let (wake_read, wake_write) = match io::pipe() {
        Ok(pipe) => pipe,
        Err(error) => return Ended::failed(&command.command, &error),
    };
    let mut child = match start(command) {
        Ok(child) => child,
        Err(error) => return Ended::failed(&command.command, &error),
    };
    control.run(Target {
        pid: child.pid,
        group: command.detached,
        reaped: false,
        wake: wake_write,
    });
    let mut collected = Collected::new(command.max);
    let (code, signal) = pump(&mut child, command, control, &wake_read, &mut collected);
    // Nothing reaches its pid from here: it is reaped, and the child is let go below.
    control.release();
    collected.ended(code, signal, command.base64)
}

/// Writes its input and reads its outputs until its end, as the TypeScript's runner does: until its outputs close and
/// its root has exited, or, once it is stopped, until its root has exited, whatever still holds its outputs.
fn pump(
    child: &mut Running,
    command: &Command,
    control: &Control,
    wake: &PipeReader,
    collected: &mut Collected,
) -> (Option<i64>, Option<String>) {
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let input = command.input.as_deref().unwrap_or_default();
    let mut written = 0;
    // Closed at once where there is nothing to write.
    let mut stdin = child.stdin.take().filter(|_| !input.is_empty());
    let fds = [
        Some(wake.as_raw_fd()),
        stdout.as_ref().map(|one| one.as_raw_fd()),
        stderr.as_ref().map(|one| one.as_raw_fd()),
        stdin.as_ref().map(|one| one.as_raw_fd()),
    ];
    if fds
        .into_iter()
        .flatten()
        .any(|fd| set_nonblocking(fd).is_err())
    {
        // Reads that could block this loop: let them go, so nothing waits on a full pipe, and wait for the end alone.
        drop((stdout, stderr, stdin));
        return wait_exit(child, control);
    }
    let mut buffer = vec![0_u8; CHUNK];
    loop {
        let stopped = control.stopped();
        if stopped && let Some(exit) = reap_if_exited(child, control) {
            // What its descendants still hold of its output is let go as the pipes drop.
            return exit;
        }
        if stdout.is_none() && stderr.is_none() && stdin.is_none() {
            return wait_exit(child, control);
        }
        let mut polled = vec![polling(wake.as_raw_fd(), libc::POLLIN)];
        let mut at = |fd: Option<RawFd>, events| {
            fd.map(|fd| {
                polled.push(polling(fd, events));
                polled.len() - 1
            })
        };
        let out_at = at(stdout.as_ref().map(|one| one.as_raw_fd()), libc::POLLIN);
        let err_at = at(stderr.as_ref().map(|one| one.as_raw_fd()), libc::POLLIN);
        let in_at = at(stdin.as_ref().map(|one| one.as_raw_fd()), libc::POLLOUT);
        let timeout = if stopped { STOPPED_LOOK_MS } else { -1 };
        let count = libc::nfds_t::try_from(polled.len()).unwrap_or(libc::nfds_t::MAX);
        // SAFETY: `polled` is a live array of `count` pollfd structures, each of an open descriptor.
        let ready = unsafe { libc::poll(polled.as_mut_ptr(), count, timeout) };
        if ready < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            // poll itself failed: nothing more can be read here, and nothing waits on a full pipe.
            drop((stdout, stderr, stdin));
            return wait_exit(child, control);
        }
        let woke = |at: Option<usize>| at.is_some_and(|at| polled[at].revents != 0);
        if polled[0].revents != 0 {
            drain(wake);
        }
        if woke(out_at) {
            read_once(&mut stdout, Output::Stdout, &mut buffer, collected, control);
        }
        if woke(err_at) {
            read_once(&mut stderr, Output::Stderr, &mut buffer, collected, control);
        }
        if woke(in_at)
            && let Some(pipe) = stdin.as_mut()
        {
            match pipe.write(&input[written..]) {
                Ok(count) => written += count,
                Err(error) if is_retry(&error) => {}
                // It reads no more: what is left of its input is dropped, as Node drops it.
                Err(_) => written = input.len(),
            }
            if written >= input.len() {
                stdin = None;
            }
        }
    }
}

/// One read of an output: a chunk kept, or the output closed at its end.
fn read_once<R: Read>(
    pipe: &mut Option<R>,
    output: Output,
    buffer: &mut [u8],
    collected: &mut Collected,
    control: &Control,
) {
    let Some(reader) = pipe.as_mut() else { return };
    match reader.read(buffer) {
        Ok(0) => *pipe = None,
        Ok(count) => {
            if collected.take(output, &buffer[..count]) {
                // Past what it may print: stopped, and what follows left out.
                control.stop();
            }
        }
        Err(error) if is_retry(&error) => {}
        Err(_) => *pipe = None,
    }
}

fn is_retry(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// Empties the wake pipe.
fn drain(mut wake: &PipeReader) {
    let mut sink = [0_u8; 64];
    while matches!(wake.read(&mut sink), Ok(count) if count > 0) {}
}

/// Its root's exit where it has exited, reaped with the stop's lock held; none while it runs.
fn reap_if_exited(child: &mut Running, control: &Control) -> Option<(Option<i64>, Option<String>)> {
    let mut state = control.lock();
    let exit = match child.reaped(libc::WNOHANG) {
        Ok(Some(status)) => exit_of(status),
        Ok(None) => return None,
        // Reaped by someone else: its end is unknown.
        Err(_) => (None, None),
    };
    if let Some(target) = state.target.as_mut() {
        target.reaped = true;
    }
    Some(exit)
}

/// Waits for its root to exit, then reaps it with the stop's lock held. The wait leaves it unreaped, so a stop
/// meanwhile still reaches its pid and never another process's. Where the system can't wait so, it looks every few
/// milliseconds instead.
fn wait_exit(child: &mut Running, control: &Control) -> (Option<i64>, Option<String>) {
    if !exited(child.pid) {
        loop {
            if let Some(exit) = reap_if_exited(child, control) {
                return exit;
            }
            std::thread::sleep(std::time::Duration::from_millis(
                STOPPED_LOOK_MS.unsigned_abs().into(),
            ));
        }
    }
    let mut state = control.lock();
    if let Some(target) = state.target.as_mut() {
        target.reaped = true;
    }
    let reaped = child.reaped(0);
    reaped.ok().flatten().map_or((None, None), exit_of)
}

/// Blocks until this thread's own child `pid` has exited, leaving it unreaped (`waitid` with `WNOWAIT`); false where it
/// can't be waited for so.
#[cfg(not(target_os = "macos"))]
fn exited(pid: u32) -> bool {
    loop {
        // SAFETY: an all-zero siginfo_t is a valid value of it, filled in by waitid.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: `info` lives across the call; the pid is this thread's own unreaped child.
        let waited = unsafe {
            libc::waitid(
                libc::P_PID,
                pid,
                &raw mut info,
                libc::WEXITED | libc::WNOWAIT,
            )
        };
        if waited == 0 {
            return true;
        }
        match io::Error::last_os_error().raw_os_error() {
            Some(libc::EINTR) => {}
            // Reaped by someone else already: gone.
            Some(libc::ECHILD) => return true,
            _ => return false,
        }
    }
}

/// Blocks until this thread's own child `pid` has exited, leaving it unreaped: a kqueue hears its exit, since macOS's
/// `waitid` isn't trusted to leave a child unreaped (CPython offers no `waitid` there). False where it can't be heard.
#[cfg(target_os = "macos")]
fn exited(pid: u32) -> bool {
    let Ok(ident) = usize::try_from(pid) else {
        return false;
    };
    // SAFETY: kqueue takes nothing and gives a descriptor of ours, closed below.
    let queue = unsafe { libc::kqueue() };
    if queue < 0 {
        return false;
    }
    let change = libc::kevent {
        ident,
        filter: libc::EVFILT_PROC,
        flags: libc::EV_ADD | libc::EV_ONESHOT,
        fflags: libc::NOTE_EXIT,
        data: 0,
        udata: std::ptr::null_mut(),
    };
    let heard = loop {
        // SAFETY: an all-zero kevent is a valid value of it, filled in by kevent.
        let mut event: libc::kevent = unsafe { std::mem::zeroed() };
        // SAFETY: the queue is open; the change and the event each live across the call, one of each.
        let count = unsafe {
            libc::kevent(
                queue,
                &raw const change,
                1,
                &raw mut event,
                1,
                std::ptr::null(),
            )
        };
        if count > 0 {
            // A process already exited can't be watched (ESRCH): it is a zombie, gone.
            break event.flags & libc::EV_ERROR == 0
                || i64::try_from(event.data).is_ok_and(|data| data == i64::from(libc::ESRCH));
        }
        let error = io::Error::last_os_error();
        if count < 0 && error.kind() != io::ErrorKind::Interrupted {
            break error.raw_os_error() == Some(libc::ESRCH);
        }
    };
    // SAFETY: the queue is ours, and closed only here.
    unsafe { libc::close(queue) };
    heard
}

pub(super) fn exit_of(status: ExitStatus) -> (Option<i64>, Option<String>) {
    (
        status.code().map(i64::from),
        status.signal().map(signal_name),
    )
}

fn polling(fd: RawFd, events: libc::c_short) -> libc::pollfd {
    libc::pollfd {
        fd,
        events,
        revents: 0,
    }
}

fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    // SAFETY: fcntl on a descriptor this thread holds open, reading then setting its status flags.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    // SAFETY: as above.
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
