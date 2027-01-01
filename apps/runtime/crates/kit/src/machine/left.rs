//! A program of the person's own started and left running, as an editor on their files: in a session of its own, so it
//! outlives Althar and nothing Althar stops reaches it, with nothing of the runtime's to read or write. It holds no lane of
//! the spawner's, since it may run for days.

use std::io;
use std::process::{Command, Stdio};

/// Starts a command and leaves it running; an error where it couldn't start. It blocks until the child has started.
pub fn start(mut command: Command) -> io::Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    apart(&mut command);
    #[cfg(unix)]
    let child = super::os::unix::one_by_one(|| command.spawn())?;
    #[cfg(windows)]
    let child = command.spawn()?;
    reaped(child);
    Ok(())
}

#[cfg(unix)]
fn apart(command: &mut Command) {
    super::os::unix::lead_session(command);
}

/// In a group of its own, with a console nobody sees, which a script's own commands take on rather than open one.
#[cfg(windows)]
fn apart(command: &mut Command) {
    use std::os::windows::process::CommandExt as _;
    use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};

    command.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
}

/// Waited for on a thread of its own, or it would stay as a zombie once it ends; with no thread to be had, it does.
#[cfg(unix)]
fn reaped(mut child: std::process::Child) {
    let waiting = std::thread::Builder::new()
        .name("left".to_owned())
        .stack_size(64 * 1024)
        .spawn(move || child.wait());
    if let Err(error) = waiting {
        tracing::debug!(%error, "A program left running won't be waited for");
    }
}

#[cfg(windows)]
fn reaped(child: std::process::Child) {
    drop(child);
}
