//! Who does a task, changed at any time (`changeTeam`, packages/runtime/src/workflow/runs/planChanges.ts, and `reviewerChange`,
//! runRecords.ts): its lead takes over from its next turn, never in the one it is in, and its reviewer from the round after the
//! one under way.

use althar_domain::{AggregateType, kinds};
use althar_kit::errors::{ErrorCode, PersonRequiredWhy, TaskRefusal};
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Fact, Writing, fields};
use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_sessions::sessions::leading::Leads;
use althar_rt_sessions::team_lead::{HeldLead, team_leads_of};
use althar_rt_store::cards::touch_card;
use althar_rt_store::plan_parameters::{PlanStep, StepKey};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

use super::Runs;
use super::following::{Follows, Planned as Plan, planned};
use super::record::{Planned, implement_of, is_skipped, steps_of};
use super::reshaping::{refused, stands};
use super::service::Inner;
use crate::changes::records::seen_of;
use crate::changes::ship::parameters::is;

/// A change of a task's team: the steps it names, each as a plan keeps one, one skipped taken off.
#[derive(Clone, Debug)]
pub struct TeamAsked {
    pub task_id: String,
    pub steps: Vec<Json>,
    pub actor_id: String,
    /// A review it puts on reads the work at its next Ship, even where a pull request of it is open already.
    pub at_ship: bool,
    /// Whether it has the person's word, which a socket never gives.
    pub word: bool,
}

/// When a task's reviewer changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reviews {
    /// Before its review round starts, or between rounds.
    Now,
    /// In a round under way, which the change waits for.
    NextRound,
    /// Once a review of it ran to its end: the one named reads what ships next.
    NextShip,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeadChanged {
    pub lead: Planned,
    pub was: Planned,
    pub when: Leads,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewChanged {
    /// None where the review came off.
    pub reviewer: Option<Planned>,
    pub when: Reviews,
}

/// What a change of a task's team changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamChanged {
    pub lead: Option<LeadChanged>,
    pub review: Option<ReviewChanged>,
}

/// A task's plan as its team stands on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Team {
    pub plan: Json,
    pub is_accepted: bool,
    /// Who leads it from its next turn; none where its plan has no lead.
    pub lead: Option<Planned>,
    /// Its review's step, skipped or not.
    pub review: Option<Json>,
}

impl Team {
    /// Whether its plan says so, by a field's name.
    pub fn says(&self, name: &str) -> bool {
        is(&self.plan, name)
    }
}

/// Whether taking a task's review off before it ships does what only the person's word does, which a socket never gives: stop
/// the review its run under way has, or, with `after_too`, drop the review it has after the merge.
pub fn review_off_takes_word(plan: &Json, is_accepted: bool, after_too: bool) -> bool {
    let reviews = |step: &Json| step.text_of("key") == Some("review") && !is_skipped(step);
    (after_too && is(plan, "reviewAfterMerge"))
        || (is_accepted && steps_of(plan).iter().any(reviews))
}

/// A task's latest run, and whether it goes on.
fn latest(connection: &Connection, task_id: &str) -> Result<Option<(bool, String)>, ReadError> {
    let latest = "SELECT r.state, e.id FROM runs r JOIN workflow_executions e ON e.run_id = r.id
      WHERE r.task_id = ?1 ORDER BY r.created_at DESC, r.rowid DESC LIMIT 1";
    first(connection, latest, [task_id], |row| {
        let state: String = row.get(0)?;
        Ok((
            matches!(state.as_str(), "running" | "suspended"),
            row.get(1)?,
        ))
    })
}

/// Where a task's reviewer stands to change. A review that was skipped, or never planned, is not a done one, nor one planned for
/// after a merge to come: its reviewer can be added.
fn reviewer_change(connection: &Connection, task_id: &str) -> Result<Reviews, ReadError> {
    // Its first step not begun: nothing of its review has.
    let Some((goes_on, execution)) = latest(connection, task_id)? else {
        return Ok(Reviews::Now);
    };
    let has = |of: &str| {
        let one = first(connection, of, [&execution], |_| Ok(()))?;
        Ok::<_, ReadError>(one.is_some())
    };
    // One that really ran, or is under way: not one skipped by the person, or never planned.
    let ran = has(
        "SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        WHERE n.execution_id = ?1 AND n.node_key = 'review'
          AND NOT (a.state = 'cancelled' AND coalesce(json_extract(a.output, '$.skipped'), 0) = 1)
          AND a.state NOT IN ('ready', 'superseded') LIMIT 1",
    )?;
    if !ran {
        return Ok(Reviews::Now);
    }
    // Its review passed, or its run went on to its ending without another round: done, though the run still publishes or waits.
    let is_over = !goes_on
        || has(
            "SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
            WHERE n.execution_id = ?1 AND n.node_key = 'review' AND a.state = 'succeeded'
              AND (json_extract(a.output, '$.verdict') = 'pass' OR json_extract(a.output, '$.findings') = 0) LIMIT 1",
        )?
        || has("SELECT 1 FROM nodes WHERE execution_id = ?1 AND node_key = 'publish' LIMIT 1")?;
    if is_over {
        return Ok(Reviews::NextShip);
    }
    let under_way = has(
        "SELECT 1 FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        WHERE n.execution_id = ?1 AND n.node_key = 'review'
          AND a.state IN ('admitted', 'running', 'waiting_attention', 'held') LIMIT 1",
    )?;
    Ok(match under_way {
        true => Reviews::NextRound,
        false => Reviews::Now,
    })
}

/// What changes of the steps a plan or a run keeps.
struct Change {
    lead: Option<Json>,
    /// The review put on, none where it comes off.
    review: Option<Option<Json>>,
    /// Its review waited for the merge: put on before the work ships, it reads it before now.
    clears_after: bool,
    at: String,
}

fn is_review(step: &Json) -> bool {
    step.text_of("key") == Some("review")
}

/// A step as a plan keeps it, on or off.
fn as_kept(step: &Json, key: &str, skipped: bool) -> Json {
    let mut step = step.clone();
    step.set_before("key", key, &[]);
    step.set_before("skipped", skipped, &[]);
    step
}

impl Change {
    /// Each one's own steps: a round of work may have had its review skipped, which a change of the lead leaves as it is.
    fn steps(&self, own: Vec<Json>) -> Vec<Json> {
        let mut steps = own;
        if let Some(lead) = &self.lead {
            for step in &mut steps {
                if step.text_of("key") == Some("implement") {
                    *step = as_kept(lead, "implement", false);
                }
            }
        }
        let Some(wanted) = &self.review else {
            return steps;
        };
        let own = steps.iter().find(|step| is_review(step)).cloned();
        steps.retain(|step| !is_review(step));
        steps.extend(match wanted {
            Some(review) => Some(as_kept(review, "review", false)),
            None => own.map(|own| as_kept(&own, "review", true)),
        });
        steps
    }

    fn over(&self, before: &Json) -> Json {
        let mut plan = before.clone();
        let after = plan.remove("reviewAfterMerge");
        if let Some(after) = after.filter(|_| !self.clears_after) {
            plan.set_before("reviewAfterMerge", after, &[]);
        }
        plan.set_before("steps", self.steps(steps_of(before)), &[]);
        if self.lead.is_some() {
            plan.set_before("leadChanged", self.at.as_str(), &[]);
        }
        plan
    }
}

/// A team's change as it was written, with what follows it.
struct Written {
    thread: String,
    lead: Option<(Planned, Planned)>,
    /// Who its session is told leads it from its next turn.
    tells: Option<Planned>,
    review: Option<ReviewChanged>,
    /// The review put on has no round to come in it, and the work is up in an open pull request: it reads that now.
    reads_head: bool,
    /// Why nothing of it changed, said once its session is told.
    refuses: Option<ActError>,
}

impl Written {
    /// Refuses a change before anything of the team does, its session told first of a lead it was never told of.
    fn refused(
        why: impl Into<ActError>,
        (thread, tells): (String, Option<Planned>),
    ) -> Result<Option<Self>, ActError> {
        match tells {
            None => Err(why.into()),
            tells => Ok(Some(Self {
                thread,
                lead: None,
                tells,
                review: None,
                reads_head: false,
                refuses: Some(why.into()),
            })),
        }
    }
}

fn of_step(step: &PlanStep) -> Planned {
    Planned {
        agent_id: step.agent_id.clone(),
        model: step.model.clone(),
        effort: step.effort.clone(),
    }
}

/// Who leads a task from its next turn, as its plan and its thread say, and whether its session was never told of them.
fn leads(
    connection: &Connection,
    (thread, plan, changed_at): (&str, &Plan, Option<&str>),
    planned: Planned,
    held: Option<&HeldLead>,
) -> Result<(Planned, bool), ReadError> {
    if !plan.is_accepted {
        return Ok((planned, false));
    }
    let step = PlanStep {
        key: StepKey::Implement,
        agent_id: planned.agent_id,
        model: planned.model,
        effort: planned.effort,
        skipped: false,
    };
    let leads = team_leads_of(connection, thread, step, changed_at, held)?;
    Ok((of_step(&leads.next), leads.untold))
}

/// Whether a review put on a task has no round to come in it: its run is over, or at its ending.
fn comes_late(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let Some((goes_on, execution)) = latest(connection, task_id)? else {
        return Ok(false);
    };
    let ending = "SELECT 1 FROM nodes WHERE execution_id = ?1 AND node_key = 'publish' LIMIT 1";
    let ending = first(connection, ending, [&execution], |_| Ok(()))?;
    Ok(!goes_on || ending.is_some())
}

/// Answers the review a task was offered, where it was: taken off again later, the offer doesn't stand again.
fn accepts_offer(
    writing: &Writing<'_>,
    (project, task_id): (&str, &str),
    actor_id: &str,
) -> Result<(), ActError> {
    let offered: Option<i64> = writing.read(|connection| {
        let offered =
            "SELECT revision FROM tasks WHERE id = ?1 AND EXISTS (SELECT 1 FROM record_events
          WHERE aggregate_type = 'task' AND aggregate_id = ?1 AND type = 'task.review_offered')";
        first(connection, offered, [task_id], |row| row.get(0)).map_err(ActError::from)
    })?;
    if let Some(revision) = offered {
        writing.record(&Fact {
            project_id: Some(project),
            aggregate_type: AggregateType::Task,
            aggregate_id: task_id,
            revision,
            kind: "task.review_offer_accepted",
            payload: fields! {},
            actor_id,
            command_id: None,
        })?;
    }
    Ok(())
}

impl Inner {
    /// Any agent Althar has may take a review's steps.
    fn may_read(&self, plan: &Json, steps: &[Json]) -> Result<(), ActError> {
        let mut named = steps.iter().filter(|step| !is_skipped(step));
        let agents = &self.limits().base().agents;
        let is_here =
            |step: &Json| (step.text_of("agentId")).is_some_and(|id| agents.find(id).is_some());
        match is(plan, "reads") && !named.all(is_here) {
            true => Err(crate::plans::no_agent()),
            false => Ok(()),
        }
    }

    fn changes_team(
        &self,
        writing: &Writing<'_>,
        asked: &TeamAsked,
        (thread, held): (String, Option<&HeldLead>),
    ) -> Result<Option<Written>, ActError> {
        let task_id = asked.task_id.as_str();
        let state = stands(writing, task_id)?;
        let (plan, pulls) = writing.read(|connection| {
            // A pull request that can't be read yet counts as none: a change of a task's team never fails for it.
            let pulls = seen_of(connection, task_id).unwrap_or_default();
            Ok::<_, ActError>((planned(connection, task_id)?, pulls))
        })?;
        let Some(plan) = plan else {
            return Err(refused(TaskRefusal::NoLead));
        };
        let before = plan.parameters()?;
        let steps = steps_of(&before);
        let Some(led) = implement_of(&steps).and_then(Planned::of) else {
            return Err(refused(TaskRefusal::NoLead));
        };
        self.may_read(&before, &asked.steps)?;
        let (lead, untold) = writing.read(|connection| {
            let changed_at = before.text_of("leadChanged").unwrap_or(&plan.proposed_at);
            let of = (thread.as_str(), &plan, Some(changed_at));
            leads(connection, of, led, held).map_err(ActError::from)
        })?;
        let review = steps.iter().find(|step| is_review(step));
        let wanted_lead = implement_of(&asked.steps).and_then(Planned::of);
        let wanted_review = asked.steps.iter().find(|step| is_review(step));

        // One that names no model or effort keeps that part of the same agent's choice.
        let other =
            |wanted: &Option<String>, has: &Option<String>| wanted.is_some() && wanted != has;
        // The plan has this lead already, and its session was never told, as a change that failed part of the way left it.
        let tells = wanted_lead.as_ref().filter(|_| untold);
        let tells = tells.map(|_| lead.clone());
        let new_lead = wanted_lead.filter(|wanted| {
            wanted.agent_id != lead.agent_id
                || other(&wanted.model, &lead.model)
                || other(&wanted.effort, &lead.effort)
        });
        let alike = |a: &Json, b: &Json| Planned::of(a) == Planned::of(b);
        let after = is(&before, "reviewAfterMerge");
        let reviewed = review.is_some_and(|review| after || !is_skipped(review));
        let keeps_after = after
            && new_lead.is_some()
            && review
                .zip(wanted_review)
                .is_some_and(|(review, wanted)| is_skipped(wanted) && alike(review, wanted));
        let reviews = wanted_review.map_or(reviewed, |wanted| !is_skipped(wanted) || keeps_after);
        let review_changes = wanted_review.is_some_and(|wanted| {
            reviewed != reviews
                || (reviews
                    && review.is_some_and(|review| {
                        !alike(review, wanted) || (after && !is_skipped(wanted))
                    }))
        });
        if new_lead.is_none() && !review_changes {
            return Ok(tells.map(|lead| Written {
                thread,
                lead: None,
                tells: Some(lead),
                review: None,
                reads_head: false,
                refuses: None,
            }));
        }
        let comes_off = review_changes && !reviews;
        if !asked.word && comes_off && review_off_takes_word(&before, plan.is_accepted, true) {
            let why = PersonRequiredWhy::Socket;
            let why = ErrorCode::PersonRequired { why };
            return Written::refused(why, (thread, tells.filter(|_| new_lead.is_none())));
        }
        // Merged, its change is in: the one it shows is the open one, else its latest. Its reviewer then reads what ships next.
        let is_open = pulls.iter().any(|one| one.is_open());
        let shown_merged = !is_open && pulls.last().is_some_and(|one| one.is_merged());
        let when = match (review_changes, state == "done" || shown_merged) {
            (false, _) => Reviews::Now,
            (true, true) => Reviews::NextShip,
            (true, false) => writing
                .read(|connection| reviewer_change(connection, task_id).map_err(ActError::from))?,
        };
        // Taking it off ends the round under way now; another reviewer takes the next.
        let when = match when {
            Reviews::NextRound if comes_off => Reviews::Now,
            when => when,
        };
        // Put on where its run is over, or at its ending, it has no round to come in it: where its work is up in an open pull
        // request, it reads that now.
        let put_on = review_changes && reviews && !reviewed && when == Reviews::Now;
        let reads_head = put_on
            && !asked.at_ship
            && is_open
            && writing
                .read(|connection| comes_late(connection, task_id).map_err(ActError::from))?;
        let review = wanted_review
            .filter(|_| review_changes)
            .map(|wanted| reviews.then(|| wanted.clone()));
        let change = Change {
            lead: implement_of(&asked.steps)
                .filter(|_| new_lead.is_some())
                .cloned(),
            clears_after: review_changes && after,
            at: writing.timestamp()?,
            review,
        };
        self.writes_team(writing, (asked, &plan, &before), &change, when)?;
        if change.review.as_ref().is_some_and(Option::is_some) && !reviewed {
            accepts_offer(writing, (&plan.project, task_id), &asked.actor_id)?;
        }
        Ok(Some(Written {
            thread,
            tells: new_lead.clone().or(tells),
            lead: new_lead.map(|new| (new, lead)),
            review: change.review.map(|review| ReviewChanged {
                reviewer: review.as_ref().and_then(Planned::of),
                when,
            }),
            reads_head,
            refuses: None,
        }))
    }

    /// Its plan, and the runs that follow it.
    fn writes_team(
        &self,
        writing: &Writing<'_>,
        (asked, plan, before): (&TeamAsked, &Plan, &Json),
        change: &Change,
        when: Reviews,
    ) -> Result<(), ActError> {
        let actor = asked.actor_id.as_str();
        let said = fields! { "leadChanged" if change.lead.as_ref().map(|_| change.at.as_str()) };
        plan.keeps(writing, &change.over(before), (actor, said))?;
        let follow = writing.read(|connection| {
            Follows::of(connection, &asked.task_id, Some(&plan.id)).map_err(ActError::from)
        })?;
        for run in follow {
            let parameters = change.over(&run.kept.parameters()?);
            run.kept.keeps(writing, &parameters, (actor, fields! {}))?;
            // Under way, its graph has the review it has now; one whose review is done keeps the graph it ran, and the reviewer
            // named reads what ships next.
            if change.review.is_some() && when != Reviews::NextShip && run.is_going {
                run.patches(writing, &parameters)?;
            }
        }
        Ok(())
    }
}

impl Runs {
    /// A task's team, from its plan and its thread; none where it has no plan.
    pub async fn team(&self, task_id: &str, thread_id: &str) -> Result<Option<Team>, ActError> {
        let held = self.0.sessions.held_lead(thread_id);
        let (task, thread) = (task_id.to_owned(), thread_id.to_owned());
        let team = move |connection: &Connection| {
            let Some(of) = planned(connection, &task)? else {
                return Ok(None);
            };
            let plan = of.read()?;
            let steps = steps_of(&plan);
            let lead = match implement_of(&steps).and_then(Planned::of) {
                None => None,
                Some(lead) => {
                    let at = (thread.as_str(), &of, plan.text_of("leadChanged"));
                    Some(leads(connection, at, lead, held.as_ref())?.0)
                }
            };
            Ok(Some(Team {
                is_accepted: of.is_accepted,
                lead,
                review: steps.into_iter().find(is_review),
                plan,
            }))
        };
        self.0.read(team).await
    }

    /// Changes a task's lead, its reviewer, or whether it is reviewed: what changed, and from when.
    pub async fn change_team(&self, asked: TeamAsked) -> Result<TeamChanged, ActError> {
        let inner = &self.0;
        let task = asked.task_id.clone();
        let thread = inner.read(move |connection| {
            let thread = "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'";
            first(connection, thread, [&task], |row| row.get::<_, String>(0))
        });
        let Some(thread) = thread.await? else {
            return Err(ActError::not_found("task", &asked.task_id));
        };
        let held = inner.sessions.held_lead(&thread);
        let (of, change) = (self.clone(), asked.clone());
        let written = inner
            .write(move |writing| of.0.changes_team(writing, &change, (thread, held.as_ref())));
        let Some(written) = written.await? else {
            return Ok(TeamChanged::default());
        };
        // Its review off ends the one under way too, as its card's own command does.
        let off = written
            .review
            .as_ref()
            .is_some_and(|review| review.reviewer.is_none() && review.when != Reviews::NextShip);
        let skipped = match off {
            true => self.skips_for(&asked).await,
            false => Ok(()),
        };
        // The lead it has now takes over whatever became of that: its plan names it already.
        let when = match &written.tells {
            None => Leads::Now,
            Some(lead) => {
                let next = LeadChoice {
                    agent_id: lead.agent_id.clone(),
                    model: lead.model.clone(),
                    effort: lead.effort.clone(),
                };
                let when = inner.sessions.lead_by(&written.thread, next).await?;
                when.unwrap_or(Leads::Now)
            }
        };
        skipped?;
        if let Some(why) = written.refuses {
            return Err(why);
        }
        if written.lead.is_none() && written.review.is_none() {
            return Ok(TeamChanged::default());
        }
        let lead = (written.lead).map(|(lead, was)| LeadChanged { lead, was, when });
        let task = asked.task_id;
        let of = task.clone();
        (inner.write(move |writing| touch_card(writing, &of))).await?;
        if written.reads_head {
            inner.changes.reads_head(&task, &asked.actor_id);
        }
        Ok(TeamChanged {
            lead,
            review: written.review,
        })
    }

    /// Skips a task's review as its team changes, by whoever changes it.
    async fn skips_for(&self, asked: &TeamAsked) -> Result<(), ActError> {
        let said = self.skips(&asked.task_id, &asked.actor_id).await?;
        self.skip_review(&asked.task_id, said).await
    }

    /// The command that skips a task's review, by `actor_id`.
    pub async fn skips(&self, task_id: &str, actor_id: &str) -> Result<Envelope, ActError> {
        let device_id = self.0.instance.device_id.clone();
        let (task, actor) = (task_id.to_owned(), actor_id.to_owned());
        self.0
            .write(move |writing| {
                Ok(Envelope {
                    command_id: writing.id::<kinds::Command>()?,
                    command_type: "task.skip_review",
                    actor_id: actor,
                    on_behalf_of: None,
                    device_id,
                    aggregate_id: None,
                    payload: fields! { "taskId" => task },
                })
            })
            .await
    }
}
