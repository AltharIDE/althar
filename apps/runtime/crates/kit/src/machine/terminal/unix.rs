//! Unix: a terminal's two ends, its shell the leader of a session of its own whose terminal it is.
//!
//! Read and written without blocking a thread, as a thread held in a read would hold the terminal open past its closing,
//! and its shell with it.

use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::process::ExitStatusExt as _;
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::{Arc, Weak};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use futures_util::future::BoxFuture;
use rustix::fs::{Mode, OFlags};
use rustix::io::{Errno, ioctl_fionbio};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{
    ControlModes, InputModes, LocalModes, OptionalActions, OutputModes, Winsize, tcgetattr,
    tcgetpgrp, tcsetattr, tcsetwinsize,
};
use tokio::io::{AsyncRead, ReadBuf};
use tokio::net::unix::pipe::{Receiver, Sender};
use tokio::process::Child;

use super::{Exit, Screen, Shell, Starts, Terminal};
use crate::machine::os::unix::{
    lead_terminal, one_by_one, program_of, signal_group, signal_process,
};
use crate::machine::reader::is_left_in;

/// How often what ran in front is looked for, once its shell has ended.
const LOOKS_EVERY: Duration = Duration::from_millis(20);

fn size(cols: u16, rows: u16) -> Winsize {
    Winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

/// Althar's end of a new terminal, which nothing Althar starts is given.
fn front_end() -> io::Result<OwnedFd> {
    let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY;
    #[cfg(target_os = "linux")]
    let flags = flags | OpenptFlags::CLOEXEC;
    let ours = openpt(flags)?;
    #[cfg(not(target_os = "linux"))]
    rustix::io::fcntl_setfd(&ours, rustix::io::FdFlags::CLOEXEC)?;
    grantpt(&ours)?;
    unlockpt(&ours)?;
    Ok(ours)
}

/// How a terminal starts out, as node-pty sets it: lines edited and echoed, keys that stop a program heard, text in UTF-8,
/// so a character is rubbed out whole.
fn set_modes(theirs: impl AsFd) -> io::Result<()> {
    let mut modes = tcgetattr(&theirs)?;
    modes.input_modes = InputModes::ICRNL
        | InputModes::IXON
        | InputModes::IXANY
        | InputModes::IMAXBEL
        | InputModes::BRKINT
        | InputModes::IUTF8;
    modes.output_modes = OutputModes::OPOST | OutputModes::ONLCR;
    modes.control_modes = ControlModes::CREAD | ControlModes::CS8 | ControlModes::HUPCL;
    modes.local_modes = LocalModes::ICANON
        | LocalModes::ISIG
        | LocalModes::IEXTEN
        | LocalModes::ECHO
        | LocalModes::ECHOE
        | LocalModes::ECHOK
        | LocalModes::ECHOKE
        | LocalModes::ECHOCTL;
    modes.set_speed(rustix::termios::speed::B38400)?;
    Ok(tcsetattr(&theirs, OptionalActions::Now, &modes)?)
}

pub(super) fn open(starts: &Starts) -> io::Result<Terminal> {
    let ours = front_end()?;
    let name = ptsname(&ours, Vec::new())?;
    let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
    let theirs = rustix::fs::open(name.as_c_str(), flags, Mode::empty())?;
    set_modes(&theirs)?;
    tcsetwinsize(&theirs, size(starts.cols, starts.rows))?;

    let mut command = Command::new(&starts.program);
    command
        .args(&starts.args)
        .env_clear()
        .envs(&starts.env)
        .current_dir(&starts.cwd)
        .stdin(Stdio::from(theirs.try_clone()?))
        .stdout(Stdio::from(theirs.try_clone()?))
        .stderr(Stdio::from(theirs));
    lead_terminal(&mut command);

    ioctl_fionbio(&ours, true)?;
    let output = Receiver::from_owned_fd_unchecked(ours.try_clone()?)?;
    let input = Sender::from_owned_fd_unchecked(ours.try_clone()?)?;
    // Its own ends of the terminal go with the command, so nothing but the shell holds them.
    let child = one_by_one(|| tokio::process::Command::from(command).spawn())?;
    let pid = child.id().unwrap_or_default();
    let ours = Arc::new(ours);
    let shell = Leader {
        child,
        pid,
        terminal: Arc::downgrade(&ours),
        front: None,
    };
    Ok(Terminal {
        pid,
        output: Box::new(Printed(output)),
        input: Box::new(input),
        screen: Box::new(Front(ours)),
        shell: Box::new(shell),
    })
}

/// What the shell prints. Linux says that nobody holds the other end any more with an error.
struct Printed(Receiver);

impl AsyncRead for Printed {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        into: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let read = ready!(Pin::new(&mut self.0).poll_read(context, into));
        Poll::Ready(match read {
            Err(error) if error.raw_os_error() == Some(Errno::IO.raw_os_error()) => Ok(()),
            read => read,
        })
    }
}

struct Front(Arc<OwnedFd>);

impl Screen for Front {
    fn resize(&self, cols: u16, rows: u16) {
        let _ = tcsetwinsize(&self.0, size(cols, rows));
    }

    fn front(&self) -> Option<String> {
        program_of(group_in_front(&self.0)?)
    }
}

/// The process group in front of a terminal, by the pid that leads it.
fn group_in_front(terminal: impl AsFd) -> Option<u32> {
    let group = tcgetpgrp(terminal).ok()?;
    Some(group.as_raw_nonzero().get().unsigned_abs())
}

/// The shell, which leads the terminal's session.
struct Leader {
    child: Child,
    pid: u32,
    /// Its terminal, for as long as it is held: never what holds it open.
    terminal: Weak<OwnedFd>,
    /// The group in front as it was asked to go.
    front: Option<u32>,
}

impl Leader {
    /// The group that was in front, while any of it still runs in this shell's session: never another's that took its number.
    fn left(&self) -> Option<u32> {
        self.front.filter(|&group| is_left_in(group, self.pid))
    }
}

impl Shell for Leader {
    fn ended(&mut self) -> BoxFuture<'_, Exit> {
        Box::pin(async {
            let Ok(status) = self.child.wait().await else {
                return Exit {
                    code: 1,
                    signalled: false,
                };
            };
            Exit {
                code: status.code().unwrap_or(0).into(),
                signalled: status.signal().is_some(),
            }
        })
    }

    fn hang_up(&mut self) {
        self.front = self.terminal.upgrade().and_then(group_in_front);
        // Only while it is still Althar's own child to wait for, so never another that took its pid.
        if let Some(pid) = self.child.id() {
            signal_process(pid, libc::SIGHUP);
        }
    }

    fn gone(&mut self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            self.ended().await;
            while self.left().is_some() {
                tokio::time::sleep(LOOKS_EVERY).await;
            }
        })
    }

    fn kill(&mut self) {
        if let Some(group) = self.left() {
            signal_group(group, libc::SIGKILL);
        }
        let _ = self.child.start_kill();
    }
}
