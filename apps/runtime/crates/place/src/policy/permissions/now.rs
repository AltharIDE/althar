//! A request by the project's rules as they are now.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use althar_agents::connection::{Decided, PermissionDecision};
use althar_git::Git;
use althar_record::Writing;
use althar_record::rusqlite::Connection;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_rules::context::{Mode, ProjectRuleSet, RuleContext, Verdict};
use althar_rules::decide::{decide, decide_inside};
use althar_rules::git_runs::git_runs_of;
use althar_rules::irreversible::lasting;
use althar_rules::push_guard::{self, Guard, pass_lines};
use tokio::runtime::Handle;

use super::Shared;
use super::asked::Asked;
use crate::policy::revisions::{self, Revision};
use crate::policy::rules::run_rules;

/// The revision a project's rules are at, and the rules a task's requests are decided by.
pub(super) struct Now {
    pub policy_id: String,
    pub project: ProjectRuleSet,
}

/// A task's request as the rules decide it, with the context they read it in and the revision they are.
pub(super) struct Ruled {
    pub policy_id: String,
    pub project: ProjectRuleSet,
    pub context: RuleContext,
    pub verdict: Verdict,
}

/// Whether a task allows everything, and what the automation that made it says, where one did.
struct Switches {
    own: bool,
    automated: Option<bool>,
}

fn switches_of(
    connection: &Connection,
    task_id: Option<&str>,
) -> Result<Option<Switches>, ReadError> {
    first(
        connection,
        "SELECT k.allow_everything,
        (SELECT json_extract(d.parts, '$.allowEverything') FROM automation_occurrences o
          JOIN automation_definitions d ON d.automation_id = o.automation_id AND d.number = o.definition
          WHERE o.task_id = k.id LIMIT 1) AS automated
      FROM tasks k WHERE k.id = ?1",
        [task_id],
        |row| {
            Ok(Switches {
                own: row.get::<_, i64>(0)? == 1,
                automated: row.get::<_, Option<i64>>(1)?.map(|said| said == 1),
            })
        },
    )
}

/// The rules a task's requests are decided by: its project's, everything allowed where the task itself allows everything
/// (ADR-043). An automation's run (docs/plans/automations.md) allows everything where its automation says, and never pushes
/// to the default branch, which no switch goes past. A change the person makes applies to the next request.
fn held_to(policy: Revision, switches: Option<Switches>) -> Now {
    let mut project = policy.rules.rule_set();
    match switches {
        Some(Switches {
            own,
            automated: Some(automated),
        }) => project = run_rules(project, automated || own),
        Some(Switches { own: true, .. }) => project.mode = Mode::Allow,
        _ => {}
    }
    Now {
        policy_id: policy.id,
        project,
    }
}

/// What git says to the guard's questions, from a thread that may wait.
struct Says {
    git: Git,
    handle: Handle,
}

impl push_guard::Git for Says {
    fn says(&self, repository: &str, args: &[&str]) -> Option<String> {
        let within = Duration::from_secs(5);
        let said = self.git.git_within(within, Path::new(repository), args);
        self.handle.block_on(said).ok()
    }
}

impl Shared {
    /// The rules now.
    pub(super) async fn rules_now(
        &self,
        project_id: &str,
        task_id: Option<&str>,
    ) -> Result<Now, ActError> {
        let policy = self.policies.current(project_id).await?;
        let task_id = task_id.map(str::to_owned);
        let reads = &self.parts.reads;
        let switches = reads
            .run(Lane::Interactive, move |connection| {
                switches_of(connection, task_id.as_deref())
            })
            .await?;
        Ok(held_to(policy, switches))
    }

    /// The rules as a transaction finds them, so nothing changes them before what it writes on them is kept.
    pub(super) fn rules_within(
        &self,
        writing: &Writing<'_>,
        project_id: &str,
        task_id: Option<&str>,
    ) -> Result<Now, ActError> {
        let policy = revisions::current(writing, &self.parts.instance, project_id)?;
        let switches =
            writing.read(|connection| Ok::<_, ActError>(switches_of(connection, task_id)?))?;
        Ok(held_to(policy, switches))
    }

    /// The branch checked out where a request that runs a command would: where a push without a destination goes.
    pub(super) async fn branch_for(&self, asked: &Asked, rules: &RuleContext) -> Option<String> {
        if !asked.runs() {
            return None;
        }
        (self.parts.git)
            .current_branch(Path::new(&rules.worktree))
            .await
    }

    /// A task's request as the rules decide it now: a command its session's sandbox holds meets only what the project said
    /// itself (ADR-071), and what crosses meets the rules as any request does.
    pub(super) async fn by_rules(
        &self,
        asked: &Arc<Asked>,
        rules: &RuleContext,
        inside: bool,
    ) -> Result<Ruled, ActError> {
        let current = self.branch_for(asked, rules).await;
        let context = &asked.context;
        let now = self
            .rules_now(&context.project_id, context.task_id.as_deref())
            .await?;
        let context = read_in(rules, &now.project, current);
        let (asked, machine) = (asked.clone(), self.parts.machine.clone());
        let (context, verdict) = (self.parts.cpu)
            .run(Lane::Interactive, move || {
                let verdict = if inside {
                    decide_inside(&asked.read, Some(&context), &machine)
                } else {
                    decide(&asked.read, &context, &machine)
                };
                (context, verdict)
            })
            .await;
        Ok(Ruled {
            policy_id: now.policy_id,
            project: now.project,
            context,
            verdict,
        })
    }

    /// Althar's hooks folder, where a lead's git runs it.
    pub(super) fn guard(&self) -> Option<Guard> {
        let made = self.parts.guards.made()?;
        Some(Guard {
            hooks: made.hooks,
            passes: made.passes,
        })
    }

    /// What a lead's git lets through of what its guard would stop, once the person allowed it: asked of git before the
    /// decision is kept, so nothing waits while the store is held. None where nothing of it is stopped.
    pub(super) async fn pass_for(
        &self,
        asked: &Arc<Asked>,
        rules: &RuleContext,
        decision: &PermissionDecision,
    ) -> Option<String> {
        if decision.decision != Decided::Allow || self.guard().is_none() {
            return None;
        }
        let (asked, rules) = (asked.clone(), rules.clone());
        let machine = self.parts.machine.clone();
        let says = Says {
            git: self.parts.git.clone(),
            handle: self.handle.clone(),
        };
        let lines = tokio::task::spawn_blocking(move || {
            lasting(&asked.read, &rules, &machine).then(|| {
                let runs = git_runs_of(&asked.read.command(), &rules, &machine);
                pass_lines(&runs, &says, &machine)
            })
        });
        lines.await.ok().flatten()
    }
}

/// A lead's rules with its project's, and the branch checked out where it matters.
pub(super) fn read_in(
    rules: &RuleContext,
    project: &ProjectRuleSet,
    current_branch: Option<String>,
) -> RuleContext {
    let mut context = rules.clone();
    context.project = Some(project.clone());
    if current_branch.is_some() {
        context.current_branch = current_branch;
    }
    context
}
