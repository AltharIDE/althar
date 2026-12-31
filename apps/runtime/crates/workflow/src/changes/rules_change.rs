//! A new revision of a project's rules, whoever changes them: the person on the rules screen, or an agent through
//! `change_settings` (ADR-097), and what it sets going (`applyRules`, packages/runtime/src/workflow/changes/rulesChange.ts).

use std::collections::BTreeMap;

use althar_record::Writing;
use althar_rt_place::policy::bots::{bot_login, kept_bots};
use althar_rt_place::policy::permissions::Permissions as Asking;
use althar_rt_place::policy::revisions::{Reviser, Revision, RulesChange, Said, latest};
use althar_rt_place::policy::rules::{
    AccountRule, Edits, NamedCommand, OnlyAccounts, Permissions, ProjectRules, RepositoryFiles,
    SandboxEdits,
};
use althar_rt_store::ActError;
use althar_rt_store::reads::first;
use althar_rules::context::{Decision, Match};
use althar_wire::generated::{
    self as wire, AccountStrategy, AllowedByPatternMatch, CommandRule, CommandRuleDecision,
    ProjectRulesViewPermissions, RuleKind, SetProjectRulesPayload,
};
use althar_wire::wire::Float;

use super::Changes;

/// What can be taken back with null, as the payload says it.
fn said<T>(given: Option<Option<T>>) -> Said<T> {
    match given {
        None => Said::Not,
        Some(None) => Said::Back,
        Some(Some(given)) => Said::As(given),
    }
}

/// The kinds a payload names, as the rules keep them.
fn words(kinds: Option<Vec<RuleKind>>) -> Option<Vec<String>> {
    let word = |kind: RuleKind| kind.as_str().to_owned();
    kinds.map(|kinds| kinds.into_iter().map(word).collect())
}

fn command_kept(command: CommandRule) -> NamedCommand {
    NamedCommand {
        pattern: command.pattern,
        decision: match command.decision {
            CommandRuleDecision::Ask => Decision::Ask,
            CommandRuleDecision::Never => Decision::Never,
            CommandRuleDecision::Allow => Decision::Allow,
        },
        matches: command.r#match.map(|matches| match matches {
            AllowedByPatternMatch::Prefix => Match::Prefix,
            AllowedByPatternMatch::Exact => Match::Exact,
        }),
    }
}

/// What the rules say of accounts once the change's own say is put over it: nothing where it says none.
fn accounts_said(
    rotate: Option<bool>,
    strategy: Option<AccountStrategy>,
    only: Option<Option<BTreeMap<String, Vec<String>>>>,
    was: &ProjectRules,
) -> Option<AccountRule> {
    if rotate.is_none() && strategy.is_none() && only.is_none() {
        return None;
    }
    let now = was.accounts();
    Some(AccountRule {
        rotate: match strategy {
            None => rotate.unwrap_or(now.rotate),
            Some(strategy) => strategy != AccountStrategy::First,
        },
        strategy: strategy.or(now.strategy),
        only: match only {
            None => now.only,
            Some(only) => only.map(|only| OnlyAccounts(only.into_iter().collect())),
        },
    })
}

/// The change to its rules a payload makes, but for its accounts, which go by what the rules are.
fn change_of(given: &SetProjectRulesPayload) -> RulesChange {
    let given = given.clone();
    let edits = |edits: wire::SandboxEdits| Edits {
        added: edits.added,
        removed: edits.removed,
    };
    RulesChange {
        permissions: given.permissions.map(|permissions| match permissions {
            ProjectRulesViewPermissions::Rules => Permissions::Rules,
            ProjectRulesViewPermissions::Coordinator => Permissions::Coordinator,
            ProjectRulesViewPermissions::Ask => Permissions::Ask,
        }),
        allow_everything: given.allow_everything,
        always_ask: words(given.always_ask),
        never: words(given.never),
        always_allow: words(given.always_allow),
        commands: (given.commands).map(|commands| commands.into_iter().map(command_kept).collect()),
        end: said(given.end),
        resolve_conflicts: given.resolve_conflicts,
        push_commits: given.push_commits,
        post_screenshots: given.post_screenshots,
        trusted_bots: given.trusted_bots.map(|bots| kept_bots(&bots)),
        leads_reach_web: given.leads_reach_web,
        branch_pattern: said(given.branch_pattern),
        title_pattern: said(given.title_pattern),
        repository_files: given.repository_files.map(|files| RepositoryFiles {
            write_skills: files.write_skills,
            write_open_spec: files.write_open_spec,
            push_protected: files.push_protected,
        }),
        move_issues: given.move_issues,
        link_issues: given.link_issues,
        after_merge_review: given.after_merge_review,
        works_in: given.works_in,
        usage_limit: given.usage_limit,
        accounts: None,
        sandbox: given.sandbox.map(|sandbox| SandboxEdits {
            commands: sandbox.commands.map(edits),
            hosts: sandbox.hosts.map(edits),
        }),
    }
}

/// Refuses a switch newly on that has something to act on now: a conflict to look for in an open task's folder. That isn't done
/// here yet, and rules that said it was would lie.
fn acts_on_nothing(
    writing: &Writing<'_>,
    project_id: &str,
    was: &ProjectRules,
    now: &ProjectRules,
) -> Result<(), ActError> {
    let is_any = |sql: &str| {
        writing.read(|connection| {
            let found = first(connection, sql, [project_id], |_| Ok(()))?;
            Ok::<_, ActError>(found.is_some())
        })
    };
    let resolves = !was.resolves_conflicts() && now.resolves_conflicts();
    if resolves
        && is_any(
            "SELECT 1 FROM tasks k JOIN folders f ON f.task_id = k.id AND f.access = 'write'
          WHERE k.project_id = ?1 AND k.state = 'open' LIMIT 1",
        )?
    {
        return Err(ActError::owed("looking for conflicts to resolve"));
    }
    Ok(())
}

/// What a change to the rules sets going once it is kept.
#[derive(Clone, Copy, Debug, Default)]
pub struct SetGoing {
    /// What their leads left while every push was the person's goes up now.
    pushes: bool,
    /// Its tasks' screenshots go on their open pull requests now.
    screenshots: bool,
}

impl SetGoing {
    /// Every request still waiting is decided again by the rules as they are now, and a switch newly on acts on what waits.
    pub async fn goes(self, permissions: &Asking, changes: &Changes, project_id: &str) {
        permissions.reconsider(project_id, None).await;
        if self.pushes {
            changes.push_now(project_id);
        }
        if self.screenshots {
            changes.sync_screenshots(project_id);
        }
    }
}

/// Rules changed: them as they are kept, and what that sets going.
pub struct RulesChanged {
    pub kept: Revision,
    pub set_going: SetGoing,
}

/// Changes a project's rules, each part given.
pub fn change_rules(
    writing: &Writing<'_>,
    reviser: &Reviser<'_>,
    given: &SetProjectRulesPayload,
) -> Result<RulesChanged, ActError> {
    let project_id = given.project_id.as_str();
    let was = reviser.current(writing, project_id)?.rules;
    let only = given.only_accounts.clone();
    let change = RulesChange {
        accounts: accounts_said(given.rotate_accounts, given.account_strategy, only, &was),
        ..change_of(given)
    };
    // One that is no whole number is no revision's.
    let expected = given
        .expected_revision
        .map(|Float(expected)| match expected {
            whole if whole.fract() == 0.0 => whole as i64,
            _ => -1,
        });
    let now = reviser.set(writing, project_id, change, expected)?;
    acts_on_nothing(writing, project_id, &was, &now)?;
    let kept = writing
        .read(|connection| Ok::<_, ActError>(latest(connection, project_id)?))?
        .ok_or_else(|| ActError::not_found("project", project_id))?;
    let set_going = SetGoing {
        pushes: !was.pushes_commits() && now.pushes_commits(),
        screenshots: !was.posts_screenshots() && now.posts_screenshots(),
    };
    Ok(RulesChanged { kept, set_going })
}

/// Trusts a review bot in the project of a task whose pull request it spoke on, beside those it trusts already: its project,
/// and the rules as they are then; none where it trusts that one already.
pub fn trust_bot(
    writing: &Writing<'_>,
    reviser: &Reviser<'_>,
    task_id: &str,
    login: &str,
) -> Result<Option<(String, RulesChanged)>, ActError> {
    let project_id: Option<String> = writing.read(|connection| {
        let of = "SELECT project_id FROM tasks WHERE id = ?1";
        first(connection, of, [task_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    let project_id = project_id.ok_or_else(|| ActError::not_found("task", task_id))?;
    let rules = reviser.current(writing, &project_id)?.rules;
    let trusted = rules.trusted_bots();
    if (trusted.iter()).any(|trusted| bot_login(trusted) == bot_login(login)) {
        return Ok(None);
    }
    let bots = trusted.iter().cloned().chain([login.to_owned()]);
    let given = SetProjectRulesPayload {
        project_id: project_id.clone(),
        trusted_bots: Some(bots.collect()),
        ..SetProjectRulesPayload::default()
    };
    let changed = change_rules(writing, reviser, &given)?;
    Ok(Some((project_id, changed)))
}
