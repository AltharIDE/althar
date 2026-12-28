//! An agent's entry: what the runtime asks of it, never which one it is. What an entry says stands here as the TypeScript
//! says it (`registry.json`, written from `packages/provider-adapters/src/registry`), and what it works out is named as a
//! way (`ways`), so a new agent is an entry and at most a way, never a branch elsewhere.
//!
//! What each field is for is said at length where an entry is written, in the TypeScript's `AgentDefinition`; here it is
//! in a line.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::command::Said;
use super::ways;
use crate::json::Texts;
use crate::system::{Place, Variables};

/// What the program a bundled agent ships with, or the person's own, is started and asked with, and everything else the
/// runtime asks of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    /// Its name in the record.
    pub id: String,
    /// Althar owns the account and the agent's loop, and starts no program: which of its loops.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native: Option<Native>,
    /// Its name as a person reads it.
    pub name: String,
    /// Where it comes from.
    pub source: Source,
    /// The command that starts it: none for one Althar runs itself.
    #[serde(deserialize_with = "Option::deserialize")]
    pub(super) launch: Option<Said>,
    /// The modes Althar starts sessions in.
    pub modes: Modes,
    /// The ids of its session config options.
    pub options: Options,
    /// Its own sign-in.
    pub sign_in: SignIn,
    /// Its own control channel for plan usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// A command that prints a plan's limits as JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) usage_limits: Option<Said>,
    /// Whether a command that failed says the agent's own server didn't start in time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) not_started: Option<ways::NotStarted>,
    /// Where it keeps a sign-in.
    pub home: Home,
    /// The folders of its own it reads in a project: where a file of the name stops it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_folders: Vec<String>,
    /// What its permission options mean.
    pub permissions: PermissionMeanings,
    /// The service its model runs on: none where it runs on whichever provider the person picks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<Service>,
    /// What prints its own version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) version: Option<Said>,
    /// The command its launch, sign-in and version run by name, and the copies of it Althar has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli: Option<Cli>,
    /// What goes in `_meta` on `session/new`, to keep the agent asking whatever its settings say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) session_meta: Option<ways::Said<ways::SessionMeta>>,
    /// Its own helpers: whether its launch switches off those that work in the background, how, and what it keeps.
    pub own_helpers: OwnHelpers,
    /// Whether a contained reader never runs a command outside its sandbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) contains: Option<ways::Contains>,
    /// False until its launch can suppress an untrusted repository's config, hooks and credentials.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub untrusted_repositories: Option<bool>,
    /// Its session settings take what a lead's sandbox lets through from the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) up_front: Option<bool>,
    /// How a lead's session is given the skills Althar chose: none, its sessions get none.
    #[serde(deserialize_with = "Option::deserialize")]
    pub skills: Option<Skills>,
    /// Whether a session's shell commands run in a sandbox Althar can rely on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) holds: Option<ways::Holds>,
    /// What its sessions wait for before `holds` and `session_meta` are asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) ready: Option<ways::Ready>,
    /// Why the program Althar brings for it can't run beside its adapter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) program: Option<ways::Program>,
    /// Where a session's shell is now, from its agent's own record.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) shell_folder: Option<ways::ShellFolder>,
    /// How it is held as the lead of a review of someone else's pull request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) reviewing: Option<Reviewing>,
    /// Session settings that make it judge permissions with no tool of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_judge: Option<PermissionJudge>,
    /// What its environment adds to keep the person's own MCP servers out of its sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) without_own_tools: Option<ways::WithoutOwnTools>,
    /// Where it finds skills, for an agent that doesn't say what it could see.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) skill_folders: Option<ways::SkillFolders>,
    /// Where the person keeps the skills it loads, for an agent that says what it could see.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) skills_kept_in: Option<ways::SkillsKeptIn>,
    /// What a session's process is given, after its own tools are taken away and a review's lead is held.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) session_env: Option<ways::SessionEnv>,
    /// Whose commands a message that starts with `/` may run: Althar's alone, where one of its own turns its asking off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Commands>,
    /// The words that open a message that is a failure, for an agent that ends its turn on one as if done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fails_in_text: Option<String>,
    /// What it does differently, for the support matrix.
    pub known_gaps: Vec<String>,
    /// What the runtime asks of it where agents differ.
    pub strategy: Strategy,
}

/// A loop of Althar's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Native {
    /// Copilot's, with its sign-ins kept by Althar.
    Copilot,
}

/// Where an agent comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Its adapter ships with Althar at a pinned version.
    Bundled,
    /// It is found on the machine.
    UserInstalled,
}

/// The modes Althar starts sessions in: none where the agent has no mode at all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Modes {
    /// Where it asks before acting: never a bypass mode.
    pub ask: Option<String>,
    /// Where it only reads.
    pub read_only: Option<String>,
    /// What a role that only reads runs in.
    pub reader: Option<String>,
}

/// The ids of an agent's session config options.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Options {
    /// Its mode's.
    pub mode: String,
    /// Its model's.
    pub model: String,
    /// Its effort's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// The effort that leaves a model at its own default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_effort: Option<String>,
    /// Options held at a value for a session's whole life: those that would approve without asking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<Texts>,
}

/// An agent's own sign-in, which its own tool owns: Althar runs its documented commands and reads what they print.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SignIn {
    /// What says whether it is signed in: without one, the first session says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) status: Option<Said>,
    /// Run when an older version rejected `status`'s flags.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) status_fallback: Option<Said>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) status_rejected: Option<ways::StatusRejected>,
    pub(super) read: ways::Said<ways::ReadSignIn>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) paid_by: Option<ways::Said<ways::PaidByOf>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) ends_at: Option<ways::EndsAt>,
    /// The providers it reaches, each with a sign-in of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub providers: Option<Providers>,
    /// What the person runs in a terminal to sign in: empty where it signs in only in Althar.
    pub login: String,
    /// The line versions before this major run instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub login_before: Option<LoginBefore>,
    /// What lists its sign-ins one by one with how each is paid for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) credentials: Option<Said>,
    /// Its sign-in as Althar runs it, without a terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_app: Option<InApp>,
    /// Its own sign-out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logout: Option<Logout>,
}

/// How a sign-in, or a provider's, is paid for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PaidBy {
    /// A plan.
    Plan,
    /// Per use, on a key.
    Key,
}

/// What an agent that reaches several providers says of them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Providers {
    pub(super) read: ways::ReadProviders,
    pub(super) of: ways::ProviderOf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) name: Option<ways::ProviderName>,
    /// The providers that are a plan with limits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plans: Option<Vec<String>>,
    /// Its own providers, paid as they always are whatever its listing says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always: Option<BTreeMap<String, PaidBy>>,
}

/// The line versions before a major run to sign in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoginBefore {
    /// The first major that takes the usual line.
    pub major: u32,
    /// What the ones before it run.
    pub line: String,
}

/// How Althar runs a sign-in without a terminal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InApp {
    /// How the program it runs is spoken to.
    pub kind: InAppKind,
    /// Where the person finishes it.
    pub ways: Vec<SignInWay>,
    /// What is run: none for one Althar runs itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) run: Option<Said>,
    /// The method asked for, where the agent has several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// What finds the address to open in what it prints: its first group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Link>,
}

/// How the program a sign-in runs is spoken to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InAppKind {
    /// Claude Code's own login, its page's code given back to it.
    ClaudeLogin,
    /// Codex's app-server.
    CodexAppServer,
    /// The agent's own ACP server, asked to authenticate.
    AcpAuthenticate,
    /// Althar's own, by a code the person types at the provider.
    CopilotDevice,
}

/// Where the person finishes a sign-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SignInWay {
    /// In this computer's browser.
    Browser,
    /// On any device, by a code.
    Device,
}

/// A pattern of JavaScript's, as the data has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    /// Its source.
    pub source: String,
    /// Its flags.
    pub flags: String,
}

/// An agent's own sign-out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Logout {
    pub(super) run: Said,
    /// The same, as the person would type it.
    pub line: String,
}

/// An agent's own control channel for plan usage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Usage {
    /// What it speaks.
    pub kind: UsageChannel,
    pub(super) run: Said,
}

/// What an agent's channel for plan usage speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UsageChannel {
    /// Codex's app-server.
    CodexAppServer,
    /// The server Copilot's SDK drives.
    CopilotSdkServer,
}

/// Where an agent keeps a sign-in: a folder of its own, a home, that a variable points it at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Home {
    /// Its usual account belongs to Althar, separately from the engine's own accounts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed: Option<bool>,
    /// The variable.
    pub variable: String,
    pub(super) usual: Folder,
    pub(super) shared: Shared,
    /// How many accounts it may have, where that isn't as many as the person adds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounts: Option<Accounts>,
}

/// How many accounts an agent may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Accounts {
    /// Its usual one alone, as a second would sign the first one out.
    One,
}

/// A folder worked out from the environment and the home folder (`~`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Folder {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variable: Option<String>,
    /// Where the variable is set, `<value>` being what it is set to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<String>,
    /// Whether one set to nothing counts as set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty: Option<bool>,
    /// Where it isn't.
    #[serde(rename = "else")]
    pub otherwise: String,
}

/// What of the usual folder a home Althar makes shares: never a sign-in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Shared {
    Only(Vec<String>),
    AllBut(Vec<String>),
}

/// How far an allow option reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AllowScope {
    /// This action.
    Once,
    /// The rest of the turn.
    Turn,
    /// The rest of the session.
    Session,
}

/// What an agent's permission options mean, by id. One that isn't listed falls back to its kind.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PermissionMeanings {
    /// Those that skip the action and carry the turn on.
    pub reject_and_continue: Vec<String>,
    /// Those that stop the turn.
    pub reject_and_stop: Vec<String>,
    /// The id it takes for a refusal that carries on, whether or not the request offers it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carry_on: Option<String>,
    /// How far each allow option reaches.
    pub allow_scopes: BTreeMap<String, AllowScope>,
    /// The start of the tool call ids on which a request is the model asking the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions: Option<String>,
    /// Where a refusal's reason reaches the model in the refused call's own result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_in_band: Option<bool>,
}

/// The service an agent's model runs on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    /// Its name.
    pub name: String,
    /// An address of its API that is asked whether it answers.
    pub url: String,
}

/// An agent's own helpers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnHelpers {
    /// Whether those that work in the background are switched off.
    pub off: bool,
    /// How.
    pub how: String,
    /// What it keeps within a turn.
    pub kept: String,
}

/// How a lead's session is given the skills Althar chose for its run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skills {
    /// How the folder of them is laid out.
    pub layout: SkillLayout,
    /// What it can do that a skill may need.
    pub capabilities: Vec<String>,
    /// How the session finds the folder.
    pub via: SkillsVia,
}

/// How a folder of skills is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkillLayout {
    /// As a plugin of Claude Code's.
    ClaudePlugin,
    /// Under `.agents/skills`.
    Agents,
    /// Each in a folder of its own.
    Plain,
}

/// How a session finds the folder of skills chosen for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", deny_unknown_fields)]
pub enum SkillsVia {
    /// Its `session_meta`.
    Meta,
    /// As a directory added to the session.
    Directory,
    /// What its environment adds over its own.
    Env {
        /// How that is worked out.
        env: ways::SkillsEnv,
    },
}

/// How an agent is held as the lead of a review of someone else's pull request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reviewing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<ways::ReviewingEnv>,
}

/// How an agent judges permissions with no tool of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PermissionJudge {
    /// What goes in `_meta` on its `session/new`.
    pub session_meta: Value,
}

/// Whose commands a message that starts with `/` may run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Commands {
    /// Althar's alone: the person's go as words.
    Althar,
}

/// The command an agent's launch, sign-in and version run by name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cli {
    /// Althar's verified engine is used, and no personal install replaces it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed: Option<bool>,
    /// The command by name, as on the person's PATH; `.exe` is added on Windows.
    pub name: String,
    /// Where npm installed it, its command is a Node script, which starts with the folder it was found in first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<bool>,
    /// The copy that ships with Althar.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) bundled: Option<ways::Bundled>,
    /// The variable an adapter that wraps it reads for which copy to drive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driven_by: Option<String>,
    /// That variable may name a copy out on the device, as well as one here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drives_out_there: Option<bool>,
    /// Where Althar can download it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download: Option<Download>,
    /// Whether a copy of the person's own is one its adapter can drive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) fits: Option<ways::Fits>,
    /// Its maker's page on installing it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guide: Option<String>,
}

/// Where Althar can download an agent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Download {
    /// The exact npm package its adapter's lockfile names.
    Npm(NpmDownload),
    /// Its releases on GitHub.
    GitHub(GitHubDownload),
    /// One version, from an address its maker gives.
    Pinned(PinnedDownload),
}

/// The exact npm package an adapter's lockfile names for this platform, checked by the integrity npm publishes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NpmDownload {
    /// True.
    pub npm: bool,
    /// The release its adapter needs.
    pub version: String,
    /// Each `platform-arch[-musl]`'s package.
    pub assets: BTreeMap<String, PinnedPackage>,
}

/// A package the lockfile pins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinnedPackage {
    /// Its name.
    pub name: String,
    /// Its version.
    pub version: String,
    /// The sha512 npm publishes for it.
    pub integrity: String,
    /// Where it is.
    pub tarball: String,
    /// The program in it.
    pub program: String,
    /// What of it is left out.
    pub prune: Vec<String>,
    /// How big its archive is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

/// An agent's latest release on GitHub, each file with the sha256 GitHub gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GitHubDownload {
    /// Its repository, owner/name.
    pub repository: String,
    /// Only releases whose tag starts so: the newest of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// The release's file for each `platform-arch`.
    pub assets: BTreeMap<String, String>,
    /// About how big the download is, as the person reads it.
    pub size: String,
}

/// One version of an agent, each file pinned by the sha256 it was seen with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinnedDownload {
    /// The version.
    pub version: String,
    /// Each `platform-arch`'s archive.
    pub assets: BTreeMap<String, PinnedArchive>,
    /// About how big the download is, as the person reads it.
    pub size: String,
}

/// A pinned archive, and each file it holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinnedArchive {
    /// Where it is.
    pub url: String,
    /// Its sha256.
    pub sha256: String,
    /// The sha256 of each file it holds, by name.
    pub files: BTreeMap<String, String>,
}

/// Where agents differ, as the runtime asks it: each a fact of the agent's, never its id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Strategy {
    /// It runs `/compact`, sent bare as a turn of its own.
    pub compacts: bool,
    /// What the person sends now is said in the turn it is at, where its connection says it takes that too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) steers: Option<bool>,
    /// How its plan's usage is read.
    pub usage: UsageRead,
    /// Its own channel is read on a timer only while the account works.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) usage_while_working: Option<bool>,
    /// The provider whose plan it runs on, where another agent's sign-in to it draws on the same week.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shares_week: Option<String>,
    /// Who makes the models it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    /// Its plan's own name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) switchers: Option<Vec<SwitcherSaid>>,
    /// What it shares of its usual folder is other programs' data, linked as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) shares_others: Option<bool>,
    /// The folder in Althar's profile its usual account is kept in where it runs out on the device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usual_on_device: Option<String>,
    /// How its sign-in is to a host the person names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in_host: Option<SignInHost>,
    /// Its own log of a session, read for a cause on this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) session_log: Option<ways::SessionLog>,
    /// How a message names one of its skills, where not as its commands are (`/name`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills_said_by: Option<String>,
}

/// How a plan's usage is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UsageRead {
    /// Its own channel, then its plan's endpoint.
    Channel,
    /// What its sessions say, then its plan's endpoint.
    Sessions,
    /// Its listing of the account's sign-ins, one a provider.
    Listing,
    /// Its plan's endpoint, or why it has none.
    Plan,
}

/// How a sign-in is to a host the person names, as a GitHub Enterprise tenant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignInHost {
    /// The variables that name the host.
    pub variables: Vec<String>,
    /// The flag its sign-in's line takes it by.
    pub flag: String,
}

/// A folder a switcher people use keeps an agent's accounts in, as the data has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SwitcherSaid {
    pub tool: String,
    pub within: Folder,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not: Option<Vec<String>>,
}

/// A folder a switcher people use keeps an agent's accounts in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Switcher {
    /// The switcher, as the person knows it.
    pub tool: String,
    /// The folder its accounts are in.
    pub within: String,
    /// Where they sit beside other folders, the start of each one's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    /// Folders named like an account's that aren't one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not: Option<Vec<String>>,
}

/// An entry as the data has it: what it says on every system, and what it says otherwise on one.
#[derive(Debug, Deserialize)]
pub(super) struct Placed {
    #[serde(flatten)]
    shared: crate::json::Fields,
}

impl Placed {
    /// The entry on a system.
    pub fn at(&self, place: Place) -> Result<Entry, serde_json::Error> {
        let mut fields = self.shared.clone();
        if let Some(mut on) = fields.shift_remove("on")
            && let Some(Value::Object(here)) = on.get_mut(place.name()).map(Value::take)
        {
            fields = crate::json::over(fields, here);
        }
        Entry::deserialize(Value::Object(fields))
    }
}

/// The variables of a command's environment, for what reads them.
pub(super) fn env_of(said: Option<&Said>) -> Variables {
    said.map(Said::plain)
        .map(|spec| spec.env)
        .unwrap_or_default()
}
