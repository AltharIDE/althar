//! What the tool tiles show, as the web's `tools.ts` has it: an agent, a project, a server, a skill, a file of one,
//! and what keeping the same servers everywhere did.

use std::collections::BTreeMap;

use althar_kit::foundations::{Brand, ProjectInk};
use gpui_kit::SharedString;
use serde::Deserialize;

/// Who can be given a tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolRoleId {
    Lead,
    Reviewer,
    Coordinator,
}

impl ToolRoleId {
    /// As the words take it.
    pub fn name(self) -> &'static str {
        match self {
            ToolRoleId::Lead => "lead",
            ToolRoleId::Reviewer => "reviewer",
            ToolRoleId::Coordinator => "coordinator",
        }
    }
}

/// The roles, in the order they are shown.
pub const TOOL_ROLES: [ToolRoleId; 3] = [
    ToolRoleId::Lead,
    ToolRoleId::Reviewer,
    ToolRoleId::Coordinator,
];

/// How a tool stands in one agent's own setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolHereState {
    In,
    Added,
    Missing,
    Out,
    Differs,
    Cant,
}

/// Whether a server is signed in to, for one agent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolSignInState {
    Yes,
    No,
    None,
    Unknown,
}

/// An agent, as the tools name it: where it keeps its servers (`file`) and its skills (`folder`).
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolAgentView {
    pub id: SharedString,
    pub name: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
    pub file: SharedString,
    pub folder: SharedString,
    #[serde(default)]
    pub signed_in: Option<bool>,
}

/// A project a tool can be kept out of.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ToolProjectView {
    pub id: SharedString,
    pub name: SharedString,
    pub ink: ProjectInk,
}

/// Why a tool didn't work, and the agent that said so (`None` where Althar read it).
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Failed {
    pub agent: Option<SharedString>,
    pub why: SharedString,
    /// A skill an agent loads without what its frontmatter sets.
    #[serde(default)]
    pub loads: Option<bool>,
}

/// What says who gets a tool and where: a server's and a skill's alike.
pub trait Reach {
    fn roles(&self) -> &[ToolRoleId];
    fn off_in(&self) -> &[SharedString];
    fn repository(&self) -> Option<&SharedString>;
}

/// An MCP server, as its tile and its sheet show it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerTileModel {
    pub id: SharedString,
    pub name: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
    /// What it runs, or where it is: a command or an address.
    pub runs: SharedString,
    pub roles: Vec<ToolRoleId>,
    pub off_in: Vec<SharedString>,
    pub repository: Option<SharedString>,
    pub here: BTreeMap<SharedString, ToolHereState>,
    pub sign_in: BTreeMap<SharedString, ToolSignInState>,
    pub failed: Option<Failed>,
}

impl Reach for ServerTileModel {
    fn roles(&self) -> &[ToolRoleId] {
        &self.roles
    }
    fn off_in(&self) -> &[SharedString] {
        &self.off_in
    }
    fn repository(&self) -> Option<&SharedString> {
        self.repository.as_ref()
    }
}

/// A skill, as its tile and its sheet show it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillTileModel {
    pub id: SharedString,
    pub name: SharedString,
    pub about: SharedString,
    pub roles: Vec<ToolRoleId>,
    pub off_in: Vec<SharedString>,
    pub repository: Option<SharedString>,
    pub here: BTreeMap<SharedString, ToolHereState>,
    pub home: Option<SharedString>,
    pub from: Option<SharedString>,
    pub update: bool,
    /// One of the person's own that an agent doesn't load, or loads without what its frontmatter sets.
    #[serde(default)]
    pub failed: Option<Failed>,
}

impl Reach for SkillTileModel {
    fn roles(&self) -> &[ToolRoleId] {
        &self.roles
    }
    fn off_in(&self) -> &[SharedString] {
        &self.off_in
    }
    fn repository(&self) -> Option<&SharedString> {
        self.repository.as_ref()
    }
}

/// How a tool's file stands in one agent's setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolFileState {
    Yours,
    Copied,
    Differs,
    Out,
    Missing,
    Cant,
}

/// A tool's file in one agent's setup: where, how it stands, and its lines.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolFileView {
    pub agent: SharedString,
    pub r#where: SharedString,
    pub state: ToolFileState,
    pub lines: Vec<SharedString>,
    pub why: Option<SharedString>,
    pub sign_in: ToolSignInState,
}

/// An agent that keeping the same servers everywhere would add to, and what.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ToolSyncTarget {
    pub agent: SharedString,
    pub r#where: SharedString,
    pub adds: Vec<SharedString>,
}

/// What a change of keeping the same everywhere did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncKind {
    Copied,
    TookOut,
}

/// One thing keeping the same servers everywhere did, and whether it was undone.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ToolSyncChange {
    pub id: SharedString,
    pub at: SharedString,
    pub name: SharedString,
    pub kind: SyncKind,
    pub from: SharedString,
    pub to: Vec<SharedString>,
    pub undone: bool,
}

/// Keeping the same servers everywhere: whether it is on, what it would add where, what it changed, what failed.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ToolSyncModel {
    pub on: bool,
    pub targets: Vec<ToolSyncTarget>,
    #[serde(default)]
    pub changes: Option<Vec<ToolSyncChange>>,
    #[serde(default)]
    pub errors: Option<Vec<SharedString>>,
}

/// How a starter server is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StarterWay {
    Address,
    Command,
}

/// A server offered to start from.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ServerStarter {
    pub name: SharedString,
    pub way: StarterWay,
    pub runs: SharedString,
    #[serde(default)]
    pub brand: Option<Brand>,
}

/// A server as the person adds it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct NewServerView {
    pub name: SharedString,
    #[serde(default)]
    pub url: Option<SharedString>,
    #[serde(default)]
    pub command: Option<SharedString>,
    #[serde(default)]
    pub args: Option<Vec<SharedString>>,
    #[serde(default)]
    pub env: Option<BTreeMap<SharedString, SharedString>>,
    #[serde(default)]
    pub headers: Option<BTreeMap<SharedString, SharedString>>,
}
