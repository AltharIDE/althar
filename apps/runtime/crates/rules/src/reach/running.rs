//! How a repository runs, worked out from what is in it until a command is kept for it
//! (packages/runtime/src/kit/machine/runCommand.ts; ADR-023): its package.json's dev script, else its start or serve
//! script, run with the package manager its lockfile names, installing first where it has packages and none are installed
//! yet; else a Procfile's web process; else a Makefile's dev, run or serve target. Nothing, where none of these says.

use crate::js::{self, pattern::patterns};
use crate::json::{Json, Object};
use crate::system::{Machine, Platform};

use super::scripts::Repository;

patterns! {
    /// A Procfile's web process.
    WEB = by_lines(r"^web:\s*(.+)");
}

/// The scripts a package.json runs by, the first it has.
const SCRIPTS: [&str; 3] = ["dev", "start", "serve"];
/// The same of a Makefile's targets.
const TARGETS: [&str; 3] = ["dev", "run", "serve"];

/// How a repository runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunCommand {
    /// What runs it: `bun run dev`.
    pub command: String,
    /// What makes a fresh copy ready first; none for nothing.
    pub setup: Option<String>,
}

/// Installs only where nothing is installed yet, in this system's shell.
fn unless_installed(install: &str, platform: Platform) -> String {
    match platform {
        Platform::Windows => format!("if not exist node_modules {install}"),
        _ => format!("test -d node_modules || {install}"),
    }
}

impl Repository<'_> {
    fn package_command(&self, platform: Platform) -> Option<RunCommand> {
        let manifest = self.manifest_in(self.folder)?;
        let scripts = manifest.get("scripts").and_then(Json::object);
        let is_script = |name: &&&str| {
            let script = scripts.and_then(|scripts: &Object| scripts.get(name));
            script.and_then(Json::text).is_some()
        };
        let script = SCRIPTS.iter().find(is_script)?;
        Some(RunCommand {
            command: format!("{} run {script}", self.manager().unwrap_or("npm")),
            setup: self.setup(platform),
        })
    }

    /// What makes a fresh copy ready before a run: its install, only where nothing is installed yet.
    fn setup(&self, platform: Platform) -> Option<String> {
        self.install()
            .map(|install| unless_installed(install, platform))
    }

    fn text_of(&self, file: &str) -> Option<String> {
        self.disk.read(&self.paths.join(&[self.folder, file]))
    }

    /// A Procfile's web process, as Heroku and Foreman run it.
    fn procfile_command(&self) -> Option<RunCommand> {
        let text = self.text_of("Procfile")?;
        let [_, web] = WEB.exec::<2>(&text)?;
        let web = js::trim(web?);
        (!web.is_empty()).then(|| RunCommand {
            command: web.to_owned(),
            setup: None,
        })
    }

    fn makefile_command(&self) -> Option<RunCommand> {
        let text = self.text_of("Makefile")?;
        let is_target = |name: &&&str| {
            let mut lines = text.split(['\n', '\r', '\u{2028}', '\u{2029}']);
            lines.any(|line| {
                line.strip_prefix(**name)
                    .is_some_and(|rest| rest.starts_with(':'))
            })
        };
        let target = TARGETS.iter().find(is_target)?;
        Some(RunCommand {
            command: format!("make {target}"),
            setup: None,
        })
    }
}

/// How the repository in `folder` runs, as what is in it says; `root` is its repository's root, where that is above it. It
/// waits on the disk.
pub fn run_command_in(
    folder: &str,
    root: &str,
    platform: Platform,
    machine: &Machine,
) -> Option<RunCommand> {
    let system = machine.system(None, None);
    let repository = Repository {
        folder,
        root,
        paths: &system.paths,
        disk: machine.disk.as_ref(),
    };
    (repository.package_command(platform))
        .or_else(|| repository.procfile_command())
        .or_else(|| repository.makefile_command())
}

/// What makes a fresh copy ready before a run, as what is in it says: its install, only where nothing is installed yet. None
/// for nothing. It waits on the disk.
pub fn setup_in(folder: &str, root: &str, platform: Platform, machine: &Machine) -> Option<String> {
    let system = machine.system(None, None);
    let repository = Repository {
        folder,
        root,
        paths: &system.paths,
        disk: machine.disk.as_ref(),
    };
    repository.setup(platform)
}
