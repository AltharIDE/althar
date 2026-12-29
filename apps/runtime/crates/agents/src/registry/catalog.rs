//! The agents a person may connect themselves: those of the public ACP registry, which is read and never run, the ones
//! Althar has a profile of, and those it refuses. A connected agent gets no implicit permission grants, extra accounts or
//! the role of permission judge.

use std::collections::{BTreeMap, BTreeSet};

use althar_kit::js::{length, patterns};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use super::entry::*;
use super::ways;
use crate::json::Texts;
use crate::paths::basename;
use crate::system::{Computer, System, Variables};

patterns! {
    ENDING = any_case(r"\.(?:exe|cmd)$");
    DROID = new(r"^droid(?:@|==|$)");
    AUGGIE = new(r"^@augmentcode\/auggie(?:@|$)");
    DEVIN = new(r"^devin(?:@|==|$)");
    ID = new(r"^[a-z0-9][a-z0-9-]{0,99}$");
    VARIABLE = new(r"^[A-Za-z_][A-Za-z0-9_]*$");
    NPX_PACKAGE = new(r"^(@[a-z0-9._-]+\/)?[a-z0-9._-]+@[0-9][a-zA-Z0-9.+_-]*$");
    UVX_PACKAGE = new(r"^[a-zA-Z0-9._-]+(?:==|@)[0-9][a-zA-Z0-9.+_-]*$");
    EXECUTABLE = new(r"^[a-zA-Z0-9][a-zA-Z0-9._-]*$");
}

/// A connection chosen by the person. A command is a program and its arguments, never shell text; its environment may
/// hold a key, so it is said by its names alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcpConnection {
    /// Its id, `acp-…`.
    pub id: String,
    /// Its name.
    pub name: String,
    /// The program.
    pub command: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// What its environment is given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<Variables>,
    /// The mode it asks in.
    pub mode: Option<String>,
    /// The mode it only reads in.
    pub reader_mode: Option<String>,
    /// The id of its mode's option.
    pub mode_option: String,
    /// The id of its model's option.
    pub model_option: String,
    /// The id of its effort's option.
    pub effort_option: Option<String>,
    /// Options held at a value.
    pub held: Texts,
    /// The registry's id for it, where it came from there.
    pub registry_id: Option<String>,
    /// The version the registry had.
    pub registry_version: Option<String>,
}

/// A profile of an agent a person may connect: it seeds a connection's settings, and is no claim that the version
/// installed passed the contract.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    /// The registry's id for it.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its program.
    pub command: String,
    /// Its arguments.
    pub args: Vec<String>,
    /// What its environment is given.
    #[serde(default, skip_serializing_if = "Variables::is_empty")]
    pub env: Variables,
    /// The mode it asks in.
    pub mode: Option<String>,
    /// The mode it only reads in.
    pub reader_mode: Option<String>,
    /// The id of its mode's option, where that isn't `mode`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode_option: Option<String>,
    /// Its maker's page on it.
    pub guide: String,
}

/// What Althar knows of the agents a person may connect.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    /// Where the public registry is.
    pub url: String,
    /// Those refused, by the registry's id, each with why.
    pub blocked: BTreeMap<String, String>,
    /// The profiles.
    pub profiles: Vec<Profile>,
}

impl AcpConnection {
    /// It, where each part is as the contract has it (`AcpConnection`, packages/contracts/src/agents/agentCatalog.ts). What
    /// its environment names by no variable's name is left out, as the contract reads it.
    pub fn read(mut self) -> Option<Self> {
        let id = self.id.strip_prefix("acp-")?;
        let lower = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        let holds = (1..=100).contains(&id.len())
            && id.bytes().all(lower)
            && (1..=160).contains(&length(&self.name))
            && (1..=1000).contains(&length(&self.command))
            && self.args.len() <= 100
            && self.args.iter().all(|arg| length(arg) <= 4096);
        if !holds {
            return None;
        }
        self.env = self.env.map(|env| {
            let named = env.iter().filter(|(name, _)| VARIABLE.test(name));
            named.collect()
        });
        let long = |env: &Variables| env.iter().any(|(_, value)| length(value) > 4096);
        (!self.env.as_ref().is_some_and(long)).then_some(self)
    }
}

impl Catalog {
    /// The profile of the registry's id.
    pub fn profile(&self, registry_id: Option<&str>) -> Option<&Profile> {
        let id = registry_id?;
        self.profiles.iter().find(|one| one.id == id)
    }

    /// Why a connection is refused: nothing where it isn't. A generic check of how an agent behaves waives none of these.
    pub fn blocker(&self, connection: &AcpConnection) -> Option<&str> {
        let blocked = |id: &str| self.blocked.get(id).map(String::as_str);
        if let Some(why) = connection.registry_id.as_deref().and_then(blocked) {
            return Some(why);
        }
        let command = connection.command.replace('\\', "/");
        let name = basename(System::here(), &command);
        let executable = ENDING.without_first(name).to_lowercase();
        let named = match executable.as_str() {
            "droid" => "factory-droid",
            other => other,
        };
        if let Some(why) = blocked(named) {
            return Some(why);
        }
        if !matches!(executable.as_str(), "npx" | "bunx" | "uvx") {
            return None;
        }
        connection.args.iter().find_map(|argument| {
            if DROID.test(argument) {
                blocked("factory-droid")
            } else if AUGGIE.test(argument) {
                blocked("auggie")
            } else if DEVIN.test(argument) {
                blocked("devin")
            } else {
                None
            }
        })
    }
}

/// Why what the registry sent isn't read, or an agent of it can't be started.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotRegistry {
    /// It isn't of the registry's shape: where, and what of it.
    #[error("The agent registry isn't as expected: {0}")]
    Shape(String),
    /// Two agents of one id.
    #[error("The agent registry contains duplicate identifiers.")]
    Duplicate,
    /// A package that isn't at the version its agent is.
    #[error("The registry package must name its exact version.")]
    Version,
    /// An executable whose name isn't one.
    #[error("The registry executable is invalid.")]
    Executable,
}

/// A package the registry says runs an agent, or a program an agent already installed has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launch {
    /// The package, for `npx` and `uvx`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// The program, for an installed one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cmd: Option<String>,
    /// Its arguments.
    #[serde(default)]
    pub args: Vec<String>,
    /// What its environment is given.
    #[serde(default)]
    pub env: Variables,
}

/// How the registry says an agent is had.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Distribution {
    /// From npm.
    #[serde(default)]
    pub npx: Option<Launch>,
    /// From PyPI.
    #[serde(default)]
    pub uvx: Option<Launch>,
    /// As a program, by `os-cpu`.
    #[serde(default)]
    pub binary: Option<BTreeMap<String, Launch>>,
}

/// An agent of the registry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Its id.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its version.
    pub version: String,
    /// What it is.
    #[serde(default)]
    pub description: Option<String>,
    /// Its repository.
    #[serde(default)]
    pub repository: Option<String>,
    /// Its site.
    #[serde(default)]
    pub website: Option<String>,
    /// How it is had.
    pub distribution: Distribution,
}

impl Launch {
    fn holds(&self, named: Option<&String>, most: usize) -> bool {
        named.is_some_and(|name| (1..=most).contains(&length(name)))
            && self.args.len() <= 100
            && self.args.iter().all(|arg| length(arg) <= 4096)
            && self
                .env
                .iter()
                .all(|(name, value)| VARIABLE.test(name) && length(value) <= 4096)
    }
}

impl Manifest {
    /// What of it isn't as the registry says: nothing where all is.
    fn fault(&self) -> Option<&'static str> {
        let https = |address: &Option<String>| match address {
            Some(address) => Url::parse(address).is_ok_and(|url| url.scheme() == "https"),
            None => true,
        };
        let package = |launch: &Option<Launch>| match launch {
            Some(launch) => launch.holds(launch.package.as_ref(), 300),
            None => true,
        };
        let Distribution { npx, uvx, binary } = &self.distribution;
        let binaries = binary.iter().flat_map(BTreeMap::values);
        [
            (ID.test(&self.id), "id"),
            ((1..=160).contains(&length(&self.name)), "name"),
            ((1..=100).contains(&length(&self.version)), "version"),
            (
                self.description.as_deref().map_or(0, length) <= 5000,
                "description",
            ),
            (https(&self.repository), "repository"),
            (https(&self.website), "website"),
            (package(npx), "distribution.npx"),
            (package(uvx), "distribution.uvx"),
            (
                binaries
                    .into_iter()
                    .all(|one| one.holds(one.cmd.as_ref(), 500)),
                "distribution.binary",
            ),
        ]
        .into_iter()
        .find_map(|(holds, what)| (!holds).then_some(what))
    }

    /// What starts it on this computer: nothing where the registry has no build for it. A program is one already
    /// installed.
    pub fn command(&self, computer: &Computer) -> Result<Option<super::LaunchSpec>, NotRegistry> {
        let spec = |command: &str, first: Vec<String>, launch: &Launch| super::LaunchSpec {
            env: launch.env.clone(),
            ..super::LaunchSpec::new(command, first.into_iter().chain(launch.args.clone()))
        };
        let Distribution { npx, uvx, binary } = &self.distribution;
        let named = |launch: &Launch| launch.package.clone().unwrap_or_default();
        if let Some(launch) = npx {
            let package = named(launch);
            if !NPX_PACKAGE.test(&package) || !package.ends_with(&format!("@{}", self.version)) {
                return Err(NotRegistry::Version);
            }
            return Ok(Some(spec("npx", vec!["--yes".to_owned(), package], launch)));
        }
        if let Some(launch) = uvx {
            let package = named(launch);
            let versioned = ["==", "@"]
                .iter()
                .any(|between| package.ends_with(&format!("{between}{}", self.version)));
            if !UVX_PACKAGE.test(&package) || !versioned {
                return Err(NotRegistry::Version);
            }
            return Ok(Some(spec("uvx", vec![package], launch)));
        }
        let cpu = match computer.arch.as_str() {
            "arm64" => "aarch64",
            "x64" => "x86_64",
            other => other,
        };
        let os = match computer.system {
            System::Windows => "windows",
            other => other.name(),
        };
        let entry = binary
            .as_ref()
            .and_then(|all| all.get(&format!("{os}-{cpu}")));
        let Some(launch) = entry else {
            return Ok(None);
        };
        let cmd = launch.cmd.as_deref().unwrap_or_default().replace('\\', "/");
        let command = basename(System::here(), &cmd);
        if !EXECUTABLE.test(command) {
            return Err(NotRegistry::Executable);
        }
        Ok(Some(spec(command, Vec::new(), launch)))
    }

    /// The registry's agents, from what it sent: a list of them, or an object that holds one. Only metadata is read here:
    /// looking through the registry never installs or starts an agent.
    pub fn read(input: Value) -> Result<Vec<Self>, NotRegistry> {
        let all = match input {
            Value::Object(mut fields) => fields.shift_remove("agents").unwrap_or_default(),
            list => list,
        };
        let all: Vec<Self> =
            serde_json::from_value(all).map_err(|error| NotRegistry::Shape(error.to_string()))?;
        if all.len() > 1000 {
            return Err(NotRegistry::Shape("more than 1000 agents".to_owned()));
        }
        if let Some((one, what)) = all
            .iter()
            .find_map(|one| one.fault().map(|what| (one, what)))
        {
            return Err(NotRegistry::Shape(format!("{}'s {what}", one.id)));
        }
        let ids: BTreeSet<&str> = all.iter().map(|agent| agent.id.as_str()).collect();
        if ids.len() != all.len() {
            return Err(NotRegistry::Duplicate);
        }
        Ok(all)
    }
}

impl Entry {
    /// The entry of an agent the person connected.
    pub(super) fn connected(
        connection: &AcpConnection,
        profile: Option<&Profile>,
        strategy: Strategy,
    ) -> Self {
        let said = |text: &str| text.to_owned();
        Self {
            id: connection.id.clone(),
            native: None,
            name: connection.name.clone(),
            source: Source::UserInstalled,
            launch: Some(super::Said::of(
                &connection.command,
                &connection.args,
                &connection.env.clone().unwrap_or_default(),
            )),
            modes: Modes {
                ask: connection.mode.clone(),
                read_only: connection.reader_mode.clone(),
                reader: connection.reader_mode.clone(),
            },
            options: Options {
                mode: connection.mode_option.clone(),
                model: connection.model_option.clone(),
                effort: connection.effort_option.clone(),
                own_effort: None,
                held: Some(connection.held.clone()),
            },
            sign_in: SignIn {
                status: None,
                status_fallback: None,
                status_rejected: None,
                read: ways::Said::Always {
                    always: Value::Null,
                },
                paid_by: None,
                ends_at: None,
                providers: None,
                login: String::new(),
                login_before: None,
                credentials: None,
                in_app: None,
                logout: None,
            },
            usage: None,
            usage_limits: None,
            not_started: None,
            // Where a command of the person's keeps its credentials isn't known: a variable made up for it would isolate
            // nothing, and make no account.
            home: Home {
                managed: None,
                variable: said("ALTHAR_ACP_HOME"),
                usual: Folder {
                    variable: None,
                    set: None,
                    empty: None,
                    otherwise: said("~/.althar-acp"),
                },
                shared: Shared::Only(Vec::new()),
                accounts: Some(Accounts::One),
            },
            project_folders: Vec::new(),
            permissions: PermissionMeanings::default(),
            service: None,
            version: None,
            cli: Some(Cli {
                managed: None,
                name: connection.command.clone(),
                node: Some(true),
                bundled: None,
                driven_by: None,
                drives_out_there: None,
                download: None,
                fits: None,
                guide: profile.map(|profile| profile.guide.clone()),
            }),
            session_meta: None,
            own_helpers: OwnHelpers {
                off: false,
                how: said("Controlled by this agent’s own configuration"),
                kept: said("Reported over ACP where available"),
            },
            contains: None,
            untrusted_repositories: Some(false),
            up_front: None,
            skills: None,
            holds: None,
            ready: None,
            program: None,
            shell_folder: None,
            reviewing: None,
            permission_judge: None,
            without_own_tools: None,
            skill_folders: None,
            skills_kept_in: None,
            session_env: None,
            commands: Some(Commands::Althar),
            fails_in_text: None,
            known_gaps: vec![
                said("One existing sign-in; sign in with the agent’s own tools."),
                said("Althar-selected skills and permission judging are unavailable."),
            ],
            strategy,
        }
    }
}
