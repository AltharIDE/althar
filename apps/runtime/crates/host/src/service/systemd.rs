//! What is asked of systemd of a service of the workspace's (`systemServices`, apps/host/src/updates/execute.ts).

use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt as _;

use crate::config::error::{Code, HostError, Hosted};

/// How long a program of an update's, or a service's start or stop, may take.
const WITHIN: Duration = Duration::from_secs(180);
/// At most this much of what it says.
const MOST: u64 = 131_072;

/// Runs a program with no shell, and what it printed; its errors are never said, as they may name what is private.
pub async fn execute(program: &str, args: &[&str]) -> Hosted<String> {
    let run = async {
        let mut child = tokio::process::Command::new(program)
            .args(args)
            // What steers a Node is this host's alone.
            .env("NODE_OPTIONS", "")
            .env("NODE_PATH", "")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        let mut said = Vec::new();
        let out = child.stdout.take()?;
        out.take(MOST + 1).read_to_end(&mut said).await.ok()?;
        let status = child.wait().await.ok()?;
        let whole = status.success() && said.len() as u64 <= MOST;
        whole.then(|| String::from_utf8_lossy(&said).into_owned())
    };
    let ran = tokio::time::timeout(WITHIN, run).await;
    ran.ok().flatten().ok_or_else(|| {
        HostError::new(
            Code::UpdateFailed,
            "A host update or service operation failed. Inspect its update status and the systemd journal.",
        )
    })
}

async fn systemctl(args: &[&str], unit: &str) -> Hosted<String> {
    let args = [&["--user"], args, &[unit]].concat();
    execute("systemctl", &args).await
}

/// Whether a service runs.
pub async fn is_active(name: &str) -> bool {
    let said = systemctl(&["is-active"], &format!("{name}.service")).await;
    said.is_ok_and(|said| said.trim() == "active")
}

pub async fn stop(name: &str) -> Hosted<()> {
    let stopped = systemctl(&["stop"], &format!("{name}.service")).await;
    stopped.map(drop)
}

/// Starts it, whatever it failed at before.
pub async fn start(name: &str) -> Hosted<()> {
    let unit = format!("{name}.service");
    systemctl(&["reset-failed"], &unit).await?;
    systemctl(&["start"], &unit).await.map(drop)
}

/// Starts its updater, and waits for none of it.
pub async fn kick(name: &str) -> Hosted<()> {
    let unit = format!("{name}-update.service");
    systemctl(&["start", "--no-block"], &unit).await.map(drop)
}
