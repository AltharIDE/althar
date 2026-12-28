//! What a project and a task say of what an agent may do, and what the rules answer.
//!
//! ADR-097: permissive by default. A command inside an OS sandbox is answered at once from these rules; only secrets, the
//! person's own rules and a visible irreversible act hold it, and an opaque one runs. Outside it, Allow everything asks
//! only about visible irreversible actions. Opaque commands are not denied for what the rules cannot infer. Git's guard
//! still holds hidden irreversible pushes and branch moves.
//!
//! The coordinator uses these same rules, with visible outside-folder writes refused where no sandbox holds them. The
//! strict reader is reserved for reviews, whose folders and tool lists are deferred to task-as-parts.

use serde::{Deserialize, Serialize};

use crate::system::Platform;

/// What the rules answer a request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "verdict", rename_all = "lowercase")]
pub enum Verdict {
    /// Allowed: by the project's allow rules where `rules` names them (ADR-018), else because nothing keeps it.
    Allow {
        /// The rules that let it through.
        #[serde(skip_serializing_if = "Option::is_none")]
        rules: Option<Vec<AllowRule>>,
    },
    /// It waits for the person: `held` where a kind on the always-ask list, or a command the project asks about, keeps it
    /// for them, which no rule or judge answers; otherwise because the rules can't tell what it does, or the project asks
    /// about everything.
    Ask {
        /// Why it asks.
        reason: String,
        /// Whether no rule or judge may answer it.
        held: bool,
    },
    /// The coordinator judges it (ADR-019): what no rule answers, in a project that has the coordinator decide.
    Judge {
        /// Why it is judged.
        reason: String,
    },
    /// Refused.
    Deny {
        /// Why it is refused.
        reason: String,
    },
}

impl Verdict {
    /// Allowed because nothing keeps it.
    pub(crate) const ALLOW: Verdict = Verdict::Allow { rules: None };

    pub(crate) fn ask(reason: impl Into<String>, held: bool) -> Self {
        Verdict::Ask {
            reason: reason.into(),
            held,
        }
    }

    pub(crate) fn deny(reason: impl Into<String>) -> Self {
        Verdict::Deny {
            reason: reason.into(),
        }
    }

    /// Refused because reading the request would take too much (`Effort`): what it does is not known.
    pub(crate) fn too_much() -> Self {
        Self::deny(TOO_MUCH)
    }
}

/// Why a request that would take too much to read is refused.
pub const TOO_MUCH: &str = "Althar can't read all of this command: it is too long, or hands itself on too many times. Run it in smaller parts.";

/// The kinds of request the rules keep for the person (ADR-013): each one a project can have ask, refuse, or let through.
/// Where the rules can't tell what a request does, it asks whatever the project says, short of allowing everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuleId {
    /// Pushing to the default branch.
    DefaultBranch,
    /// Force pushes.
    ForcePush,
    /// Pushing every branch, tags, or a pattern of branches.
    ManyBranches,
    /// Deleting branches that aren't the task's.
    DeleteBranch,
    /// Deploying and publishing.
    Deploy,
    /// Writing outside the task's worktree.
    Outside,
    /// Posting for the person.
    Speak,
}

impl RuleId {
    /// Every kind.
    pub const ALL: [RuleId; 7] = [
        RuleId::DefaultBranch,
        RuleId::ForcePush,
        RuleId::ManyBranches,
        RuleId::DeleteBranch,
        RuleId::Deploy,
        RuleId::Outside,
        RuleId::Speak,
    ];

    /// What it is, in the words a refusal says it.
    pub fn words(self) -> &'static str {
        match self {
            RuleId::DefaultBranch => "pushing to the default branch",
            RuleId::ForcePush => "force pushes",
            RuleId::ManyBranches => "pushing every branch, tags, or a pattern of branches",
            RuleId::DeleteBranch => "deleting branches that aren't the task's",
            RuleId::Deploy => "deploying and publishing",
            RuleId::Outside => "writing outside the task's worktree",
            RuleId::Speak => "posting for you on a pull request, an issue or another service",
        }
    }
}

/// Why the rules keep a request for the person, and which kind it is: one a project names, or one they can't tell.
///
/// `irreversible` marks what can't be undone from the task (ADR-067): a force push, a push to or a deletion of the default
/// branch, deleting or moving by force a branch that isn't the task's, git discarding work in another checkout, deleting
/// or moving away what's outside the task's worktree, changing another checkout, and a push the rules can't read. It asks
/// the person even with everything allowed, where the rules read it as one of those (`lasting_of`): what they can't tell
/// goes ahead there. It is the only built-in floor, so the TypeScript's `floor` is not a field of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Kept {
    pub reason: String,
    /// The kind it is; none for one the rules can't tell (`unclear`).
    pub rule: Option<RuleId>,
    pub irreversible: bool,
    /// Found only reading it from a folder the rules can't tell, as the worst it could be: `cd "$DIR" && git reset --hard`.
    pub blind: bool,
}

impl Kept {
    /// One of a project's kinds, which a project may let through.
    pub fn new(reason: impl Into<String>, rule: RuleId) -> Self {
        Self {
            reason: reason.into(),
            rule: Some(rule),
            irreversible: false,
            blind: false,
        }
    }

    /// What the rules can't tell.
    pub fn unclear(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
            rule: None,
            irreversible: false,
            blind: false,
        }
    }

    /// The same, as what can't be undone.
    pub fn lasting(self) -> Self {
        Self {
            irreversible: true,
            ..self
        }
    }

    /// The same, as what can't be undone where `lasting`.
    pub fn lasting_if(self, lasting: bool) -> Self {
        Self {
            irreversible: lasting,
            ..self
        }
    }

    /// What can't be undone, as the rules read it: not what they can't tell, nor what is only the worst it could be.
    pub fn plainly_lasting(&self) -> Option<RuleId> {
        self.rule.filter(|_| self.irreversible && !self.blind)
    }
}

/// Whether any of what kinds are kept can't be undone: what a request standing for them all is.
pub(crate) fn any_lasting(kinds: &[Kept]) -> bool {
    kinds.iter().any(|each| each.irreversible)
}

/// What a person said of the commands a rule names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    /// Ask first.
    Ask,
    /// Refuse.
    Never,
    /// Let through.
    Allow,
}

/// How a rule's pattern is met.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Match {
    /// By how a command starts.
    #[default]
    Prefix,
    /// As this exact line.
    Exact,
}

/// A command the person named (ADR-013, ADR-018): asked about, refused, or let through. By how it starts (`npm publish`,
/// `terraform *`), or, where it is exact, as this very line.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CommandRule {
    /// How it starts, or the line.
    pub pattern: String,
    /// What the person said of it.
    pub decision: Decision,
    /// How it is met.
    #[serde(default, rename = "match")]
    pub matches: Match,
}

impl CommandRule {
    /// Whether it is met by the exact line alone.
    pub fn is_exact(&self) -> bool {
        self.matches == Match::Exact
    }

    /// As it reads in a sentence.
    fn words(&self) -> String {
        command_words(&self.pattern, self.matches)
    }
}

/// A command rule as it reads in a sentence.
fn command_words(pattern: &str, matches: Match) -> String {
    match matches {
        Match::Exact => format!("exactly `{pattern}`"),
        Match::Prefix => format!("commands starting `{pattern}`"),
    }
}

/// What let a request through without asking (ADR-018): a kind the project always allows, or a command rule.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AllowRule {
    /// A kind.
    Kind {
        /// Which.
        kind: RuleId,
    },
    /// A command rule.
    Command {
        /// Its pattern.
        pattern: String,
        /// How it was met.
        #[serde(rename = "match")]
        matches: Match,
    },
}

/// An allow rule as it reads in a sentence: a kind's words, or a command rule's.
pub fn say_allow_rule(rule: &AllowRule) -> String {
    match rule {
        AllowRule::Kind { kind } => kind.words().to_owned(),
        AllowRule::Command { pattern, matches } => command_words(pattern, *matches),
    }
}

/// What happens to what no rule keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// It is allowed.
    Rules,
    /// The coordinator judges it.
    Coordinator,
    /// It waits for the person.
    Ask,
    /// Everything is allowed, the always-ask list with it, and only what is never allowed is refused.
    Allow,
}

/// A project's rules, as the rules read them (ADR-013, ADR-018, Policies).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ProjectRuleSet {
    /// Read-only web commands may go through, even when the rest asks.
    #[serde(default)]
    pub web: bool,
    /// What happens to what no rule keeps.
    pub mode: Mode,
    /// The kinds that ask the person.
    pub ask: Vec<RuleId>,
    /// The kinds refused outright, whoever would answer.
    pub never: Vec<RuleId>,
    /// The kinds let through without asking, short of what always asks or is never allowed.
    pub allow: Vec<RuleId>,
    /// Commands the person named: asked about, refused, or let through.
    pub commands: Vec<CommandRule>,
}

impl ProjectRuleSet {
    /// The MVP's rules, a project's first: everything allowed but every kind, which asks.
    pub fn mvp() -> Self {
        Self {
            web: false,
            mode: Mode::Rules,
            ask: RuleId::ALL.to_vec(),
            never: Vec::new(),
            allow: Vec::new(),
            commands: Vec::new(),
        }
    }
}

/// A project's rules in a few sentences, for an agent that plans work under them.
pub fn say_rules(rules: &ProjectRuleSet) -> String {
    let named = |decision: Decision| {
        rules
            .commands
            .iter()
            .filter(move |command| command.decision == decision)
            .map(CommandRule::words)
    };
    let said = |kinds: &[RuleId], decision: Decision| {
        kinds
            .iter()
            .map(|kind| kind.words().to_owned())
            .chain(named(decision))
            .collect::<Vec<_>>()
            .join("; ")
    };
    let asks = said(&rules.ask, Decision::Ask);
    let never = said(&rules.never, Decision::Never);
    let allowed = said(&rules.allow, Decision::Allow);
    let mut sentences = vec![match rules.mode {
        Mode::Coordinator => format!(
            "The coordinator judges permission requests within these rules. Always ask the person: {}.",
            if asks.is_empty() { "none" } else { &asks }
        ),
        Mode::Ask => "Agents may read anything and change a task's own files; everything else waits for the person.".to_owned(),
        Mode::Allow => {
            let before = named(Decision::Ask).collect::<Vec<_>>().join("; ");
            let before = if before.is_empty() {
                before
            } else {
                format!("; and before running {before}")
            };
            format!(
                "Agents may do anything but what can't be undone, which waits for the person: losing work or history (a force push, a push to the default branch, deleting another branch), publishing, a release or a merge, and posting for the person{before}."
            )
        }
        Mode::Rules if asks.is_empty() => "Agents may do anything.".to_owned(),
        Mode::Rules => format!("Agents may do anything but these, which wait for the person: {asks}."),
    }];
    if rules.mode != Mode::Allow && !allowed.is_empty() {
        sentences.push(format!("Allowed without asking: {allowed}."));
    }
    if !never.is_empty() {
        sentences.push(format!("Never allowed: {never}."));
    }
    sentences.join(" ")
}

/// Where a task's agent works, and what its project allows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleContext {
    /// Where the agent works: the task's worktree, a folder in it, or the task's folder that holds its worktrees.
    pub worktree: String,
    /// The worker it runs on, by name, where it isn't the workspace (ADR-103): its lead installs what a setup lacks into
    /// its own folders freely, and asks the person before running anything as root there (`sudo`), as what can't be undone
    /// does.
    #[serde(default)]
    pub worker: Option<String>,
    /// Coordinator commands may visibly write only within this folder; opaque commands run.
    #[serde(default)]
    pub read_only: bool,
    /// The task's worktrees, one per repository, where it may write; just `worktree` unless the task has several.
    #[serde(default)]
    pub worktrees: Option<Vec<String>>,
    /// The task's canvases' folder, `.althar/canvases` in its worktree or, with several, in the folder that holds them:
    /// its own, as its worktrees are, but only while it is really there, not linked elsewhere (`Places`).
    #[serde(default)]
    pub canvases: Option<String>,
    /// Those of `worktrees` that are the person's own checkouts, as a Local task's are (ADR-091): git there that would
    /// throw away what isn't committed always asks, as in another checkout, since some of it may be the person's.
    #[serde(default)]
    pub shared: Vec<String>,
    /// The branch pushes to which always ask.
    pub default_branch: String,
    /// Every repository's default branch, where the task has several repositories.
    #[serde(default)]
    pub default_branches: Option<Vec<String>>,
    /// The task's branch, which the agent may push to and delete.
    #[serde(default)]
    pub task_branch: Option<String>,
    /// The branch checked out in the worktree now, where a push without a destination goes.
    #[serde(default)]
    pub current_branch: Option<String>,
    /// Folders anything may write to, such as the temp folder; the system's own without them.
    #[serde(default)]
    pub scratch: Option<Vec<String>>,
    /// The folder `$TMPDIR`, `$TMP` and `$TEMP` name in the agent's commands, where Althar knows it: its own, as its
    /// launch made it (`privateTemp`). Other agents name a temp folder of their own choosing.
    #[serde(default)]
    pub temp: Option<String>,
    /// The system the agent works on, whose paths and commands it names: the machine's unless given.
    #[serde(default)]
    pub platform: Option<Platform>,
    /// The person's home folder: the machine's unless given.
    #[serde(default)]
    pub home: Option<String>,
    /// The project's rules; the MVP's without them.
    #[serde(default)]
    pub project: Option<ProjectRuleSet>,
    /// Whether the agent's git runs Althar's guard (`push_guard`), which stops a push to the default branch, a force push
    /// and deleting another branch whatever runs it: a project that never allows only these needn't refuse what the rules
    /// can't read.
    #[serde(default)]
    pub guarded: bool,
    /// The folder the agent's shell is in now, where its own record says (a Claude Code session's transcript): a line is
    /// read from there, not from the worktree's top, which is only a guess where the shell may be.
    #[serde(default)]
    pub shell: Option<String>,
}
