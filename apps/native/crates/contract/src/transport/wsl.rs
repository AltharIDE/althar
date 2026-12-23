//! A workspace in a WSL distro on this PC (`@althar/transport-node`'s `wsl/`): wsl.exe runs the distro's althar-host as
//! its user, whose stdio is the bridge, as OpenSSH's is for a server. No key, no host key, no network: WSL itself is the
//! way in, and only this Windows user's wsl.exe reaches their distros.
//!
//! What's here first is what every caller of wsl.exe shares: its arguments for a connection, a check, an update, what the
//! workspace runs, and setup's own commands; its environment; and its output read as text. Opening a connection
//! ([`open`]) is below them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::ssh::{quote, ssh_environment};
use crate::{API_VERSION, ApiError};

/// A workspace in a WSL distro on this PC: the distro, by its name, and the Linux user it runs as where that isn't the
/// distro's default (`althar`, which setup makes where the default is root).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WslTarget {
    pub distro: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
}

fn invalid() -> Box<ApiError> {
    ApiError::new(
        "InvalidConnection",
        "Use a WSL distro by its name, and a Linux user by theirs.",
    )
}

/// A distro's name, as WSL takes one: letters, digits, dots, dashes and underscores, at most 64, not starting with a mark.
pub fn is_distro(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_alphanumeric()
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

/// A Linux login, as useradd makes one.
pub fn is_user(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 32
        && (bytes[0].is_ascii_lowercase() || bytes[0] == b'_')
        && bytes[1..].iter().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        })
}

/// Whether a target names a distro and a user WSL would take as they are: nothing is passed on that a shell would read.
pub fn is_wsl_target(target: &WslTarget) -> bool {
    is_distro(&target.distro) && target.user.as_deref().is_none_or(is_user)
}

/// Where the distro user's systemd manager listens, for every command run there: WSLg points XDG_RUNTIME_DIR at a folder
/// of its own, where `systemctl --user` (the launcher's, an update's restart) finds nothing.
pub const MANAGER: &str = "export XDG_RUNTIME_DIR=\"/run/user/$(id -u)\"\nexport DBUS_SESSION_BUS_ADDRESS=\"unix:path=$XDG_RUNTIME_DIR/bus\"";

/// Before the workspace is asked anything, its service is started, or waited for while the distro's user manager comes
/// up after the distro was started by this very call: `systemctl --user start` returns once a `Type=notify` service is
/// ready, and at once where it runs already. A user manager that never answers leaves it to the launcher, which says so.
const STARTED: &str = "tries=0\nuntil systemctl --user start althar-host.service >/dev/null 2>&1; do\n  tries=$((tries + 1)); [ \"$tries\" -lt 40 ] || break; sleep 0.5\ndone";

const LAUNCHER: &str = "\"${XDG_DATA_HOME:-$HOME/.local/share}/althar-host-program/launcher\"";

/// wsl.exe's literal arguments: the distro and user, then `--exec`, so no login shell of the distro's reads the command,
/// and a known POSIX shell runs it there. Never a Windows path, and nothing of Windows' environment crosses.
fn arguments_for(
    target: &WslTarget,
    command: &str,
    start: bool,
) -> Result<Vec<String>, Box<ApiError>> {
    if !is_wsl_target(target) {
        return Err(invalid());
    }
    let started = if start {
        format!("{STARTED}\n")
    } else {
        String::new()
    };
    let script = format!("{MANAGER}\n{started}exec /bin/sh {LAUNCHER} {command}");
    let mut arguments = vec!["--distribution".to_owned(), target.distro.clone()];
    if let Some(user) = &target.user {
        arguments.extend(["--user".to_owned(), user.clone()]);
    }
    arguments.extend(
        ["--cd", "~", "--exec", "/bin/sh", "-c"]
            .into_iter()
            .map(str::to_owned),
    );
    arguments.push(script);
    Ok(arguments)
}

/// Its status, read-only, or its stdio bridge to the workspace given: the service started first either way.
pub fn wsl_arguments(
    target: &WslTarget,
    workspace_id: Option<&str>,
) -> Result<Vec<String>, Box<ApiError>> {
    if workspace_id.is_some_and(|id| !super::ssh::is_identity(id, "home")) {
        return Err(invalid());
    }
    let command = match workspace_id {
        None => "status --json".to_owned(),
        Some(workspace) => format!(
            "connect-stdio --home-id {} --client-api-version {API_VERSION}",
            quote(workspace)
        ),
    };
    arguments_for(target, &command, true)
}

/// The workspace's own managed update, as `ssh_update_arguments` runs it over SSH.
pub fn wsl_update_arguments(
    target: &WslTarget,
    allow_incompatible: bool,
) -> Result<Vec<String>, Box<ApiError>> {
    arguments_for(
        target,
        &format!(
            "update --apply{} --wait --json",
            if allow_incompatible {
                " --allow-incompatible"
            } else {
                ""
            }
        ),
        false,
    )
}

/// What the workspace's installed release is, as `ssh_release_info_arguments` asks it over SSH.
pub fn wsl_release_info_arguments(target: &WslTarget) -> Result<Vec<String>, Box<ApiError>> {
    arguments_for(target, "release-info --json", false)
}

/// A command run in the distro as given, by its user or root: setup's own, with its script on stdin.
pub fn wsl_command_arguments(
    target: &WslTarget,
    command: &[&str],
    as_root: bool,
) -> Result<Vec<String>, Box<ApiError>> {
    if !is_wsl_target(target) {
        return Err(invalid());
    }
    let mut arguments = vec!["--distribution".to_owned(), target.distro.clone()];
    if as_root {
        arguments.extend(["--user".to_owned(), "root".to_owned()]);
    } else if let Some(user) = &target.user {
        arguments.extend(["--user".to_owned(), user.clone()]);
    }
    arguments.extend(["--cd", "~", "--exec"].into_iter().map(str::to_owned));
    arguments.extend(command.iter().map(|part| (*part).to_owned()));
    Ok(arguments)
}

/// WSL's own program, where Windows keeps it: one given only in a test.
pub fn wsl_program(executable: Option<&Path>, environment: &HashMap<String, String>) -> PathBuf {
    if let Some(executable) = executable {
        return executable.to_path_buf();
    }
    let root = super::ssh::named(environment, "SystemRoot")
        .cloned()
        .unwrap_or_else(|| "C:\\Windows".to_owned());
    // Joined as Windows joins a path, whatever this computer is (`win32.join`).
    format!("{}\\System32\\wsl.exe", root.trim_end_matches(['\\', '/'])).into()
}

/// The SSH transport's environment, with wsl.exe told to speak UTF-8 rather than UTF-16, and no WSLENV: nothing of this
/// PC's environment is shared into the distro.
pub fn wsl_environment(source: &HashMap<String, String>) -> HashMap<String, String> {
    let mut environment = ssh_environment(source);
    environment.insert("WSL_UTF8".to_owned(), "1".to_owned());
    environment
}

/// What wsl.exe said, as text: UTF-8 where WSL_UTF8 is honoured, and UTF-16 by a WSL from before it, which every other
/// byte of plain text then shows as nothing.
pub fn wsl_text(output: &[u8]) -> String {
    let head = &output[..output.len().min(512)];
    let zeros = head
        .iter()
        .enumerate()
        .filter(|(index, byte)| index % 2 == 1 && **byte == 0)
        .count();
    let text = if zeros as f64 > head.len() as f64 / 4.0 {
        let units: Vec<u16> = output
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(output).into_owned()
    };
    text.strip_prefix('\u{feff}')
        .unwrap_or(&text)
        .replace('\0', "")
}

/// Connects to a distro's workspace through wsl.exe (`@althar/transport-node`'s `wsl/`): wsl.exe runs the distro's
/// `althar-host connect-stdio` as its user, the service started first, and its stdio is the bridge to the workspace's
/// socket, read as OpenSSH's is (`Handshake::Bridged`), with the socket's authority. Only Windows has wsl.exe; the app
/// dials it there alone, and a stand-in runs it in the tests elsewhere.
pub async fn open(
    program: &Path,
    environment: &HashMap<String, String>,
    target: &WslTarget,
    workspace_id: &str,
) -> Result<super::ssh::Bridged, Box<ApiError>> {
    let arguments = wsl_arguments(target, Some(workspace_id))?;
    let spawned = super::ssh::spawn(program, environment, &arguments, wsl_not_installed)?;
    super::ssh::bridged(spawned, workspace_id, wsl_failure).await
}

fn wsl_not_installed() -> Box<ApiError> {
    ApiError::new(
        "WslNotInstalled",
        "WSL isn’t installed or turned on on this PC. Install it, then try again.",
    )
}

/// What wsl.exe's own failure says, by its error's code, which reads the same in every language Windows speaks: the distro
/// gone, WSL not installed or not turned on, or the distro not starting; none where it says nothing WSL's (`wslFailure`).
pub fn wsl_failure(diagnostics: &[u8]) -> Option<Box<ApiError>> {
    let said = wsl_text(diagnostics);
    let upper = said.to_ascii_uppercase();
    let says = |codes: &[&str]| codes.iter().any(|code| upper.contains(code));
    if says(&["WSL_E_DISTRO_NOT_FOUND", "WSL_E_DISTRIBUTION_NOT_FOUND"]) {
        Some(ApiError::new(
            "WslDistroMissing",
            "This WSL distro isn’t on this PC any more. Check its name in a terminal with wsl --list.",
        ))
    } else if says(&[
        "WSL_E_WSL_OPTIONAL_COMPONENT_REQUIRED",
        "WSL_E_NOT_INSTALLED",
        "HCS_E_HYPERV_NOT_INSTALLED",
        "VIRTUALIZATION",
        "WSL_E_VM_MODE_INVALID_STATE",
    ]) {
        Some(wsl_not_installed())
    } else if ["WSL_E_", "Wsl/", "HCS_E_", "E_ACCESSDENIED", "E_UNEXPECTED"]
        .iter()
        .any(|code| said.contains(code))
    {
        Some(ApiError::new(
            "WslWontStart",
            "Althar could not start WSL or its distro. Restart WSL, then try again.",
        ))
    } else {
        None
    }
}
