//! A run's own process, as Althar starts it for the person (packages/runtime/src/workspace/launches/runProcess.ts, and what
//! of packages/runtime/src/kit/machine/machine.ts it is told): the shell line it runs, the environment it gets, how it
//! ended in words, and the packages of the copy of the default branch it runs in.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use althar_agents::registry::LaunchSpec;
use althar_git::{Git, GitFailed};
use althar_kit::js::patterns;
use althar_record::json::sha256_hex;
use althar_rules::reach::{RunCommand, run_command_in, setup_in};
use althar_rules::system::{Machine, Platform};

use crate::projects::on_disk;

/// The variable that says whose work a process is.
pub const WORK: &str = "ALTHAR_WORK";
/// The exact run or agent session that started a process.
pub const RUN: &str = "ALTHAR_RUN";
/// The variable Docker Compose names a stack by, its containers, networks and volumes after it.
pub const COMPOSE: &str = "COMPOSE_PROJECT_NAME";

/// What a run gets of Althar's environment beyond what every child does: what a desktop app it opens, such as an Electron
/// app, needs of the person's session on Linux, the display it opens its window on, the X server's key and the session's
/// bus. macOS and Windows need nothing more: a window opens there from what every child has alone.
const RUN_INHERITS: [&str; 4] = [
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
];

patterns! {
    /// What Compose doesn't take in a stack's name.
    ODD = new(r"[^a-z0-9_-]+");
    /// What it doesn't take at its start.
    ODD_START = new(r"^[^a-z0-9]+");
}

/// A run's work as `ALTHAR_WORK` says it: a task's, or a project's, of its default branch.
pub fn work_of(project_id: &str, task_id: Option<&str>) -> String {
    match task_id {
        Some(task_id) => format!("task:{task_id}"),
        None => format!("run:{project_id}"),
    }
}

/// The stack name a task's folder gives what starts in it (`<project>-<task>`, as the folder is `<root>/<project>/<task>`):
/// its own, so tasks' stacks of the same repository never take each other's containers, nor the person's from their own
/// checkout, which Compose names after the repository's folder. As Compose takes it: lower case, letters, digits, dashes
/// and underscores, from a letter or a digit; none where the folder names none.
pub fn compose_of(task_folder: &str) -> Option<String> {
    let parts: Vec<&str> = (task_folder.split(['\\', '/']))
        .filter(|part| !part.is_empty())
        .collect();
    let last = parts.get(parts.len().saturating_sub(2)..)?;
    let named = ODD.replace_all(&last.join("-").to_lowercase(), "-");
    let named = ODD_START.without_first(&named);
    (!named.is_empty()).then_some(named)
}

/// How a run's line is started: by the system's shell, with what it is told beside what it inherits.
pub fn run_spec(
    line: &str,
    env: impl IntoIterator<Item = (&'static str, String)>,
    platform: Platform,
) -> LaunchSpec {
    let mut spec = if platform == Platform::Windows {
        // The line as it is: cmd.exe takes off the outer quotes (/s).
        let quoted = format!("\"{line}\"");
        let args = ["/d", "/s", "/c", &quoted];
        LaunchSpec {
            verbatim: true,
            ..LaunchSpec::new("cmd.exe", args)
        }
    } else {
        LaunchSpec::new("/bin/sh", ["-c", line])
    };
    for (name, value) in env {
        spec.env.set(name, value);
    }
    spec.inherit_env = RUN_INHERITS.map(str::to_owned).to_vec();
    spec
}

/// How a run is started, whole: its setup first, where it has one.
pub fn line_of(run: &RunCommand) -> String {
    match &run.setup {
        Some(setup) => format!("({setup}) && {}", run.command),
        None => run.command.clone(),
    }
}

/// How a repository runs, as it is kept for it: its command, and what makes a fresh copy ready.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeptFor<'a> {
    pub command: Option<&'a str>,
    pub setup: Option<&'a str>,
}

/// How a repository runs in a folder and is made ready: what is kept for it, and, for what isn't, what is in the folder
/// says. It waits on the disk.
pub fn run_of(
    kept: KeptFor<'_>,
    folder: &str,
    root: &str,
    machine: &Machine,
) -> Option<RunCommand> {
    let command = match kept.command {
        Some(command) => command.to_owned(),
        None => run_command_in(folder, root, machine.platform, machine)?.command,
    };
    Some(ready_first(&command, kept.setup, folder, root, machine))
}

/// A command run once its repository is made ready: by the setup kept for it, else its own install. It waits on the disk.
pub fn ready_first(
    command: &str,
    setup: Option<&str>,
    folder: &str,
    root: &str,
    machine: &Machine,
) -> RunCommand {
    let setup = setup.map(str::to_owned);
    RunCommand {
        command: command.to_owned(),
        setup: setup.or_else(|| setup_in(folder, root, machine.platform, machine)),
    }
}

/// Signals a process gets for its own fault, rather than from someone stopping it.
const CRASHES: [&str; 7] = [
    "SIGSEGV", "SIGBUS", "SIGILL", "SIGFPE", "SIGABRT", "SIGTRAP", "SIGSYS",
];

/// The numbers the shell a run runs in gives signals: Linux's, or, elsewhere off Windows, the BSDs' and macOS's.
const SIGNALS: [(i64, &str); 12] = [
    (1, "SIGHUP"),
    (2, "SIGINT"),
    (3, "SIGQUIT"),
    (4, "SIGILL"),
    (5, "SIGTRAP"),
    (6, "SIGABRT"),
    (8, "SIGFPE"),
    (9, "SIGKILL"),
    (11, "SIGSEGV"),
    (13, "SIGPIPE"),
    (14, "SIGALRM"),
    (15, "SIGTERM"),
];
const LINUX: [(i64, &str); 4] = [
    (7, "SIGBUS"),
    (10, "SIGUSR1"),
    (12, "SIGUSR2"),
    (31, "SIGSYS"),
];
const BSD: [(i64, &str); 4] = [
    (10, "SIGBUS"),
    (12, "SIGSYS"),
    (30, "SIGUSR1"),
    (31, "SIGUSR2"),
];

fn signal_named(number: i64, platform: Platform) -> Option<&'static str> {
    let own = if platform == Platform::Linux {
        &LINUX
    } else {
        &BSD
    };
    let mut all = SIGNALS.iter().chain(own);
    all.find(|(value, _)| *value == number)
        .map(|(_, name)| *name)
}

fn killed_by(signal: &str) -> String {
    let crashed = if CRASHES.contains(&signal) {
        ", so it crashed"
    } else {
        ""
    };
    format!("killed by {signal}{crashed}")
}

/// How a run ended by itself, in words after "ended at once": the signal that killed it, its exit code, and, where the shell
/// running it says a signal as 128 and its number, or Windows a fault as an NTSTATUS code, which it was.
pub fn ended_how(code: Option<i64>, signal: Option<&str>, platform: Platform) -> String {
    if let Some(signal) = signal {
        return format!(", {}", killed_by(signal));
    }
    let Some(code) = code else {
        return String::new();
    };
    let windows = platform == Platform::Windows;
    if windows && code >= 0xc000_0000 {
        return format!(", with exit code 0x{code:X}, so it crashed");
    }
    let mut said = format!(", with exit code {code}");
    let signal = (!windows && code > 128).then(|| signal_named(code - 128, platform));
    if let Some(signal) = signal.flatten() {
        let _ = write!(said, ": {}", killed_by(signal));
    }
    said
}

/// The lockfiles a copy installs its packages from.
const LOCKFILES: [&str; 5] = [
    "bun.lock",
    "bun.lockb",
    "pnpm-lock.yaml",
    "yarn.lock",
    "package-lock.json",
];

/// Where a copy notes which lockfiles the packages in it are installed from: beside it, as git's cleaning leaves it alone.
fn installed_note(copy: &Path) -> PathBuf {
    let mut named = copy.as_os_str().to_owned();
    named.push(".installed");
    named.into()
}

/// Makes the packages in a copy of the default branch, freshened just now, those of its lockfiles: where they changed since
/// its packages were installed, or Althar never noted it, all git ignores in it goes, its packages first, so the setup a run
/// does first, which installs only where nothing is installed, installs them again. Without it, a copy installed once runs
/// every later default branch on its first packages: a dependency added since is missing, and so is a package whose own
/// install never ran, as Electron's binary.
///
/// What it removes is only in the copy, Althar's own: git asks which repository the folder is, and `copy` holds a git folder
/// of its own, made as it was freshened.
pub async fn installed_as_locked(git: &Git, copy: &Path) -> Result<(), GitFailed> {
    let mut args: Vec<String> = ["ls-files", "--stage", "--"].map(str::to_owned).to_vec();
    for name in LOCKFILES {
        args.extend([name.to_owned(), format!("**/{name}")]);
    }
    let locks = git.git(copy, args).await?;
    let digest = sha256_hex(&locks);
    let note = installed_note(copy);
    let (at, now) = (note.clone(), digest.clone());
    let noted = on_disk(move || std::fs::read_to_string(at).is_ok_and(|noted| noted == now)).await;
    if noted.unwrap_or(false) {
        return Ok(());
    }
    git.git(copy, ["clean", "-fdqX"]).await?;
    // Unnoted, it is only cleaned again next time.
    if let Ok(Err(error)) = on_disk(move || std::fs::write(note, digest)).await {
        tracing::warn!(%error, "Could not note what a run’s copy is installed from");
    }
    Ok(())
}
