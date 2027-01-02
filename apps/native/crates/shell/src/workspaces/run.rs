//! Running OpenSSH's programs and wsl.exe for a workspace, as Electron's `setup.ts` runs them (`runProgram`): one child,
//! given what to read on its stdin, its output kept (the first megabyte of stdout, the last 64 KiB of stderr) and said a
//! line at a time as it comes, stopped with its process tree at its deadline or as it's called off. Blocking, on the
//! thread that asks: setup, an update, a claim and a worker's setup each run on a thread of their own, never the window's.
//!
//! [`Cancel`] is what calls work off, as an `AbortSignal` does: once cancelled, it stays so, and whoever waits on it
//! wakes.

use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use althar_contract::transport::ssh::{process_environment, ssh_environment};

/// What calls work off: cancelled once, for good, with why where it was said. Clones share it.
#[derive(Clone, Default)]
pub struct Cancel(Arc<(Mutex<Option<String>>, Condvar)>);

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }

    /// Calls it off, saying why; called off already, the first why stands.
    pub fn cancel(&self, why: impl Into<String>) {
        let (reason, woken) = &*self.0;
        let mut reason = reason
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if reason.is_none() {
            *reason = Some(why.into());
        }
        woken.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.reason().is_some()
    }

    /// Why it was called off, once it was.
    pub fn reason(&self) -> Option<String> {
        self.0
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Waits up to `time`, or until it's called off: whether it was.
    pub fn wait(&self, time: Duration) -> bool {
        let (reason, woken) = &*self.0;
        let deadline = Instant::now() + time;
        let mut reason = reason
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while reason.is_none() {
            let now = Instant::now();
            if now >= deadline {
                return false;
            }
            reason = woken
                .wait_timeout(reason, deadline - now)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        true
    }

    /// A cancel called off with this one, or on its own: as `AbortSignal.any`.
    pub fn child(&self) -> Cancel {
        let child = Cancel::new();
        let parent = self.clone();
        let weak = Arc::downgrade(&child.0);
        std::thread::spawn(move || {
            loop {
                if parent.wait(Duration::from_millis(250)) {
                    if let Some(inner) = weak.upgrade() {
                        Cancel(inner).cancel(parent.reason().unwrap_or_default());
                    }
                    return;
                }
                match weak.upgrade() {
                    Some(inner) if Cancel(inner.clone()).is_cancelled() => return,
                    Some(_) => {}
                    None => return,
                }
            }
        });
        child
    }
}

/// What a program came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ran {
    /// Its exit code; none where a signal stopped it.
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    /// Stopped at its deadline: whatever code it then exited with (OpenSSH says 255) is the deadline's, not its own.
    pub timed_out: bool,
}

/// How a program is run.
pub struct RunOptions<'a> {
    /// What it reads on stdin, closed after.
    pub input: Option<String>,
    /// Its environment, where it isn't OpenSSH's (`ssh_environment`): wsl.exe's, told to speak UTF-8.
    pub environment: Option<HashMap<String, String>>,
    /// Each line of its output, as it comes.
    pub line: Option<&'a mut (dyn FnMut(&str) + Send)>,
    pub cancel: Cancel,
    pub timeout: Duration,
}

impl<'a> RunOptions<'a> {
    pub fn new(cancel: Cancel, timeout: Duration) -> RunOptions<'a> {
        RunOptions {
            input: None,
            environment: None,
            line: None,
            cancel,
            timeout,
        }
    }
}

/// The most of its stdout kept, and of its stderr.
const STDOUT_KEPT: usize = 1_048_576;
const STDERR_KEPT: usize = 65_536;

/// Runs a program to its end, its deadline or its cancel: never fails, a program that couldn't start having ended as
/// OpenSSH's own failure does, with 255.
pub fn run_program(program: &Path, args: &[String], options: RunOptions<'_>) -> Ran {
    let RunOptions {
        input,
        environment,
        mut line,
        cancel,
        timeout,
    } = options;
    let environment = environment.unwrap_or_else(|| ssh_environment(&process_environment()));
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .envs(&environment)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    detach(&mut command);
    let Ok(mut child) = command.spawn() else {
        return Ran {
            code: Some(255),
            ..Ran::default()
        };
    };
    let pid = child.id();
    let _running = Running::of(pid);
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.unwrap_or_default();
        std::thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
    }
    let stderr = child.stderr.take().map(|mut stderr| {
        std::thread::spawn(move || {
            let mut kept: Vec<u8> = Vec::new();
            let mut buffer = [0u8; 8192];
            while let Ok(read) = stderr.read(&mut buffer) {
                if read == 0 {
                    break;
                }
                kept.extend_from_slice(&buffer[..read]);
                if kept.len() > STDERR_KEPT {
                    kept.drain(..kept.len() - STDERR_KEPT);
                }
            }
            String::from_utf8_lossy(&kept).into_owned()
        })
    });
    // Stopped at its deadline or as it's called off, by a watcher of its own, while its output is read here.
    let done = Cancel::new();
    let timed_out = Arc::new(Mutex::new(false));
    let watcher = {
        let done = done.clone();
        let cancel = cancel.clone();
        let timed_out = timed_out.clone();
        std::thread::spawn(move || {
            let deadline = Instant::now() + timeout;
            loop {
                if done.wait(Duration::from_millis(50)) {
                    return;
                }
                if cancel.is_cancelled() {
                    stop(pid);
                    return;
                }
                if Instant::now() >= deadline {
                    *timed_out
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
                    stop(pid);
                    return;
                }
            }
        })
    };
    // Kept as bytes and read once whole: a letter of several bytes may come in two reads.
    let mut stdout: Vec<u8> = Vec::new();
    let mut partial: Vec<u8> = Vec::new();
    if let Some(mut out) = child.stdout.take() {
        let mut buffer = [0u8; 8192];
        while let Ok(read) = out.read(&mut buffer) {
            if read == 0 {
                break;
            }
            let chunk = &buffer[..read];
            if stdout.len() < STDOUT_KEPT {
                stdout.extend_from_slice(chunk);
            }
            partial.extend_from_slice(chunk);
            while let Some(end) = partial.iter().position(|byte| *byte == b'\n') {
                let one: Vec<u8> = partial.drain(..=end).collect();
                if let Some(line) = line.as_deref_mut() {
                    line(&String::from_utf8_lossy(&one[..one.len() - 1]));
                }
            }
        }
    }
    if !partial.is_empty()
        && let Some(line) = line
    {
        line(&String::from_utf8_lossy(&partial));
    }
    let status = child.wait().ok();
    done.cancel("ended");
    let _ = watcher.join();
    let stderr = stderr
        .and_then(|reading| reading.join().ok())
        .unwrap_or_default();
    let timed_out = *timed_out
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    Ran {
        code: status.and_then(|status| status.code()),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr,
        timed_out,
    }
}

/// A child in a process group of its own, so stopping it stops whatever it started; hidden on Windows.
fn detach(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
}

/// Stops a child and its process tree: its group, on Unix; its tree, by taskkill, on Windows.
pub fn stop(pid: u32) {
    #[cfg(unix)]
    {
        // SAFETY: a signal to the child's own process group, made for it as it started.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGTERM);
        }
    }
    #[cfg(windows)]
    {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_owned());
        let mut taskkill = Command::new(format!("{root}\\System32\\taskkill.exe"));
        taskkill.args(["/PID", &pid.to_string(), "/T", "/F"]);
        detach(&mut taskkill);
        let _ = taskkill.status();
    }
}

/// The programs running now, each stopped as the app quits.
static RUNNING: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn running() -> std::sync::MutexGuard<'static, Vec<u32>> {
    RUNNING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A program running, until this goes.
pub(in crate::workspaces) struct Running(u32);

impl Running {
    pub(in crate::workspaces) fn of(pid: u32) -> Running {
        running().push(pid);
        Running(pid)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        running().retain(|one| *one != self.0);
    }
}

/// The app quits: every program still running is stopped now, as nothing is left to wait for one called off to go.
pub fn stop_all() {
    for pid in running().drain(..) {
        stop(pid);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str, options: RunOptions<'_>) -> Ran {
        let mut environment = HashMap::new();
        environment.insert("PATH".to_owned(), "/usr/bin:/bin".to_owned());
        run_program(
            Path::new("/bin/sh"),
            &["-c".to_owned(), script.to_owned()],
            RunOptions {
                environment: Some(environment),
                ..options
            },
        )
    }

    #[test]
    fn it_reads_its_input_and_says_each_line_as_it_comes() {
        let mut lines = Vec::new();
        let mut hear = |line: &str| lines.push(line.to_owned());
        let ran = sh(
            "cat; printf 'last'; echo oops >&2; exit 3",
            RunOptions {
                input: Some("one\ntwo\n".into()),
                line: Some(&mut hear),
                ..RunOptions::new(Cancel::new(), Duration::from_secs(10))
            },
        );
        assert_eq!(lines, ["one", "two", "last"]);
        assert_eq!(ran.code, Some(3));
        assert_eq!(ran.stdout, "one\ntwo\nlast");
        assert_eq!(ran.stderr, "oops\n");
        assert!(!ran.timed_out);
    }

    #[test]
    fn a_letter_split_between_two_reads_is_whole() {
        let ran = sh(
            "printf 'caf\\303'; sleep 0.3; printf '\\251\\n'",
            RunOptions::new(Cancel::new(), Duration::from_secs(10)),
        );
        assert_eq!(ran.stdout, "café\n");
    }

    #[test]
    fn it_stops_at_its_deadline_and_as_it_is_called_off() {
        let started = Instant::now();
        let ran = sh(
            "sleep 30",
            RunOptions::new(Cancel::new(), Duration::from_millis(200)),
        );
        assert!(ran.timed_out);
        assert!(started.elapsed() < Duration::from_secs(10));
        let cancel = Cancel::new();
        let later = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            later.cancel("stopped");
        });
        let ran = sh(
            "sleep 30",
            RunOptions::new(cancel.clone(), Duration::from_secs(30)),
        );
        assert!(!ran.timed_out);
        assert_eq!(cancel.reason().as_deref(), Some("stopped"));
        assert!(started.elapsed() < Duration::from_secs(20));
    }
}
