//! Setting a workspace up in a WSL distro, as Electron's `apps/desktop/src/main/workspaces/wsl/wslSetup.ts` does beside
//! a server's: the same bootstrap protocol (`ssh.sh`), run as the distro's user through wsl.exe rather than OpenSSH,
//! after `wsl.sh`, as root, has systemd running and the user's manager lingering (`apps/host/bootstrap/README.md`, "In
//! a WSL distro"). WSL is the way in: no host key, no login key, and root needs no password, so what a server's
//! administrator does by hand Althar does here, saying each step.
//!
//! Both scripts are embedded as the TS imports them (`?raw`). Each function here only makes wsl.exe's arguments and the
//! script to pipe to its stdin; running them is the setup's (`setup::wsl`). A target WSL wouldn't take is refused as the
//! contract refuses it, in its words. Not ported: `wslFailure`'s own message and code table of the transport package:
//! only its reason is read here ([`wsl_trouble_of`]), as the TS reads only that.

use std::sync::LazyLock;

use althar_contract::transport::ssh::quote;
use althar_contract::transport::wsl::{WslTarget, wsl_command_arguments, wsl_text};
use regex::Regex;

/// `ssh.sh`, the bootstrap protocol a workspace's user runs.
const SCRIPT: &str = include_str!("../../../../../../host/bootstrap/ssh.sh");
/// `wsl.sh`, which prepares the distro as root.
const ROOT_SCRIPT: &str = include_str!("../../../../../../host/bootstrap/wsl.sh");

/// What wsl.exe's own environment lacks for the distro user's systemd: where its manager listens. WSLg points
/// XDG_RUNTIME_DIR at a folder of its own, where `systemctl --user` finds nothing.
const MANAGER: &str = "export XDG_RUNTIME_DIR=\"/run/user/$(id -u)\"\nif [ -S \"$XDG_RUNTIME_DIR/bus\" ]; then export DBUS_SESSION_BUS_ADDRESS=\"unix:path=$XDG_RUNTIME_DIR/bus\"; fi";

/// What to run wsl.exe with, and what to give it on stdin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piped {
    pub args: Vec<String>,
    pub input: String,
}

/// A script piped to the distro's sh with its operation and arguments set before it, rather than on wsl.exe's command
/// line, which Windows caps at 32,767 characters and a release's signed manifest goes past.
fn piped(body: &str, operation: &str, args: &[String]) -> String {
    let set: Vec<String> = std::iter::once(operation)
        .chain(args.iter().map(String::as_str))
        .map(quote)
        .collect();
    format!("set -- {}\n{body}", set.join(" "))
}

fn arguments(target: &WslTarget, command: &[&str], as_root: bool) -> Result<Vec<String>, String> {
    wsl_command_arguments(target, command, as_root).map_err(|error| error.message)
}

/// `ssh.sh`'s operation, as the workspace's user: wsl.exe's arguments, and its stdin.
pub fn wsl_bootstrap(
    target: &WslTarget,
    operation: &str,
    args: &[String],
) -> Result<Piped, String> {
    Ok(Piped {
        args: arguments(target, &["/bin/sh", "-s"], false)?,
        input: format!("{MANAGER}\n{}", piped(SCRIPT, operation, args)),
    })
}

/// `wsl.sh`'s operation, as root.
pub fn wsl_root(target: &WslTarget, operation: &str, args: &[String]) -> Result<Piped, String> {
    Ok(Piped {
        args: arguments(target, &["/bin/sh", "-s"], true)?,
        input: piped(ROOT_SCRIPT, operation, args),
    })
}

/// Who the distro runs a command as, by default or as the target names: its login and uid, a line each.
pub fn wsl_login(target: &WslTarget) -> Result<Vec<String>, String> {
    arguments(target, &["/bin/sh", "-c", "id -un && id -u"], false)
}

/// The archive fetched and checked on this PC, copied into the distro where `ssh.sh`'s upload waits for it, through /mnt.
pub fn wsl_copy_in(target: &WslTarget, file: &str, to: &str) -> Result<Vec<String>, String> {
    arguments(
        target,
        &[
            "/bin/sh",
            "-c",
            "cp -- \"$(wslpath -u \"$1\")\" \"$2\"",
            "sh",
            file,
            to,
        ],
        false,
    )
}

static SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*\[.*\]\s*$").unwrap());
static BOOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^\s*\[boot\]\s*$").unwrap());
static SYSTEMD_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*systemd\s*=").unwrap());

/// A distro's /etc/wsl.conf with systemd on: `systemd=true` in its [boot] section, in place of any systemd line there,
/// the section added where it has none. Everything else stays as it was, line for line.
pub fn with_systemd(conf: &str) -> String {
    let mut lines: Vec<&str> = conf
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let mut out: Vec<&str> = Vec::new();
    let mut in_boot = false;
    let mut done = false;
    for line in lines {
        if SECTION.is_match(line) {
            if in_boot && !done {
                out.push("systemd=true");
                done = true;
            }
            in_boot = BOOT.is_match(line);
            out.push(line);
            continue;
        }
        if in_boot && SYSTEMD_LINE.is_match(line) {
            if !done {
                out.push("systemd=true");
            }
            done = true;
            continue;
        }
        out.push(line);
    }
    if in_boot && !done {
        out.push("systemd=true");
    } else if !done {
        if out.last().is_some_and(|last| !last.trim().is_empty()) {
            out.push("");
        }
        out.push("[boot]");
        out.push("systemd=true");
    }
    format!("{}\n", out.join("\n"))
}

static DISTRO_MISSING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)WSL_E_DISTRO_NOT_FOUND|WSL_E_DISTRIBUTION_NOT_FOUND").unwrap()
});
static NOT_INSTALLED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)WSL_E_WSL_OPTIONAL_COMPONENT_REQUIRED|WSL_E_NOT_INSTALLED|HCS_E_HYPERV_NOT_INSTALLED|VIRTUALIZATION|WSL_E_VM_MODE_INVALID_STATE").unwrap()
});
static WONT_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"WSL_E_|Wsl/|HCS_E_|E_ACCESSDENIED|E_UNEXPECTED").unwrap());

/// What stopped a run of wsl.exe that never reached the distro's sh, by WSL's own codes, which read the same in every
/// language Windows speaks: the distro gone, WSL not there or not turned on, or the distro not starting. None where it
/// says nothing WSL's.
pub fn wsl_trouble_of(stderr: &str, stdout: &str) -> Option<&'static str> {
    let said = wsl_text(format!("{stderr}\n{stdout}").replace('\0', "").as_bytes());
    if DISTRO_MISSING.is_match(&said) {
        Some("WslDistroMissing")
    } else if NOT_INSTALLED.is_match(&said) {
        Some("WslNotInstalled")
    } else if WONT_START.is_match(&said) {
        Some("WslWontStart")
    } else {
        None
    }
}
