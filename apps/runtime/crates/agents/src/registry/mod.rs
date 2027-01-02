//! The registry of agents. Each is an entry, not a code path: what an entry says is data, written from the TypeScript's
//! own (`registry.json`, never by hand), and what it works out is a way of its own by name (`ways`). The runtime asks an
//! `Agent`, never which one it is.
//!
//! An `Agent` is its entry with what it stands on here: the computer, the adapters that ship with Althar, whether a
//! sandbox starts, and, once `located`, which copy of its program its commands run.

mod catalog;
mod claude;
mod command;
mod config_env;
mod entry;
mod held_skills;
mod own_tools;
mod sandbox;
mod secrets;
mod session;
mod shell_folder;
mod sign_in;
mod ways;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use althar_kit::machine::spawner::Spawner;
use serde::Deserialize;
use serde_json::Value;

pub use catalog::{AcpConnection, Catalog, Launch, Manifest, NotRegistry, Profile};
pub use command::{Adapters, LaunchSpec, NoLaunch, OutOnDevice, Said, StartsIn};
pub use entry::*;
pub use sandbox::Sandbox;
pub use secrets::Secrets;
pub use session::{
    Contained, HeldSkill, Reads, Role, SandboxHold, SessionOptions, StartingAt, UpFront,
};
pub use shell_folder::ShellFolder;
pub use sign_in::Provider;
pub(crate) use sign_in::open_code_pays;

use crate::failures::session_log::codex_log_said;
use crate::paths::join;
use crate::programs::installs::{self, Located};
use crate::programs::{bundled, installs::in_a_terminal, packages};
use crate::system::{Computer, Variables};

/// The registry, written by `packages/provider-adapters/tests/vectors/registryData.test.ts`.
const DATA: &str = include_str!("registry.json");

/// The key in a permission answer's `_meta` that carries why Althar refused, for an agent that reads it
/// (`PermissionMeanings::reason_in_band`).
pub const REFUSAL_META: &str = "althar/refusal";

/// The registry's text, as read.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Data {
    agents: Vec<entry::Placed>,
    catalog: Catalog,
    secrets: Secrets,
    plain_strategy: Strategy,
    refusal_meta: String,
    bwrap_try: Vec<String>,
}

/// What every agent stands on here.
#[derive(Debug)]
struct Here {
    computer: Computer,
    adapters: Adapters,
    secrets: Secrets,
    sandbox: Sandbox,
    bwrap_try: Vec<String>,
}

/// Finds the copy of an agent's program its commands run: looked up each time, so a copy downloaded while Althar runs is
/// used at once.
pub type Find = Arc<dyn Fn() -> Option<Located> + Send + Sync>;

/// An agent: its entry, with what it stands on here.
#[derive(Clone)]
pub struct Agent {
    entry: Arc<Entry>,
    here: Arc<Here>,
    find: Option<Find>,
    expects: Option<Arc<str>>,
}

impl std::fmt::Debug for Agent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Agent").field(&self.entry.id).finish()
    }
}

impl std::ops::Deref for Agent {
    type Target = Entry;

    fn deref(&self) -> &Entry {
        &self.entry
    }
}

/// The agents Althar runs, those a person may connect, and what they stand on.
#[derive(Debug)]
pub struct Registry {
    agents: Vec<Agent>,
    catalog: Catalog,
    plain: Strategy,
    here: Arc<Here>,
}

impl Registry {
    /// The registry on this computer, with a sandbox not yet tried. An error is a fault of the build: the data is its
    /// own, and a test reads it for every system.
    pub fn new(computer: Computer, adapters: Adapters) -> Result<Self, serde_json::Error> {
        Self::with_sandbox(computer, adapters, Sandbox::default())
    }

    /// The same, where whether a sandbox starts is known.
    pub fn with_sandbox(
        computer: Computer,
        adapters: Adapters,
        sandbox: Sandbox,
    ) -> Result<Self, serde_json::Error> {
        let data: Data = serde_json::from_str(DATA)?;
        debug_assert_eq!(data.refusal_meta, REFUSAL_META);
        let place = computer.place();
        let here = Arc::new(Here {
            computer,
            adapters,
            secrets: data.secrets,
            sandbox,
            bwrap_try: data.bwrap_try,
        });
        let agents = data
            .agents
            .iter()
            .map(|placed| {
                Ok(Agent {
                    entry: Arc::new(placed.at(place)?),
                    here: here.clone(),
                    find: None,
                    expects: None,
                })
            })
            .collect::<Result<_, serde_json::Error>>()?;
        Ok(Self {
            agents,
            catalog: data.catalog,
            plain: data.plain_strategy,
            here,
        })
    }

    /// What bubblewrap is asked to do where only trying says whether it starts.
    pub fn bwrap_try(&self) -> &[String] {
        &self.here.bwrap_try
    }

    /// Every agent, in the order the person sees them.
    pub fn agents(&self) -> &[Agent] {
        &self.agents
    }

    /// The agent of an id the record keeps.
    pub fn get(&self, id: &str) -> Option<&Agent> {
        self.agents.iter().find(|agent| agent.id == id)
    }

    /// The agents a person may connect themselves.
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// Where keys and sign-ins are kept, which no agent reads.
    pub fn secrets(&self) -> &Secrets {
        &self.here.secrets
    }

    /// A strategy with none of the ways an agent may have, for an id the registry hasn't.
    pub fn plain_strategy(&self) -> &Strategy {
        &self.plain
    }

    /// An agent of an entry made elsewhere: one the person connected (`Entry::connected`), or a test's.
    pub fn agent(&self, entry: Entry) -> Agent {
        Agent {
            entry: Arc::new(entry),
            here: self.here.clone(),
            find: None,
            expects: None,
        }
    }

    /// The agent the person connected.
    pub fn connected(&self, connection: &AcpConnection) -> Agent {
        let profile = self.catalog.profile(connection.registry_id.as_deref());
        self.agent(Entry::connected(connection, profile, self.plain.clone()))
    }
}

/// A folder the data says, from the environment and the home folder.
fn placed(folder: &entry::Folder, computer: &Computer, env: &Variables, home: &str) -> String {
    let system = computer.system;
    let set = folder.variable.as_deref().and_then(|name| env.get(name));
    let set = set.filter(|value| !value.is_empty() || folder.empty == Some(true));
    if let (Some(value), Some(where_set)) = (set, &folder.set) {
        return match where_set.strip_prefix("<value>/") {
            Some(under) => join(system, &[value, under]),
            None => value.to_owned(),
        };
    }
    match folder.otherwise.strip_prefix('~') {
        Some("") => home.to_owned(),
        Some(under) => join(system, &[home, under]),
        None => folder.otherwise.clone(),
    }
}

impl Home {
    /// Its usual folder: where the variable says, else its own under the home folder.
    pub fn usual(&self, computer: &Computer, env: &Variables, home: &str) -> String {
        placed(&self.usual, computer, env, home)
    }

    /// Which of these names in the usual folder aren't the account's own, and are linked into a home Althar makes.
    pub fn shared<'a>(&self, names: &[&'a str]) -> Vec<&'a str> {
        let has = |list: &[String], name: &str| list.iter().any(|one| one == name);
        names
            .iter()
            .copied()
            .filter(|name| match &self.shared {
                entry::Shared::Only(only) => has(only, name),
                entry::Shared::AllBut(left) => !has(left, name),
            })
            .collect()
    }
}

impl Strategy {
    /// Whether what the person sends now is said in the turn it is at (`AgentSession::steer`).
    pub fn steers(&self) -> bool {
        self.steers == Some(true)
    }

    /// Whether its own channel is read on a timer only while the account works.
    pub fn usage_while_working(&self) -> bool {
        self.usage_while_working == Some(true)
    }

    /// Whether what it shares of its usual folder is other programs' data.
    pub fn shares_others(&self) -> bool {
        self.shares_others == Some(true)
    }

    /// Whether it keeps a log of its sessions, read for a cause on this computer.
    pub fn has_session_log(&self) -> bool {
        self.session_log.is_some()
    }

    /// What its own log says of a session since a turn began (in ms), read for a cause on this computer, from the
    /// environment an account's sessions run with: its own home where they are pointed at one, else the usual one. Empty
    /// where there is none. It reads the disk.
    pub fn session_log(
        &self,
        computer: &Computer,
        env: &Variables,
        session: &str,
        since: i64,
    ) -> String {
        match self.session_log {
            None => String::new(),
            Some(ways::SessionLog::Codex) => {
                let home = env
                    .get("CODEX_HOME")
                    .or_else(|| computer.env.get("CODEX_HOME"))
                    .map_or_else(|| Path::new(&computer.home).join(".codex"), PathBuf::from);
                codex_log_said(&home, session, since)
            }
        }
    }

    /// Where switchers people use keep its accounts, each in a folder of its own: read by name only.
    pub fn switchers(&self, computer: &Computer, env: &Variables, home: &str) -> Vec<Switcher> {
        let said = self.switchers.as_deref().unwrap_or_default();
        said.iter()
            .map(|one| Switcher {
                tool: one.tool.clone(),
                within: placed(&one.within, computer, env, home),
                prefix: one.prefix.clone(),
                not: one.not.clone(),
            })
            .collect()
    }
}

impl Agent {
    /// The same agent with every command it runs pointed at where its program is, and what the person runs to sign in
    /// naming the same copy.
    #[must_use]
    pub fn located(&self, find: Find) -> Self {
        Self {
            find: Some(find),
            ..self.clone()
        }
    }

    /// The same agent, started only at this version: the one an agent the person connected passed its check at.
    #[must_use]
    pub fn expecting(&self, version: &str) -> Self {
        Self {
            expects: Some(version.into()),
            ..self.clone()
        }
    }

    /// The version it is started at alone, where it is held to one.
    pub fn expected_version(&self) -> Option<&str> {
        self.expects.as_deref()
    }

    /// Its entry.
    pub fn entry(&self) -> &Entry {
        &self.entry
    }

    /// The computer it is on.
    pub fn computer(&self) -> &Computer {
        &self.here.computer
    }

    /// The Node the adapters that ship with Althar run on.
    pub fn node(&self) -> &str {
        self.here.adapters.node()
    }

    /// The version of the adapter that ships with Althar for it, from its package; none for an agent that needs none, or where
    /// it can't be read (`adapterOf`, apps/desktop/src/main/report/facts.ts).
    pub fn adapter_version(&self) -> Option<String> {
        let folder = packages::package_from(self.packages(), bundled::adapter_of(&self.id)?)?;
        Some(packages::said(&packages::manifest(&folder)?, "version")?.to_owned())
    }

    fn run(&self, said: &Said) -> Result<LaunchSpec, NoLaunch> {
        let spec = said.at(&self.here.adapters)?;
        Ok(match (&self.entry.cli, &self.find) {
            (Some(cli), Some(find)) => installs::pointed(spec, cli, find(), &self.here.computer),
            _ => spec,
        })
    }

    fn may_run(&self, said: Option<&Said>) -> Result<Option<LaunchSpec>, NoLaunch> {
        said.map(|said| self.run(said)).transpose()
    }

    /// The command that starts it.
    pub fn launch(&self) -> Result<LaunchSpec, NoLaunch> {
        match &self.entry.launch {
            Some(said) => self.run(said),
            None => Err(NoLaunch::Inside(self.entry.name.clone())),
        }
    }

    /// What prints its own version.
    pub fn version(&self) -> Result<Option<LaunchSpec>, NoLaunch> {
        self.may_run(self.entry.version.as_ref())
    }

    /// What prints a plan's limits as JSON, run in an account's home.
    pub fn usage_limits(&self) -> Result<Option<LaunchSpec>, NoLaunch> {
        self.may_run(self.entry.usage_limits.as_ref())
    }

    /// Its own control channel for plan usage.
    pub fn usage_channel(&self) -> Result<Option<LaunchSpec>, NoLaunch> {
        self.may_run(self.entry.usage.as_ref().map(|usage| &usage.run))
    }

    /// What says whether it is signed in.
    pub fn sign_in_status(&self) -> Result<Option<LaunchSpec>, NoLaunch> {
        self.may_run(self.sign_in.status.as_ref())
    }

    /// What says it on an older version, run only where that rejected `sign_in_status`'s flags.
    pub fn sign_in_status_fallback(&self) -> Result<Option<LaunchSpec>, NoLaunch> {
        self.may_run(self.sign_in.status_fallback.as_ref())
    }

    /// What lists its sign-ins one by one.
    pub fn credentials(&self) -> Result<Option<LaunchSpec>, NoLaunch> {
        self.may_run(self.sign_in.credentials.as_ref())
    }

    /// What signs it in without a terminal.
    pub fn sign_in_in_app(&self) -> Result<Option<LaunchSpec>, NoLaunch> {
        let in_app = self.sign_in.in_app.as_ref();
        self.may_run(in_app.and_then(|in_app| in_app.run.as_ref()))
    }

    /// Its own sign-out.
    pub fn sign_out(&self) -> Result<Option<LaunchSpec>, NoLaunch> {
        self.may_run(self.sign_in.logout.as_ref().map(|logout| &logout.run))
    }

    /// What the person runs in a terminal to sign in, naming the copy its commands run.
    pub fn login(&self) -> String {
        let login = &self.sign_in.login;
        let named = self.entry.cli.as_ref().and_then(|cli| {
            let rest = login.strip_prefix(&cli.name)?;
            rest.starts_with(' ').then_some(rest)
        });
        let found = self.find.as_ref().and_then(|find| find());
        match (named, found) {
            (Some(rest), Some(found)) => {
                format!("{}{rest}", in_a_terminal(&found, &self.here.computer))
            }
            _ => login.clone(),
        }
    }

    /// Where Althar's own packages are, which its adapters are found from.
    fn packages(&self) -> &Path {
        self.here.adapters.packages()
    }

    /// The copy of its program that ships with Althar: none where this platform has none.
    pub fn bundled(&self) -> Option<PathBuf> {
        let computer = &self.here.computer;
        match self.entry.cli.as_ref()?.bundled? {
            ways::Bundled::ClaudeCode => bundled::bundled_claude(computer, self.packages()),
            ways::Bundled::Codex => bundled::bundled_codex(computer, self.packages()),
        }
    }

    /// Whether a copy of the person's own, at this path, is one its adapter can drive: any, for an agent that speaks ACP
    /// itself.
    pub fn fits(&self, path: &str) -> bool {
        let fits = self.entry.cli.as_ref().and_then(|cli| cli.fits);
        let path = Path::new(path);
        match fits {
            None => true,
            Some(ways::Fits::ClaudeFits) => {
                bundled::claude_fits(&self.here.computer, self.packages(), path)
            }
            Some(ways::Fits::CodexFits) => bundled::codex_fits(self.packages(), path),
        }
    }

    /// Whether its adapter drives only some versions of the person's own (`fits`).
    pub fn is_particular(&self) -> bool {
        self.entry
            .cli
            .as_ref()
            .is_some_and(|cli| cli.fits.is_some())
    }

    /// Why the program Althar brings for it can't run beside its adapter, said before it is spawned: `env`, the launch's
    /// environment, may name the person's own to drive instead.
    pub fn program_problem(&self, env: &Variables) -> Option<String> {
        let computer = &self.here.computer;
        match self.entry.program? {
            ways::Program::ClaudeCode if env.get("CLAUDE_CODE_EXECUTABLE").is_some() => None,
            ways::Program::ClaudeCode => bundled::claude_problem(computer, self.packages()),
            // In a Flatpak its adapter drives the bridge, which runs only the copy it is told: told none, there is none.
            ways::Program::Codex if computer.flatpak().is_some() => {
                let told = env.get("ALTHAR_CODEX_PROGRAM").is_some();
                (!told).then(|| "Codex's own program for this computer is missing.".to_owned())
            }
            ways::Program::Codex if env.get("CODEX_PATH").is_some() => None,
            ways::Program::Codex => bundled::codex_problem(computer, self.packages()),
        }
    }

    /// Whether the agent's own sandbox is known to start here: no, where it isn't known yet, so nothing is held by one
    /// not known to start and every command meets Althar's rules.
    fn sandbox_starts(&self) -> bool {
        let known = self.here.sandbox.known(&self.here.computer);
        known.unwrap_or(false)
    }

    fn claude(&self) -> claude::Claude<'_> {
        claude::Claude {
            computer: &self.here.computer,
            secrets: &self.here.secrets,
            starts: self.sandbox_starts(),
        }
    }

    /// Whether `session_meta` holds a contained reader to a sandbox it never runs a command outside of.
    pub fn contains(&self) -> bool {
        match self.entry.contains {
            None => false,
            Some(ways::Contains::ClaudeSandboxStarts) => self.sandbox_starts(),
        }
    }

    /// Whether its sessions have nothing to wait for before `holds` and `session_meta` are asked. Where they do, `ready`
    /// finds it out.
    pub fn is_ready(&self) -> bool {
        match self.entry.ready {
            None => true,
            Some(ways::Ready::ClaudeCode) => self.here.sandbox.known(&self.here.computer).is_some(),
        }
    }

    /// Finds out what its sessions wait for, once a launch: the app asks as its runtime starts, so it is usually in long
    /// before.
    pub async fn ready(&self, spawner: &dyn Spawner) {
        match self.entry.ready {
            None => {}
            Some(ways::Ready::ClaudeCode) => {
                let here = &self.here;
                let probe = here.sandbox.probe(&here.computer, &here.bwrap_try, spawner);
                probe.await;
            }
        }
    }

    /// What goes in `_meta` on `session/new`, to keep the agent asking whatever its settings say: nothing for one that
    /// takes none.
    pub fn session_meta(&self, role: Role, options: &SessionOptions) -> Option<Value> {
        Some(match self.entry.session_meta.as_ref()? {
            ways::Said::Always { always } => always.clone(),
            ways::Said::Way(ways::SessionMeta::ClaudeCode) => {
                self.claude().session_meta(role, options)
            }
        })
    }

    /// Whether a session's shell commands run in a sandbox Althar can rely on: nothing where the rules read every
    /// command.
    pub fn holds(&self, role: Role, options: &SessionOptions) -> Option<SandboxHold> {
        match self.entry.holds? {
            ways::Holds::ClaudeHolds => self.claude().holds(role, options),
        }
    }

    /// Whether its session settings take what a lead's sandbox lets through from the start.
    pub fn up_front(&self) -> bool {
        self.entry.up_front == Some(true)
    }

    /// Whether it says how it is held as the lead of a review of someone else's pull request.
    pub fn reviews(&self) -> bool {
        self.entry.reviewing.is_some()
    }

    /// Where a session's shell is, from its agent's own record: `home`, the account's folder; `cwd`, where the session
    /// started. None where the agent keeps none.
    pub fn shell_folder(&self, home: &str, cwd: &str, session_id: &str) -> Option<ShellFolder> {
        match self.entry.shell_folder? {
            ways::ShellFolder::ClaudeShellFolder => {
                Some(ShellFolder::of_claude(home, cwd, session_id))
            }
        }
    }

    fn launched_env(&self) -> Variables {
        entry::env_of(self.entry.launch.as_ref())
    }

    /// What its environment adds, as it starts somewhere, to keep the person's own MCP servers out of its sessions.
    pub fn without_own_tools(&self, at: &StartingAt) -> Variables {
        let system = self.here.computer.system;
        let launched = self.launched_env();
        let made = match self.entry.without_own_tools {
            None => Vec::new(),
            Some(ways::WithoutOwnTools::CodexWithoutOwnTools) => own_tools::codex(system, at),
            Some(ways::WithoutOwnTools::Opencode) => {
                let open_code = config_env::OpenCode {
                    launched: &launched,
                };
                let base = open_code.base_at(system, &at.home, at.in_sandbox);
                own_tools::open_code(system, base, at)
            }
        };
        made.into_iter().collect()
    }

    /// What its environment adds, over `own`, as the lead of a review of someone else's pull request, so that nothing of
    /// the repository's own config, hooks or plugins loads.
    pub fn reviewing_env(&self, own: &Variables) -> Variables {
        let launched = self.launched_env();
        match self.entry.reviewing.as_ref().and_then(|one| one.env) {
            None => Variables::none(),
            Some(ways::ReviewingEnv::CodexReviewing) => config_env::codex_reviewing(own),
            Some(ways::ReviewingEnv::OpenCodeReviewing) => config_env::OpenCode {
                launched: &launched,
            }
            .reviewing(own),
        }
    }

    /// What a session's process is given, over `own`, after its own tools are taken away and a review's lead is held.
    pub fn session_env(&self, own: &Variables, options: &SessionOptions) -> Variables {
        let launched = self.launched_env();
        match self.entry.session_env {
            None => Variables::none(),
            Some(ways::SessionEnv::Codex) => {
                config_env::codex_session(self.here.computer.system, own, options)
            }
            Some(ways::SessionEnv::Opencode) => config_env::OpenCode {
                launched: &launched,
            }
            .session(own, options),
        }
    }

    /// What its environment adds, over `own`, so a session finds the folder of skills chosen for it: nothing for an agent
    /// told of it another way.
    pub fn skills_env(&self, folder: &str, own: &Variables) -> Variables {
        let launched = self.launched_env();
        match self.entry.skills.as_ref().map(|skills| &skills.via) {
            Some(SkillsVia::Env {
                env: ways::SkillsEnv::CopilotDirect,
            }) => Variables::from_iter([("ALTHAR_NATIVE_SKILLS", folder)]),
            Some(SkillsVia::Env {
                env: ways::SkillsEnv::Opencode,
            }) => config_env::OpenCode {
                launched: &launched,
            }
            .skills(folder, own),
            _ => Variables::none(),
        }
    }

    /// Whether it doesn't say what skills it could see, so the folders it reads are read instead.
    pub fn has_skill_folders(&self) -> bool {
        self.entry.skill_folders.is_some()
    }

    /// Where it finds skills, for an agent that doesn't say what it could see: the folders it reads, as it reads them.
    pub fn skill_folders(&self, at: &StartingAt) -> Vec<String> {
        let system = self.here.computer.system;
        match self.entry.skill_folders {
            None => Vec::new(),
            Some(ways::SkillFolders::Opencode) => {
                let usual = join(system, &[&at.home, ".config"]);
                let config = at.env.said("XDG_CONFIG_HOME").unwrap_or(&usual);
                let own = at.env.said("OPENCODE_CONFIG_DIR");
                let mut folders: Vec<String> = own
                    .into_iter()
                    .flat_map(|own| ["skills", "skill"].map(|name| join(system, &[own, name])))
                    .collect();
                if at.in_sandbox {
                    folders.push(config_env::persons_open_code_skills(system, &at.home));
                }
                folders.extend(
                    ["skills", "skill"].map(|name| join(system, &[config, "opencode", name])),
                );
                folders.extend(
                    [".claude", ".agents"].map(|name| join(system, &[&at.home, name, "skills"])),
                );
                let project = own_tools::up_to_repository(system, &at.cwd);
                folders.extend(project.iter().flat_map(|folder| {
                    [
                        [".opencode", "skills"],
                        [".opencode", "skill"],
                        [".claude", "skills"],
                        [".agents", "skills"],
                    ]
                    .map(|[own, name]| join(system, &[folder, own, name]))
                }));
                folders
            }
        }
    }

    /// Where the person keeps the skills it loads, for an agent that says what it could see: read before a session has
    /// said it.
    pub fn skills_kept_in(&self, at: &StartingAt) -> Vec<String> {
        let system = self.here.computer.system;
        let Some(way) = self.entry.skills_kept_in else {
            return Vec::new();
        };
        // Where its own variable says, else under the home folder.
        let kept = |variable: &str, own: &str| match at.env.get(variable) {
            Some(set) if !set.is_empty() => join(system, &[set, "skills"]),
            _ => join(system, &[&at.home, own, "skills"]),
        };
        let (own, mut folders) = match way {
            ways::SkillsKeptIn::ClaudeCode => {
                (".claude", vec![kept("CLAUDE_CONFIG_DIR", ".claude")])
            }
            ways::SkillsKeptIn::Codex => (
                ".agents",
                vec![
                    join(system, &[&at.home, ".agents", "skills"]),
                    kept("CODEX_HOME", ".codex"),
                ],
            ),
        };
        let project = own_tools::up_to_repository(system, &at.cwd);
        folders.extend(
            project
                .iter()
                .map(|folder| join(system, &[folder, own, "skills"])),
        );
        folders
    }
}
