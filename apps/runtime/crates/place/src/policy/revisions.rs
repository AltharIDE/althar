//! The revisions of a project's rules (packages/runtime/src/policy/policies.ts): a new one for each change, never one
//! changed, recorded as a fact by whoever made it. A run cites the revision it went by.

use std::collections::HashSet;

use althar_domain::{AggregateType, kinds};
use althar_kit::errors::{ErrorCode, RuleOnAnotherListList};
use althar_kit::js;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Ledger, Writing, fields, set};
use althar_rt_store::reads::{Lane, first};
use althar_rt_store::{ActError, Instance, ReadError, Reads};
use althar_rules::always::{AlwaysDecision, AlwaysRule};
use althar_rules::context::{Decision, Match};
use althar_rules::hosts::{command_start_of, host_of};
use althar_wire::generated::{AccountStrategy, AfterMergeRule, TaskEnd, UsageLimit, WorksIn};

use super::rules::{
    AccountRule, Edits, NamedCommand, Permissions, ProjectRules, RepositoryFiles, SandboxEdits,
    kind_word,
};
use crate::settings::{NewProjectDefaults, new_project_defaults};

/// A project's rules as a revision has them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Revision {
    pub id: String,
    pub revision: i64,
    pub rules: ProjectRules,
}

/// The newest revision of a project's rules; none where it has none yet.
pub fn latest(connection: &Connection, project_id: &str) -> Result<Option<Revision>, ReadError> {
    let kept = first(
        connection,
        "SELECT id, revision, rules FROM policies WHERE project_id = ?1 ORDER BY revision DESC LIMIT 1",
        [project_id],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get_ref(2)?.as_str()?.to_owned(),
            ))
        },
    )?;
    kept.map(|(id, revision, rules)| {
        Ok(Revision {
            id,
            revision,
            rules: ProjectRules::read(&rules)?,
        })
    })
    .transpose()
}

/// The rules a revision holds, as a run cites them.
pub fn rules_of(connection: &Connection, policy_id: &str) -> Result<ProjectRules, ReadError> {
    let kept: String = first(
        connection,
        "SELECT rules FROM policies WHERE id = ?1",
        [policy_id],
        |row| row.get(0),
    )?
    .ok_or_else(|| ReadError::not_found("policy", policy_id))?;
    ProjectRules::read(&kept)
}

/// Whether a revision never said if everything is allowed: a project's from before ADR-097.
fn never_said(rules: &ProjectRules) -> bool {
    rules.allow_everything.is_none() && rules.permissions != Some(Permissions::Allow)
}

/// The order a project's first rules are written in, as they are put together: the built-in ones, then what the person
/// chose for new projects.
const MADE: [&str; 11] = [
    "source",
    "alwaysAsk",
    "allowEverything",
    "usageLimit",
    "accounts",
    "end",
    "pushCommits",
    "postScreenshots",
    "resolveConflicts",
    "moveIssues",
    "afterMergeReview",
];

/// A project's first rules in the order they are made in ([`MADE`]).
fn as_made(rules: Json) -> Json {
    let Json::Fields(mut fields) = rules else {
        return rules;
    };
    let place = |name: &str| MADE.iter().position(|made| *made == name);
    fields.sort_by_key(|(name, _)| place(name).unwrap_or(MADE.len()));
    Json::Fields(fields)
}

/// The order what a change adds to a project's rules is written in, after what they said already.
const ADDED: [&str; 22] = [
    "end",
    "branchPattern",
    "titlePattern",
    "permissions",
    "allowEverything",
    "alwaysAsk",
    "never",
    "alwaysAllow",
    "commands",
    "worksIn",
    "resolveConflicts",
    "pushCommits",
    "postScreenshots",
    "trustedBots",
    "leadsReachWeb",
    "usageLimit",
    "moveIssues",
    "linkIssues",
    "afterMergeReview",
    "repositoryFiles",
    "sandbox",
    "accounts",
];

/// A project's rules in the order a change leaves them: what `stood`, as it is read back, then what it adds ([`ADDED`]).
fn as_changed(rules: Json, stood: &Json) -> Json {
    let Json::Fields(mut fields) = rules else {
        return rules;
    };
    let added = |name: &str| ADDED.iter().position(|added| *added == name);
    fields.sort_by_key(|(name, _)| match stood.get(name) {
        Some(_) => (false, 0),
        None => (true, added(name).unwrap_or(ADDED.len())),
    });
    Json::Fields(fields)
}

/// Writes a revision of a project's rules after `stood`, its first where none does, recorded as a fact by whoever made it.
fn insert_revision(
    writing: &Writing<'_>,
    project_id: &str,
    stood: Option<&Revision>,
    rules: ProjectRules,
    actor_id: &str,
) -> Result<Revision, ActError> {
    let id = writing.id::<kinds::Policy>()?;
    let revision = stood.map_or(1, |stood| stood.revision + 1);
    let kept = match stood {
        None => as_made(rules.json()?),
        Some(stood) => as_changed(rules.json()?, &stood.rules.json()?),
    };
    writing.insert(&set!("policies";
        "id" => id.clone(),
        "project_id" => project_id.to_owned(),
        "revision" => revision,
        "rules" => kept.text(),
        "created_by_actor_id" => actor_id.to_owned(),
        "created_at" => writing.timestamp()?,
    ))?;
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Policy,
        aggregate_id: &id,
        revision: 1,
        kind: "policy.revised",
        payload: fields! { "revision" => revision, "rules" => kept },
        actor_id,
        command_id: None,
    })?;
    Ok(Revision {
        id,
        revision,
        rules,
    })
}

/// The project's rules now: its first, the MVP's, made when it has none. A project from before ADR-097 that never said
/// whether everything is allowed gets a revision with it on, once: the person's own off stays off, and their Never and Ask
/// me rules stay as they were.
pub fn current(
    writing: &Writing<'_>,
    instance: &Instance,
    project_id: &str,
) -> Result<Revision, ActError> {
    let known = writing.read(|connection| Ok::<_, ActError>(latest(connection, project_id)?))?;
    let by = &instance.system_id;
    match known {
        None => insert_revision(writing, project_id, None, ProjectRules::first(), by),
        Some(known) if never_said(&known.rules) => {
            let rules = ProjectRules {
                allow_everything: Some(true),
                ..known.rules.clone()
            };
            insert_revision(writing, project_id, Some(&known), rules, by)
        }
        Some(known) => Ok(known),
    }
}

/// The rules a project is made with: the first revision's, with what the person chose for new projects over the built-in.
/// Only what differs from the built-in is written, so a profile that chose nothing makes the same rules as always.
pub fn starting_rules(defaults: &NewProjectDefaults) -> ProjectRules {
    let built_in = NewProjectDefaults::default();
    let first = ProjectRules::first();
    let accounts = match defaults.account_strategy {
        _ if !defaults.rotate_accounts => Some(AccountRule {
            rotate: false,
            strategy: None,
            only: None,
        }),
        AccountStrategy::First | AccountStrategy::MostRoom => None,
        chosen => Some(AccountRule {
            rotate: true,
            strategy: Some(chosen),
            only: None,
        }),
    };
    let chosen = ProjectRules {
        usage_limit: differs(defaults.usage_limit, built_in.usage_limit),
        accounts,
        end: differs(defaults.end, built_in.end),
        push_commits: differs(defaults.push_commits, built_in.push_commits),
        post_screenshots: differs(defaults.post_screenshots, built_in.post_screenshots),
        resolve_conflicts: differs(defaults.resolve_conflicts, built_in.resolve_conflicts),
        move_issues: differs(defaults.move_issues, built_in.move_issues),
        after_merge_review: differs(defaults.after_merge_review, built_in.after_merge_review),
        ..first.clone()
    };
    if chosen == first {
        return first;
    }
    ProjectRules {
        source: "defaults".to_owned(),
        ..chosen
    }
}

fn differs<T: PartialEq>(chosen: T, built_in: T) -> Option<T> {
    (chosen != built_in).then_some(chosen)
}

/// A new project's first rules, from what the person chose for new projects; later changes are the project's own. This
/// computer's place for chats with no project (`computer`) has everything allowed, whatever they chose: its chats work on
/// the computer as the person can, and what can't be undone, as deleting or moving away what isn't theirs, still asks.
pub fn seed_rules(
    writing: &Writing<'_>,
    instance: &Instance,
    project_id: &str,
    computer: bool,
) -> Result<(), ActError> {
    let defaults =
        writing.read(|connection| Ok::<_, ActError>(new_project_defaults(connection)?))?;
    let mut rules = starting_rules(&defaults);
    if computer {
        rules.allow_everything = Some(true);
    }
    insert_revision(writing, project_id, None, rules, &instance.system_id)?;
    Ok(())
}

/// The rules with one an "always" answer keeps (ADR-018): a never in place of an allow for the same words, an allow only
/// where nothing is kept for them, and a kind on its list (a never takes it off the allowed).
pub fn with_remembered(mut rules: ProjectRules, rule: &AlwaysRule) -> ProjectRules {
    match rule {
        AlwaysRule::Kind { kind, decision } => {
            let word = kind_word(*kind);
            let holds =
                |kinds: &Option<Vec<String>>| kinds.iter().flatten().any(|kind| *kind == word);
            if *decision == AlwaysDecision::Allow {
                // Kept already; or never allowed, which a card can't loosen.
                if !holds(&rules.always_allow) && !holds(&rules.never) {
                    rules.always_allow.get_or_insert_default().push(word);
                }
                return rules;
            }
            if let Some(allow) = rules.always_allow.as_mut() {
                allow.retain(|kind| *kind != word);
            }
            let never = rules.never.get_or_insert_default();
            if !never.contains(&word) {
                never.push(word);
            }
        }
        AlwaysRule::Command {
            pattern,
            matches,
            decision,
        } => {
            let decision = match decision {
                AlwaysDecision::Allow => Decision::Allow,
                AlwaysDecision::Never => Decision::Never,
            };
            let same = |each: &NamedCommand| each.same(pattern, *matches);
            // Kept already; or an allow over the same words that always ask or are never allowed, which a card can't loosen.
            let holds = |each: &NamedCommand| {
                same(each) && (each.decision == decision || decision == Decision::Allow)
            };
            if rules.commands.iter().flatten().any(holds) {
                return rules;
            }
            let commands = rules.commands.get_or_insert_default();
            commands.retain(|each| !same(each));
            commands.push(NamedCommand {
                pattern: pattern.clone(),
                decision,
                matches: Some(*matches).filter(|matches| *matches == Match::Exact),
            });
        }
    }
    rules
}

/// What can be taken back as well as said: to deciding by the code host, or to what the repositories say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Said<T> {
    /// Not said: it stays as it is.
    #[default]
    Not,
    /// Taken back.
    Back,
    /// Said.
    As(T),
}

/// What the person may change of a project's rules, at once: what isn't given stays as it is.
#[derive(Clone, Debug, Default)]
pub struct RulesChange {
    pub permissions: Option<Permissions>,
    pub allow_everything: Option<bool>,
    pub always_ask: Option<Vec<String>>,
    pub never: Option<Vec<String>>,
    pub always_allow: Option<Vec<String>>,
    pub commands: Option<Vec<NamedCommand>>,
    pub end: Said<TaskEnd>,
    pub resolve_conflicts: Option<bool>,
    pub push_commits: Option<bool>,
    pub post_screenshots: Option<bool>,
    pub trusted_bots: Option<Vec<String>>,
    pub leads_reach_web: Option<bool>,
    pub branch_pattern: Said<String>,
    pub title_pattern: Said<String>,
    pub repository_files: Option<RepositoryFiles>,
    pub move_issues: Option<bool>,
    pub link_issues: Option<bool>,
    pub after_merge_review: Option<AfterMergeRule>,
    pub works_in: Option<WorksIn>,
    pub usage_limit: Option<UsageLimit>,
    pub accounts: Option<AccountRule>,
    pub sandbox: Option<SandboxEdits>,
}

/// What stands once something said, where it was.
fn said<T>(change: Option<T>, stood: Option<T>) -> Option<T> {
    change.or(stood)
}

/// What stands of a pattern once something said of it: one of nothing but space takes it back.
fn said_pattern(change: Said<String>, stood: Option<String>) -> Option<String> {
    match change {
        Said::Not => stood,
        Said::Back => None,
        Said::As(typed) => Some(js::trim(&typed).to_owned()).filter(|typed| !typed.is_empty()),
    }
}

/// The commands as they are kept: a rule by how a command starts reads its words; an exact one keeps the line as it is,
/// quotes and all. One of nothing but space isn't one.
fn tidied(commands: Vec<NamedCommand>) -> Vec<NamedCommand> {
    let tidy = |rule: NamedCommand| {
        let exact = rule.met() == Match::Exact;
        let typed = js::trim(&rule.pattern);
        let pattern = if exact {
            typed.to_owned()
        } else {
            let words = typed.split(js::is_space).filter(|word| !word.is_empty());
            words.collect::<Vec<_>>().join(" ")
        };
        (!pattern.is_empty()).then_some(NamedCommand {
            pattern,
            decision: rule.decision,
            matches: exact.then_some(Match::Exact),
        })
    };
    commands.into_iter().filter_map(tidy).collect()
}

/// An allow for words the rules ask about or never allow, which would replace what comes first or sit beside it doing
/// nothing: refused, naming the list the words are on.
fn on_another_list(stood: &[NamedCommand], given: &[NamedCommand]) -> Option<ErrorCode> {
    let allows = given.iter().filter(|rule| rule.decision == Decision::Allow);
    allows.into_iter().find_map(|rule| {
        let kept = stood.iter().chain(given).find(|other| {
            other.decision != Decision::Allow && other.same(&rule.pattern, rule.met())
        })?;
        Some(ErrorCode::RuleOnAnotherList {
            pattern: rule.pattern.clone(),
            exact: rule.met() == Match::Exact,
            list: match kept.decision {
                Decision::Never => RuleOnAnotherListList::Never,
                _ => RuleOnAnotherListList::Ask,
            },
        })
    })
}

/// A list's edits as kept: each entry tidied, once, dropping what isn't one; an entry on both sides stays added.
fn kept_edits(edits: &Edits, tidy: impl Fn(&str) -> Option<String>) -> Edits {
    let once = |typed: &[String]| {
        let mut met = HashSet::new();
        let tidied = typed.iter().filter_map(|each| tidy(each));
        tidied
            .filter(|each| met.insert(each.clone()))
            .collect::<Vec<_>>()
    };
    let added = once(&edits.added);
    let mut removed = once(&edits.removed);
    removed.retain(|each| !added.contains(each));
    Edits { added, removed }
}

/// The sandbox's edits with what changed of them: a list given replaces that list, whole; the other stays.
fn sandbox_with(stood: Option<SandboxEdits>, change: &SandboxEdits) -> SandboxEdits {
    let stood = stood.unwrap_or_default();
    let commands = change
        .commands
        .as_ref()
        .map(|edits| kept_edits(edits, command_start_of));
    let hosts = change
        .hosts
        .as_ref()
        .map(|edits| kept_edits(edits, host_of));
    SandboxEdits {
        commands: said(commands, stood.commands),
        hosts: said(hosts, stood.hosts),
    }
}

impl RulesChange {
    /// The rules with this change in them.
    fn over(self, mut rules: ProjectRules) -> ProjectRules {
        // An earlier revision's allow mode is the switch now, over the first mode, so turning it off leaves a mode that
        // holds.
        if rules.permissions == Some(Permissions::Allow) {
            rules.permissions = None;
            rules.allow_everything = Some(true);
        }
        let sandbox = match &self.sandbox {
            Some(change) => Some(sandbox_with(rules.sandbox, change)),
            None => rules.sandbox,
        };
        ProjectRules {
            source: "person".to_owned(),
            permissions: said(self.permissions, rules.permissions),
            allow_everything: said(self.allow_everything, rules.allow_everything),
            always_ask: self.always_ask.unwrap_or(rules.always_ask),
            never: said(self.never, rules.never),
            always_allow: said(self.always_allow, rules.always_allow),
            commands: said(self.commands, rules.commands),
            end: match self.end {
                Said::Not => rules.end,
                Said::Back => None,
                Said::As(end) => Some(end),
            },
            resolve_conflicts: said(self.resolve_conflicts, rules.resolve_conflicts),
            push_commits: said(self.push_commits, rules.push_commits),
            post_screenshots: said(self.post_screenshots, rules.post_screenshots),
            trusted_bots: said(self.trusted_bots, rules.trusted_bots),
            leads_reach_web: said(self.leads_reach_web, rules.leads_reach_web),
            branch_pattern: said_pattern(self.branch_pattern, rules.branch_pattern),
            title_pattern: said_pattern(self.title_pattern, rules.title_pattern),
            repository_files: said(self.repository_files, rules.repository_files),
            move_issues: said(self.move_issues, rules.move_issues),
            link_issues: said(self.link_issues, rules.link_issues),
            after_merge_review: said(self.after_merge_review, rules.after_merge_review),
            works_in: said(self.works_in, rules.works_in),
            usage_limit: said(self.usage_limit, rules.usage_limit),
            accounts: said(self.accounts, rules.accounts),
            sandbox,
        }
    }
}

/// Who changes a project's rules.
pub struct Reviser<'a> {
    pub instance: &'a Instance,
    pub actor_id: &'a str,
}

impl Reviser<'_> {
    /// A new revision of the project's rules, where the change makes one: none for what they say already. Read, changed and
    /// written in one transaction, so two changes made at once each build on the other.
    fn revise(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        change: impl FnOnce(&Revision) -> Result<Option<ProjectRules>, ActError>,
    ) -> Result<(), ActError> {
        let now = self.current(writing, project_id)?;
        if let Some(next) = change(&now)? {
            insert_revision(writing, project_id, Some(&now), next, self.actor_id)?;
        }
        Ok(())
    }

    /// The project's rules now: its first made where it has none yet.
    pub fn current(&self, writing: &Writing<'_>, project_id: &str) -> Result<Revision, ActError> {
        writing.read(|connection| {
            let sql = "SELECT 1 FROM projects WHERE id = ?1";
            first(connection, sql, [project_id], |_| Ok(()))?
                .ok_or_else(|| ActError::not_found("project", project_id))
        })?;
        current(writing, self.instance, project_id)
    }

    /// What a usage limit does in the project.
    pub fn set_usage_limit(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        limit: UsageLimit,
    ) -> Result<(), ActError> {
        self.revise(writing, project_id, |now| {
            Ok((now.rules.usage_limit() != limit).then(|| ProjectRules {
                usage_limit: Some(limit),
                ..now.rules.clone()
            }))
        })
    }

    /// What the project's rules say of agents' accounts: how it picks among them stays as the person chose it, where this
    /// doesn't say.
    pub fn set_accounts(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        accounts: AccountRule,
    ) -> Result<(), ActError> {
        self.revise(writing, project_id, |now| {
            let stood = now.rules.accounts();
            let accounts = AccountRule {
                strategy: accounts.strategy.or_else(|| stood.strategy),
                ..accounts
            };
            Ok((stood != accounts).then(|| ProjectRules {
                accounts: Some(accounts),
                ..now.rules.clone()
            }))
        })
    }

    /// Keeps a rule an "always" answer made, recorded as whoever answered: none where it holds already.
    pub fn remember(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        rule: &AlwaysRule,
    ) -> Result<(), ActError> {
        self.revise(writing, project_id, |now| {
            let next = with_remembered(now.rules.clone(), rule);
            Ok((next != now.rules).then(|| ProjectRules {
                source: "person".to_owned(),
                ..next
            }))
        })
    }

    /// What the person changed of the project's rules, and them as they are now: no revision where nothing changed. Given
    /// the revision the change was made against, it is refused where the rules have moved on since, so a list replaced
    /// whole never drops a rule kept meanwhile. An allow for words the rules ask about or never allow is refused.
    pub fn set(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        change: RulesChange,
        expected: Option<i64>,
    ) -> Result<ProjectRules, ActError> {
        let mut said = None;
        self.revise(writing, project_id, |now| {
            if expected.is_some_and(|expected| expected != now.revision) {
                return Err(ErrorCode::RulesChanged.into());
            }
            let commands = change.commands.clone().map(tidied);
            let stood = now.rules.commands.as_deref().unwrap_or_default();
            if let Some(refused) = on_another_list(stood, commands.as_deref().unwrap_or_default()) {
                return Err(refused.into());
            }
            let next = RulesChange { commands, ..change }.over(now.rules.clone());
            said = Some(next.clone());
            let same = ProjectRules {
                source: now.rules.source.clone(),
                ..next.clone()
            } == now.rules;
            Ok((!same).then_some(next))
        })?;
        said.ok_or_else(|| ActError::not_found("project", project_id))
    }
}

/// A project's rules, read as they stand by whoever isn't writing.
#[derive(Clone)]
pub struct Policies {
    ledger: Ledger,
    reads: Reads,
    instance: Instance,
}

impl Policies {
    pub fn new(ledger: Ledger, reads: Reads, instance: Instance) -> Self {
        Self {
            ledger,
            reads,
            instance,
        }
    }

    /// The project's rules now, by revision: its first made when it has none ([`current`]).
    pub async fn current(&self, project_id: &str) -> Result<Revision, ActError> {
        let of = project_id.to_owned();
        let known = self
            .reads
            .run(Lane::Interactive, move |connection| latest(connection, &of))
            .await?;
        if let Some(known) = known.filter(|known| !never_said(&known.rules)) {
            return Ok(known);
        }
        let (instance, of) = (self.instance.clone(), project_id.to_owned());
        self.ledger
            .write(None, move |writing| current(writing, &instance, &of))
            .await
    }

    /// The rules a revision holds, as a run cites them.
    pub async fn rules_of(&self, policy_id: &str) -> Result<ProjectRules, ReadError> {
        let of = policy_id.to_owned();
        self.reads
            .run(Lane::Interactive, move |connection| {
                rules_of(connection, &of)
            })
            .await
    }
}
