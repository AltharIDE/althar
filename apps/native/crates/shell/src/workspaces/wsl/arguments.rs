//! `wsl.exe`'s literal arguments for a workspace in a distro: the distro and user, then `--exec`, so no login shell of
//! the distro's reads the command, and a known POSIX shell runs it there. Never a Windows path, and nothing of Windows'
//! environment crosses ([`wsl_environment`]).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::LazyLock;

use althar_contract::API_VERSION;
use regex::Regex;

/// A workspace in a WSL distro on this PC: the distro, by its name, and the Linux user it runs as, where that isn't the
/// distro's default (`althar`, which setup makes where the default is root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WslTarget {
    pub distro: String,
    pub user: Option<String>,
}

impl WslTarget {
    pub fn distro(distro: &str) -> WslTarget {
        WslTarget {
            distro: distro.to_owned(),
            user: None,
        }
    }

    pub fn user(mut self, user: &str) -> WslTarget {
        self.user = Some(user.to_owned());
        self
    }
}

/// A target, a user or a workspace that a shell or `wsl.exe` would read as more than a name: nothing is run for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidTarget;

impl std::fmt::Display for InvalidTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "not a WSL distro by its name, a Linux user by theirs and a workspace by its id",
        )
    }
}

impl std::error::Error for InvalidTarget {}

static DISTRO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$").expect("a pattern"));
static USER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z_][a-z0-9_-]{0,31}$").expect("a pattern"));
static WORKSPACE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^home_[0-9a-f]{32}$").expect("a pattern"));

/// A distro's name, as WSL takes one: letters, digits, dots, dashes and underscores. The whole name: a line's end
/// after it is not part of one.
pub fn is_distro(name: &str) -> bool {
    !name.contains(['\n', '\r']) && DISTRO.is_match(name)
}

/// A Linux login, as useradd makes one.
pub fn is_user(name: &str) -> bool {
    !name.contains(['\n', '\r']) && USER.is_match(name)
}

/// Whether a target names a distro and a user WSL would take as they are: nothing is passed on that a shell would read.
pub fn is_wsl_target(target: &WslTarget) -> bool {
    is_distro(&target.distro) && target.user.as_deref().is_none_or(is_user)
}

fn quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Where the distro user's systemd manager listens, for every command run there: WSLg points XDG_RUNTIME_DIR at a
/// folder of its own, where `systemctl --user` (the launcher's, an update's restart) finds nothing.
const MANAGER: &str = "export XDG_RUNTIME_DIR=\"/run/user/$(id -u)\"\nexport DBUS_SESSION_BUS_ADDRESS=\"unix:path=$XDG_RUNTIME_DIR/bus\"";

/// Before the workspace is asked anything, its service is started, or waited for while the distro's user manager comes
/// up after the distro was started by this very call: `systemctl --user start` returns once a `Type=notify` service is
/// ready, and at once where it runs already. A user manager that never answers leaves it to the launcher, which says so.
const STARTED: &str = "tries=0\nuntil systemctl --user start althar-host.service >/dev/null 2>&1; do\n  tries=$((tries + 1)); [ \"$tries\" -lt 40 ] || break; sleep 0.5\ndone";

const LAUNCHER: &str = "\"${XDG_DATA_HOME:-$HOME/.local/share}/althar-host-program/launcher\"";

fn arguments_for(
    target: &WslTarget,
    command: &str,
    start: bool,
) -> Result<Vec<String>, InvalidTarget> {
    let started = if start {
        format!("{STARTED}\n")
    } else {
        String::new()
    };
    let script = format!("{MANAGER}\n{started}exec /bin/sh {LAUNCHER} {command}");
    wsl_command_arguments(target, &["/bin/sh", "-c", &script], false)
}

/// The workspace's status, read-only, or its stdio bridge to the workspace given: the service started first either way.
pub fn wsl_arguments(
    target: &WslTarget,
    workspace_id: Option<&str>,
) -> Result<Vec<String>, InvalidTarget> {
    let command = match workspace_id {
        None => "status --json".to_owned(),
        Some(id) if WORKSPACE.is_match(id) && !id.contains(['\n', '\r']) => format!(
            "connect-stdio --home-id {} --client-api-version {API_VERSION}",
            quote(id)
        ),
        Some(_) => return Err(InvalidTarget),
    };
    arguments_for(target, &command, true)
}

/// The workspace's own managed update, as it runs over SSH.
pub fn wsl_update_arguments(
    target: &WslTarget,
    allow_incompatible: bool,
) -> Result<Vec<String>, InvalidTarget> {
    let allow = if allow_incompatible {
        " --allow-incompatible"
    } else {
        ""
    };
    arguments_for(
        target,
        &format!("update --apply{allow} --wait --json"),
        false,
    )
}

/// What the workspace's installed release is.
pub fn wsl_release_info_arguments(target: &WslTarget) -> Result<Vec<String>, InvalidTarget> {
    arguments_for(target, "release-info --json", false)
}

/// A command run in the distro as given, by its user or root: setup's own, with its script on stdin.
pub fn wsl_command_arguments(
    target: &WslTarget,
    command: &[&str],
    as_root: bool,
) -> Result<Vec<String>, InvalidTarget> {
    if !is_wsl_target(target) {
        return Err(InvalidTarget);
    }
    let mut arguments = vec!["--distribution".to_owned(), target.distro.clone()];
    let user = if as_root {
        Some("root")
    } else {
        target.user.as_deref()
    };
    if let Some(user) = user {
        arguments.extend(["--user".to_owned(), user.to_owned()]);
    }
    arguments.extend(["--cd", "~", "--exec"].map(str::to_owned));
    arguments.extend(command.iter().map(|part| (*part).to_owned()));
    Ok(arguments)
}

/// A program of Windows' own, where Windows keeps it (`System32`), whatever the PATH says.
pub fn system_program(name: &str, env: &dyn Fn(&str) -> Option<OsString>) -> PathBuf {
    let root = env("SystemRoot").unwrap_or_else(|| OsString::from("C:\\Windows"));
    // Joined as Windows joins it on every platform, so a test reads the same path anywhere.
    let mut path = root;
    path.push("\\System32\\");
    path.push(name);
    PathBuf::from(path)
}

/// WSL's own program, where Windows keeps it.
pub fn wsl_program(env: &dyn Fn(&str) -> Option<OsString>) -> PathBuf {
    system_program("wsl.exe", env)
}

/// What a transport's program is run with: provider tokens and supervisor capabilities have no purpose in it or in
/// what it reaches.
const KEPT: [&str; 16] = [
    "HOME",
    "USER",
    "LOGNAME",
    "PATH",
    "SSH_AUTH_SOCK",
    "SSH_ASKPASS",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "SystemRoot",
    "WINDIR",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "TEMP",
    "TMP",
];

/// The environment `wsl.exe` is run in, and nothing else: the transport's, with `wsl.exe` told to speak UTF-8 rather
/// than UTF-16, and no WSLENV, so nothing of this PC's environment is shared into the distro.
pub fn wsl_environment(env: &dyn Fn(&str) -> Option<OsString>) -> BTreeMap<String, OsString> {
    let mut result = BTreeMap::new();
    result.insert("LANG".to_owned(), OsString::from("C.UTF-8"));
    result.insert("LC_ALL".to_owned(), OsString::from("C.UTF-8"));
    for name in KEPT {
        if let Some(value) = env(name) {
            result.insert(name.to_owned(), value);
        }
    }
    result.insert("WSL_UTF8".to_owned(), OsString::from("1"));
    result
}

/// What `wsl.exe` said, as text: UTF-8 where WSL_UTF8 is honoured, and UTF-16 by a WSL from before it, which every
/// other byte of plain text then shows as nothing.
pub fn wsl_text(output: &[u8]) -> String {
    let head = &output[..output.len().min(512)];
    let zeros = head
        .iter()
        .enumerate()
        .filter(|(index, byte)| index % 2 == 1 && **byte == 0)
        .count();
    let text = if zeros * 4 > head.len() {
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

/// What stopped `wsl.exe` before the distro's althar-host answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WslTrouble {
    /// The distro isn't on this PC any more.
    DistroMissing,
    /// WSL isn't installed or turned on.
    NotInstalled,
    /// WSL or its distro couldn't be started.
    WontStart,
    /// Nothing of WSL's: the workspace in the distro didn't answer.
    HostUnavailable,
}

impl WslTrouble {
    /// The transport's reason for it, as the TypeScript transport names it (`TransportError['reason']`).
    pub fn reason(self) -> &'static str {
        match self {
            WslTrouble::DistroMissing => "WslDistroMissing",
            WslTrouble::NotInstalled => "WslNotInstalled",
            WslTrouble::WontStart => "WslWontStart",
            WslTrouble::HostUnavailable => "HostUnavailable",
        }
    }
}

static MISSING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)WSL_E_DISTRO_NOT_FOUND|WSL_E_DISTRIBUTION_NOT_FOUND").expect("a pattern")
});
static NOT_INSTALLED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)WSL_E_WSL_OPTIONAL_COMPONENT_REQUIRED|WSL_E_NOT_INSTALLED|HCS_E_HYPERV_NOT_INSTALLED|VIRTUALIZATION|WSL_E_VM_MODE_INVALID_STATE").expect("a pattern")
});
static WONT_START: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"WSL_E_|Wsl/|HCS_E_|E_ACCESSDENIED|E_UNEXPECTED").expect("a pattern")
});

/// What `wsl.exe`'s own failure says, by its error's code, which reads the same in every language Windows speaks: the
/// distro gone, WSL not installed or not turned on, or the distro not starting. None of its words reach an error.
pub fn wsl_failure(output: &[u8]) -> WslTrouble {
    let said = wsl_text(output);
    if MISSING.is_match(&said) {
        WslTrouble::DistroMissing
    } else if NOT_INSTALLED.is_match(&said) {
        WslTrouble::NotInstalled
    } else if WONT_START.is_match(&said) {
        WslTrouble::WontStart
    } else {
        WslTrouble::HostUnavailable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> String {
        format!("home_{}", "1".repeat(32))
    }

    fn of(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn runs_the_distros_althar_host_through_exec_never_a_login_shell_as_its_user_where_one_is_named()
     {
        let id = workspace();
        let args = wsl_arguments(&WslTarget::distro("Ubuntu-24.04"), Some(&id)).unwrap();
        assert_eq!(args[..2], ["--distribution", "Ubuntu-24.04"]);
        assert!(!args.iter().any(|arg| arg == "--user"));
        assert_eq!(
            args[args.len() - 4..args.len() - 1],
            ["--exec", "/bin/sh", "-c"]
        );
        let script = args.last().unwrap();
        assert!(script.contains(&format!(
            "connect-stdio --home-id '{id}' --client-api-version {API_VERSION}"
        )));
        assert!(script.contains("althar-host-program/launcher\""));
        let named = wsl_arguments(&WslTarget::distro("Debian").user("althar"), None).unwrap();
        assert!(named.windows(2).any(|pair| pair == ["--user", "althar"]));
        let status = wsl_arguments(&WslTarget::distro("Debian"), None).unwrap();
        assert!(status.last().unwrap().ends_with("launcher\" status --json"));
    }

    #[test]
    fn starts_the_service_first_for_a_status_and_a_connection_and_not_for_an_update() {
        let target = WslTarget::distro("Ubuntu");
        for script in [
            wsl_arguments(&target, None).unwrap().pop().unwrap(),
            wsl_arguments(&target, Some(&workspace()))
                .unwrap()
                .pop()
                .unwrap(),
        ] {
            assert!(script.contains("XDG_RUNTIME_DIR=\"/run/user/$(id -u)\""));
            assert!(
                script
                    .find("systemctl --user start althar-host.service")
                    .unwrap()
                    < script.find("exec /bin/sh").unwrap()
            );
        }
        let update = wsl_update_arguments(&target, false).unwrap().pop().unwrap();
        assert!(!update.contains("systemctl --user start"));
        assert!(update.contains("export XDG_RUNTIME_DIR=\"/run/user/$(id -u)\""));
        assert!(
            update.contains("export DBUS_SESSION_BUS_ADDRESS=\"unix:path=$XDG_RUNTIME_DIR/bus\"")
        );
        assert!(update.ends_with(
            "\nexec /bin/sh \"${XDG_DATA_HOME:-$HOME/.local/share}/althar-host-program/launcher\" update --apply --wait --json"
        ));
        assert!(
            wsl_update_arguments(&target, true)
                .unwrap()
                .pop()
                .unwrap()
                .contains("update --apply --allow-incompatible --wait --json")
        );
        let info = wsl_release_info_arguments(&target).unwrap().pop().unwrap();
        assert!(info.contains("XDG_RUNTIME_DIR=\"/run/user/$(id -u)\""));
        assert!(info.ends_with("release-info --json"));
    }

    #[test]
    fn refuses_a_distro_a_user_or_a_workspace_a_shell_or_wsl_would_read_as_more_than_a_name() {
        let long = "x".repeat(65);
        for distro in ["", "-d", "Ubuntu Linux", "a;b", "Ubuntu\n", &long, "..\\C"] {
            assert!(!is_wsl_target(&WslTarget::distro(distro)), "{distro:?}");
            assert_eq!(
                wsl_arguments(&WslTarget::distro(distro), None),
                Err(InvalidTarget)
            );
        }
        for user in ["Root", "a b", "$(id)", "-u", "maya\n"] {
            assert_eq!(
                wsl_arguments(&WslTarget::distro("Ubuntu").user(user), None),
                Err(InvalidTarget),
                "{user:?}"
            );
        }
        assert_eq!(
            wsl_arguments(&WslTarget::distro("Ubuntu"), Some("home_x; rm -rf ~")),
            Err(InvalidTarget)
        );
    }

    /// sh runs the script as written, the workspace quoted: the launcher stood in for by printf.
    #[cfg(unix)]
    #[test]
    fn gives_sh_a_script_it_runs_as_written() {
        let id = workspace();
        let script = wsl_arguments(&WslTarget::distro("Ubuntu"), Some(&id))
            .unwrap()
            .pop()
            .unwrap();
        let script = script
            .replace(&format!("{STARTED}\n"), "")
            .replace(&format!("exec /bin/sh {LAUNCHER}"), "printf \"%s|\" ");
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &script])
            .env_clear()
            .env("HOME", "/tmp")
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            format!("connect-stdio|--home-id|{id}|--client-api-version|{API_VERSION}|")
        );
    }

    #[test]
    fn runs_setups_own_commands_as_the_distros_user_its_own_user_or_root() {
        assert_eq!(
            wsl_command_arguments(&WslTarget::distro("Ubuntu"), &["/bin/sh", "-s"], false).unwrap(),
            [
                "--distribution",
                "Ubuntu",
                "--cd",
                "~",
                "--exec",
                "/bin/sh",
                "-s"
            ]
        );
        let target = WslTarget::distro("Ubuntu").user("althar");
        assert!(
            wsl_command_arguments(&target, &["id"], false)
                .unwrap()
                .iter()
                .any(|arg| arg == "althar")
        );
        assert!(
            wsl_command_arguments(&target, &["id"], true)
                .unwrap()
                .windows(2)
                .any(|pair| pair == ["--user", "root"])
        );
    }

    #[test]
    fn finds_wsl_where_windows_keeps_it_and_shares_none_of_this_pcs_environment_into_the_distro() {
        assert_eq!(
            wsl_program(&of(&[("SystemRoot", "D:\\Win")])),
            PathBuf::from("D:\\Win\\System32\\wsl.exe")
        );
        assert_eq!(
            wsl_program(&of(&[])),
            PathBuf::from("C:\\Windows\\System32\\wsl.exe")
        );
        let env = wsl_environment(&of(&[
            ("PATH", "C:\\bin"),
            ("WSLENV", "ANTHROPIC_API_KEY/u"),
            ("ANTHROPIC_API_KEY", "secret"),
            ("SystemRoot", "C:\\Windows"),
        ]));
        assert_eq!(env["WSL_UTF8"], "1");
        assert!(!env.contains_key("WSLENV"));
        assert!(!env.contains_key("ANTHROPIC_API_KEY"));
        assert_eq!(env["SystemRoot"], "C:\\Windows");
    }

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn reads_what_wsl_says_in_utf8_or_in_utf16_from_a_wsl_before_wsl_utf8() {
        assert_eq!(wsl_text(b"Ubuntu\r\nDebian\r\n"), "Ubuntu\r\nDebian\r\n");
        assert_eq!(
            wsl_text(&utf16("\u{feff}Ubuntu\r\nDebian\r\n")),
            "Ubuntu\r\nDebian\r\n"
        );
        assert_eq!(wsl_text(b""), "");
    }

    #[test]
    fn knows_wsls_own_troubles_by_their_codes_and_nothing_else_as_one() {
        assert_eq!(
            wsl_failure(b"Error code: Wsl/Service/WSL_E_DISTRO_NOT_FOUND"),
            WslTrouble::DistroMissing
        );
        assert_eq!(
            wsl_failure(&utf16(
                "Error code: Wsl/WSL_E_WSL_OPTIONAL_COMPONENT_REQUIRED"
            )),
            WslTrouble::NotInstalled
        );
        assert_eq!(
            wsl_failure(b"Error code: Wsl/Service/CreateInstance/E_ACCESSDENIED"),
            WslTrouble::WontStart
        );
        assert_eq!(
            wsl_failure(b"sh: 1: althar-host: not found"),
            WslTrouble::HostUnavailable
        );
        assert_eq!(WslTrouble::DistroMissing.reason(), "WslDistroMissing");
    }
}
