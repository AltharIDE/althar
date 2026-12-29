//! Unix: a terminal's two ends, its shell the leader of a session of its own whose terminal it is.
//!
//! Read and written without blocking a thread, as a thread held in a read would hold the terminal open past its closing,
//! and its shell with it.

use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::process::ExitStatusExt as _;
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::task::{Context, Poll, ready};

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
use crate::machine::os::unix::{lead_terminal, program_of, signal_process};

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
    let child = tokio::process::Command::from(command).spawn()?;
    let pid = child.id().unwrap_or_default();
    Ok(Terminal {
        pid,
        output: Box::new(Printed(output)),
        input: Box::new(input),
        screen: Box::new(Front(Arc::new(ours))),
        shell: Box::new(Leader(child)),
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
        let group = tcgetpgrp(&self.0).ok()?;
        program_of(group.as_raw_nonzero().get().unsigned_abs())
    }
}

struct Leader(Child);

impl Shell for Leader {
    fn ended(&mut self) -> BoxFuture<'_, Exit> {
        Box::pin(async {
            let Ok(status) = self.0.wait().await else {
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
        // Only while it is still Althar's own child to wait for, so never another that took its pid.
        if let Some(pid) = self.0.id() {
            signal_process(pid, libc::SIGHUP);
        }
    }

    fn kill(&mut self) {
        let _ = self.0.start_kill();
    }
}
