//! What a worker says of itself as it connects and with its heartbeats, kept to what can be shown and trusted
//! (`readinessOf`, `capacityOf`, packages/worker-protocol/src/agentRuns/agentRuns.ts).

use std::collections::HashSet;
use std::hash::Hash;

use crate::is_protocol_id;
use crate::protocol::wire;
use crate::runs::checkout::is_object_id;

/// A capability for any project the workspace grants: a worker its workspace set up offers its agents so, and the grants decide.
pub const ANY_PROJECT: &str = "*";
/// The most capabilities, agents signed in or wanted, and agents' models a worker says.
pub(crate) const MOST_CAPABILITIES: usize = 32;
/// The most programs a worker is asked for, and says where it has.
pub const MOST_SERVER_PROGRAMS: usize = 32;
const MOST_TOOLS: usize = 64;
const MOST_MODELS: usize = 96;
/// The most projects whose history a worker says it holds, and commits of each.
const MOST_HISTORIES: usize = 64;
const MOST_HISTORY_COMMITS: usize = 32;
/// The most kept runs a worker's hello names.
const MOST_KEPT_NAMED: usize = 64;

/// Whether text is one plain line of one to `most` characters, as a peer's words are shown.
pub(crate) fn is_shown(text: &str, most: usize) -> bool {
    !text.is_empty() && text.chars().count() <= most && !text.contains(is_control)
}

fn is_control(character: char) -> bool {
    character < ' ' || character == '\u{7f}'
}

/// Whether text is a path on a worker: absolute, of plain pieces.
pub(crate) fn is_path(path: &str) -> bool {
    path.encode_utf16().count() <= 1024
        && !path.contains(is_control)
        && path
            .strip_prefix('/')
            .is_some_and(|rest| rest.split('/').all(|part| !matches!(part, "" | "." | "..")))
}

/// Whether text is an agent's id.
pub(crate) fn is_provider_id(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_lowercase())
        && id.len() <= 48
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A name that starts with a letter or digit, of these and some more.
fn is_plain(text: &str, most: usize, starts: fn(u8) -> bool, also: &[u8]) -> bool {
    let mut bytes = text.bytes();
    text.len() <= most
        && bytes.next().is_some_and(starts)
        && bytes.all(|b| starts(b) || also.contains(&b))
}

fn is_lower(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}

fn is_letter(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
}

/// Whether a worker can be asked for a program an MCP server starts: a bare name, or an absolute path.
pub fn is_server_program(name: &str) -> bool {
    let is_place = name
        .strip_prefix('/')
        .is_some_and(|rest| is_shown(rest, 1023));
    is_plain(name, 64, is_letter, b"._+-") || is_place
}

/// The first of each, in their order.
pub(crate) fn once<T: Clone + Eq + Hash>(all: impl IntoIterator<Item = T>, most: usize) -> Vec<T> {
    let mut seen = HashSet::new();
    let first = all.into_iter().filter(|one| seen.insert(one.clone()));
    first.take(most).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Linux,
    Macos,
    Windows,
}

impl Platform {
    pub fn name(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Macos => "macos",
            Self::Windows => "windows",
        }
    }
}

/// How much of a worker's computer its runs may use, as it said last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capacity {
    pub platform: Platform,
    /// `x64` or `arm64`.
    pub architecture: &'static str,
    pub cpu_cores: u32,
    pub free_memory_mib: u32,
    pub free_disk_mib: u32,
    /// All the memory its runs may use, free or not; none from an older worker, which doesn't say.
    pub total_memory_mib: Option<u32>,
    /// How busy its CPUs were since its last report, 0 to 100; none from an older worker, or before it has a reading.
    pub cpu_percent: Option<u32>,
}

impl Capacity {
    pub(crate) fn of(said: &wire::AgentWorkerCapacity) -> Option<Self> {
        let platform = match said.platform.as_str() {
            "linux" => Platform::Linux,
            "macos" => Platform::Macos,
            "windows" => Platform::Windows,
            _ => return None,
        };
        let architecture = match said.architecture.as_str() {
            "x64" => "x64",
            "arm64" => "arm64",
            _ => return None,
        };
        (1..=65_535).contains(&said.cpu_cores).then_some(Self {
            platform,
            architecture,
            cpu_cores: said.cpu_cores,
            free_memory_mib: said.free_memory_mib,
            free_disk_mib: said.free_disk_mib,
            total_memory_mib: Some(said.total_memory_mib).filter(|total| *total > 0),
            cpu_percent: said.cpu_percent.map(|percent| percent.min(100)),
        })
    }
}

/// A program on a worker's PATH, or one a run asks it to install first: `bun`, `node`, `pnpm` or `uv`, at a version or `latest`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    pub version: String,
}

/// Why the agents' sandbox doesn't start on a worker, with the command an administrator runs to let it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SandboxProblem {
    /// `NoUserNamespaces`, `NoBubblewrap`, `NoSocat` or `Failed`.
    pub problem: &'static str,
    pub fix: Option<String>,
}

/// The models an agent signed in on a worker offers, each by its id and name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Models {
    pub provider_id: String,
    pub models: Vec<(String, String)>,
}

/// A signed-in agent started once on a worker, as a run starts it: whether it did, and where not, why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Started {
    pub provider_id: String,
    pub starts: bool,
    pub problem: Option<String>,
}

/// What a worker's own check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Readiness {
    /// None where its agents' sandbox starts.
    pub sandbox: Option<SandboxProblem>,
    pub tools: Vec<Tool>,
    pub models: Vec<Models>,
    pub agents: Vec<Started>,
}

impl Readiness {
    pub(crate) fn of(said: &wire::AgentWorkerReadiness) -> Self {
        let problems = ["NoUserNamespaces", "NoBubblewrap", "NoSocat"];
        let problem = problems
            .into_iter()
            .find(|one| *one == said.sandbox_problem);
        let sandbox = (!said.sandbox_starts).then(|| SandboxProblem {
            problem: problem.unwrap_or("Failed"),
            fix: Some(said.sandbox_fix.clone()).filter(|fix| is_shown(fix, 4096)),
        });
        let tools = said.tools.iter().filter(|tool| {
            is_plain(&tool.name, 48, is_lower, b"._+-")
                && is_plain(&tool.version, 64, is_letter, b"._+-")
        });
        let models = said.models.iter();
        let models = models.filter(|entry| is_provider_id(&entry.provider_id));
        let agents = said.agents.iter();
        let agents = agents.filter(|agent| is_provider_id(&agent.provider_id));
        Self {
            sandbox,
            tools: tools
                .take(MOST_TOOLS)
                .map(|tool| Tool {
                    name: tool.name.clone(),
                    version: tool.version.clone(),
                })
                .collect(),
            models: models
                .take(MOST_CAPABILITIES)
                .map(|entry| Models {
                    provider_id: entry.provider_id.clone(),
                    models: entry
                        .models
                        .iter()
                        .filter(|model| is_shown(&model.id, 200) && is_shown(&model.name, 200))
                        .take(MOST_MODELS)
                        .map(|model| (model.id.clone(), model.name.clone()))
                        .collect(),
                })
                .collect(),
            agents: agents
                .take(MOST_CAPABILITIES)
                .map(|agent| Started {
                    provider_id: agent.provider_id.clone(),
                    starts: agent.starts,
                    problem: Some(agent.problem.clone())
                        .filter(|problem| !agent.starts && is_shown(problem, 400)),
                })
                .collect(),
        }
    }
}

/// Why a worker's own check, as it reported it, keeps an agent's run from it; none where it found both start.
pub fn unready(readiness: Option<&Readiness>, provider_id: &str) -> Option<String> {
    let Some(readiness) = readiness else {
        return Some("The worker hasn’t checked it can run a task yet.".to_owned());
    };
    if readiness.sandbox.is_some() {
        return Some("The worker’s agents’ sandbox can’t start there.".to_owned());
    }
    let mut agents = readiness.agents.iter();
    match agents.find(|agent| agent.provider_id == provider_id) {
        Some(Started { starts: true, .. }) => None,
        None => Some("The worker hasn’t started this agent once yet.".to_owned()),
        // Why, in the agent's own words, where its check said.
        Some(Started { problem: None, .. }) => {
            Some("This agent couldn’t start on the worker.".to_owned())
        }
        Some(Started {
            problem: Some(problem),
            ..
        }) => Some(format!(
            "This agent couldn’t start on the worker: {problem}"
        )),
    }
}

/// Where a worker has a program an MCP server of its workspace's starts, as its check found it: absolute, or none where it isn't
/// there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerProgram {
    pub name: String,
    pub path: Option<String>,
}

/// What a worker's check said of the programs it was asked for, kept to the names it could be asked and paths there.
pub(crate) fn server_programs(said: &wire::AgentWorkerReadiness) -> Vec<ServerProgram> {
    let mut found: Vec<ServerProgram> = Vec::new();
    for one in said.server_programs.iter().take(MOST_SERVER_PROGRAMS) {
        let is_new = !found.iter().any(|before| before.name == one.name);
        if is_new && is_server_program(&one.name) && (one.path.is_empty() || is_path(&one.path)) {
            found.push(ServerProgram {
                name: one.name.clone(),
                path: Some(one.path.clone()).filter(|path| !path.is_empty()),
            });
        }
    }
    found
}

/// What a worker's connection said of it: as its latest hello there said it, who is signed in and its check as its heartbeats do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "each is a thing its release does"
)]
pub struct Said {
    /// Of its agents, those signed in on it, where it says.
    pub signed_in: Option<Vec<String>>,
    /// The Althar release it runs, where it says.
    pub release: Option<String>,
    /// It offers its agents for any project the workspace grants it.
    pub any_project: bool,
    pub readiness: Option<Readiness>,
    /// It updates when its workspace asks.
    pub updates_on_request: bool,
    /// Its updater takes the release its workspace names, and moves anyway where asked; one of 0.3.4 or before doesn't.
    pub takes_named_release: bool,
    /// It speaks the protocol a version behind its workspace's, which serves it all the same: it's the one to update.
    pub behind: bool,
    /// It runs the person's MCP servers that start as a command.
    pub runs_servers: bool,
    /// Where it has each program the workspace's MCP servers start, as its check last said; of one that runs them.
    pub server_programs: Option<Vec<ServerProgram>>,
}

impl Said {
    pub(crate) fn of(hello: &wire::AgentWorkerHello, behind: bool) -> Self {
        let mut said = Self {
            signed_in: hello
                .reports_sign_in
                .then(|| once(hello.signed_in.iter().cloned(), usize::MAX)),
            release: Some(hello.release.clone()).filter(|release| !release.is_empty()),
            any_project: hello.any_project,
            updates_on_request: hello.updates_on_request,
            takes_named_release: hello.takes_named_release,
            behind,
            runs_servers: hello.runs_mcp_servers,
            ..Self::default()
        };
        if let Some(readiness) = &hello.readiness {
            said.checked(readiness);
        }
        said
    }

    /// Its check as it says it now.
    fn checked(&mut self, readiness: &wire::AgentWorkerReadiness) {
        self.readiness = Some(Readiness::of(readiness));
        if self.runs_servers {
            self.server_programs = Some(server_programs(readiness));
        }
    }

    /// What a heartbeat says anew.
    pub(crate) fn heard(&mut self, heartbeat: &wire::AgentWorkerHeartbeat) {
        if heartbeat.reports_sign_in && heartbeat.signed_in.iter().all(|id| is_provider_id(id)) {
            let signed_in = once(heartbeat.signed_in.iter().cloned(), MOST_CAPABILITIES);
            self.signed_in = Some(signed_in);
        }
        if let Some(readiness) = &heartbeat.readiness {
            self.checked(readiness);
        }
    }
}

/// Whether a hello says only what one may, of a worker that speaks `version`.
pub(crate) fn is_whole_hello(hello: &wire::AgentWorkerHello, version: u32) -> bool {
    let offers = &hello.capabilities;
    let distinct: HashSet<_> = offers
        .iter()
        .map(|one| (&one.project_id, &one.provider_id))
        .collect();
    let projects: HashSet<_> = hello.histories.iter().map(|one| &one.project_id).collect();
    let is_offered = |one: &wire::AgentWorkerCapability| {
        let any = hello.any_project && one.project_id == ANY_PROJECT;
        (any || is_protocol_id(&one.project_id, "proj_")) && is_provider_id(&one.provider_id)
    };
    let is_held = |one: &wire::AgentWorkerHistory| {
        is_protocol_id(&one.project_id, "proj_")
            && one.commits.len() <= MOST_HISTORY_COMMITS
            && one.commits.iter().all(|commit| is_object_id(commit))
    };
    is_protocol_id(&hello.worker_id, "wrk_")
        && (1..=MOST_CAPABILITIES).contains(&offers.len())
        && distinct.len() == offers.len()
        && offers.iter().all(is_offered)
        && hello.signed_in.len() <= MOST_CAPABILITIES
        && hello.signed_in.iter().all(|id| is_provider_id(id))
        && hello.release.encode_utf16().count() <= 64
        && hello.histories.len() <= MOST_HISTORIES
        && projects.len() == hello.histories.len()
        && hello.histories.iter().all(is_held)
        && hello.detached_runs.len() <= MOST_KEPT_NAMED
        && hello.detached_runs.iter().all(|run| is_protocol_id(run, "war_"))
        // From version 2, the connection it is on, which all its streams there name; none before.
        && match version {
            2.. => is_protocol_id(&hello.connection_id, "wcn_"),
            _ => hello.connection_id.is_empty(),
        }
}

/// Whether text is a workspace's name for its workers at Althar's relay (apps/relay/PROTOCOL.md, section 1):
/// `w-<workspace>.<region>.<domain>`.
pub(crate) fn is_relay_name(name: &str) -> bool {
    let mut parts = name.split('.');
    let workspace = parts.next().and_then(|first| first.strip_prefix("w-"));
    let region = parts.next().unwrap_or_default();
    let mut domain = parts.peekable();
    let is_label = |label: &str| {
        label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && is_plain(label, 63, is_lower, b"-")
    };
    name.len() <= 253
        && workspace.is_some_and(|id| althar_rt_reach::encoded::is_hex(id, 32))
        && (2..=8).contains(&region.len())
        && region.bytes().all(|b| b.is_ascii_lowercase())
        && domain.peek().is_some()
        && domain.all(is_label)
}

/// Whether text is where a worker may reach its workspace (`host:port`), as its enrollment keeps it.
pub(crate) fn is_home_address(address: &str) -> bool {
    (1..=270).contains(&address.len())
        && address
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".:[]_-".contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_is_kept_to_what_can_be_shown() {
        let agent = |provider: &str, starts: bool, problem: &str| wire::AgentWorkerAgentStart {
            provider_id: provider.to_owned(),
            starts,
            problem: problem.to_owned(),
        };
        let tool = |name: &str, version: &str| wire::AgentWorkerTool {
            name: name.to_owned(),
            version: version.to_owned(),
        };
        let mut said = wire::AgentWorkerReadiness {
            sandbox_starts: false,
            sandbox_problem: "Invented".to_owned(),
            sandbox_fix: "one\ntwo".to_owned(),
            tools: vec![tool("node", "24.1.0"), tool("No", "1"), tool("bun", "-1")],
            models: Vec::new(),
            agents: vec![
                agent("codex", false, "It has no network."),
                agent("claude", false, "a\u{7}b"),
                agent("opencode", true, "said all the same"),
                agent("Bad", true, ""),
            ],
            server_programs: Vec::new(),
        };
        let read = Readiness::of(&said);
        let problem = SandboxProblem {
            problem: "Failed",
            fix: None,
        };
        assert_eq!(read.sandbox, Some(problem));
        assert_eq!(read.tools.len(), 1);
        assert_eq!(read.agents.len(), 3);
        assert!(unready(Some(&read), "codex").unwrap().contains("sandbox"));
        said.sandbox_starts = true;
        let read = Readiness::of(&said);
        let why = unready(Some(&read), "codex").unwrap();
        assert!(why.ends_with(": It has no network."), "{why}");
        assert_eq!(
            unready(Some(&read), "claude").unwrap(),
            "This agent couldn’t start on the worker."
        );
        assert_eq!(unready(Some(&read), "opencode"), None);
        assert!(unready(Some(&read), "other").is_some() && unready(None, "codex").is_some());
    }

    #[test]
    fn the_programs_it_has_are_those_it_could_be_asked_for_each_once() {
        let program = |name: &str, path: &str| wire::AgentWorkerServerProgram {
            name: name.to_owned(),
            path: path.to_owned(),
        };
        let said = wire::AgentWorkerReadiness {
            server_programs: vec![
                program("npx", "/usr/bin/npx"),
                program("npx", "/elsewhere/npx"),
                program("uvx", ""),
                program("/opt/a tool", "/opt/a tool"),
                program("bad name", "/a"),
                program("up", "/a/../b"),
            ],
            ..Default::default()
        };
        let read = server_programs(&said);
        let read: Vec<_> = read
            .iter()
            .map(|one| (one.name.as_str(), one.path.as_deref()))
            .collect();
        let expected = [
            ("npx", Some("/usr/bin/npx")),
            ("uvx", None),
            ("/opt/a tool", Some("/opt/a tool")),
        ];
        assert_eq!(read, expected);
    }

    #[test]
    fn a_name_at_the_relay_and_an_address_are_told_only_where_they_are_one() {
        let own = format!("w-{}.eu.althar-relay.net", "1".repeat(32));
        assert!(is_relay_name(&own) && is_relay_name(&own.replace("eu.", "euwest.")));
        for name in [
            own.replace("w-", "h-"),
            own.replace(".eu.", ".e."),
            own.replace(".althar-relay.net", ""),
            own.replace("althar-relay", "-relay"),
            format!("{own}."),
        ] {
            assert!(!is_relay_name(&name), "{name}");
        }
        assert!(is_home_address("192.168.1.4:6770") && is_home_address("[fd7a::1]:6770"));
        assert!(!is_home_address("") && !is_home_address("a b:1") && !is_home_address("a/b:1"));
        assert!(is_path("/home/a b/c") && !is_path("/") && !is_path("a") && !is_path("/a//b"));
    }

    #[test]
    fn a_capacity_of_a_system_it_doesnt_know_is_none() {
        let said = wire::AgentWorkerCapacity {
            platform: "linux".to_owned(),
            architecture: "x64".to_owned(),
            cpu_cores: 8,
            cpu_percent: Some(140),
            ..Default::default()
        };
        let read = Capacity::of(&said).unwrap();
        assert_eq!((read.cpu_percent, read.total_memory_mib), (Some(100), None));
        let other = |platform: &str, cpu_cores| {
            let platform = platform.to_owned();
            Capacity::of(&wire::AgentWorkerCapacity {
                platform,
                cpu_cores,
                ..said.clone()
            })
        };
        assert!(other("plan9", 8).is_none() && other("linux", 0).is_none());
    }
}
