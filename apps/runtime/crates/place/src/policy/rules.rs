//! A project's rules as a revision holds them (packages/runtime/src/policy/policies.ts; docs/architecture/05, ADR-013):
//! who answers agents' requests and what the person keeps for themselves, how a task ends, what a usage limit does, and
//! the agents' accounts. What a revision doesn't say is what holds without it, each said here once.

use althar_record::json::Json;
use althar_rt_store::ReadError;
use althar_rules::context::{CommandRule, Decision, Match, Mode, ProjectRuleSet, RuleId};
use althar_wire::generated::{AccountStrategy, AfterMergeRule, TaskEnd, UsageLimit, WorksIn};
use serde::{Deserialize, Deserializer, Serialize};

/// What holds of what no rule keeps, as a revision says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Permissions {
    /// It is allowed.
    Rules,
    /// The coordinator judges it.
    Coordinator,
    /// It waits for the person.
    Ask,
    /// Everything is allowed: an earlier revision's word for what `allow_everything` says now, over the first mode.
    Allow,
}

/// A command the person named, as a revision keeps it: by the whole line, or by how it starts without `match`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedCommand {
    pub pattern: String,
    pub decision: Decision,
    #[serde(rename = "match", default, skip_serializing_if = "Option::is_none")]
    pub matches: Option<Match>,
}

impl NamedCommand {
    /// How it is met.
    pub fn met(&self) -> Match {
        self.matches.unwrap_or_default()
    }

    /// Whether it names the same words as another, met the same way.
    pub fn same(&self, pattern: &str, met: Match) -> bool {
        self.pattern == pattern && self.met() == met
    }
}

/// What may be done with skill and OpenSpec files in a project's repositories: each off, unless the person said so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepositoryFiles {
    pub write_skills: bool,
    pub write_open_spec: bool,
    pub push_protected: bool,
}

/// The accounts each agent may use, by agent, in the order they were said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnlyAccounts(pub Vec<(String, Vec<String>)>);

impl OnlyAccounts {
    /// Those an agent may use; none where every one of its accounts may be.
    pub fn of(&self, agent_id: &str) -> Option<&[String]> {
        let of = |(agent, _): &&(String, Vec<String>)| agent == agent_id;
        self.0.iter().find(of).map(|(_, only)| only.as_slice())
    }
}

impl Serialize for OnlyAccounts {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.0.iter().map(|(agent, only)| (agent, only)))
    }
}

impl<'de> Deserialize<'de> for OnlyAccounts {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let kept = Json::deserialize(deserializer)?;
        let refused = || serde::de::Error::custom("not accounts by agent");
        let accounts = |(agent, only): &(String, Json)| {
            let Json::List(only) = only else { return None };
            let named = |one: &Json| match one {
                Json::Text(id) => Some(id.clone()),
                _ => None,
            };
            let only: Option<Vec<String>> = only.iter().map(named).collect();
            Some((agent.clone(), only?))
        };
        let all: Option<Vec<_>> = kept
            .fields()
            .ok_or_else(refused)?
            .iter()
            .map(accounts)
            .collect();
        all.map(Self).ok_or_else(refused)
    }
}

/// An agent's accounts here (ADR-012): whether work moves on to the next as one runs out, and which each may use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRule {
    pub rotate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strategy: Option<AccountStrategy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<OnlyAccounts>,
}

/// What the person added to a list Althar works out, and took from it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edits {
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

/// What the person changed of what leads' sandboxes let through from the start.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxEdits {
    /// The commands they run outside it, by how they start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Edits>,
    /// The hosts they reach without asking.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosts: Option<Edits>,
}

/// A revision's rules, its fields in the order a revision read back has them. A kind it names that is none of the rules' is
/// kept, and read as [`ProjectRules::rule_set`] says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRules {
    /// Who said them: `mvp`, `defaults` or `person`.
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Permissions>,
    /// Everything is allowed (ADR-043): only what can't be undone from the task still waits for the person (ADR-067), and
    /// what is never allowed is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_everything: Option<bool>,
    /// The kinds that always ask the person.
    pub always_ask: Vec<String>,
    /// The kinds refused outright.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub never: Option<Vec<String>>,
    /// The kinds let through without asking (ADR-018).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_allow: Option<Vec<String>>,
    /// The commands the person named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<NamedCommand>>,
    /// How a task ends when its plan doesn't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<TaskEnd>,
    /// Whether a task's lead resolves a conflict with its default branch on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolve_conflicts: Option<bool>,
    /// Whether what a lead commits goes up to its open pull request as its turn ends (ADR-072).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub push_commits: Option<bool>,
    /// Whether a task's screenshots go up to its open pull request on their own (ADR-077).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_screenshots: Option<bool>,
    /// The bots whose words on a task's pull request its lead hears, by their accounts in small letters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trusted_bots: Option<Vec<String>>,
    /// Whether project leads and reviewers read the web.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leads_reach_web: Option<bool>,
    /// How a task's branch is named, over what each repository's docs say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_pattern: Option<String>,
    /// How its pull request's title is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_pattern: Option<String>,
    /// What may be done with skill and OpenSpec files in its repositories.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository_files: Option<RepositoryFiles>,
    /// Whether a task's issue is moved along with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub move_issues: Option<bool>,
    /// Whether a task's pull request is linked on the issue it came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_issues: Option<bool>,
    /// What a review after the merge brings back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_merge_review: Option<AfterMergeRule>,
    /// Where new tasks start (ADR-091).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub works_in: Option<WorksIn>,
    /// What a usage limit does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage_limit: Option<UsageLimit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounts: Option<AccountRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sandbox: Option<SandboxEdits>,
}

impl ProjectRules {
    /// The MVP's rules, a project's first revision: every kind asks, the rest is allowed.
    pub fn first() -> Self {
        let kinds = RuleId::ALL.into_iter().map(kind_word).collect();
        Self {
            source: "mvp".to_owned(),
            always_ask: kinds,
            allow_everything: Some(true),
            ..Self::default()
        }
    }

    /// A revision's, as its row keeps them.
    pub fn read(kept: &str) -> Result<Self, ReadError> {
        serde_json::from_str(kept)
            .map_err(|error| ReadError::unreadable("a project's rules", error))
    }

    /// Them as JSON, in the order a revision read back has them.
    pub fn json(&self) -> Result<Json, ReadError> {
        let unreadable = |error| ReadError::unreadable("a project's rules", error);
        let text = serde_json::to_string(self).map_err(unreadable)?;
        Json::parse(&text).map_err(unreadable)
    }

    /// Whether everything is allowed: by the switch, or as an earlier revision said it, as a mode.
    pub fn allows_everything(&self) -> bool {
        self.allow_everything == Some(true) || self.permissions == Some(Permissions::Allow)
    }

    /// What holds for what no rule keeps while everything isn't allowed: the first mode where it doesn't say.
    pub fn mode(&self) -> Mode {
        match self.permissions {
            None | Some(Permissions::Allow | Permissions::Rules) => Mode::Rules,
            Some(Permissions::Coordinator) => Mode::Coordinator,
            Some(Permissions::Ask) => Mode::Ask,
        }
    }

    /// Them as the rules read them; those the MVP wrote in words ask about every kind, as the MVP did.
    pub fn rule_set(&self) -> ProjectRuleSet {
        let named = |kinds: &Option<Vec<String>>| {
            let kinds = kinds.iter().flatten();
            kinds.filter_map(|kind| kind_of(kind)).collect()
        };
        let ask: Option<Vec<RuleId>> = self.always_ask.iter().map(|kind| kind_of(kind)).collect();
        let command = |named: &NamedCommand| CommandRule {
            pattern: named.pattern.clone(),
            decision: named.decision,
            matches: named.met(),
        };
        ProjectRuleSet {
            web: self.leads_reach_web.unwrap_or(true),
            mode: if self.allows_everything() {
                Mode::Allow
            } else {
                self.mode()
            },
            ask: ask.unwrap_or_else(|| RuleId::ALL.to_vec()),
            never: named(&self.never),
            allow: named(&self.always_allow),
            commands: self.commands.iter().flatten().map(command).collect(),
        }
    }

    /// What it allows of skill and OpenSpec files in its repositories.
    pub fn repository_files(&self) -> RepositoryFiles {
        self.repository_files.unwrap_or_default()
    }

    /// What a usage limit does: work moves on, unless the person chose.
    pub fn usage_limit(&self) -> UsageLimit {
        self.usage_limit.unwrap_or(UsageLimit::Move)
    }

    /// Whether a task's issue moves to In Progress as the task starts: it does unless the person turned it off.
    pub fn moves_issues(&self) -> bool {
        self.move_issues.unwrap_or(true)
    }

    /// Whether a task's pull request is linked on its issue as it opens: it is unless the person turned it off.
    pub fn links_issues(&self) -> bool {
        self.link_issues.unwrap_or(true)
    }

    /// What a review after the merge brings back: only major findings, unless the person chose.
    pub fn after_merge_review(&self) -> AfterMergeRule {
        self.after_merge_review.unwrap_or(AfterMergeRule::Major)
    }

    /// Where new tasks start: in a worktree of their own, unless the person chose Local.
    pub fn works_in(&self) -> WorksIn {
        self.works_in.unwrap_or(WorksIn::Worktree)
    }

    /// Whether the lead resolves a conflict on its own: it does unless the person turned it off.
    pub fn resolves_conflicts(&self) -> bool {
        self.resolve_conflicts != Some(false)
    }

    /// Whether a task's lead does, as the task says, else as its project's rules do.
    pub fn resolves_conflicts_for(&self, task: Option<bool>) -> bool {
        task.unwrap_or_else(|| self.resolves_conflicts())
    }

    /// Whether a lead's commits are pushed on their own: they are unless the person turned it off.
    pub fn pushes_commits(&self) -> bool {
        self.push_commits.unwrap_or(true)
    }

    /// Whether a task's screenshots are posted to its pull request on their own: not unless the person turned it on.
    pub fn posts_screenshots(&self) -> bool {
        self.post_screenshots == Some(true)
    }

    /// The bots the leads hear: none unless the person trusted one.
    pub fn trusted_bots(&self) -> &[String] {
        self.trusted_bots.as_deref().unwrap_or_default()
    }

    /// What it says of accounts: work moves among all of them, unless the person said otherwise.
    pub fn accounts(&self) -> AccountRule {
        self.accounts.clone().unwrap_or(AccountRule {
            rotate: true,
            strategy: None,
            only: None,
        })
    }

    /// Which account is chosen. Older rules chose the most room when switching was on, and the first account when it was
    /// off.
    pub fn account_strategy(&self) -> AccountStrategy {
        let accounts = self.accounts();
        match accounts.strategy {
            _ if !accounts.rotate => AccountStrategy::First,
            None | Some(AccountStrategy::First) => AccountStrategy::MostRoom,
            Some(chosen) => chosen,
        }
    }
}

/// A kind's word, as a revision keeps it.
pub(crate) fn kind_word(kind: RuleId) -> String {
    match serde_json::to_value(kind) {
        Ok(serde_json::Value::String(word)) => word,
        _ => String::new(),
    }
}

/// The kind a word is; none for one that is no kind.
fn kind_of(word: &str) -> Option<RuleId> {
    RuleId::ALL
        .into_iter()
        .find(|kind| kind_word(*kind) == word)
}

/// The rules an automation's run is decided by (`runRules`, packages/runtime/src/workspace/tasks/automated.ts): its
/// project's, everything allowed where it allows everything, and pushing to the default branch never allowed, which
/// allowing everything doesn't go past.
pub fn run_rules(mut project: ProjectRuleSet, allows_everything: bool) -> ProjectRuleSet {
    if allows_everything {
        project.mode = Mode::Allow;
    }
    if !project.never.contains(&RuleId::DefaultBranch) {
        project.never.push(RuleId::DefaultBranch);
    }
    project
}
