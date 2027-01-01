//! The workspace's systemd unit (apps/host/src/service/service.ts): what it says, putting it in its place, and what is asked
//! of systemd. Only a unit that is Althar's own is ever written over.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use althar_kit::files::{private_directory, write_private};
use althar_kit::js::trim_end;
use futures_util::future::BoxFuture;

use super::vault::{Vault, VaultMetadata, VaultOptions, external_key_file};
use crate::config::error::{Code, HostError, Hosted};
use crate::config::options::{HostOptions, is_name, is_plain};
use crate::config::private::{on_disk, read};

const MARKER: &str = "# Althar host service v1";
/// How long one of the system's own commands may take.
const WITHIN: Duration = Duration::from_secs(30);

/// Starts one of the system's own commands, with these variables beside the host's own, and waits for it.
pub type Runs = dyn Fn(&'static str, Vec<String>, Vec<(String, String)>) -> BoxFuture<'static, Hosted<()>>
    + Send
    + Sync;

/// What a unit is written for.
pub struct ServiceCommands<'a> {
    /// The program a unit starts, with what comes before its command: each an absolute path.
    pub program: Vec<String>,
    /// The `PATH` its agents are found on.
    pub path: String,
    pub run: &'a Runs,
}

fn validated(text: &str) -> Hosted<&str> {
    if is_plain(text) {
        return Ok(text);
    }
    Err(HostError::invalid(
        "Service paths and environment must not contain control characters.",
    ))
}

/// A word as systemd reads it whole.
fn quoted(text: &str) -> Hosted<String> {
    let text = validated(text)?.replace('\\', "\\\\").replace('"', "\\\"");
    Ok(format!("\"{}\"", text.replace('%', "%%")))
}

/// What the unit says. No PrivateTmp: clients outside the unit must reach the already-private API socket through SSH
/// forwarding.
pub fn render_service(options: &HostOptions, program: &[String], path: &str) -> Hosted<String> {
    let named = [&options.profile, &options.worktrees, &options.key_file];
    let mut absolute = program.iter().chain(named);
    if !absolute.all(|path| Path::new(path).is_absolute()) {
        return Err(HostError::invalid(
            "The service requires absolute executable, profile and credential paths.",
        ));
    }
    let sealed = options.encrypted_credential.as_ref();
    // LoadCredential is a scalar assignment, unlike the word arguments in ExecStart. systemd splits it at the first colon and
    // uses the rest as the literal path.
    let credential = validated(sealed.unwrap_or(&options.key_file))?;
    if trim_end(credential) != credential || credential.ends_with('\\') {
        return Err(HostError::invalid(
            "Systemd credential paths cannot end in whitespace or a backslash.",
        ));
    }
    let credential = credential.replace('%', "%%");
    let loads = match sealed {
        None => "LoadCredential",
        Some(_) => "LoadCredentialEncrypted",
    };
    let mut start = match &options.installation {
        None => [program, &["serve".to_owned()]].concat(),
        Some(installation) => {
            let launcher = format!("{}/launcher", installation.trim_end_matches('/'));
            let words = [
                "/bin/sh",
                &launcher,
                "serve",
                "--installation",
                installation,
            ];
            words.map(str::to_owned).to_vec()
        }
    };
    let places = [
        "--profile",
        &options.profile,
        "--worktrees",
        &options.worktrees,
    ];
    start.extend(places.map(str::to_owned));
    let start: Vec<String> = start
        .iter()
        .map(|word| quoted(word))
        .collect::<Hosted<_>>()?;
    let (start, path) = (start.join(" "), quoted(&format!("PATH={path}"))?);
    Ok(format!(
        r#"{MARKER}
[Unit]
Description=Althar project workspace
After=network-online.target
StartLimitIntervalSec=60
StartLimitBurst=3

[Service]
Type=notify
NotifyAccess=all
{loads}=master-key:{credential}
ExecStart=:{start} "--key-file" "%d/master-key"
WorkingDirectory=%h
Environment={path}
UMask=0077
NoNewPrivileges=true
ProtectSystem=full
RestrictSUIDSGID=true
Restart=on-failure
RestartPreventExitStatus=64 78
RestartSec=5s
TimeoutStartSec=120s
TimeoutStopSec=90s
KillMode=control-group
LogRateLimitIntervalSec=30s
LogRateLimitBurst=1000

[Install]
WantedBy=default.target
"#
    ))
}

/// Starts a command with no shell and waits for it. What it says is never said again: it may name what is private.
pub fn run_external(
    command: &'static str,
    args: Vec<String>,
    env: Vec<(String, String)>,
) -> BoxFuture<'static, Hosted<()>> {
    Box::pin(async move {
        let started = tokio::process::Command::new(command)
            .args(args)
            .envs(env)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn();
        let ended = async { started?.wait().await };
        match tokio::time::timeout(WITHIN, ended).await {
            Ok(Ok(status)) if status.success() => Ok(()),
            _ => Err(HostError::new(
                Code::ServiceUnavailable,
                "The Linux service manager could not complete this request. Check the systemd user session, credentials and service journal.",
            )),
        }
    })
}

/// That what the service would open its vault by is right: its key, or the credential systemd opens for it.
async fn checked(options: &HostOptions) -> Hosted<()> {
    let vault = VaultOptions::of(options);
    let Some(sealed) = options.encrypted_credential.clone() else {
        return Vault::open(vault).await.map(drop);
    };
    on_disk(move || {
        let profile = althar_kit::files::existing_directory(&vault.profile)?;
        let kept = read(&profile.join("host-vault.json"), 4096)?.ok_or_else(|| {
            HostError::new(
                Code::NotInitialized,
                "Initialize this host before installing its service.",
            )
        })?;
        VaultMetadata::read(&kept).ok_or_else(HostError::storage)?;
        let credential = VaultOptions {
            key_file: sealed.into(),
            ..vault
        };
        let credential = external_key_file(&credential, &profile, false)?;
        let credential = read(&credential, 65_536)?.unwrap_or_default();
        if credential.is_empty() {
            return Err(HostError::invalid(
                "The OS-sealed service credential is missing or empty.",
            ));
        }
        Ok(())
    })
    .await
}

fn put_in_place(options: &HostOptions, program: &[String], path: &str) -> Hosted<PathBuf> {
    let directory = Path::new(&options.unit_directory);
    private_directory(directory)?;
    if !is_name(&options.service_name, 60) {
        return Err(HostError::invalid("The service name is invalid."));
    }
    let unit = directory.join(format!("{}.service", options.service_name));
    let previous = read(&unit, 65_536)?;
    let own = format!("{MARKER}\n");
    if previous.is_some_and(|previous| !previous.starts_with(own.as_bytes())) {
        return Err(HostError::invalid(
            "This unit is not managed by Althar. Choose another service name or move the existing unit first.",
        ));
    }
    write_private(&unit, render_service(options, program, path)?.as_bytes())?;
    Ok(unit)
}

/// Writes the unit, has systemd read it, and starts it where asked to: where it is.
pub async fn install_service(
    options: &HostOptions,
    commands: ServiceCommands<'_>,
) -> Hosted<PathBuf> {
    checked(options).await?;
    let ServiceCommands { program, path, run } = commands;
    let of = options.clone();
    let unit = on_disk(move || put_in_place(&of, &program, &path)).await?;
    let systemctl = |args: &[&str]| {
        let args = std::iter::once("--user").chain(args.iter().copied());
        run("systemctl", args.map(str::to_owned).collect(), Vec::new())
    };
    systemctl(&["daemon-reload"]).await?;
    if options.start {
        let name = format!("{}.service", options.service_name);
        systemctl(&["enable", "--now", &name]).await?;
    }
    Ok(unit)
}
