//! The shell a terminal starts, as an editor's terminal would: which, with what environment, and what of it is told by name
//! (`shellOf`, `envOf`, `isShell`, packages/runtime/src/workspace/launches/terminals.ts).

use althar_agents::system::Variables;
use althar_kit::js::patterns;
use althar_rules::system::Platform;

patterns! {
    /// What Althar's own processes are told that a shell of the person's shouldn't be.
    OWN = new(r"^(ELECTRON_|ALTHAR_|VSCODE_|CHROME_)|^(NODE_OPTIONS|NODE_CHANNEL_FD|ORIGINAL_XDG_CURRENT_DESKTOP)$");
    EXE = any_case(r"\.exe$");
}

/// A shell to start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonsShell {
    pub file: String,
    pub args: &'static [&'static str],
}

/// The person's shell, as their system starts it: a login shell, so it has their `PATH`, as an editor's terminal does.
pub fn shell_of(
    platform: Platform,
    env: &Variables,
    exists: impl Fn(&str) -> bool,
) -> PersonsShell {
    if platform == Platform::Windows {
        return PersonsShell {
            file: "powershell.exe".to_owned(),
            args: &["-NoLogo"],
        };
    }
    let own = env.said("SHELL").filter(|own| exists(own));
    let file = own.unwrap_or_else(|| match platform {
        Platform::MacOs => "/bin/zsh",
        _ if exists("/bin/bash") => "/bin/bash",
        _ => "/bin/sh",
    });
    PersonsShell {
        file: file.to_owned(),
        args: &["-l"],
    }
}

/// The shell's environment: Althar's, less what is Althar's own, saying what kind of terminal it is.
pub fn env_of(env: &Variables, platform: Platform) -> Variables {
    let theirs = env.iter().filter(|(name, _)| !OWN.test(name));
    let mut told: Variables = theirs.collect();
    told.set("TERM", "xterm-256color");
    told.set("COLORTERM", "truecolor");
    told.set("TERM_PROGRAM", "Althar");
    let version = env.get("npm_package_version").unwrap_or("1");
    told.set("TERM_PROGRAM_VERSION", version);
    // An app started from the Dock has no language, and a shell with none prints anything past ASCII wrongly.
    if platform != Platform::Windows && told.said("LANG").is_none() {
        told.set("LANG", "en_US.UTF-8");
    }
    told
}

/// A program's name, however the system gives it: by its path (as Linux does), a login shell's with its dash, Windows' with
/// .exe.
pub fn name_of(program: &str) -> String {
    let undashed = |name: &str| name.strip_prefix('-').unwrap_or(name).to_owned();
    let path = undashed(program);
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default();
    EXE.without_first(&undashed(name))
}

/// Whether what runs in front is the shell itself, by its name.
pub fn is_shell(front: &str, shell: &str) -> bool {
    let now = name_of(front);
    now.is_empty() || now == name_of(shell)
}
