//! `wsl.exe` started on a workspace in a distro: its stdin and stdout are the workspace's stdio bridge, carrying the
//! API's frames as a server's OpenSSH does, and what it says on stderr before it ends says what stopped it. And the
//! short runs a look at WSL makes (`reg.exe`, `wsl.exe --list`), each with all it said and a limit on how long it may
//! take.

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc;
use std::thread::JoinHandle;

use super::arguments::{
    InvalidTarget, WslTarget, WslTrouble, wsl_arguments, wsl_environment, wsl_failure, wsl_program,
};
use super::distros::{Ran, RunOptions};

/// No console window of its own, on Windows: the app has none to share.
pub(super) fn quietly(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// `CREATE_NO_WINDOW`.
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

fn all_of(mut stream: impl Read + Send + 'static, name: &str) -> io::Result<JoinHandle<Vec<u8>>> {
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            let mut said = Vec::new();
            let _ = stream.read_to_end(&mut said);
            said
        })
}

/// Runs a Windows program by its path to its end, or until its time is up, when it is stopped and has no code: what a
/// look at WSL runs `reg.exe` and `wsl.exe` by.
pub fn run_windows(program: &Path, args: &[&str], options: RunOptions) -> Ran {
    let none = || Ran {
        code: None,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(environment) = options.environment {
        command.env_clear().envs(environment);
    }
    quietly(&mut command);
    let Ok(mut child) = command.spawn() else {
        return none();
    };
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        return none();
    };
    let (Ok(out), Ok(err)) = (
        all_of(out, "althar-ran-stdout"),
        all_of(err, "althar-ran-stderr"),
    ) else {
        let _ = child.kill();
        return none();
    };
    // The wait is on a thread of its own, so the limit holds whatever the program does.
    let (ended, ending) = mpsc::channel();
    let id = child.id();
    let waiting = std::thread::Builder::new()
        .name("althar-ran".into())
        .spawn(move || {
            let status = child.wait();
            let _ = ended.send(());
            (child, status)
        });
    let Ok(waiting) = waiting else {
        return none();
    };
    let in_time = ending.recv_timeout(options.timeout).is_ok();
    if !in_time {
        stop_tree(id);
    }
    let code = match waiting.join() {
        Ok((_, Ok(status))) if in_time => status.code(),
        _ => None,
    };
    Ran {
        code,
        stdout: out.join().unwrap_or_default(),
        stderr: err.join().unwrap_or_default(),
    }
}

/// Stops a process that ran past its time, and on Windows whatever it started.
fn stop_tree(id: u32) {
    #[cfg(windows)]
    {
        let env = |name: &str| std::env::var_os(name);
        let mut kill = Command::new(super::arguments::system_program("taskkill.exe", &env));
        kill.args(["/PID", &id.to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        quietly(&mut kill);
        let _ = kill.status();
    }
    #[cfg(unix)]
    {
        // SAFETY: a signal to a process this started and still waits on, so its id is its own.
        unsafe { libc::kill(id as libc::pid_t, libc::SIGKILL) };
    }
}

/// Why a bridge couldn't be opened.
#[derive(Debug)]
pub enum BridgeError {
    /// The distro, the user or the workspace isn't one by its name.
    Invalid(InvalidTarget),
    /// `wsl.exe` couldn't be started: WSL isn't on this PC.
    NotInstalled(io::Error),
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BridgeError::Invalid(invalid) => invalid.fmt(f),
            BridgeError::NotInstalled(error) => write!(f, "wsl.exe couldn't be started: {error}"),
        }
    }
}

impl std::error::Error for BridgeError {}

impl BridgeError {
    /// The trouble it is, as `wsl.exe`'s own failures are said.
    pub fn trouble(&self) -> Option<WslTrouble> {
        match self {
            BridgeError::Invalid(_) => None,
            BridgeError::NotInstalled(_) => Some(WslTrouble::NotInstalled),
        }
    }
}

/// `wsl.exe` running the distro's althar-host: what is written to `to` the workspace reads, and what it answers comes
/// on `from`. Dropped, the process is stopped.
pub struct Bridge {
    pub to: Option<ChildStdin>,
    pub from: Option<ChildStdout>,
    child: Child,
    said: Option<JoinHandle<Vec<u8>>>,
}

impl Bridge {
    /// Whether `wsl.exe` has ended, and with what code where it has one.
    pub fn ended(&mut self) -> io::Result<Option<Option<i32>>> {
        Ok(self.child.try_wait()?.map(|status| status.code()))
    }

    /// Waits for `wsl.exe` to end and reads what stopped it from what it said, by WSL's own codes: the workspace not
    /// answering where it says nothing of WSL's.
    pub fn trouble(&mut self) -> WslTrouble {
        self.to = None;
        let _ = self.child.wait();
        let said = self
            .said
            .take()
            .and_then(|said| said.join().ok())
            .unwrap_or_default();
        wsl_failure(&said)
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            stop_tree(self.child.id());
            let _ = self.child.wait();
        }
    }
}

/// Starts `program` as the bridge, in `environment` and nothing else.
fn start(
    program: &Path,
    arguments: &[String],
    environment: impl IntoIterator<Item = (String, OsString)>,
) -> io::Result<Bridge> {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .env_clear()
        .envs(environment)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    quietly(&mut command);
    let mut child = command.spawn()?;
    let said = match child.stderr.take() {
        Some(err) => Some(all_of(err, "althar-wsl-stderr")?),
        None => None,
    };
    Ok(Bridge {
        to: child.stdin.take(),
        from: child.stdout.take(),
        child,
        said,
    })
}

/// The workspace in the distro, as a stdio bridge: only the one named. The distro is started where it was stopped, and
/// the workspace's service with it.
pub fn open_wsl_connection(target: &WslTarget, workspace_id: &str) -> Result<Bridge, BridgeError> {
    let env = |name: &str| std::env::var_os(name);
    let arguments = wsl_arguments(target, Some(workspace_id)).map_err(BridgeError::Invalid)?;
    start(&wsl_program(&env), &arguments, wsl_environment(&env)).map_err(BridgeError::NotInstalled)
}

/// The workspace's status in the distro, read-only: nothing is trusted or paired. Its JSON is what it writes.
pub fn inspect_wsl_distro(target: &WslTarget) -> Result<Bridge, BridgeError> {
    let env = |name: &str| std::env::var_os(name);
    let arguments = wsl_arguments(target, None).map_err(BridgeError::Invalid)?;
    start(&wsl_program(&env), &arguments, wsl_environment(&env)).map_err(BridgeError::NotInstalled)
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::time::Duration;

    use super::*;

    /// A stand-in for `wsl.exe` that gives back what it is given, and one that fails as WSL does where a distro is gone:
    /// the system's own shell, on each platform.
    #[cfg(unix)]
    fn stand_in(script: &str) -> (std::path::PathBuf, Vec<String>) {
        ("/bin/sh".into(), vec!["-c".into(), script.into()])
    }
    #[cfg(windows)]
    fn stand_in(script: &str) -> (std::path::PathBuf, Vec<String>) {
        let env = |name: &str| std::env::var_os(name);
        (
            super::super::arguments::system_program("cmd.exe", &env),
            vec!["/D".into(), "/C".into(), script.into()],
        )
    }

    fn kept() -> Vec<(String, OsString)> {
        ["PATH", "SystemRoot"]
            .into_iter()
            .filter_map(|name| Some((name.to_owned(), std::env::var_os(name)?)))
            .collect()
    }

    #[test]
    fn carries_what_is_written_to_the_program_and_what_it_answers() {
        let echo = if cfg!(windows) { "findstr x*" } else { "cat" };
        let (program, arguments) = stand_in(echo);
        let mut bridge = start(&program, &arguments, kept()).unwrap();
        let mut to = bridge.to.take().unwrap();
        to.write_all(b"a frame\n").unwrap();
        drop(to);
        let mut heard = String::new();
        bridge
            .from
            .take()
            .unwrap()
            .read_to_string(&mut heard)
            .unwrap();
        assert_eq!(heard.trim_end(), "a frame");
        assert_eq!(bridge.trouble(), WslTrouble::HostUnavailable);
        assert_eq!(bridge.ended().unwrap(), Some(Some(0)));
    }

    #[test]
    fn says_what_stopped_it_by_wsls_own_code() {
        let (program, arguments) =
            stand_in("echo Error code: Wsl/Service/WSL_E_DISTRO_NOT_FOUND 1>&2 & exit 1");
        let mut bridge = start(&program, &arguments, kept()).unwrap();
        assert_eq!(bridge.trouble(), WslTrouble::DistroMissing);
        assert_eq!(bridge.ended().unwrap(), Some(Some(1)));
        // A program that isn't there: WSL not installed.
        let missing = start(Path::new("no-such-wsl.exe"), &[], kept()).map(|_| ());
        assert!(missing.is_err());
        assert_eq!(
            BridgeError::NotInstalled(missing.unwrap_err()).trouble(),
            Some(WslTrouble::NotInstalled)
        );
        assert!(open_wsl_connection(&WslTarget::distro("a;b"), "home_x").is_err());
    }

    #[test]
    fn runs_a_program_to_its_end_with_all_it_said_and_stops_one_that_runs_past_its_time() {
        let (program, arguments) = stand_in("echo said& echo failed 1>&2& exit 3");
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let ran = run_windows(
            &program,
            &arguments,
            RunOptions {
                timeout: Duration::from_secs(20),
                environment: None,
            },
        );
        assert_eq!(ran.code, Some(3));
        assert_eq!(String::from_utf8_lossy(&ran.stdout).trim(), "said");
        assert_eq!(String::from_utf8_lossy(&ran.stderr).trim(), "failed");

        let slow = if cfg!(windows) {
            "ping -n 30 127.0.0.1"
        } else {
            "exec sleep 30"
        };
        let (program, arguments) = stand_in(slow);
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let started = std::time::Instant::now();
        let ran = run_windows(
            &program,
            &arguments,
            RunOptions {
                timeout: Duration::from_millis(300),
                environment: None,
            },
        );
        assert_eq!(ran.code, None);
        assert!(started.elapsed() < Duration::from_secs(20));
        // A program that isn't there ran nothing.
        let none = run_windows(
            Path::new("no-such-program.exe"),
            &[],
            RunOptions {
                timeout: Duration::from_secs(1),
                environment: None,
            },
        );
        assert_eq!(none.code, None);
    }

    /// Windows itself, asked as the window's setup asks it: `reg.exe` and `wsl.exe` where the system keeps them. What
    /// it finds is the machine's; that the look ends with an answer, whatever WSL is there, is what is held.
    #[cfg(windows)]
    #[test]
    fn looks_at_this_pcs_own_wsl() {
        let env = |name: &str| std::env::var_os(name);
        let look = super::super::distros::look_at_wsl(&run_windows, &env, true);
        println!("WSL on this PC: {look:?}");
        assert!(look.installed || look.distros.is_empty());
    }
}
