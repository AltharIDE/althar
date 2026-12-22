//! What adding a worker needs of the computer, and where it writes its log: ports, so a test fakes each, as `workerSetup.ts`
//! is given `SetupSystem`, an `interactive` spawner and a `WorkerLog`. This module defines its own port rather than
//! reaching into `setup`'s; [`SetupBacked`] is the computer as `setup::NativeSetup` has it, given to a setup here.
//!
//! Every method blocks, on the thread of the setup that calls it, never the window's. Not as in the TS: a promise's
//! rejection is a `Result`, an `AbortSignal` is a [`Cancel`], the scratch folder is made and taken away by two calls, and
//! the sign-in's child process is a pair of ports ([`Interactive`], [`Child`]) that give its output to callbacks.

use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_contract::transport::ssh::{process_environment, ssh_environment, ssh_program};
use serde_json::Value;

use crate::workspaces::release::{HostRelease, ReleaseProblem};
use crate::workspaces::run::{Cancel, Ran, RunOptions, Running, stop};
use crate::workspaces::setup::{Program as SetupProgram, SetupSystem};

/// One of OpenSSH's programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Ssh,
    SshKeyscan,
    SshAdd,
    Sftp,
}

impl Program {
    pub fn name(self) -> &'static str {
        match self {
            Program::Ssh => "ssh",
            Program::SshKeyscan => "ssh-keyscan",
            Program::SshAdd => "ssh-add",
            Program::Sftp => "sftp",
        }
    }
}

/// What adding a worker asks of the computer.
pub trait WorkerSystem: Send + Sync {
    /// Runs one of OpenSSH's programs.
    fn run(&self, program: Program, args: &[String], options: RunOptions<'_>) -> Ran;
    /// The release to install, found and authenticated, for this architecture.
    fn release(&self, arch: &str, cancel: &Cancel) -> Result<HostRelease, ReleaseProblem>;
    /// The release's archive, fetched here into `to` and checked against its digest; `progress` is told the bytes so far.
    fn fetch_archive(
        &self,
        release: &HostRelease,
        to: &Path,
        progress: &mut dyn FnMut(u64),
        cancel: &Cancel,
    ) -> Result<(), String>;
    fn read_file(&self, path: &Path) -> Option<String>;
    fn write_file(&self, path: &Path, text: &str) -> Result<(), String>;
    /// A new folder only this user can open, for one attempt's archive; [`WorkerSystem::remove_scratch`] takes it away.
    fn scratch(&self) -> Result<PathBuf, String>;
    fn remove_scratch(&self, path: &Path);
    /// The person's home folder, where `~/` in OpenSSH's own settings points.
    fn user_home(&self) -> PathBuf;
}

/// How serious a line of the log is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
}

/// Where it goes in main.log: Althar's own log, for what went wrong. A field with no value is left out, as JSON leaves out
/// what is `undefined`.
pub trait WorkerLog: Send + Sync {
    fn log(&self, level: Level, message: &str, fields: Vec<(&'static str, Value)>);
}

impl dyn WorkerLog {
    pub fn info(&self, message: &str, fields: Vec<(&'static str, Value)>) {
        self.log(Level::Info, message, fields);
    }
    pub fn warn(&self, message: &str, fields: Vec<(&'static str, Value)>) {
        self.log(Level::Warn, message, fields);
    }
    pub fn error(&self, message: &str, fields: Vec<(&'static str, Value)>) {
        self.log(Level::Error, message, fields);
    }
}

/// A connection that ssh keeps open for a sign-in, whose input carries a pasted code.
pub trait Child: Send + Sync {
    /// A line to its input.
    fn write(&self, line: &str);
    /// Stops it and what it started; nothing once it ended.
    fn kill(&self);
}

/// Starts OpenSSH with its input left open, for a sign-in, and gives what it says to the callbacks: its output and its
/// errors as they come, in chunks, and how it ended.
pub trait Interactive: Send + Sync {
    fn spawn(
        &self,
        args: &[String],
        on_stdout: Box<dyn FnMut(&str) + Send>,
        on_stderr: Box<dyn FnMut(&str) + Send>,
        on_exit: Box<dyn FnOnce(Option<i32>) + Send>,
    ) -> Result<Box<dyn Child>, String>;
}

/// The computer as the setup module has it, which already finds a release, fetches its archive and keeps the files.
pub struct SetupBacked(pub Arc<dyn SetupSystem>);

impl WorkerSystem for SetupBacked {
    fn run(&self, program: Program, args: &[String], options: RunOptions<'_>) -> Ran {
        let program = match program {
            Program::Ssh => SetupProgram::Ssh,
            Program::SshKeyscan => SetupProgram::SshKeyscan,
            Program::SshAdd => SetupProgram::SshAdd,
            Program::Sftp => SetupProgram::Sftp,
        };
        self.0.run(program, args, options)
    }
    fn release(&self, arch: &str, cancel: &Cancel) -> Result<HostRelease, ReleaseProblem> {
        self.0.release(arch, cancel)
    }
    fn fetch_archive(
        &self,
        release: &HostRelease,
        to: &Path,
        progress: &mut dyn FnMut(u64),
        cancel: &Cancel,
    ) -> Result<(), String> {
        self.0.fetch_archive(release, to, progress, cancel)
    }
    fn read_file(&self, path: &Path) -> Option<String> {
        self.0.read_file(path)
    }
    fn write_file(&self, path: &Path, text: &str) -> Result<(), String> {
        self.0.write_file(path, Some(text))
    }
    fn scratch(&self) -> Result<PathBuf, String> {
        self.0.scratch()
    }
    fn remove_scratch(&self, path: &Path) {
        self.0.remove_scratch(path);
    }
    fn user_home(&self) -> PathBuf {
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(PathBuf::from)
            .unwrap_or_default()
    }
}

/// OpenSSH as the computer has it, started with its input open.
pub struct NativeInteractive {
    environment: HashMap<String, String>,
    program: PathBuf,
}

impl NativeInteractive {
    /// `executable` is the ssh a build from source brings; none, the system's (`ssh_program`).
    pub fn new(executable: Option<&Path>) -> NativeInteractive {
        let environment = ssh_environment(&process_environment());
        NativeInteractive {
            program: ssh_program(executable, &process_environment()),
            environment,
        }
    }
}

struct NativeChild {
    pid: u32,
    input: std::sync::Mutex<Option<std::process::ChildStdin>>,
    ended: Arc<AtomicBool>,
}

impl Child for NativeChild {
    fn write(&self, line: &str) {
        if let Some(input) = self
            .input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_mut()
        {
            let _ = input.write_all(format!("{line}\n").as_bytes());
            let _ = input.flush();
        }
    }
    fn kill(&self) {
        if !self.ended.load(Ordering::SeqCst) {
            stop(self.pid);
        }
    }
}

impl Interactive for NativeInteractive {
    fn spawn(
        &self,
        args: &[String],
        mut on_stdout: Box<dyn FnMut(&str) + Send>,
        mut on_stderr: Box<dyn FnMut(&str) + Send>,
        on_exit: Box<dyn FnOnce(Option<i32>) + Send>,
    ) -> Result<Box<dyn Child>, String> {
        let mut command = Command::new(&self.program);
        command
            .args(args)
            .env_clear()
            .envs(&self.environment)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt as _;
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        let pid = child.id();
        let running = Running::of(pid);
        let ended = Arc::new(AtomicBool::new(false));
        let input = child.stdin.take();
        let mut stdout = child.stdout.take();
        let mut stderr = child.stderr.take();
        let reading = std::thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            while let Some(Ok(read)) = stderr.as_mut().map(|stderr| stderr.read(&mut buffer)) {
                if read == 0 {
                    break;
                }
                on_stderr(&String::from_utf8_lossy(&buffer[..read]));
            }
        });
        let finished = ended.clone();
        std::thread::spawn(move || {
            let _running = running;
            let mut buffer = [0u8; 8192];
            // A character split between two reads is whole again, as Node's `setEncoding('utf8')` makes it.
            let mut held: Vec<u8> = Vec::new();
            while let Some(Ok(read)) = stdout.as_mut().map(|stdout| stdout.read(&mut buffer)) {
                if read == 0 {
                    break;
                }
                held.extend_from_slice(&buffer[..read]);
                let whole = match std::str::from_utf8(&held) {
                    Ok(_) => held.len(),
                    Err(error) => error.valid_up_to(),
                };
                let rest = held.split_off(whole);
                on_stdout(&String::from_utf8_lossy(&held));
                held = rest;
            }
            let status = child.wait().ok();
            finished.store(true, Ordering::SeqCst);
            let _ = reading.join();
            on_exit(status.and_then(|status| status.code()));
        });
        Ok(Box::new(NativeChild {
            pid,
            input: std::sync::Mutex::new(input),
            ended,
        }))
    }
}
