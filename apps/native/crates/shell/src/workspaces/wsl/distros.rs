//! WSL's distros on this PC, as the window offers them for a workspace: read from where WSL keeps them for this Windows
//! user (the registry's Lxss key), never by asking `wsl.exe` for its list, which offers to install WSL where it isn't
//! and starts nothing it shouldn't. Which are running comes from `wsl.exe`, which says so without starting any.

use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;

use super::arguments::{is_distro, system_program, wsl_environment, wsl_program, wsl_text};

/// Where WSL keeps this Windows user's distros: one key under it each, and the default's id beside them.
pub const LXSS: &str = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss";

/// How long a look waits for `reg.exe` and for `wsl.exe`.
const WITHIN: Duration = Duration::from_secs(10);

static TOOLS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(docker-desktop|rancher-desktop|podman-)").expect("a pattern")
});
static VALUE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s+(\S+)\s+REG_\w+\s+(.*)$").expect("a pattern"));

/// Distros a tool keeps for itself, as Docker Desktop, Rancher Desktop and Podman do: never a person's to work in.
pub fn is_tool_distro(name: &str) -> bool {
    TOOLS.is_match(name)
}

/// A distro installed on this PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    /// WSL 1 or 2.
    pub version: u8,
    pub default: bool,
}

/// A number as `reg.exe` prints one: `0x2`, or decimal.
fn number(value: &str) -> Option<i64> {
    let (digits, radix) = match value.strip_prefix("0x") {
        Some(hex) => (hex, 16),
        None => (value, 10),
    };
    let end = digits
        .find(|digit: char| !digit.is_digit(radix))
        .unwrap_or(digits.len());
    i64::from_str_radix(&digits[..end], radix).ok()
}

/// The distros `reg query <Lxss> /s` lists: each installed one (State 1) by its name, its WSL version (its own, else
/// the default's, else 2) and whether it's the default. Tools' own are left out, and the default comes first.
pub fn distros_in(text: &str) -> Vec<Installed> {
    let mut keys: Vec<(String, HashMap<String, String>)> = Vec::new();
    let mut current: Option<usize> = None;
    for raw in text.lines() {
        let line = raw.trim_end();
        if line.len() >= 5 && line[..5].eq_ignore_ascii_case("HKEY_") {
            let id = line
                .trim_end_matches(['\\', '/'])
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or(line)
                .to_lowercase();
            let at = match keys.iter().position(|(known, _)| *known == id) {
                Some(at) => {
                    keys[at].1.clear();
                    at
                }
                None => {
                    keys.push((id, HashMap::new()));
                    keys.len() - 1
                }
            };
            current = Some(at);
            continue;
        }
        if let (Some(found), Some(at)) = (VALUE.captures(line), current) {
            keys[at]
                .1
                .insert(found[1].to_lowercase(), found[2].trim().to_owned());
        }
    }
    let root = keys
        .iter()
        .find(|(id, _)| id == "lxss")
        .map(|(_, values)| values);
    let read = |values: &HashMap<String, String>, name: &str| {
        values.get(name).and_then(|value| number(value))
    };
    let fallback = if root.and_then(|root| read(root, "defaultversion")) == Some(1) {
        1
    } else {
        2
    };
    let default_id = root
        .and_then(|root| root.get("defaultdistribution"))
        .map(|id| id.to_lowercase());
    let mut distros = Vec::new();
    for (id, values) in &keys {
        let Some(name) = values.get("distributionname") else {
            continue;
        };
        if id == "lxss" || !is_distro(name) || is_tool_distro(name) {
            continue;
        }
        if read(values, "state").is_some_and(|state| state != 1) {
            continue;
        }
        let version = match read(values, "version") {
            Some(1) => 1,
            Some(2) => 2,
            _ => fallback,
        };
        distros.push(Installed {
            name: name.clone(),
            version,
            default: Some(id) == default_id.as_ref(),
        });
    }
    // The default first; the rest as the registry lists them.
    distros.sort_by_key(|distro| !distro.default);
    distros
}

/// The running distros `wsl --list --running --quiet` names, of those known, in its order: whatever else it says (none
/// are running) isn't one.
pub fn running_in(output: &[u8], known: &[&str]) -> Vec<String> {
    let mut running: Vec<String> = Vec::new();
    for line in wsl_text(output).lines() {
        let line = line.trim();
        if known.contains(&line) && !running.iter().any(|one| one == line) {
            running.push(line.to_owned());
        }
    }
    running
}

/// How a Windows program is run for a look.
pub struct RunOptions {
    pub timeout: Duration,
    /// The whole environment it is run in; none for the app's own.
    pub environment: Option<BTreeMap<String, OsString>>,
}

/// What a program that ran said: its code, none where it never ran or was stopped.
pub struct Ran {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// A distro as the window offers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WslDistro {
    pub name: String,
    pub version: u8,
    pub default: bool,
    pub running: bool,
}

/// WSL as it is on this PC.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WslLook {
    pub installed: bool,
    pub distros: Vec<WslDistro>,
}

/// WSL as it is on this PC: installed where its key is there; its distros, and which run. Nothing where this isn't
/// Windows. A read that fails is WSL as not there, so the window offers to install it rather than an error.
pub fn look_at_wsl(
    run: &dyn Fn(&Path, &[&str], RunOptions) -> Ran,
    env: &dyn Fn(&str) -> Option<OsString>,
    on_windows: bool,
) -> WslLook {
    if !on_windows {
        return WslLook::default();
    }
    let read = run(
        &system_program("reg.exe", env),
        &["query", LXSS, "/s"],
        RunOptions {
            timeout: WITHIN,
            environment: None,
        },
    );
    if read.code != Some(0) {
        return WslLook::default();
    }
    let distros = distros_in(&wsl_text(&read.stdout));
    if distros.is_empty() {
        return WslLook {
            installed: true,
            distros: Vec::new(),
        };
    }
    let listed = run(
        &wsl_program(env),
        &["--list", "--running", "--quiet"],
        RunOptions {
            timeout: WITHIN,
            environment: Some(wsl_environment(env)),
        },
    );
    let known: Vec<&str> = distros.iter().map(|one| one.name.as_str()).collect();
    let running = if listed.code == Some(0) {
        running_in(&listed.stdout, &known)
    } else {
        Vec::new()
    };
    WslLook {
        installed: true,
        distros: distros
            .into_iter()
            .map(|one| WslDistro {
                running: running.contains(&one.name),
                name: one.name,
                version: one.version,
                default: one.default,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// `reg query <Lxss> /s`, as reg.exe prints it: Ubuntu the default on WSL 2, Debian stopped, an old Ubuntu on WSL 1,
    /// Docker's own, and one being installed.
    fn reg() -> String {
        let key = LXSS.replace("HKCU", "HKEY_CURRENT_USER");
        [
            String::new(),
            key.clone(),
            "    DefaultDistribution    REG_SZ    {7a1b2c3d-0000-4000-8000-000000000001}".into(),
            "    DefaultVersion    REG_DWORD    0x2".into(),
            String::new(),
            format!("{key}\\{{3f9e0000-0000-4000-8000-000000000002}}"),
            "    State    REG_DWORD    0x1".into(),
            "    DistributionName    REG_SZ    Debian".into(),
            "    Version    REG_DWORD    0x2".into(),
            "    BasePath    REG_SZ    C:\\Users\\maya\\AppData\\Local\\Packages\\Debian\\LocalState".into(),
            String::new(),
            format!("{key}\\{{7A1B2C3D-0000-4000-8000-000000000001}}"),
            "    State    REG_DWORD    0x1".into(),
            "    DistributionName    REG_SZ    Ubuntu".into(),
            "    Version    REG_DWORD    0x2".into(),
            String::new(),
            format!("{key}\\{{11110000-0000-4000-8000-000000000003}}"),
            "    State    REG_DWORD    0x1".into(),
            "    DistributionName    REG_SZ    Ubuntu-20.04".into(),
            "    Version    REG_DWORD    0x1".into(),
            String::new(),
            format!("{key}\\{{22220000-0000-4000-8000-000000000004}}"),
            "    State    REG_DWORD    0x1".into(),
            "    DistributionName    REG_SZ    docker-desktop".into(),
            "    Version    REG_DWORD    0x2".into(),
            String::new(),
            format!("{key}\\{{33330000-0000-4000-8000-000000000005}}"),
            "    State    REG_DWORD    0x3".into(),
            "    DistributionName    REG_SZ    kali-linux".into(),
            String::new(),
        ]
        .join("\r\n")
    }

    fn installed(name: &str, version: u8, default: bool) -> Installed {
        Installed {
            name: name.to_owned(),
            version,
            default,
        }
    }

    #[test]
    fn reads_wsls_distros_from_the_registry_the_default_first_each_by_its_own_version_tools_own_left_out()
     {
        assert_eq!(
            distros_in(&reg()),
            [
                installed("Ubuntu", 2, true),
                installed("Debian", 2, false),
                installed("Ubuntu-20.04", 1, false),
            ]
        );
        assert!(is_tool_distro("docker-desktop-data"));
        assert!(is_tool_distro("rancher-desktop"));
        assert!(!is_tool_distro("Ubuntu"));
        // A distro without its own version is on WSL's default: 1, where the PC was set to it.
        let old = reg()
            .replace(
                "DefaultVersion    REG_DWORD    0x2",
                "DefaultVersion    REG_DWORD    0x1",
            )
            .replace(
                "    DistributionName    REG_SZ    Debian\r\n    Version    REG_DWORD    0x2",
                "    DistributionName    REG_SZ    Debian",
            );
        let debian = distros_in(&old)
            .into_iter()
            .find(|one| one.name == "Debian")
            .unwrap();
        assert_eq!(debian.version, 1);
        // Nothing under the key: WSL with no distro yet.
        let key = LXSS.replace("HKCU", "HKEY_CURRENT_USER");
        assert_eq!(distros_in(&format!("\r\n{key}\r\n")), []);
    }

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn reads_which_distros_run_in_either_encoding_and_nothing_from_what_wsl_says_where_none_do() {
        let known = ["Ubuntu", "Debian"];
        assert_eq!(running_in(b"Ubuntu\r\n", &known), ["Ubuntu"]);
        // An older WSL prints UTF-16, with a byte-order mark.
        assert_eq!(
            running_in(&utf16("\u{feff}Ubuntu\r\nDebian\r\n"), &known),
            ["Ubuntu", "Debian"]
        );
        assert_eq!(
            running_in(b"There are no running distributions.\r\n", &known),
            Vec::<String>::new()
        );
    }

    fn env(name: &str) -> Option<OsString> {
        (name == "SystemRoot").then(|| OsString::from("C:\\Windows"))
    }

    fn said(code: i32, stdout: &str, stderr: &str) -> Ran {
        Ran {
            code: Some(code),
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    #[test]
    fn looks_at_wsl_only_on_windows_through_reg_and_wsl_and_takes_a_read_that_fails_as_wsl_not_there()
     {
        type Call = (String, Vec<String>, Option<OsString>);
        let calls: RefCell<Vec<Call>> = RefCell::default();
        let run = |program: &Path, args: &[&str], options: RunOptions| {
            let program = program.to_string_lossy().into_owned();
            calls.borrow_mut().push((
                program.clone(),
                args.iter().map(|arg| (*arg).to_owned()).collect(),
                options
                    .environment
                    .and_then(|environment| environment.get("WSL_UTF8").cloned()),
            ));
            if program.ends_with("reg.exe") {
                said(0, &reg(), "")
            } else {
                said(0, "Ubuntu\r\n", "")
            }
        };
        assert_eq!(look_at_wsl(&run, &env, false), WslLook::default());
        assert!(calls.borrow().is_empty());

        let look = look_at_wsl(&run, &env, true);
        let distro = |name: &str, version, default, running| WslDistro {
            name: name.to_owned(),
            version,
            default,
            running,
        };
        assert_eq!(
            look,
            WslLook {
                installed: true,
                distros: vec![
                    distro("Ubuntu", 2, true, true),
                    distro("Debian", 2, false, false),
                    distro("Ubuntu-20.04", 1, false, false),
                ],
            }
        );
        let calls = calls.into_inner();
        assert_eq!(calls[0].0, "C:\\Windows\\System32\\reg.exe");
        assert_eq!(calls[0].1, ["query", LXSS, "/s"]);
        // wsl.exe asked only which run, told to speak UTF-8: never for its list, which would offer to install WSL.
        assert_eq!(calls[1].0, "C:\\Windows\\System32\\wsl.exe");
        assert_eq!(calls[1].1, ["--list", "--running", "--quiet"]);
        assert_eq!(calls[1].2, Some(OsString::from("1")));

        let none = |_: &Path, _: &[&str], _: RunOptions| {
            said(
                1,
                "",
                "ERROR: The system was unable to find the specified registry key or value.",
            )
        };
        assert_eq!(look_at_wsl(&none, &env, true), WslLook::default());
        // A distro list, and wsl.exe failing to say which run: they're all said as stopped, not as missing.
        let quiet = |program: &Path, _: &[&str], _: RunOptions| {
            if program.to_string_lossy().ends_with("reg.exe") {
                said(0, &reg(), "")
            } else {
                said(1, "", "Wsl/E_UNEXPECTED")
            }
        };
        let look = look_at_wsl(&quiet, &env, true);
        assert_eq!(look.distros.len(), 3);
        assert!(look.distros.iter().all(|one| !one.running));
    }
}
