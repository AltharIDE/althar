//! A project's rules, of the `projects`, `accounts` and `tasks` areas (packages/runtime/src/api/{projects,accounts,tasks}.ts):
//! as the rules screen shows them and changes them, and as the person changes one: what a usage limit does, which accounts
//! its agents use, and a task allowed everything.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use althar_git::Git;
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields};
use althar_rt_place::policy::bots::{bot_login, bot_name, kept_bots};
use althar_rt_place::policy::conventions::conventions_on_base;
use althar_rt_place::policy::revisions::{Reviser, Revision, RulesChange, Said, latest};
use althar_rt_place::policy::rules::{
    AccountRule, Edits, NamedCommand, OnlyAccounts, Permissions, ProjectRules, RepositoryFiles,
    SandboxEdits,
};
use althar_rt_place::policy::tally::tally_of;
use althar_rt_place::policy::worked_out::{Places, places};
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use althar_rules::context::{Decision, Match, Mode, RuleId};
use althar_rules::reach::with_edits;
use althar_rules::system::Machine;
use althar_wire::generated::{
    self as wire, AccountStrategy, AllowedByPatternMatch, CommandRule, CommandRuleDecision,
    FoundPattern, GetProjectRulesPayload, KindTally, ProjectRulesView, ProjectRulesViewPermissions,
    RepositoryConventions, RepositoryFilesSetting, RuleKind, SandboxReachView,
    SandboxReachViewEdits, SetProjectAccountsPayload, SetProjectRulesPayload,
    SetTaskAllowEverythingPayload, SetUsageLimitPayload, TrustedBot,
};
use althar_wire::server::Answered;
use althar_wire::wire::Float;
use futures_util::future::join_all;

use crate::commanded::{Commanded, act};
use crate::errors::{act_failed, read_failed};
use crate::{Asked, Caller, Services, lane};

fn by<P>(asked: &Commanded<P>) -> Reviser<'_> {
    Reviser {
        instance: asked.instance(),
        actor_id: &asked.caller.identity.actor_id,
    }
}

/// How many repositories' conventions are read at once.
const READ_AT_ONCE: usize = 4;

/// What the record says beside a project's rules, for their screen.
struct Beside {
    repositories: Vec<(String, PathBuf, Option<String>)>,
    places: Places,
    tally: Vec<KindTally>,
    /// The bots that spoke on its tasks' pull requests, the latest first, with their names where they were kept.
    spoke: Vec<(Option<String>, Option<String>)>,
}

fn is_there(connection: &Connection, project_id: &str) -> Result<(), ReadError> {
    let sql = "SELECT 1 FROM projects WHERE id = ?1";
    first(connection, sql, [project_id], |_| Ok(()))?
        .ok_or_else(|| ReadError::not_found("project", project_id))
}

/// A kind of call by the contract's word for it; none for one the contract doesn't have.
fn kinds(kinds: Vec<RuleId>) -> Vec<RuleKind> {
    let word = |kind: RuleId| {
        let word = serde_json::to_value(kind).ok()?;
        serde_json::from_value(word).ok()
    };
    kinds.into_iter().filter_map(word).collect()
}

fn command_shown(command: &NamedCommand) -> CommandRule {
    CommandRule {
        pattern: command.pattern.clone(),
        decision: match command.decision {
            Decision::Ask => CommandRuleDecision::Ask,
            Decision::Never => CommandRuleDecision::Never,
            Decision::Allow => CommandRuleDecision::Allow,
        },
        r#match: command.matches.map(|matches| match matches {
            Match::Prefix => AllowedByPatternMatch::Prefix,
            Match::Exact => AllowedByPatternMatch::Exact,
        }),
        extra: Default::default(),
    }
}

fn edits_shown(edits: Option<Edits>) -> wire::SandboxEdits {
    let Edits { added, removed } = edits.unwrap_or_default();
    wire::SandboxEdits {
        added,
        removed,
        extra: Default::default(),
    }
}

/// What each repository says of its pull requests on its default branch.
async fn conventions(
    git: &Git,
    repositories: Vec<(String, PathBuf, Option<String>)>,
) -> Vec<RepositoryConventions> {
    let mut said = Vec::with_capacity(repositories.len());
    for some in repositories.chunks(READ_AT_ONCE) {
        let read = some.iter().map(|(name, path, base)| async move {
            let base = base.as_deref().unwrap_or("main");
            let found = conventions_on_base(git, path, base, "origin").await;
            let pattern = |found: althar_rt_place::policy::conventions::Found| FoundPattern {
                pattern: found.pattern,
                from: found.from,
                extra: Default::default(),
            };
            RepositoryConventions {
                repository: name.clone(),
                branch: found.branch.map(pattern),
                title: found.title.map(pattern),
                template: found.template.map(|template| template.path),
                extra: Default::default(),
            }
        });
        said.extend(join_all(read).await);
    }
    said
}

/// The review and triage bots that spoke, each once, the latest first, but those the project trusts.
fn suggested(spoke: Vec<(Option<String>, Option<String>)>, trusted: &[String]) -> Vec<TrustedBot> {
    let trusted: Vec<String> = trusted.iter().map(|login| bot_login(login)).collect();
    let mut suggested: Vec<TrustedBot> = Vec::new();
    for (login, name) in spoke {
        let Some(login) = login.filter(|login| !trusted.contains(login)) else {
            continue;
        };
        if !suggested.iter().any(|bot| bot.login == login) {
            suggested.push(TrustedBot {
                name: name.unwrap_or_else(|| bot_name(&login)),
                login,
                extra: Default::default(),
            });
        }
    }
    suggested
}

/// A project's rules as their screen shows them, with what each of its repositories says on its default branch, what its
/// leads' sandboxes let through as worked out from them here, how each kind of ask and refusal went lately, and the bots
/// it could trust.
async fn rules_view(
    services: &Services,
    caller: &Caller,
    project_id: String,
    Revision {
        revision, rules, ..
    }: Revision,
) -> Result<ProjectRulesView, ReadError> {
    let queries = &services.queries;
    let of = project_id.clone();
    let beside = queries.read(lane(caller), move |connection, reading| {
        Ok(Beside {
            repositories: rows(
                connection,
                "SELECT b.display_name AS name, l.path, b.default_base_ref AS base FROM repository_bindings b
          JOIN repository_locations l ON l.binding_id = b.id AND l.device_id = ?2
          WHERE b.project_id = ?1 AND b.detached_at IS NULL ORDER BY b.created_at, b.rowid",
                [&of, &reading.instance.device_id],
                |row| Ok((row.get(0)?, row.get::<_, String>(1)?.into(), row.get(2)?)),
            )?,
            places: places(connection, &reading.instance, &of, None)?,
            tally: tally_of(connection, &of, reading.clock.now_millis())?,
            spoke: rows(
                connection,
                "SELECT json_extract(payload, '$.login') AS login, json_extract(payload, '$.name') AS name FROM observations
          WHERE project_id = ?1 AND kind = 'bot_spoke' ORDER BY observed_at DESC, rowid DESC",
                [&of],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?,
        })
    });
    let beside = beside.await?;
    let places = beside.places;
    let reach = on_disk(move || places.reach(&Machine::local()));
    let (conventions, reach) = tokio::join!(conventions(&queries.git, beside.repositories), reach);
    let reach = reach.unwrap_or_default();
    let SandboxEdits { commands, hosts } = rules.sandbox.clone().unwrap_or_default();
    let (commands, hosts) = (edits_shown(commands), edits_shown(hosts));
    let set = rules.rule_set();
    let accounts = rules.accounts();
    let trusted = rules.trusted_bots().iter().map(|login| TrustedBot {
        login: login.clone(),
        name: bot_name(login),
        extra: Default::default(),
    });
    let files = rules.repository_files();
    let only = accounts
        .only
        .clone()
        .map(|only| only.0.into_iter().collect());
    Ok(ProjectRulesView {
        project_id,
        permissions: match rules.mode() {
            Mode::Coordinator => ProjectRulesViewPermissions::Coordinator,
            Mode::Ask => ProjectRulesViewPermissions::Ask,
            _ => ProjectRulesViewPermissions::Rules,
        },
        allow_everything: rules.allows_everything(),
        always_ask: kinds(set.ask),
        never: kinds(set.never),
        always_allow: kinds(set.allow),
        commands: rules.commands.iter().flatten().map(command_shown).collect(),
        end: rules.end,
        works_in: rules.works_in(),
        resolve_conflicts: rules.resolves_conflicts(),
        push_commits: rules.pushes_commits(),
        post_screenshots: rules.posts_screenshots(),
        trusted_bots: trusted.collect(),
        leads_reach_web: rules.leads_reach_web.unwrap_or(true),
        usage_limit: rules.usage_limit(),
        rotate_accounts: accounts.rotate,
        account_strategy: rules.account_strategy(),
        only_accounts: only,
        branch_pattern: rules.branch_pattern.clone(),
        title_pattern: rules.title_pattern.clone(),
        move_issues: rules.moves_issues(),
        link_issues: rules.links_issues(),
        after_merge_review: rules.after_merge_review(),
        repository_files: RepositoryFilesSetting {
            write_skills: files.write_skills,
            write_open_spec: files.write_open_spec,
            push_protected: files.push_protected,
            extra: Default::default(),
        },
        suggested_bots: suggested(beside.spoke, rules.trusted_bots()),
        revision: Float(revision as f64),
        conventions,
        sandbox: SandboxReachView {
            commands: with_edits(&reach.commands, &commands.added, &commands.removed),
            hosts: with_edits(&reach.hosts, &hosts.added, &hosts.removed),
            edits: SandboxReachViewEdits {
                commands,
                hosts,
                extra: Default::default(),
            },
            extra: Default::default(),
        },
        tally: beside.tally,
        extra: Default::default(),
    })
}

/// `GetProjectRules`.
pub async fn get_project_rules(
    (services, caller, payload): Asked<GetProjectRulesPayload>,
) -> Answered<ProjectRulesView> {
    let project_id = payload.project_id;
    let of = project_id.clone();
    let there = services.queries.read(lane(&caller), move |connection, _| {
        is_there(connection, &of)
    });
    there.await.map_err(read_failed("GetProjectRules"))?;
    let now = services.policies.current(&project_id).await;
    let now = now.map_err(act_failed("GetProjectRules"))?;
    let view = rules_view(&services, &caller, project_id, now);
    view.await.map_err(read_failed("GetProjectRules"))
}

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

/// Refuses a switch newly on that has something to act on now: a conflict to look for in an open task's folder, or
/// screenshots to send to an open task's pull request. None of that is done here yet, and rules that said it was would lie.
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
    let posts = !was.posts_screenshots() && now.posts_screenshots();
    if posts
        && is_any(
            "SELECT 1 FROM tasks k JOIN external_links l ON l.task_id = k.id AND l.kind = 'change' AND l.state = 'open'
          WHERE k.project_id = ?1 AND k.state = 'open' LIMIT 1",
        )?
    {
        return Err(ActError::owed("sending to a pull request"));
    }
    Ok(())
}

/// `SetProjectRules`: a new revision of them, then every request still waiting decided again by them, and them as their
/// screen shows them.
pub async fn set_project_rules(
    asked: Commanded<SetProjectRulesPayload>,
) -> Answered<ProjectRulesView> {
    let (services, caller) = (asked.services.clone(), asked.caller.clone());
    let project_id = asked.payload.project_id.clone();
    let pushes = Arc::new(AtomicBool::new(false));
    let pushing = pushes.clone();
    let kept = act(asked, move |writing, asked| {
        let given = &asked.payload;
        let project_id = given.project_id.as_str();
        let reviser = by(asked);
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
        pushing.store(
            !was.pushes_commits() && now.pushes_commits(),
            Ordering::Relaxed,
        );
        writing
            .read(|connection| Ok::<_, ActError>(latest(connection, project_id)?))?
            .ok_or_else(|| ActError::not_found("project", project_id))
    });
    let kept = kept.await?;
    services.permissions.reconsider(&project_id, None).await;
    // What their leads left while every push was the person's goes up now.
    if pushes.load(Ordering::Relaxed) {
        services.changes.push_now(&project_id);
    }
    let view = rules_view(&services, &caller, project_id, kept);
    view.await.map_err(read_failed("SetProjectRules"))
}

/// `SetUsageLimit`.
pub async fn set_usage_limit(asked: Commanded<SetUsageLimitPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        by(asked).set_usage_limit(writing, &given.project_id, given.policy)
    })
    .await
}

/// `SetProjectAccounts`: the accounts said by agent, in the order of the agents' names, as the wire's map gives them.
pub async fn set_project_accounts(asked: Commanded<SetProjectAccountsPayload>) -> Answered<()> {
    act(asked, |writing, asked| {
        let given = &asked.payload;
        let only = given.only.clone();
        let accounts = AccountRule {
            rotate: given.rotate,
            strategy: None,
            only: only.map(|only| OnlyAccounts(only.into_iter().collect())),
        };
        by(asked).set_accounts(writing, &given.project_id, accounts)
    })
    .await
}

/// `SetTaskAllowEverything`.
pub async fn set_task_allow_everything(
    asked: Commanded<SetTaskAllowEverythingPayload>,
) -> Answered<()> {
    let given = &asked.payload;
    let (task_id, on) = (given.task_id.as_str(), given.allow_everything);
    let payload = fields! { "taskId" => task_id, "allowEverything" => on };
    let envelope = asked.envelope("task.set_allow_everything", payload);
    let allowed = asked
        .services
        .permissions
        .allow_everything(envelope, task_id, on);
    allowed.await.map_err(act_failed(asked.caller.rules.tag))
}
