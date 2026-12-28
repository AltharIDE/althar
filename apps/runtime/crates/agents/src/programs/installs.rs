//! Finding an agent's command, on a Mac, Windows or Linux: every copy is the agent's own program, run as itself. The
//! person's own install always wins: on the PATH, or where the usual installers put one, since an app opened from the
//! Finder or the Start menu doesn't get the PATH a terminal has. Where they have none, the copy that ships with Althar
//! stands in, then one Althar downloaded at their asking, each by its full path.

use std::sync::Arc;

use althar_kit::js::patterns;

use crate::paths::{dirname, is_absolute, join};
use crate::registry::{Cli, LaunchSpec, OutOnDevice};
use crate::system::{Computer, System, Variables};

patterns! {
    PLAIN = new(r"^[\w./-]+$");
    PLAIN_ON_WINDOWS = new(r"^[\w./:\\-]+$");
}

/// Where installers put commands, outside a GUI app's PATH, on each system.
pub fn usual_dirs(computer: &Computer) -> Vec<String> {
    let system = computer.system;
    let home = |parts: &[&str]| {
        let mut all = vec![computer.home.as_str()];
        all.extend(parts);
        join(system, &all)
    };
    let own = [
        home(&[".local", "bin"]),
        home(&[".opencode", "bin"]),
        home(&[".grok", "bin"]),
        home(&[".kimi-code", "bin"]),
        home(&[".bun", "bin"]),
    ];
    let mut dirs = Vec::new();
    match system {
        System::Windows => {
            dirs.extend(own);
            dirs.push(home(&["scoop", "shims"]));
            dirs.extend(
                computer
                    .env
                    .get("APPDATA")
                    .map(|data| join(system, &[data, "npm"])),
            );
        }
        System::MacOs | System::Linux => {
            let brew = if system == System::MacOs {
                "/opt/homebrew/bin"
            } else {
                "/home/linuxbrew/.linuxbrew/bin"
            };
            dirs.extend([brew.to_owned(), "/usr/local/bin".to_owned()]);
            dirs.extend(own);
        }
    }
    dirs
}

/// The names a command goes by: on Windows with each of PATHEXT's endings. A `.cmd` or `.bat` only runs through a shell,
/// so it counts only where the caller runs commands through one (`scripts`).
pub fn names_of(command: &str, system: System, env: &Variables, scripts: bool) -> Vec<String> {
    if system != System::Windows {
        return vec![command.to_owned()];
    }
    env.get("PATHEXT")
        .unwrap_or(".COM;.EXE;.BAT;.CMD")
        .split(';')
        .map(str::to_lowercase)
        .filter(|ending| !ending.is_empty() && (scripts || ending == ".exe" || ending == ".com"))
        .map(|ending| format!("{command}{ending}"))
        .collect()
}

/// A program's file name on a system: `opencode.exe` on Windows.
pub fn program_name(command: &str, system: System) -> String {
    match system {
        System::Windows => format!("{command}.exe"),
        System::MacOs | System::Linux => command.to_owned(),
    }
}

/// Whether this process may run a file.
#[cfg(unix)]
pub fn is_executable(path: &str) -> bool {
    rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
}

/// Whether a file is there: Windows has no permission to run one.
#[cfg(windows)]
pub fn is_executable(path: &str) -> bool {
    std::path::Path::new(path).exists()
}

/// Whose a copy is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Whose {
    /// The person's own.
    Theirs,
    /// The one that ships with Althar.
    Bundled,
    /// The one Althar downloaded.
    Althar,
}

/// How a copy out on the device is run from here: given the spec that names it.
pub type RunOut = Arc<dyn Fn(&LaunchSpec) -> OutOnDevice + Send + Sync>;

/// A copy of a command, found.
#[derive(Clone)]
pub struct Located {
    /// The command as a spec should run it: its bare name where it is on the PATH (outside Windows), else its full path.
    pub command: String,
    /// Whose it is.
    pub whose: Whose,
    /// Where this copy isn't here but out on the device (a Flatpak's host): how it is run there.
    pub out: Option<RunOut>,
}

impl std::fmt::Debug for Located {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Located")
            .field("command", &self.command)
            .field("whose", &self.whose)
            .field("out", &self.out.is_some())
            .finish()
    }
}

/// The copies of a command Althar has.
#[derive(Clone, Copy, Debug, Default)]
pub struct Copies<'a> {
    /// The one that ships with it.
    pub bundled: Option<&'a str>,
    /// The one it downloaded.
    pub kept: Option<&'a str>,
}

/// What finding a command asks.
pub struct Looking<'a> {
    /// The computer: its system, its PATH and the person's home folder.
    pub computer: &'a Computer,
    /// The usual places, where not this computer's own.
    pub dirs: Option<&'a [String]>,
    /// Whether a file may be run.
    pub is_executable: &'a dyn Fn(&str) -> bool,
    /// Whether a copy of the person's, at this path, is one Althar can run.
    pub fits: &'a dyn Fn(&str) -> bool,
    /// On Windows, a `.cmd` or `.bat` counts too: for a caller that runs it through a shell.
    pub scripts: bool,
}

/// Where a command is: the person's, on the PATH or in a usual place, where it fits; else the copy that ships with
/// Althar; else the one it downloaded. On Windows always by its full path.
pub fn locate(command: &str, copies: Copies<'_>, looking: &Looking<'_>) -> Option<Located> {
    let system = looking.computer.system;
    let env = &looking.computer.env;
    let names = names_of(command, system, env, looking.scripts);
    let in_dirs = |dirs: &mut dyn Iterator<Item = &str>| {
        dirs.filter(|dir| !dir.is_empty())
            .flat_map(|dir| names.iter().map(move |name| join(system, &[dir, name])))
            .find(|path| (looking.is_executable)(path) && (looking.fits)(path))
    };
    let found = |command: String, whose: Whose| {
        Some(Located {
            command,
            whose,
            out: None,
        })
    };
    let path = env.get("PATH").or_else(|| env.get("Path"));
    let between = if system == System::Windows { ';' } else { ':' };
    if let Some(on_path) = in_dirs(&mut path.unwrap_or_default().split(between)) {
        let named = match system {
            System::Windows => on_path,
            System::MacOs | System::Linux => command.to_owned(),
        };
        return found(named, Whose::Theirs);
    }
    let usual = usual_dirs(looking.computer);
    let dirs = looking.dirs.unwrap_or(&usual);
    if let Some(usual) = in_dirs(&mut dirs.iter().map(String::as_str)) {
        return found(usual, Whose::Theirs);
    }
    [
        (copies.bundled, Whose::Bundled),
        (copies.kept, Whose::Althar),
    ]
    .into_iter()
    .find_map(|(copy, whose)| {
        let path = copy.filter(|path| (looking.is_executable)(path))?;
        found(path.to_owned(), whose)
    })
}

/// A path as a shell reads it as one word: single quotes on a Mac and Linux, double quotes on Windows.
pub fn quoted(path: &str, system: System) -> String {
    match system {
        System::Windows if PLAIN_ON_WINDOWS.test(path) => path.to_owned(),
        System::Windows => format!("\"{path}\""),
        // A backslash is only a separator on Windows; elsewhere the shell would read it as an escape.
        _ if PLAIN.test(path) => path.to_owned(),
        _ => format!("'{}'", path.replace('\'', "'\\''")),
    }
}

/// How a person's own terminal runs a copy: its path, where this system can reach it. One that lives inside a Flatpak's
/// sandbox is reached through the installed app, by the id the sandbox names.
pub(crate) fn in_a_terminal(found: &Located, computer: &Computer) -> String {
    let quoted = |text: &str| quoted(text, computer.system);
    match computer.flatpak().filter(|id| !id.is_empty()) {
        Some(id) if found.whose == Whose::Bundled => {
            format!(
                "flatpak run --command={} {}",
                quoted(&found.command),
                quoted(id)
            )
        }
        _ => quoted(&found.command),
    }
}

/// An agent's command pointed at where its program is. An adapter that drives the program rather than being it is told by
/// its variable which copy to drive, unless that is the one beside it, or one out on the device it can't reach.
pub(crate) fn pointed(
    mut spec: LaunchSpec,
    cli: &Cli,
    found: Option<Located>,
    computer: &Computer,
) -> LaunchSpec {
    let Some(found) = found else {
        return spec;
    };
    if spec.command != cli.name {
        let reached = found.out.is_none() || cli.drives_out_there == Some(true);
        if let Some(variable) = &cli.driven_by
            && found.whose != Whose::Bundled
            && reached
        {
            spec.env.set(variable, found.command);
        }
        return spec;
    }
    // An npm-installed Node script found off the PATH finds the Node beside it, as it would in the terminal that
    // installed it.
    let system = computer.system;
    let script = cli.node == Some(true) && found.whose == Whose::Theirs;
    if script && is_absolute(system, &found.command) {
        let between = if system == System::Windows { ";" } else { ":" };
        let path: Vec<String> = [
            Some(dirname(system, &found.command)),
            computer.env.said("PATH").map(str::to_owned),
        ]
        .into_iter()
        .flatten()
        .collect();
        spec.env.set("PATH", path.join(between));
    }
    spec.command = found.command;
    if let Some(out) = found.out {
        spec.on_device = Some(out(&spec));
    }
    spec
}
