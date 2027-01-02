//! A command's run on Windows: started on its lane's thread with no console window (`CREATE_NO_WINDOW`, as Node's
//! `windowsHide` starts it), and where it is detached in a Job Object of its own from its first instruction, so a stop
//! reaches everything it started; its outputs read and its input written on threads of their own, since Windows'
//! pipes can't be polled, while this thread waits for its root's exit. Stopped, the job, or the root alone, is killed
//! (Windows can't ask), and once its root has exited what its descendants still hold of its output is let go.

use std::io::{self, Read, Write};
use std::os::windows::io::{
    AsHandle as _, AsRawHandle as _, FromRawHandle as _, OwnedHandle, RawHandle,
};
use std::os::windows::process::CommandExt as _;
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

use windows_sys::Win32::Foundation::{WAIT_FAILED, WAIT_OBJECT_0};
use windows_sys::Win32::System::IO::{CancelIoEx, CancelSynchronousIo};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects,
    WaitForSingleObject,
};

use super::{CHUNK, Collected, Command, Control, Ended, Output};
use crate::machine::os::windows::{Job, exited, resume, terminate};

pub(super) use crate::machine::os::windows::error_name;

/// How many times, and how far apart, a read or write left behind is asked to give up before it is left to end alone.
const CANCELS: usize = 20;
const CANCEL_EVERY: Duration = Duration::from_millis(5);

/// A running command's process, as a stop reaches it.
pub(super) struct Target {
    /// Its root, held open as long as a stop may reach it.
    process: OwnedHandle,
    /// The job it and all it started are in, where it is detached.
    job: Option<Arc<Job>>,
    /// Althar killed its root while it ran: it ended by a signal, as Node says.
    terminated: bool,
    wake: Arc<OwnedHandle>,
}

impl Target {
    /// Kills it, with its job where it has one: a root already gone keeps the code it exited with.
    pub(super) fn stop(&mut self) {
        let gone = exited(self.process.as_raw_handle());
        match &self.job {
            Some(job) => job.terminate(),
            None if !gone => terminate(self.process.as_raw_handle()),
            None => {}
        }
        if !gone {
            self.terminated = true;
        }
        wake(&self.wake);
    }
}

/// What the readers and the writer share with the runner.
struct Shared {
    collected: Collected,
    /// Whether stdout, stderr and stdin are still read or written.
    open: [bool; 3],
}

const STDIN: usize = 2;

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Where a command named without its folder is, on the PATH it is given alone; none where it isn't there. Left to look
/// for it, Rust looks beside this program and on this process's own PATH too, and Node in the folder the command runs in,
/// where a `git.exe` that came with someone's repository would run in place of git. One named by its path is as it is.
fn program_of(command: &Command) -> Option<PathBuf> {
    let named = command.command.to_string_lossy();
    if named.contains(['\\', '/', ':']) {
        return Some(PathBuf::from(&command.command));
    }
    let path = command
        .env
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
        .map(|(_, value)| value.clone())
        .or_else(|| std::env::var_os("PATH"))?;
    let own = named.contains('.').then(|| named.to_string());
    let names: Vec<String> = own
        .into_iter()
        .chain([format!("{named}.com"), format!("{named}.exe")])
        .collect();
    std::env::split_paths(&path)
        // One that isn't absolute would be read from the folder the command runs in.
        .filter(|folder| folder.is_absolute())
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|program| program.is_file())
}

/// Runs a command to its end on this thread.
pub(super) fn run(command: &Command, control: &Arc<Control>) -> Ended {
    let Some(program) = program_of(command) else {
        return Ended::failed(&command.command, &io::ErrorKind::NotFound.into());
    };
    let wake = match event() {
        Ok(event) => Arc::new(event),
        Err(error) => return Ended::failed(&command.command, &error),
    };
    // A job that reaches all it starts, to stop: not one that kills what it leaves running when it ends, as a Unix
    // group's leftovers live on too.
    let job = if command.detached {
        match Job::reaching() {
            Ok(job) => Some(Arc::new(job)),
            Err(error) => return Ended::failed(&command.command, &error),
        }
    } else {
        None
    };
    let mut process = std::process::Command::new(program);
    process
        .args(&command.args)
        .env_clear()
        .envs(command.env.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW | if job.is_some() { CREATE_SUSPENDED } else { 0 });
    if let Some(cwd) = &command.cwd {
        process.current_dir(cwd);
    }
    let mut child = match process.spawn() {
        Ok(child) => child,
        Err(error) => return Ended::failed(&command.command, &error),
    };
    if let Some(job) = &job
        && let Err(error) = job
            .assign(child.as_raw_handle())
            .and_then(|()| resume(&child))
    {
        // It never ran a single instruction outside its job.
        terminate(child.as_raw_handle());
        let _ = child.wait();
        return Ended::failed(&command.command, &error);
    }
    let process = match child.as_handle().try_clone_to_owned() {
        Ok(process) => process,
        Err(error) => {
            terminate(child.as_raw_handle());
            let _ = child.wait();
            return Ended::failed(&command.command, &error);
        }
    };
    control.run(Target {
        process,
        job,
        terminated: false,
        wake: wake.clone(),
    });
    let shared = Arc::new(Mutex::new(Shared {
        collected: Collected::new(command.max),
        open: [true, true, true],
    }));
    let mut threads: Vec<(usize, RawHandle, JoinHandle<()>)> = Vec::new();
    let pipes: [(Option<Box<dyn Read + Send>>, RawHandle); 2] = [
        take_reader(child.stdout.take()),
        take_reader(child.stderr.take()),
    ];
    for (index, (pipe, raw)) in pipes.into_iter().enumerate() {
        let output = if index == 0 {
            Output::Stdout
        } else {
            Output::Stderr
        };
        match pipe {
            Some(pipe) => {
                let (shared_out, control_out, wake_out) =
                    (shared.clone(), control.clone(), wake.clone());
                match std::thread::Builder::new()
                    .name("althar-spawner-read".to_owned())
                    .spawn(move || {
                        read_all(pipe, output, index, &shared_out, &control_out, &wake_out)
                    }) {
                    Ok(thread) => threads.push((index, raw, thread)),
                    // No thread to read it on: it is read no more, and what it holds is dropped.
                    Err(_) => lock(&shared).open[index] = false,
                }
            }
            None => lock(&shared).open[index] = false,
        }
    }
    let input = command.input.clone().unwrap_or_default();
    match child.stdin.take().filter(|_| !input.is_empty()) {
        Some(stdin) => {
            let raw = stdin.as_raw_handle();
            let (shared_in, wake_in) = (shared.clone(), wake.clone());
            match std::thread::Builder::new()
                .name("althar-spawner-write".to_owned())
                .spawn(move || write_all(stdin, &input, &shared_in, &wake_in))
            {
                Ok(thread) => threads.push((STDIN, raw, thread)),
                Err(_) => lock(&shared).open[STDIN] = false,
            }
        }
        None => lock(&shared).open[STDIN] = false,
    }
    wait_end(&child, control, &shared, &wake);
    for (index, pipe, thread) in threads {
        cancel(&shared, index, pipe, &thread);
    }
    let terminated = {
        let mut state = control.lock();
        state.target.take().is_some_and(|target| target.terminated)
    };
    let status = child.wait().ok();
    let collected = std::mem::replace(&mut lock(&shared).collected, Collected::new(0));
    let code = if terminated {
        None
    } else {
        status.and_then(|status| exit_of(status).0)
    };
    collected.ended(
        code,
        terminated.then(|| "SIGTERM".to_owned()),
        command.base64,
    )
}

/// How a process ended: the whole 32 bits of its code, as Node gives them: 0xC0000005 is 3221225477, not a negative
/// number.
pub(super) fn exit_of(status: std::process::ExitStatus) -> (Option<i64>, Option<String>) {
    let code = status.code().map(|code| i64::from(code.cast_unsigned()));
    (code, None)
}

fn take_reader<R: Read + Send + std::os::windows::io::AsRawHandle + 'static>(
    pipe: Option<R>,
) -> (Option<Box<dyn Read + Send>>, RawHandle) {
    match pipe {
        Some(pipe) => {
            let raw = pipe.as_raw_handle();
            (Some(Box::new(pipe)), raw)
        }
        None => (None, std::ptr::null_mut()),
    }
}

/// Waits until its root has exited and its outputs are read to their end, or, once it is stopped, until its root has
/// exited, whatever still holds its outputs.
fn wait_end(child: &Child, control: &Control, shared: &Mutex<Shared>, wake: &OwnedHandle) {
    let process = child.as_raw_handle();
    let mut gone = false;
    loop {
        let waited = if gone {
            // SAFETY: the event is open while `wake` is held.
            unsafe { WaitForSingleObject(wake.as_raw_handle(), INFINITE) }
        } else {
            let handles = [process, wake.as_raw_handle()];
            // SAFETY: both handles are open for the length of the wait, and the array lives across it.
            unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) }
        };
        if waited == WAIT_FAILED {
            // Nothing to wait on: look again a little later rather than spin.
            std::thread::sleep(CANCEL_EVERY);
        }
        gone = gone || waited == WAIT_OBJECT_0 || exited(process);
        let open = {
            let shared = lock(shared);
            shared.open[0] || shared.open[1]
        };
        if gone && (!open || control.stopped()) {
            return;
        }
    }
}

/// Reads an output to its end, keeping what it may.
fn read_all(
    mut pipe: Box<dyn Read + Send>,
    output: Output,
    index: usize,
    shared: &Mutex<Shared>,
    control: &Control,
    wake_on: &OwnedHandle,
) {
    let mut buffer = vec![0_u8; CHUNK];
    loop {
        match pipe.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                let over = lock(shared).collected.take(output, &buffer[..count]);
                if over {
                    // Past what it may print: stopped, and what follows left out.
                    control.stop();
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    // Marked done before the pipe is let go: a cancel, which looks under the same lock, never reaches a closed handle.
    lock(shared).open[index] = false;
    drop(pipe);
    wake(wake_on);
}

/// Writes its input, then closes it; one that reads no more has the rest dropped.
fn write_all(
    mut stdin: std::process::ChildStdin,
    input: &[u8],
    shared: &Mutex<Shared>,
    wake_on: &OwnedHandle,
) {
    let _ = stdin.write_all(input);
    lock(shared).open[STDIN] = false;
    drop(stdin);
    wake(wake_on);
}

/// Asks a read or write left behind to give up: what a descendant still holds is let go, as the TypeScript lets go of
/// its streams. One that won't is left to end alone, as its descendant does.
fn cancel(shared: &Mutex<Shared>, index: usize, pipe: RawHandle, thread: &JoinHandle<()>) {
    for _ in 0..CANCELS {
        {
            let shared = lock(shared);
            if !shared.open[index] {
                return;
            }
            // SAFETY: the pipe is open while it is marked open, which only changes under this lock; the thread's
            // handle is open while its JoinHandle is held. Either cancel finding nothing to cancel is harmless.
            unsafe {
                CancelIoEx(pipe, std::ptr::null());
                CancelSynchronousIo(thread.as_raw_handle());
            }
        }
        std::thread::sleep(CANCEL_EVERY);
    }
}

/// An event that wakes the runner once each time it is set.
fn event() -> io::Result<OwnedHandle> {
    // SAFETY: no security attributes or name; an auto-reset event, not set.
    let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the handle was just opened for us and nothing else owns it.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn wake(event: &OwnedHandle) {
    // SAFETY: the event is open while it is borrowed.
    unsafe { SetEvent(event.as_raw_handle()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_program_on_the_path_it_is_given_and_never_in_the_folder_it_runs_in() {
        let folder = tempfile::tempdir().expect("a folder");
        let planted = folder.path().join("althar-planted.exe");
        std::fs::write(&planted, "").expect("written");
        let on = |path: &std::ffi::OsStr| {
            let mut command = Command::new("althar-planted");
            command.cwd = Some(folder.path().to_owned());
            command.env = vec![("Path".into(), path.to_owned())];
            program_of(&command)
        };
        assert_eq!(on(folder.path().as_os_str()), Some(planted.clone()));
        assert_eq!(on(".;;C:\\nowhere-althar".as_ref()), None);
        assert_eq!(
            program_of(&Command::new(planted.as_os_str())),
            Some(planted)
        );
    }
}
