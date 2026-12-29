//! How a session, or what only asks an agent something, reaches it from a folder (`Agents.fromRegistry`,
//! packages/runtime/src/store/instance/config.ts): the command its entry says, with what its environment adds and keeps
//! out; or Althar's own loop, at the other end of two streams.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use althar_agents::connection::Transport;
use althar_agents::native::{NativeOptions, NativeProcesses, NativeProvider, Natives};
use althar_agents::registry::{Agent, LaunchSpec, NoLaunch, SessionOptions, StartingAt};
use althar_agents::system::{Computer, Variables};
use futures_util::future::BoxFuture;

/// Gives the model behind Althar's own agent for one of its accounts.
pub type NativeOf = Arc<dyn Fn(&str) -> Arc<dyn NativeProvider> + Send + Sync>;

/// Hears what an agent's process writes to stderr: the agent's id, the words, its process, and whether they are its last.
pub type AgentStderr = Arc<dyn Fn(&str, &str, u32, bool) + Send + Sync>;

/// How an agent is reached.
pub struct Start {
    /// The folder it works in.
    pub cwd: String,
    /// What the account adds to its environment: its own home (ADR-012).
    pub env: Variables,
    /// What the session is started with.
    pub options: SessionOptions,
    /// What records the processes Althar's own agent starts.
    pub processes: Option<Arc<dyn NativeProcesses>>,
}

impl Start {
    /// In a folder, as an account.
    pub fn of(cwd: impl Into<String>, env: Variables) -> Self {
        Self {
            cwd: cwd.into(),
            env,
            options: SessionOptions::default(),
            processes: None,
        }
    }
}

/// Reaches an agent: the registry's as they are started, or a test's.
pub trait Reaches: Send + Sync {
    /// The way to it. None is started yet, but for Althar's own.
    fn reach(&self, agent: Arc<Agent>, start: Start) -> BoxFuture<'_, Result<Transport, NoLaunch>>;
}

/// How many ordinary git settings come before the lead's guard.
pub const SIGNED_OUT_GIT_CONFIG: usize = 1;

/// Keeps branch creation within the worktree, without resetting the person's credential helpers (ADR-097).
pub fn agent_git() -> Variables {
    Variables::from_iter([
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "branch.autoSetupMerge"),
        ("GIT_CONFIG_VALUE_0", "false"),
        ("GIT_TERMINAL_PROMPT", "0"),
    ])
}

/// What signs the person in to a code host in Althar's own environment, which every other agent is given
/// (`child_environment`): a token, or a way to one.
const SIGN_INS: [&str; 12] = [
    "GH_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "GLAB_TOKEN",
    "GITLAB_TOKEN",
    "GITLAB_ACCESS_TOKEN",
    "SSH_AUTH_SOCK",
    "SSH_AGENT_PID",
    "SSH_ASKPASS",
    "GIT_ASKPASS",
    "GIT_SSH",
];

/// How git reaches a host over SSH signed out: by none of the person's keys, agents or settings, in place of a command of
/// theirs that may name a key.
const SSH_SIGNED_OUT: &str =
    "ssh -F none -o BatchMode=yes -o IdentityAgent=none -o IdentityFile=none";

/// What an agent's environment adds so it carries none of the person's sign-ins to code hosts, `signed_out` being a folder
/// with none in it: the variables that hold one are empty, which git, ssh and the hosts' tools read as not set. And a branch it makes from a remote's follows nothing: git would write that to the repository's
/// `.git/config`, which an agent's sandbox refuses, so `git switch -c x origin/x` failed halfway (ADR-066).
pub fn without_sign_ins(signed_out: &str) -> Variables {
    let set = [
        ("GIT_SSH_COMMAND", SSH_SIGNED_OUT),
        ("GH_CONFIG_DIR", signed_out),
        ("GLAB_CONFIG_DIR", signed_out),
        // An empty helper resets git's list of them: the person's keychain and stored credentials aren't asked.
        ("GIT_CONFIG_COUNT", "2"),
        ("GIT_CONFIG_KEY_0", "credential.helper"),
        ("GIT_CONFIG_VALUE_0", ""),
        ("GIT_CONFIG_KEY_1", "branch.autoSetupMerge"),
        ("GIT_CONFIG_VALUE_1", "false"),
        ("GIT_TERMINAL_PROMPT", "0"),
    ];
    let none = SIGN_INS.map(|name| (name, ""));
    none.into_iter().chain(set).collect()
}

/// What the environment of a review's lead adds to `without_sign_ins`' (whose git settings it keeps), beside its agent's
/// own. Git reads none of the person's config or the system's: a filter, diff or merge driver defined there would run on
/// the pull request's files. And git uses a bare repository only where it is named, never one it finds by itself: a pull
/// request can carry one, whose config names a program for git to run.
pub fn reading_untrusted() -> Variables {
    Variables::from_iter([
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_CONFIG_COUNT", "3"),
        ("GIT_CONFIG_KEY_2", "safe.bareRepository"),
        ("GIT_CONFIG_VALUE_2", "explicit"),
    ])
}

/// The registry's agents, as they are started.
pub struct Reaching {
    natives: Natives,
    native_of: NativeOf,
    stderr: Option<AgentStderr>,
    /// A folder with no sign-in in it, made at the first review of someone else's work.
    signed_out: Arc<OnceLock<Result<tempfile::TempDir, String>>>,
}

impl Reaching {
    /// Althar's own agents by `natives`, on the models `native_of` gives; what each other's process writes to stderr goes to
    /// `stderr`.
    pub fn new(natives: Natives, native_of: NativeOf, stderr: Option<AgentStderr>) -> Self {
        Self {
            natives,
            native_of,
            stderr,
            signed_out: Arc::default(),
        }
    }

    async fn signed_out(&self) -> Result<Variables, NoLaunch> {
        let made = self.signed_out.clone();
        let folder = super::off_thread(move || {
            let make = || {
                let making = tempfile::Builder::new()
                    .prefix("althar-no-sign-in-")
                    .tempdir();
                making.map_err(|error| error.to_string())
            };
            let made = made.get_or_init(make);
            let path = made
                .as_ref()
                .map(|folder| folder.path().to_string_lossy().into_owned());
            path.map_err(Clone::clone)
        });
        // A review never starts with the person's sign-ins because a folder couldn't be made.
        let folder = folder.await.map_err(NoLaunch::Folder)?;
        Ok(without_sign_ins(&folder))
    }

    fn native(&self, start: Start, held: Variables) -> Transport {
        let account = start.env.get("ALTHAR_COPILOT_ACCOUNT").unwrap_or_default();
        let provider = (self.native_of)(account);
        let options = NativeOptions {
            env: agent_git().with(&held).with(&start.env),
            skills: start.options.skills,
            untrusted: start.options.untrusted,
            offline: start.options.offline,
            processes: start.processes,
        };
        self.natives.agent(provider, options)
    }
}

/// What starts an agent's process in a folder: the command its entry says, with its environment put together. `signed_out`
/// is what a review of someone else's work adds (`without_sign_ins`).
pub fn launch_in(
    agent: &Agent,
    start: &Start,
    signed_out: Option<&Variables>,
) -> Result<LaunchSpec, NoLaunch> {
    let mut spec = agent.launch()?;
    let computer: &Computer = agent.computer();
    let nothing = Variables::none();
    let own = agent.without_own_tools(&StartingAt {
        env: computer.env.clone().with(&start.env),
        home: computer.home.clone(),
        cwd: start.cwd.clone(),
        in_sandbox: computer.flatpak().is_some() && spec.on_device.is_none(),
    });
    let mut so_far = spec.env.clone().with(&own);
    let held = match signed_out {
        Some(_) => reading_untrusted().with(&agent.reviewing_env(&so_far)),
        None => Variables::none(),
    };
    so_far = so_far.with(&held);
    // The run's skills, where the agent finds them through its environment: what it would have, with the folder added.
    let skills = match &start.options.skills {
        Some(folder) => agent.skills_env(folder, &so_far),
        None => Variables::none(),
    };
    so_far = so_far.with(&skills);
    let session = agent.session_env(&so_far, &start.options);
    spec.env = spec
        .env
        .with(&agent_git())
        .with(signed_out.unwrap_or(&nothing))
        .with(&own)
        .with(&held)
        .with(&skills)
        .with(&session)
        .with(&start.env);
    Ok(spec)
}

impl Reaches for Reaching {
    fn reach(&self, agent: Arc<Agent>, start: Start) -> BoxFuture<'_, Result<Transport, NoLaunch>> {
        Box::pin(async move {
            let signed_out = match start.options.untrusted {
                true => Some(self.signed_out().await?),
                false => None,
            };
            if agent.native.is_some() {
                let held = signed_out.map(|none| none.with(&reading_untrusted()));
                return Ok(self.native(start, held.unwrap_or_default()));
            }
            let id = agent.id.clone();
            let expected_version = agent.expected_version().map(str::to_owned);
            let cwd = PathBuf::from(&start.cwd);
            // Reads the agent's own settings.
            let making = move || launch_in(&agent, &start, signed_out.as_ref());
            let spec = super::off_thread(making).await?;
            let stderr = self
                .stderr
                .clone()
                .map(|hears| -> althar_agents::processes::Told {
                    Arc::new(move |chunk, pid, ended| hears(&id, chunk, pid, ended))
                });
            Ok(Transport::Process {
                spec: Box::new(spec),
                cwd,
                expected_version,
                capture: None,
                stderr,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use althar_agents::processes::child_environment;

    use super::*;

    #[test]
    fn an_agent_signed_out_is_given_no_way_into_a_code_host_althar_has() {
        let ways = SIGN_INS.into_iter().chain(["GIT_SSH_COMMAND"]);
        let parent = Variables::from_iter(ways.map(|name| (name, "made-up-for-a-test")));
        let mut spec = LaunchSpec::new("x", [""; 0]);
        // As every other agent is started: each of them reaches it.
        let given = child_environment(&spec, &parent);
        assert!(SIGN_INS.iter().all(|name| given.get(name).is_some()));
        spec.env = without_sign_ins("/none");
        let given = child_environment(&spec, &parent);
        assert!(SIGN_INS.iter().all(|name| given.get(name) == Some("")));
        assert_eq!(given.get("GIT_SSH_COMMAND"), Some(SSH_SIGNED_OUT));
        assert_eq!(given.get("GH_CONFIG_DIR"), Some("/none"));
    }
}
