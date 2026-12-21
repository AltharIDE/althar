//! Setting a workspace up in a WSL distro: the same bootstrap protocol as a server's (`apps/host/bootstrap/ssh.sh`), run
//! as the distro's user through `wsl.exe` rather than OpenSSH, after `wsl.sh`, as root, has systemd running and the
//! user's manager lingering (apps/host/bootstrap/README.md, "In a WSL distro"). WSL is the way in: no host key, no
//! login key, and root needs no password, so what a server's administrator does by hand Althar does here.
//!
//! These are the setup's pieces that touch the distro: what `wsl.exe` is given and fed. The setup's own steps come with
//! the workspaces' port.

use super::arguments::{InvalidTarget, WslTarget, WslTrouble, wsl_command_arguments, wsl_failure};

const SCRIPT: &str = include_str!("../../../../../../host/bootstrap/ssh.sh");
const ROOT_SCRIPT: &str = include_str!("../../../../../../host/bootstrap/wsl.sh");

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// What `wsl.exe`'s own environment lacks for the distro user's systemd: where its manager listens. WSLg points
/// XDG_RUNTIME_DIR at a folder of its own, where `systemctl --user` finds nothing.
const MANAGER: &str = "export XDG_RUNTIME_DIR=\"/run/user/$(id -u)\"\nif [ -S \"$XDG_RUNTIME_DIR/bus\" ]; then export DBUS_SESSION_BUS_ADDRESS=\"unix:path=$XDG_RUNTIME_DIR/bus\"; fi";

/// A script piped to the distro's sh with its operation and arguments set before it, rather than on `wsl.exe`'s command
/// line, which Windows caps at 32,767 characters and a release's signed manifest goes past.
fn piped(body: &str, operation: &str, args: &[&str]) -> String {
    let set: Vec<String> = std::iter::once(operation)
        .chain(args.iter().copied())
        .map(quote)
        .collect();
    format!("set -- {}\n{body}", set.join(" "))
}

/// What `wsl.exe` is run with for a step of the setup: its arguments, and its stdin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fed {
    pub args: Vec<String>,
    pub input: String,
}

/// ssh.sh's operation, as the workspace's user.
pub fn wsl_bootstrap(
    target: &WslTarget,
    operation: &str,
    args: &[&str],
) -> Result<Fed, InvalidTarget> {
    Ok(Fed {
        args: wsl_command_arguments(target, &["/bin/sh", "-s"], false)?,
        input: format!("{MANAGER}\n{}", piped(SCRIPT, operation, args)),
    })
}

/// wsl.sh's operation, as root.
pub fn wsl_root(target: &WslTarget, operation: &str, args: &[&str]) -> Result<Fed, InvalidTarget> {
    Ok(Fed {
        args: wsl_command_arguments(target, &["/bin/sh", "-s"], true)?,
        input: piped(ROOT_SCRIPT, operation, args),
    })
}

/// Who the distro runs a command as, by default or as the target names: its login and uid, a line each.
pub fn wsl_login(target: &WslTarget) -> Result<Vec<String>, InvalidTarget> {
    wsl_command_arguments(target, &["/bin/sh", "-c", "id -un && id -u"], false)
}

/// The archive fetched and checked on this PC, copied into the distro where ssh.sh's upload waits for it, through /mnt.
pub fn wsl_copy_in(target: &WslTarget, file: &str, to: &str) -> Result<Vec<String>, InvalidTarget> {
    wsl_command_arguments(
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

fn is_section(line: &str) -> bool {
    let line = line.trim();
    line.starts_with('[') && line.ends_with(']')
}

fn is_boot(line: &str) -> bool {
    line.trim().eq_ignore_ascii_case("[boot]")
}

fn is_systemd(line: &str) -> bool {
    let line = line.trim_start();
    line.len() >= 7
        && line[..7].eq_ignore_ascii_case("systemd")
        && line[7..].trim_start().starts_with('=')
}

/// A distro's /etc/wsl.conf with systemd on: `systemd=true` in its `[boot]` section, in place of any systemd line
/// there, the section added where it has none. Everything else stays as it was, line for line.
pub fn with_systemd(conf: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut in_boot = false;
    let mut done = false;
    for line in conf.lines() {
        if is_section(line) {
            if in_boot && !done {
                out.push("systemd=true");
                done = true;
            }
            in_boot = is_boot(line);
            out.push(line);
            continue;
        }
        if in_boot && is_systemd(line) {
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
        out.extend(["[boot]", "systemd=true"]);
    }
    format!("{}\n", out.join("\n"))
}

/// What stopped a run of `wsl.exe` that never reached the distro's sh, by WSL's own codes, whichever stream says them:
/// the distro gone, WSL not there or not turned on, or the distro not starting. None where it says nothing of WSL's.
pub fn wsl_trouble_of(stderr: &[u8], stdout: &[u8]) -> Option<WslTrouble> {
    let said: Vec<u8> = stderr
        .iter()
        .chain(b"\n")
        .chain(stdout)
        .copied()
        .filter(|byte| *byte != 0)
        .collect();
    match wsl_failure(&said) {
        WslTrouble::HostUnavailable => None,
        trouble => Some(trouble),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_systemd_on_in_a_distros_wsl_conf_keeping_the_rest_of_it_line_for_line() {
        assert_eq!(with_systemd(""), "[boot]\nsystemd=true\n");
        assert_eq!(
            with_systemd("[network]\nhostname=box\n"),
            "[network]\nhostname=box\n\n[boot]\nsystemd=true\n"
        );
        assert_eq!(
            with_systemd("[boot]\ncommand=echo hi\n[user]\ndefault=maya\n"),
            "[boot]\ncommand=echo hi\nsystemd=true\n[user]\ndefault=maya\n"
        );
        assert_eq!(
            with_systemd("[Boot]\r\nsystemd = false\r\n"),
            "[Boot]\nsystemd=true\n"
        );
        assert_eq!(
            with_systemd("[boot]\nsystemd=true\nsystemd=false\n"),
            "[boot]\nsystemd=true\n"
        );
    }

    #[test]
    fn knows_wsls_own_troubles_by_their_codes_whichever_stream_says_them_and_nothing_else_as_one() {
        assert_eq!(
            wsl_trouble_of(b"Error code: Wsl/Service/WSL_E_DISTRO_NOT_FOUND", b""),
            Some(WslTrouble::DistroMissing)
        );
        let wide: Vec<u8> = "Error code: Wsl/WSL_E_WSL_OPTIONAL_COMPONENT_REQUIRED"
            .bytes()
            .flat_map(|byte| [byte, 0])
            .collect();
        assert_eq!(wsl_trouble_of(b"", &wide), Some(WslTrouble::NotInstalled));
        assert_eq!(
            wsl_trouble_of(
                b"Error code: Wsl/Service/CreateInstance/E_ACCESSDENIED",
                b""
            ),
            Some(WslTrouble::WontStart)
        );
        assert_eq!(wsl_trouble_of(b"sh: 1: althar-host: not found", b""), None);
    }

    #[test]
    fn feeds_the_scripts_to_the_distros_sh_their_operation_set_before_them() {
        let target = WslTarget::distro("Ubuntu").user("althar");
        let user = wsl_bootstrap(&target, "probe", &["it's", "x y"]).unwrap();
        assert_eq!(
            user.args,
            [
                "--distribution",
                "Ubuntu",
                "--user",
                "althar",
                "--cd",
                "~",
                "--exec",
                "/bin/sh",
                "-s"
            ]
        );
        assert!(user.input.starts_with(MANAGER));
        assert!(user.input.contains("\nset -- 'probe' 'it'\\''s' 'x y'\n"));
        assert!(user.input.ends_with(SCRIPT));
        let root = wsl_root(&target, "prepare", &[]).unwrap();
        assert!(root.args.windows(2).any(|pair| pair == ["--user", "root"]));
        assert!(root.input.starts_with("set -- 'prepare'\n"));
        assert!(root.input.ends_with(ROOT_SCRIPT));
        assert_eq!(
            wsl_login(&target).unwrap().last().unwrap(),
            "id -un && id -u"
        );
        let copy = wsl_copy_in(&target, "C:\\Temp\\althar.tar", "/tmp/upload").unwrap();
        assert_eq!(
            copy[copy.len() - 3..],
            ["sh", "C:\\Temp\\althar.tar", "/tmp/upload"]
        );
        assert!(wsl_bootstrap(&WslTarget::distro("a;b"), "probe", &[]).is_err());
    }
}
