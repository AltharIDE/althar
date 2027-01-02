//! That a release has what it runs agents and terminals with (apps/host/src/updates/preflight.ts), asked of it by its own
//! `verify-release`, run as it will run, before an installation takes it.

use std::path::Path;
use std::time::Duration;

use althar_agents::programs::installs::is_executable;
use althar_agents::registry::Download;
use althar_agents::system::Computer;
use althar_kit::files::private_temp;
use althar_kit::machine::terminal::{Starts, open};
use serde_json::Value;
use tokio::io::AsyncReadExt as _;

use crate::config::error::{Code, HostError, Hosted};
use crate::worker::registry;

/// How long a shell has to start, print and end.
const WITHIN: Duration = Duration::from_secs(30);

/// A shell started as a terminal starts one, that prints and ends well.
async fn starts_a_shell(folder: &Path) -> bool {
    let env = [("PATH", "/usr/bin:/bin"), ("LANG", "C.UTF-8")];
    let starts = Starts {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), "echo althar-pty".into()],
        cwd: folder.to_owned(),
        env: env.map(|(name, value)| (name.into(), value.into())).into(),
        cols: 80,
        rows: 24,
    };
    let Ok(mut terminal) = open(&starts) else {
        return false;
    };
    let heard = async {
        let mut printed = Vec::new();
        // A terminal whose shell has gone ends in an error on Linux: what it printed came before it.
        let _ = terminal.output.read_to_end(&mut printed).await;
        let exit = terminal.shell.ended().await;
        exit.code == 0 && String::from_utf8_lossy(&printed).contains("althar-pty")
    };
    let heard = tokio::time::timeout(WITHIN, heard).await;
    heard.unwrap_or_else(|_| {
        terminal.shell.kill();
        false
    })
}

/// An adapter's version, as this release is built with it.
fn built_with(adapter: &str) -> Option<String> {
    let package = include_str!("../../../../../host/package.json");
    let package: Value = serde_json::from_str(package).ok()?;
    Some(package["dependencies"][adapter].as_str()?.to_owned())
}

/// What the release at `release` runs its agents and terminals with: a shell in a terminal; the adapters, at this release's
/// versions; for each agent whose own program comes on first use, a pinned package for this system to download; and where it
/// carries the worker, what its agents' sandbox needs.
pub async fn verify_programs(release: &Path) -> Hosted<()> {
    let failed = |words: String| HostError::new(Code::UpdateFailed, words);
    let probe = private_temp("althar-release-probe-")?;
    if !starts_a_shell(probe.path()).await {
        return Err(failed(
            "The release can’t start a terminal here.".to_owned(),
        ));
    }
    let computer = Computer::here();
    let agents = registry(&computer, release, None).map_err(|error| failed(error.message))?;
    let adapters = [
        ("claude-code", "@agentclientprotocol/claude-agent-acp"),
        ("codex", "@agentclientprotocol/codex-acp"),
    ];
    let adapters = adapters.map(|(id, adapter)| (agents.get(id), adapter));
    for (agent, adapter) in &adapters {
        let version = agent.and_then(|agent| agent.adapter_version());
        if version.is_none() || version != built_with(adapter) {
            return Err(HostError::new(
                Code::ReleaseRejected,
                "The bundled adapter versions do not match this host release.",
            ));
        }
    }
    let here = format!("{}-{}", computer.system.name(), computer.arch);
    for (agent, _) in &adapters {
        let cli = agent.and_then(|agent| agent.cli.as_ref());
        let download = cli.and_then(|cli| cli.download.as_ref());
        if !matches!(download, Some(Download::Npm(package)) if package.assets.contains_key(&here)) {
            return Err(failed(
                "The release has no pinned provider CLI to download for this platform.".to_owned(),
            ));
        }
    }
    let runs = |path: &Path| is_executable(&path.to_string_lossy());
    if runs(&release.join("althar-worker")) {
        let tools = release.join("tools").join("bin");
        let missing = ["bwrap", "rg", "socat"]
            .into_iter()
            .find(|name| !runs(&tools.join(name)));
        if let Some(name) = missing {
            return Err(failed(format!(
                "The release is missing {name}, which its worker’s sandbox needs."
            )));
        }
    }
    Ok(())
}
