//! WSL's distros on this PC, as the window offers them for a workspace, as Electron's `wsl/distros.ts` reads them: from
//! where WSL keeps them for this Windows user (the registry's Lxss key), never by asking wsl.exe for its list, which
//! offers to install WSL where it isn't and starts nothing it shouldn't. Which are running comes from wsl.exe, which says
//! so without starting any.
//!
//! The port to run Windows programs is [`RunWindows`], a function given in, so a test fakes reg.exe and wsl.exe;
//! [`native_run`] is the one the shell gives, over `run_program`, blocking on the thread that asks. "Windows" and the
//! environment are given in as well, as the TS's `platform` and `env`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use althar_client::elsewhere::model::{WslDistro, WslLook};
use althar_contract::transport::wsl::{is_distro, wsl_environment, wsl_program, wsl_text};
use regex::Regex;

use crate::workspaces::run::{Cancel, Ran, RunOptions, run_program};

/// Where WSL keeps this Windows user's distros: one key under it each, and the default's id beside them.
pub const LXSS: &str = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss";

/// How one Windows program is run: what the TS passes as options.
pub struct WindowsRun<'a> {
    pub cancel: &'a Cancel,
    pub timeout: Duration,
    pub environment: Option<HashMap<String, String>>,
}

/// Runs a Windows program by its path: wsl.exe and reg.exe here.
pub type RunWindows<'a> = &'a dyn Fn(&str, &[String], &WindowsRun<'_>) -> Ran;

/// The port the shell gives: the program run to its end, on this thread.
pub fn native_run(program: &str, args: &[String], run: &WindowsRun<'_>) -> Ran {
    let mut options = RunOptions::new(run.cancel.clone(), run.timeout);
    options.environment = run.environment.clone();
    run_program(Path::new(program), args, options)
}

/// A distro read from the registry, before it's known whether it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    pub version: u8,
    pub default: bool,
}

/// Distros a tool keeps for itself, as Docker Desktop, Rancher Desktop and Podman do: never a person's to work in.
pub fn is_tool_distro(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["docker-desktop", "rancher-desktop", "podman-"]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

fn value_line() -> &'static Regex {
    static LINE: OnceLock<Regex> = OnceLock::new();
    LINE.get_or_init(|| Regex::new(r"^\s+(\S+)\s+REG_\w+\s+(.*)$").expect("a fixed pattern"))
}

/// JavaScript's `parseInt` as the TS reads a registry number: hex after 0x, else decimal; `Some(None)` is NaN.
fn number(value: Option<&String>) -> Option<Option<i64>> {
    let value = value?;
    let (digits, radix) = match value.strip_prefix("0x") {
        Some(hex) => (hex, 16),
        None => (value.as_str(), 10),
    };
    let sign_free = digits.trim_start();
    let end = sign_free
        .char_indices()
        .find(|(_, c)| !c.is_digit(radix))
        .map_or(sign_free.len(), |(at, _)| at);
    Some(i64::from_str_radix(&sign_free[..end], radix).ok())
}

/// The distros `reg query <Lxss> /s` lists: each installed one (State 1) by its name, its WSL version (its own, else the
/// default's, else 2) and whether it's the default. Tools' own are left out, and the default comes first.
pub fn distros_in(text: &str) -> Vec<Installed> {
    let mut keys: Vec<(String, HashMap<String, String>)> = Vec::new();
    for raw in text.split('\n') {
        let line = raw.trim_end();
        if line.len() >= 5 && line[..5].eq_ignore_ascii_case("HKEY_") {
            let name = line
                .trim_end_matches(['\\', '/'])
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or("")
                .to_lowercase();
            match keys.iter_mut().find(|(one, _)| *one == name) {
                Some(found) => found.1 = HashMap::new(),
                None => keys.push((name, HashMap::new())),
            }
            continue;
        }
        if let (Some(found), Some((_, values))) = (value_line().captures(line), keys.last_mut()) {
            values.insert(found[1].to_lowercase(), found[2].trim().to_owned());
        }
    }
    let root = keys.iter().find(|(id, _)| id == "lxss").map(|(_, v)| v);
    let get = |name: &str| root.and_then(|values| values.get(name));
    let fallback = if number(get("defaultversion")) == Some(Some(1)) {
        1
    } else {
        2
    };
    let default_id = get("defaultdistribution").map(|id| id.to_lowercase());
    let mut distros = Vec::new();
    for (id, values) in &keys {
        let Some(name) = values.get("distributionname") else {
            continue;
        };
        if id == "lxss" || !is_distro(name) || is_tool_distro(name) {
            continue;
        }
        if let Some(state) = number(values.get("state"))
            && state != Some(1)
        {
            continue;
        }
        let version = match number(values.get("version")) {
            Some(Some(1)) => 1,
            Some(Some(2)) => 2,
            _ => fallback,
        };
        distros.push(Installed {
            name: name.clone(),
            version,
            default: Some(id) == default_id.as_ref(),
        });
    }
    distros.sort_by_key(|one| !one.default);
    distros
}

/// The running distros `wsl --list --running --quiet` names, of those known, in the order it said them: whatever else it
/// says (none are running) isn't one.
pub fn running_in(output: &[u8], known: &[String]) -> Vec<String> {
    let mut running: Vec<String> = Vec::new();
    for line in wsl_text(output).split('\n') {
        let line = line.trim();
        if known.iter().any(|one| one == line) && !running.iter().any(|one| one == line) {
            running.push(line.to_owned());
        }
    }
    running
}

/// WSL as it is on this PC: installed where its key is there; its distros, and which run. Nothing where this isn't
/// Windows. A read that fails is WSL as not there, so the window offers to install it rather than an error.
pub fn look_at_wsl(
    run: RunWindows<'_>,
    cancel: &Cancel,
    env: &HashMap<String, String>,
    windows: bool,
) -> WslLook {
    let none = WslLook {
        installed: false,
        distros: Vec::new(),
    };
    if !windows {
        return none;
    }
    let system = althar_contract::transport::ssh::named(env, "SystemRoot")
        .map_or("C:\\Windows", String::as_str)
        .trim_end_matches(['\\', '/']);
    let read = run(
        &format!("{system}\\System32\\reg.exe"),
        &["query".to_owned(), LXSS.to_owned(), "/s".to_owned()],
        &WindowsRun {
            cancel,
            timeout: Duration::from_secs(10),
            environment: None,
        },
    );
    if read.code != Some(0) {
        return none;
    }
    let distros = distros_in(&read.stdout);
    if distros.is_empty() {
        return WslLook {
            installed: true,
            distros: Vec::new(),
        };
    }
    let listed = run(
        &wsl_program(None, env).to_string_lossy(),
        &[
            "--list".to_owned(),
            "--running".to_owned(),
            "--quiet".to_owned(),
        ],
        &WindowsRun {
            cancel,
            timeout: Duration::from_secs(10),
            environment: Some(wsl_environment(env)),
        },
    );
    let known: Vec<String> = distros.iter().map(|one| one.name.clone()).collect();
    let running = if listed.code == Some(0) {
        running_in(listed.stdout.as_bytes(), &known)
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
