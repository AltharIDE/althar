//! How a session is started beyond the agent's own entry: its role, what it may reach, and the skills it is given and not.

use serde::{Deserialize, Serialize};

/// Whether a session writes: a lead does; the coordinator, a reviewer and a review's lead only read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// One whose writes are let through by the rules.
    #[default]
    Lead,
    /// One whose writes are refused outright.
    Reader,
}

/// How a session is started beyond its role.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct SessionOptions {
    /// Native web tools, for project leads and reviewers: never an offline review or the coordinator. Not said is as
    /// each agent has it.
    pub web: Option<bool>,
    /// It has no network where the agent lets Althar take it away.
    pub offline: bool,
    /// It leads a review of someone else's pull request, whose repository's settings and hooks are the pull request's to
    /// write.
    pub untrusted: bool,
    /// Where a trusted reader, the coordinator, may reach, where the agent has a sandbox Althar can hold to it.
    pub contained: Option<Contained>,
    /// For a lead, what its sandbox lets through from the start.
    pub sandbox: Option<UpFront>,
    /// Whether the agent's own sandbox starts where the session runs, where that isn't this computer: a worker says so
    /// of itself.
    pub sandbox_starts: Option<bool>,
    /// The folder of skills Althar chose for this run, laid out as the agent's `skills.layout` says.
    pub skills: Option<String>,
    /// The person's own skills it isn't given.
    pub held_skills: Vec<HeldSkill>,
}

impl SessionOptions {
    /// Whether it is given native web tools: asked for, and not offline.
    pub(super) fn has_web(&self) -> bool {
        self.web == Some(true) && !self.offline
    }

    /// What holds the coordinator: nothing for one that leads a review, or is offline.
    pub(super) fn containing(&self) -> Option<&Contained> {
        self.contained
            .as_ref()
            .filter(|_| !self.untrusted && !self.offline)
    }
}

/// How a session's sandbox holds its shell commands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SandboxHold {
    /// The commands that run outside it from the start, by how they start.
    pub outside: Vec<String>,
    /// Whether a request may ask to run outside it (`rawInput.dangerouslyDisableSandbox`).
    pub unsandboxed: bool,
}

/// The coordinator's folder, and what its sandboxed commands may read: real paths.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contained {
    /// The folder.
    pub folder: String,
    /// What is read.
    pub reads: Reads,
}

/// What a contained reader's commands may read.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reads {
    /// Given back of what is denied.
    pub allowed: Vec<String>,
    /// Never read.
    pub denied: Vec<String>,
}

/// What a lead's sandbox lets through from the start, which the project's rules work out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpFront {
    /// Commands it runs outside the sandbox rather than failing inside it first, by how they start.
    pub commands: Vec<String>,
    /// Hosts it reaches without asking.
    pub hosts: Vec<String>,
    /// Hosts the person put in Never.
    #[serde(default)]
    pub denied_hosts: Vec<String>,
    /// Folders outside its own it writes to without asking, from the home folder as `~/…`.
    #[serde(default)]
    pub writes: Vec<String>,
}

/// One of the person's skills a session isn't given.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeldSkill {
    /// As Althar lists it: its folder's name; a plugin's as `<plugin>:<skill>`.
    pub name: String,
    /// What its `SKILL.md` calls it, where that isn't its folder's name.
    #[serde(default)]
    pub called: Option<String>,
}

/// Where an agent starts, for what its environment keeps out and where it finds skills.
#[derive(Clone, Debug, Default)]
pub struct StartingAt {
    /// Its environment, the account's home among it.
    pub env: crate::system::Variables,
    /// The person's home folder.
    pub home: String,
    /// The session's folder.
    pub cwd: String,
    /// Inside a Flatpak's sandbox, not out on the device.
    pub in_sandbox: bool,
}
