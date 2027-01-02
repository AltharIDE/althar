//! What the machine's tests share: a folder of their own, a wait for a condition, and commands for this system's
//! shell.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use althar_kit::machine::spawner::Command;

/// A folder of the test's own, removed when dropped.
pub fn folder() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("althar-machine-")
        .tempdir()
        .expect("a temporary folder")
}

/// A path in a folder, as a command's argument.
pub fn at(folder: &Path, name: &str) -> PathBuf {
    folder.join(name)
}

/// Waits until `done` says so, looking every 10 ms, for up to `limit`; whether it did.
pub async fn until(limit: Duration, mut done: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if done() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    done()
}

/// `sh -c script sh args…`, with this process's environment, in a group of its own, as the runtime starts git.
#[cfg(unix)]
pub fn sh(script: &str, args: &[&Path]) -> Command {
    let mut command = Command::new("sh")
        .args(["-c", script, "sh"])
        .with_env_of_this_process();
    command
        .args
        .extend(args.iter().map(|arg| OsString::from(arg.as_os_str())));
    command.detached = true;
    command
}

/// PowerShell running `script`, with this process's environment and `vars` beside it, as the runtime starts git there:
/// not in a group of its own.
#[cfg(windows)]
pub fn powershell(script: &str, vars: &[(&str, &Path)]) -> Command {
    // With its output redirected, Windows PowerShell writes its progress to stderr as CLIXML unless told not to.
    let script = format!("$ProgressPreference = 'SilentlyContinue'; {script}");
    let mut command = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .with_env_of_this_process();
    command.env.extend(
        vars.iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value.as_os_str()))),
    );
    command
}

/// A command that runs until its gate, a file, is there.
#[cfg(unix)]
pub fn held(gate: &Path) -> Command {
    sh(r#"while [ ! -e "$1" ]; do sleep 0.01; done"#, &[gate])
}

#[cfg(windows)]
pub fn held(gate: &Path) -> Command {
    powershell(
        "while (-not (Test-Path -LiteralPath $env:GATE)) { Start-Sleep -Milliseconds 10 }",
        &[("GATE", gate)],
    )
}

/// A command that leaves a mark, a file, once it starts.
#[cfg(unix)]
pub fn marking(mark: &Path) -> Command {
    sh(r#": > "$1""#, &[mark])
}

#[cfg(windows)]
pub fn marking(mark: &Path) -> Command {
    powershell(
        "New-Item -ItemType File -Path $env:MARK | Out-Null",
        &[("MARK", mark)],
    )
}

/// A command that prints `text` and nothing else.
#[cfg(unix)]
pub fn printing(text: &str) -> Command {
    sh(&format!("printf %s '{text}'"), &[])
}

#[cfg(windows)]
pub fn printing(text: &str) -> Command {
    powershell(&format!("[Console]::Out.Write('{text}')"), &[])
}

/// A command that runs until it is stopped.
#[cfg(unix)]
pub fn forever() -> Command {
    sh("while :; do sleep 1; done", &[])
}

#[cfg(windows)]
pub fn forever() -> Command {
    powershell("while ($true) { Start-Sleep -Seconds 1 }", &[])
}

/// Opens every gate.
pub fn open(gates: &[PathBuf]) {
    for gate in gates {
        std::fs::write(gate, b"").expect("a gate opened");
    }
}
