//! A terminal in a run's folder: the person's shell in a pseudo-terminal, as a terminal on the home opens one.
//!
//! It runs as each managed command does, in a unit of its own beside the run's, held by the run's lease: the unit's
//! guardian (`run_terminal_unit`) owns the pseudo-terminal, starts the shell on it, and passes on what it prints, in
//! frames, with what runs in front of it as that changes. What the home sends comes on its input as the other units'
//! does, with two frames more: a new size, and holding what it prints while the home can't keep up.

use std::{
    ffi::{OsStr, OsString},
    fs, io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::process::CommandExt as _,
    },
    path::{Path, PathBuf},
    process::{ExitCode, Stdio},
    time::Duration,
};

use rustix::{
    fs::{Mode, OFlags, open},
    io::ioctl_fionbio,
    process::{geteuid, ioctl_tiocsctty, setsid},
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
    termios::{Winsize, tcgetpgrp, tcsetwinsize},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::unix::pipe::{Receiver, Sender},
    process::Command,
    sync::watch,
    time::{MissedTickBehavior, interval, timeout},
};

use crate::{
    agent::{CHUNK_BYTES, LOST_LEASE, READY_MARKER, UNIT_INPUT, UNIT_LEASE, lease_expiry},
    agent_setup::{install_given_tools, worker_environment},
    project::monotonic_ms,
};

/// A terminal's new size: its columns, then its rows, each two bytes.
pub(crate) const UNIT_SIZE: u8 = 2;
/// Holds what a terminal prints (one), or lets it go again (zero).
pub(crate) const UNIT_FLOW: u8 = 3;
/// What a terminal's guardian sends: what its shell printed, or the name of what runs in front of it now.
pub(crate) const PRINTED: u8 = 0;
pub(crate) const FRONT: u8 = 1;
/// How often what runs in front of the shell is read.
const FRONT_EVERY: Duration = Duration::from_millis(500);
pub(crate) const MAX_SIDE: u32 = 4096;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// The person's shell on this computer, as its account names it, where it is there; else bash, or sh.
pub(crate) fn login_shell() -> PathBuf {
    let uid = geteuid().as_raw().to_string();
    let named = fs::read_to_string("/etc/passwd").ok().and_then(|text| {
        text.lines().find_map(|line| {
            let fields: Vec<&str> = line.split(':').collect();
            (fields.len() == 7 && fields[2] == uid).then(|| PathBuf::from(fields[6]))
        })
    });
    named
        .filter(|shell| {
            shell.is_absolute()
                && shell.is_file()
                && !shell.ends_with("nologin")
                && !shell.ends_with("false")
        })
        .unwrap_or_else(|| {
            if Path::new("/bin/bash").is_file() {
                "/bin/bash".into()
            } else {
                "/bin/sh".into()
            }
        })
}

/// A size the home asked for, kept within what a terminal can be.
pub(crate) fn side(value: u32) -> u16 {
    u16::try_from(value.clamp(1, MAX_SIDE)).unwrap_or(80)
}

/// In the shell's own process, before it becomes the shell: a session of its own, its terminal the one it was given.
pub fn become_terminal_shell(shell: &OsStr) -> io::Result<ExitCode> {
    setsid()?;
    ioctl_tiocsctty(io::stdin().as_fd())?;
    // Interactive rather than a login shell: a system's profile would set its own PATH, and lose the tools the run's
    // setup installed. Its own rc files still run, as they do in a terminal on the home.
    let error = std::process::Command::new(shell).arg("-i").exec();
    eprintln!("Could not start {}: {error}", Path::new(shell).display());
    Ok(ExitCode::from(1))
}

fn front_of(master: &OwnedFd) -> Option<String> {
    let group = tcgetpgrp(master).ok()?;
    let name = fs::read_to_string(format!("/proc/{}/comm", group.as_raw_nonzero())).ok()?;
    let name = name.trim();
    (!name.is_empty() && name.len() <= 64 && !name.chars().any(char::is_control))
        .then(|| name.to_owned())
}

async fn frame(out: &mut Sender, kind: u8, data: &[u8]) -> io::Result<()> {
    for piece in data.chunks(CHUNK_BYTES) {
        out.write_u8(kind).await?;
        out.write_u16_le(piece.len() as u16).await?;
        out.write_all(piece).await?;
    }
    out.flush().await
}

/// A read of the pseudo-terminal: what its shell printed, or none once nothing holds its other end (EIO).
fn printed(read: io::Result<usize>) -> io::Result<Option<usize>> {
    match read {
        Ok(0) => Ok(None),
        Ok(count) => Ok(Some(count)),
        Err(error) if error.raw_os_error() == Some(rustix::io::Errno::IO.raw_os_error()) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// The guardian of a terminal's unit: as a command's guardian, held by its lease, with a pseudo-terminal for its shell.
pub async fn run_terminal_unit(cols: u16, rows: u16, shell: &Path) -> io::Result<ExitCode> {
    let mut permit = Receiver::from_owned_fd(io::stdin().as_fd().try_clone_to_owned()?)?;
    {
        use std::io::Write as _;
        let mut stdout = io::stdout().lock();
        stdout.write_all(&[READY_MARKER])?;
        stdout.flush()?;
    }
    let until = timeout(Duration::from_secs(8), permit.read_u64_le()).await??;
    if monotonic_ms() >= until {
        return Ok(ExitCode::from(LOST_LEASE));
    }
    let (deadline, expiry) = watch::channel(until);
    // The tools its run's setup installed, found in it as its agent finds them.
    install_given_tools().await;
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC)?;
    grantpt(&master)?;
    unlockpt(&master)?;
    tcsetwinsize(
        &master,
        Winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )?;
    let name = ptsname(&master, Vec::new())?;
    let follower = open(
        name.as_c_str(),
        OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let stdio = || -> io::Result<Stdio> { Ok(Stdio::from(follower.try_clone()?)) };
    let mut command = Command::new(std::env::current_exe()?);
    worker_environment(&mut command)
        .arg("--terminal-shell")
        .arg(shell)
        .env("TERM", "xterm-256color")
        .env("COLORTERM", "truecolor")
        .env("TERM_PROGRAM", "Althar")
        .env("SHELL", shell)
        .stdin(stdio()?)
        .stdout(stdio()?)
        .stderr(stdio()?)
        .kill_on_drop(true);
    if std::env::var_os("LANG").is_none_or(|lang| lang.is_empty()) {
        command.env("LANG", "C.UTF-8");
    }
    if let Some(user) = std::env::var_os("USER") {
        command.env("USER", &user).env("LOGNAME", user);
    }
    let mut child = command.spawn()?;
    drop(follower);
    // Read and written as a pipe is: both ends wait without blocking the guardian, which keeps its lease meanwhile.
    ioctl_fionbio(&master, true)?;
    let mut from_shell = Receiver::from_owned_fd_unchecked(master.try_clone()?)?;
    let mut to_shell = Sender::from_owned_fd_unchecked(master.try_clone()?)?;
    let mut out = Sender::from_owned_fd_unchecked(io::stdout().as_fd().try_clone_to_owned()?)?;
    let mut buffer = vec![0; CHUNK_BYTES * 8];
    let mut input = vec![0; CHUNK_BYTES];
    let mut held = false;
    let mut front = String::new();
    let mut look = interval(FRONT_EVERY);
    look.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let ended = loop {
        tokio::select! {
            biased;
            _ = lease_expiry(expiry.clone()) => return Ok(ExitCode::from(LOST_LEASE)),
            kind = permit.read_u8() => match kind? {
                UNIT_LEASE => {
                    let until = permit.read_u64_le().await?;
                    if monotonic_ms() >= *deadline.borrow() || until <= monotonic_ms() {
                        return Ok(ExitCode::from(LOST_LEASE));
                    }
                    deadline.send_replace(until);
                }
                UNIT_INPUT => {
                    let size = usize::from(permit.read_u16_le().await?);
                    if size == 0 || size > input.len() {
                        return Err(invalid("Invalid terminal input frame"));
                    }
                    permit.read_exact(&mut input[..size]).await?;
                    to_shell.write_all(&input[..size]).await?;
                }
                UNIT_SIZE => {
                    let cols = permit.read_u16_le().await?;
                    let rows = permit.read_u16_le().await?;
                    let winsize = Winsize { ws_row: rows.max(1), ws_col: cols.max(1), ws_xpixel: 0, ws_ypixel: 0 };
                    // A shell that ended in between has no size to change.
                    let _ = tcsetwinsize(&master, winsize);
                }
                UNIT_FLOW => held = permit.read_u8().await? != 0,
                _ => return Err(invalid("Invalid terminal unit control frame")),
            },
            read = from_shell.read(&mut buffer), if !held => match printed(read)? {
                Some(count) => frame(&mut out, PRINTED, &buffer[..count]).await?,
                None => break None,
            },
            _ = look.tick() => {
                if let Some(now) = front_of(&master)
                    && now != front
                {
                    frame(&mut out, FRONT, now.as_bytes()).await?;
                    front = now;
                }
            }
            status = child.wait() => break Some(status?),
        }
    };
    // What it printed last, as it ended, before its end is said.
    while let Ok(Ok(Some(count))) =
        timeout(Duration::from_millis(200), from_shell.read(&mut buffer))
            .await
            .map(printed)
    {
        frame(&mut out, PRINTED, &buffer[..count]).await?;
    }
    let status = match ended {
        Some(status) => status,
        None => timeout(Duration::from_secs(2), child.wait()).await??,
    };
    let code = status
        .code()
        .filter(|code| *code != i32::from(LOST_LEASE) && *code != 244)
        .and_then(|code| u8::try_from(code).ok())
        .unwrap_or(1);
    Ok(ExitCode::from(code))
}

/// The arguments its unit's guardian runs with: its size, then the shell.
pub(crate) fn terminal_args(cols: u16, rows: u16, shell: &Path) -> Vec<OsString> {
    vec![
        "--terminal-unit".into(),
        cols.to_string().into(),
        rows.to_string().into(),
        shell.as_os_str().to_owned(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_stays_within_what_a_terminal_can_be() {
        assert_eq!(side(0), 1);
        assert_eq!(side(120), 120);
        assert_eq!(side(1_000_000), MAX_SIDE as u16);
    }

    #[tokio::test]
    async fn says_what_was_printed_and_what_runs_in_front_in_frames_a_chunk_long() -> io::Result<()>
    {
        let (mut out, mut home) = tokio::net::unix::pipe::pipe()?;
        frame(&mut out, PRINTED, &[b'x'; CHUNK_BYTES + 1]).await?;
        frame(&mut out, FRONT, b"vim").await?;
        drop(out);
        let mut read = Vec::new();
        home.read_to_end(&mut read).await?;
        let mut expected = vec![PRINTED];
        expected.extend((CHUNK_BYTES as u16).to_le_bytes());
        expected.extend([b'x'; CHUNK_BYTES]);
        expected.extend([PRINTED, 1, 0, b'x', FRONT, 3, 0]);
        expected.extend(b"vim");
        assert_eq!(read, expected);
        Ok(())
    }

    #[test]
    fn a_terminal_nothing_holds_any_more_has_printed_its_last() {
        assert_eq!(printed(Ok(12)).ok(), Some(Some(12)));
        assert_eq!(printed(Ok(0)).ok(), Some(None));
        let hung_up = io::Error::from_raw_os_error(rustix::io::Errno::IO.raw_os_error());
        assert_eq!(printed(Err(hung_up)).ok(), Some(None));
        assert!(printed(Err(io::Error::from(io::ErrorKind::PermissionDenied))).is_err());
    }

    #[test]
    fn the_shell_is_one_that_runs() {
        let shell = login_shell();
        assert!(
            shell.is_absolute() && shell.is_file(),
            "{}",
            shell.display()
        );
        assert_eq!(
            terminal_args(80, 24, Path::new("/bin/sh")),
            ["--terminal-unit", "80", "24", "/bin/sh"].map(OsString::from)
        );
    }
}
