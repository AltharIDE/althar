//! The person's agents' own commands, as sync writes through them and a check asks them (`commandEnv`, `runIn` and
//! `commandsAt`, packages/runtime/src/agents/tools/agentTools.ts): in the home and the places their settings were read
//! from, the copy the agent's sessions run.

use std::sync::Arc;
use std::time::Duration;

use althar_agents::paths::join;
use althar_agents::programs::installs::{Located, Whose};
use althar_agents::registry::{Agent, Registry};
use althar_agents::servers::SyncedAgent;
use althar_agents::servers::keepers::{Keeps, ServerKeeper, keeper_of};
use althar_agents::system::{Computer, System, Variables};
use althar_kit::machine::spawner::{Command, Ended, Spawner};
use futures_util::future::BoxFuture;

use crate::agents::installs::Installs;

/// How a command of an agent's went: its exit code and what it said.
#[derive(Clone, PartialEq, Eq)]
pub struct Said {
    pub code: i64,
    pub output: String,
}

impl Said {
    /// One that failed with these words.
    pub fn failed(output: String) -> Self {
        Self { code: 1, output }
    }
}

/// What runs the agents' own commands.
pub trait Runs: Send + Sync + 'static {
    /// Runs one, by its program's name, to its end.
    fn run(&self, program: &'static str, args: Vec<String>) -> BoxFuture<'_, Said>;
}

/// The variables that move where an agent keeps its settings: a command sync runs sees only those its settings were read
/// by.
const PLACES: [&str; 5] = [
    "CODEX_HOME",
    "XDG_CONFIG_HOME",
    "CLAUDE_CONFIG_DIR",
    "OPENCODE_CONFIG",
    "OPENCODE_CONFIG_DIR",
];

/// Where the person's agents' commands are, beside the PATH Althar was started with, which an app opened from the Dock
/// lacks.
fn agent_path(system: System, home: &str, path: Option<&str>) -> String {
    let own = [
        &[".local", "bin"] as &[&str],
        &[".opencode", "bin"],
        &[".bun", "bin"],
        &[".npm-global", "bin"],
    ];
    let own = own.map(|parts| join(system, &[&[home], parts].concat()));
    let between = if system == System::Windows { ";" } else { ":" };
    path.filter(|path| !path.is_empty())
        .into_iter()
        .chain(own.iter().map(String::as_str))
        .chain(["/opt/homebrew/bin", "/usr/local/bin"])
        .collect::<Vec<_>>()
        .join(between)
}

/// The environment an agent's command runs in, as sync writes through it: the same home and the same places its settings
/// were read from (`theirs`), so a write lands in the file that was read, never one an inherited `CODEX_HOME` or another
/// home names.
pub fn command_env(theirs: &Computer, inherited: &Variables) -> Variables {
    let (home, places) = (theirs.home.as_str(), &theirs.env);
    let mut env = inherited.clone();
    for place in PLACES {
        match places.get(place) {
            Some(value) => env.set(place, value),
            None => env.remove(place),
        }
    }
    env.set("HOME", home);
    // Windows' name for it, which is what a program there goes by.
    if inherited.get("USERPROFILE").is_some() {
        env.set("USERPROFILE", home);
    }
    // Codex's home where its settings were read: the configured one, else the home's own.
    let codex = match places.said("CODEX_HOME") {
        Some(codex) => codex.to_owned(),
        None => join(theirs.system, &[home, ".codex"]),
    };
    env.set("CODEX_HOME", codex);
    let path = places.get("PATH").or_else(|| inherited.get("PATH"));
    env.set("PATH", agent_path(theirs.system, home, path));
    env
}

/// The agents' own commands, on this computer.
pub(super) struct Commands {
    /// As the agents' settings are read on it.
    pub theirs: Arc<Computer>,
    /// The environment Althar runs in.
    pub inherited: Arc<Computer>,
    pub registry: Arc<Registry>,
    pub installs: Installs,
    pub spawner: Arc<dyn Spawner>,
}

/// How one of the agents whose servers these are keeps them, by its own command.
fn keeper(program: &str) -> Option<&'static ServerKeeper> {
    let mut keepers = SyncedAgent::ALL.map(keeper_of).into_iter();
    keepers.find(|keeper| keeper.program == program)
}

impl Commands {
    fn agent(&self, program: &str) -> Option<&Agent> {
        self.registry.get(keeper(program)?.agent)
    }

    /// Where one of the agents' own commands is, as its sessions find it, out on the device too: the person's install,
    /// else the copy Althar downloaded or ships; none where it is nowhere, or no agent's.
    fn located(&self, program: &str) -> Option<Located> {
        self.installs.locate(self.agent(program)?)
    }

    /// Where a setup check asks one of the agents' own commands: the copy its sessions run. That is the one found, but
    /// where it is out on the device and what its sessions drive doesn't run a copy out there: they run the one beside
    /// their adapter, which ships with Althar, and so does the check, where there is one.
    pub fn sessions_copy(&self, program: &str) -> Option<Located> {
        let found = self.located(program)?;
        let agent = self.agent(program)?;
        let cli = agent.entry().cli.as_ref();
        let reached = cli.is_some_and(|cli| cli.drives_out_there == Some(true));
        match agent.bundled().filter(|_| found.out.is_some() && !reached) {
            Some(bundled) => Some(Located {
                command: bundled.to_string_lossy().into_owned(),
                whose: Whose::Bundled,
                out: None,
            }),
            None => Some(found),
        }
    }

    /// What they are run with.
    pub fn env(&self) -> Variables {
        command_env(&self.theirs, &self.inherited.env)
    }
}

/// How long a command has.
const WITHIN: Duration = Duration::from_secs(60);

/// How long one that ran out of time has to go, once it is stopped, for the last it said to be read.
const GOES_WITHIN: Duration = Duration::from_secs(2);

/// The most it may say, as Node's `execFile` has it.
const MOST: usize = 1024 * 1024;

impl Runs for Commands {
    /// Runs one as its sessions find it: a home may have Althar's copy of Claude Code or Codex, which is on no PATH, and
    /// its own command must still be the one that writes its settings. One out on a Flatpak's device, or nowhere, is run
    /// by its name, which says it isn't here.
    fn run(&self, program: &'static str, args: Vec<String>) -> BoxFuture<'_, Said> {
        Box::pin(async move {
            let found = self.located(program).filter(|found| found.out.is_none());
            let mut command = Command::new(found.map_or(program.to_owned(), |found| found.command));
            command = command.args(args);
            let env = self.env();
            let env = env.iter().map(|(name, value)| (name.into(), value.into()));
            command.env = env.collect();
            command.max = MOST;
            command.detached = true;
            command.first = true;
            // It may start each of the person's servers, or call them: out of the way of git, whose lanes are few.
            command.network = true;
            let (ended, late) = self.ended(command).await;
            let error = ended.as_ref().and_then(|ended| ended.error.as_ref());
            if error.is_some_and(|error| error.code.as_deref() == Some("ENOENT")) {
                // The agent's name where the command writes its servers.
                let writes =
                    keeper(program).filter(|one| matches!(one.keeps, Keeps::Command { .. }));
                let whose = writes.map_or(program, |keeper| keeper.name);
                return Said {
                    code: 127,
                    output: format!(
                        "Its `{program}` command isn’t on this computer, so {whose} wasn’t changed."
                    ),
                };
            }
            let Some(ended) = ended else {
                return Said::failed(String::new());
            };
            let code = ended
                .code
                .filter(|code| *code != 0 || !(late || ended.over));
            Said {
                code: code.unwrap_or(1),
                output: ended.stdout + &ended.stderr,
            }
        })
    }
}

impl Commands {
    /// A command's end, and whether its time was up first.
    async fn ended(&self, command: Command) -> (Option<Ended>, bool) {
        let mut started = self.spawner.start(command);
        started.begun().await;
        let stopper = started.stopper();
        let mut ended = std::pin::pin!(started.ended());
        match tokio::time::timeout(WITHIN, &mut ended).await {
            Ok(ended) => (Some(ended), false),
            Err(_) => {
                stopper.stop();
                let last = tokio::time::timeout(GOES_WITHIN, &mut ended).await;
                (last.ok(), true)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_home(env: &[(&str, &str)]) -> Computer {
        Computer {
            system: althar_agents::system::System::Linux,
            home: "/h".to_owned(),
            env: env.iter().copied().collect(),
            ..Computer::here()
        }
    }

    #[test]
    fn a_command_runs_where_its_settings_were_read_never_where_althar_inherited() {
        let inherited: Variables = [
            ("CODEX_HOME", "/elsewhere/codex"),
            ("XDG_CONFIG_HOME", "/elsewhere"),
            ("CLAUDE_CONFIG_DIR", "/elsewhere/claude"),
            ("HOME", "/other"),
            ("LANG", "C"),
        ]
        .into_iter()
        .collect();
        let env = command_env(&at_home(&[("PATH", "/bin")]), &inherited);
        assert_eq!(env.get("HOME"), Some("/h"));
        assert_eq!(env.get("CODEX_HOME"), Some("/h/.codex"));
        assert_eq!(env.get("XDG_CONFIG_HOME"), None);
        assert_eq!(env.get("CLAUDE_CONFIG_DIR"), None);
        assert_eq!(env.get("LANG"), Some("C"));
        assert_eq!(env.get("USERPROFILE"), None);
        let path: Vec<&str> = env.get("PATH").unwrap_or_default().split(':').collect();
        assert_eq!(path.first(), Some(&"/bin"));
        assert!(path.contains(&"/h/.local/bin"));
    }

    #[test]
    fn a_place_the_person_configured_is_kept() {
        let theirs = at_home(&[("CODEX_HOME", "/kept/codex")]);
        let inherited: Variables = [("USERPROFILE", "/other")].into_iter().collect();
        let env = command_env(&theirs, &inherited);
        assert_eq!(env.get("CODEX_HOME"), Some("/kept/codex"));
        assert_eq!(env.get("USERPROFILE"), Some("/h"));
        // No empty folder on the PATH where there was none: it would be the one a command starts in.
        assert!(!env.get("PATH").unwrap_or_default().starts_with(':'));
    }
}
