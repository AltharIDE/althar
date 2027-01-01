//! An agent the person is talking to, a coordinator or a task's lead outside a step, whose account runs out of usage
//! (`outOfUsageElsewhere`, packages/runtime/src/workflow/runs/capacity.ts, and `holds`, recovery.ts there). Where the project
//! moves its work on, the next free agent takes the thread over, with what the person said waiting for it, and gives it back
//! once the one it stands in for has usage again; otherwise what they said waits for the reset, over a restart too. On a step,
//! it is its run's to move on.

use std::collections::HashSet;
use std::sync::Arc;

use crate::input::waiting::stopped;
use crate::sessions::errors::SessionError;
use crate::sessions::switching::{HandedOn, Switch};
use crate::sessions::{Asked, Sessions};
use althar_kit::background::{Background, Loop, Queue, Scope};
use althar_kit::js::date_parse;
use althar_record::Ledger;
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::accounts::limits::words::{Now, Taker, Then, Waits, out_words};
use althar_rt_place::agents::accounts::limits::{Choice, Limits, Out, Pick, Ranking, Takeover};
use althar_rt_place::agents::services::AgentServices;
use althar_rt_place::policy::revisions::Policies;
use althar_rt_place::workers::choice::{Choices, WorkerChoice};
use althar_rt_store::backoff::Backoff;
use althar_rt_store::follow_ups::{End, EndKind, FollowUps, TurnEnd};
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError, Reads, content};
use althar_wire::generated::UsageLimit;

/// What it stands on.
#[derive(Clone)]
pub struct Parts {
    pub sessions: Sessions,
    pub agents: AgentServices,
    pub policies: Policies,
    pub ledger: Ledger,
    pub reads: Reads,
    /// What each task's worker can start; none where this runtime has no workers.
    pub workers: Option<Choices>,
}

/// What an agent's account having nothing left leads to, outside a step. Cloning it shares it.
#[derive(Clone)]
pub struct OutOfUsage {
    parts: Arc<Parts>,
    /// What waits is to be looked at again: usage was read, a turn went through, or one ran out.
    changed: Queue<()>,
}

/// The session a turn ran in, where the person talks to its agent.
#[derive(Clone, Debug)]
struct RanOut {
    project_id: String,
    coordinates: bool,
    session_id: String,
    agent_id: String,
    account_id: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    task_id: Option<String>,
}

fn ran_out(connection: &Connection, turn_id: &str) -> Result<Option<RanOut>, ReadError> {
    first(
        connection,
        "SELECT t.project_id, t.kind = 'coordinator', s.id, s.agent_id, s.account_id, s.model, s.effort, t.task_id FROM turn_deliveries d
        JOIN threads t ON t.id = d.thread_id AND t.kind IN ('coordinator', 'task')
        JOIN provider_sessions s ON s.id = d.provider_session_id
        WHERE d.id = ?1",
        [turn_id],
        |row| {
            Ok(RanOut {
                project_id: row.get(0)?,
                coordinates: row.get(1)?,
                session_id: row.get(2)?,
                agent_id: row.get(3)?,
                account_id: row.get(4)?,
                model: row.get(5)?,
                effort: row.get(6)?,
                task_id: row.get(7)?,
            })
        },
    )
}

/// What an agent that ran out still has to read, outside a step: its thread's last turn reached the limit, and nobody stopped it
/// since, nor the one that was to take it over as it started.
#[derive(Clone, Debug)]
struct Waiting {
    thread_id: String,
    turn_id: String,
    agent_id: String,
    account_id: Option<String>,
}

fn waiting(connection: &Connection) -> Result<Vec<Waiting>, ReadError> {
    let stopped = stopped("0");
    let waits = format!(
        "SELECT t.id, d.id, s.agent_id, s.account_id FROM threads t
        JOIN projects p ON p.id = t.project_id AND p.archived_at IS NULL
        JOIN turn_deliveries d ON d.id = (SELECT id FROM turn_deliveries WHERE thread_id = t.id ORDER BY requested_at DESC, rowid DESC LIMIT 1)
        JOIN provider_sessions s ON s.id = d.provider_session_id
        WHERE t.kind IN ('coordinator', 'task') AND d.error_class = 'usage_limit'
          AND NOT EXISTS (SELECT 1 FROM runs r WHERE r.task_id = t.task_id AND r.state IN ('running', 'suspended'))
          AND NOT EXISTS (SELECT 1 FROM tasks k WHERE k.id = t.task_id AND k.state IN ('done', 'abandoned'))
          AND NOT EXISTS (SELECT 1 FROM record_events f
            WHERE f.aggregate_type = 'provider_session'
              AND f.aggregate_id = (SELECT latest.id FROM provider_sessions latest WHERE latest.thread_id = t.id
                ORDER BY (SELECT max(owner.sequence) FROM record_events owner WHERE owner.aggregate_type = 'provider_session' AND owner.aggregate_id = latest.id) DESC,
                  latest.started_at DESC, latest.rowid DESC LIMIT 1)
              AND ((f.type = 'provider_session.stop_requested' AND json_extract(f.payload, '$.state') = 'completed'
                  AND json_extract(f.payload, '$.reason') IN ('stopped', 'settled'))
                OR (f.type = 'provider_session.failed' AND json_extract(f.payload, '$.stopped') = 1)))
          AND EXISTS (SELECT 1 FROM user_inputs i WHERE i.thread_id = t.id AND i.state IN ('queued', 'noted') AND NOT {stopped})
        ORDER BY t.rowid"
    );
    rows(connection, &waits, [], |row| {
        Ok(Waiting {
            thread_id: row.get(0)?,
            turn_id: row.get(1)?,
            agent_id: row.get(2)?,
            account_id: row.get(3)?,
        })
    })
}

/// The coordinators' and the tasks' leads that were started standing in for another, with their threads.
fn standing(connection: &Connection) -> Result<Vec<(String, String)>, ReadError> {
    rows(
        connection,
        "SELECT s.thread_id, s.id FROM provider_sessions s JOIN threads t ON t.id = s.thread_id AND t.kind IN ('coordinator', 'task')
        WHERE s.state IN ('active', 'waiting_approval')
          AND EXISTS (SELECT 1 FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
            AND f.type = 'provider_session.starting' AND json_extract(f.payload, '$.standsIn') IS NOT NULL)
        ORDER BY s.rowid",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// What can go on, once its time comes.
#[derive(Clone, Debug)]
enum Due {
    /// What waited for an account's reset is given.
    Message(Waiting),
    /// The lead a session stands in for takes its thread back.
    Back {
        thread_id: String,
        session_id: String,
    },
}

impl Due {
    /// What it is tried again by.
    fn key(&self) -> &str {
        match self {
            Self::Message(waiting) => &waiting.turn_id,
            Self::Back { session_id, .. } => session_id,
        }
    }
}

/// How long a stand-in whose lead couldn't be queued back just now waits before the next try.
const NOT_YET_BACK: i64 = 30_000;

/// What the loop has tried.
#[derive(Default)]
struct Tried {
    /// The turns whose waiting message was given this launch: one that fails again waits for its own reset.
    given: HashSet<String>,
    failed: Backoff,
}

impl OutOfUsage {
    pub fn new(parts: Parts) -> Self {
        Self {
            parts: Arc::new(parts),
            changed: Queue::sliding(1),
        }
    }

    fn limits(&self) -> &Limits {
        &self.parts.agents.limits
    }

    /// Looks at what waits again.
    fn look_again(&self) {
        self.changed.offer(());
    }

    /// Listens for the coordinators' turns that run out, for as long as `scope` lasts. A task's lead's are heard by the runs,
    /// which say so here ([`Self::ran_out`]) where it was on no step.
    pub fn follow(&self, follow_ups: &FollowUps, scope: &Scope) {
        let on = self.clone();
        follow_ups.after(
            "Runs.followUp",
            &[EndKind::TurnEnded],
            scope,
            move |end, given| {
                let on = on.clone();
                async move {
                    match end {
                        // After a restart nothing runs that could be moved on: what waits is found by the loop.
                        End::TurnEnded(turn) if !given.after_restart => {
                            // One that went through may have ended an account's having nothing left.
                            if turn.state == "completed" && turn.error_class.is_none() {
                                on.look_again();
                            }
                            on.ended(&turn, true).await
                        }
                        _ => Ok(()),
                    }
                }
            },
        );
    }

    /// Carries on what waits for a reset, an earlier launch's too, for as long as `scope` lasts.
    pub fn begin(&self, background: &Background, scope: &Scope) {
        let (on, told) = (self.clone(), self.parts.agents.plan_usage.told());
        let hears = move |looping: Loop| async move {
            let each = |_| async { on.look_again() };
            looping.stream::<_, _, _, ()>(&told, each).await;
        };
        background.run::<_, _, ()>("Coordinator.usageHeard", scope, hears);
        let on = self.clone();
        let carries = move |looping: Loop| async move { on.carries_on(&looping).await };
        background.run::<_, _, ()>("Coordinator.waitsForUsage", scope, carries);
    }

    /// A turn of a task's lead ended, on no step: where its account ran out, it is moved on, or what it was told waits.
    pub async fn ran_out(&self, turn: &TurnEnd) -> Result<(), SessionError> {
        self.ended(turn, false).await
    }

    async fn ended(&self, turn: &TurnEnd, coordinates: bool) -> Result<(), SessionError> {
        if turn.error_class.as_deref() != Some("usage_limit") {
            return Ok(());
        }
        let turn_id = turn.turn_id.clone();
        let read = (self.parts.reads).run(Lane::Interactive, move |connection| {
            ran_out(connection, &turn_id)
        });
        let Some(out) = read.await?.filter(|out| out.coordinates == coordinates) else {
            return Ok(());
        };
        let ran_out = self.moves_on(&turn.thread_id, &out).await;
        self.look_again();
        ran_out
    }

    /// Whether the session that ran out holds its thread still, with nobody else picked to lead it.
    fn holds(&self, thread_id: &str, out: &RanOut) -> bool {
        self.parts.sessions.summary(thread_id).is_some_and(|on| {
            let next = on.next_lead.map(|next| next.agent_id);
            on.session_id == out.session_id
                && !on.stopping
                && !on.handing_over
                && next.is_none_or(|next| next == out.agent_id)
        })
    }

    async fn moves_on(&self, thread_id: &str, ran: &RanOut) -> Result<(), SessionError> {
        // Stopped or handed on since: what is on the thread now has what waits.
        if !self.holds(thread_id, ran) {
            return Ok(());
        }
        let limits = self.limits();
        let (agent_id, project_id) = (ran.agent_id.as_str(), ran.project_id.as_str());
        // The model it is on, as it ran out: not its agent's default, which the thread may never have been given.
        let model = match &ran.model {
            Some(model) => Some(model.clone()),
            None => {
                let ranking = Ranking {
                    project_id: Some(project_id),
                    only: Some(agent_id),
                    ..Ranking::default()
                };
                limits.model_for(ranking).await?
            }
        };
        let account_id = ran.account_id.as_deref();
        let out = self.out(agent_id, account_id, Some(project_id)).await?;
        let resets_at = out.and_then(|out| out.resets_at);
        let from = limits.named(agent_id, model.as_deref(), account_id).await?;
        let off = limits.agent_off(agent_id).await?;
        let rules = self.parts.policies.current(project_id).await?.rules;
        if off || rules.usage_limit() == UsageLimit::Move {
            let given = Choice {
                agent_id,
                model: model.as_deref(),
            };
            // What its worker couldn't start, where the task runs on one: the next is tried there.
            let mut tried: Vec<(String, Option<String>)> = Vec::new();
            loop {
                let worker = match (&self.parts.workers, &ran.task_id) {
                    (Some(choices), Some(task)) => choices.of(project_id, task).await?,
                    _ => None,
                };
                let there = (worker.as_ref(), tried.as_slice());
                let next = self
                    .next((thread_id, project_id), given, off, there)
                    .await?;
                let Some(next) = next else {
                    break;
                };
                let onto = (next.agent_id.clone(), next.model.clone());
                let to_account = (next.agent_id == agent_id).then_some(next.account_id.as_str());
                let to = limits.named(&next.agent_id, next.model.as_deref(), to_account);
                let to = to.await?;
                let taken = Choice {
                    agent_id: &next.agent_id,
                    model: next.model.as_deref(),
                };
                // Another model stands in until this one's reset, and gives the thread back then; the same one elsewhere just
                // carries on as the lead.
                let taker = Taker {
                    who: to.who(),
                    own_work: next.own_work,
                    stands_in: !limits.same_model(taken, given).await?,
                    other_model: next.other_model && from.model.is_some(),
                };
                let said = self.words(
                    &from.who().words(),
                    resets_at.as_deref(),
                    Then::Takes(taker),
                );
                // The same model on another account goes on at the effort picked for it, which another agent's may not have.
                let same = next.agent_id == agent_id && next.model == model;
                let effort = ran.effort.clone().filter(|_| same);
                let switched = self.parts.sessions.switch_agent(Switch {
                    asked: Asked {
                        thread_id: thread_id.to_owned(),
                        agent_id: next.agent_id,
                        model: next.model,
                        effort,
                        account_id: Some(next.account_id),
                    },
                    only_from: Some(ran.session_id.clone()),
                    said: Some(said),
                    about: Some(HandedOn::Limit),
                    ..Switch::default()
                });
                match switched.await {
                    Ok(_) => return Ok(()),
                    // Its start said why in the thread. What waits is said to wait all the same.
                    Err(error) => {
                        tracing::warn!(%error, thread = thread_id, "Could not hand on a thread whose agent is out of usage");
                        if !self.holds(thread_id, ran) {
                            return Ok(());
                        }
                        let failed = matches!(error, SessionError::Failed(_));
                        if worker.is_none() || !failed {
                            break;
                        }
                        tried.push(onto);
                    }
                }
            }
        }
        let thread = thread_id.to_owned();
        let theirs = self.parts.reads.run(Lane::Interactive, move |connection| {
            let theirs = "SELECT 1 FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
                WHERE i.thread_id = ?1 AND i.state = 'queued' AND a.kind = 'person' LIMIT 1";
            first(connection, theirs, [thread], |row| row.get::<_, i64>(0))
        });
        let theirs = theirs.await?.is_some();
        let then = match theirs {
            true => Then::Waits(Waits::Message),
            false => Then::Nothing,
        };
        let mut title = self.words(&from.who().words(), resets_at.as_deref(), then);
        if !theirs {
            title.push_str(" The waiting work resumes when usage is available.");
        }
        let said = content! { Notice;
            "source" => "runtime", "severity" => "warning", "title" => title, "about" => "limit",
        };
        let at = At::of(project_id, thread_id);
        let kept = self
            .parts
            .ledger
            .write(None, move |writing| add_item(writing, &at, &said).map(drop));
        let kept: Result<(), ActError> = kept.await;
        Ok(kept?)
    }

    fn words(&self, from: &str, resets_at: Option<&str>, then: Then<'_>) -> String {
        let base = &self.parts.agents.base;
        let now = Now {
            at: base.background.clock().now_millis(),
            face: &base.face(),
        };
        out_words(from, resets_at, None, then, now)
    }

    /// Who takes the work over: the same agent's next account first, where the project turned that on, unless the agent is off;
    /// then the next free agent.
    async fn next(
        &self,
        (thread_id, project_id): (&str, &str),
        from: Choice<'_>,
        off: bool,
        (worker, tried): (Option<&WorkerChoice>, &[(String, Option<String>)]),
    ) -> Result<Option<Takeover>, ActError> {
        let limits = self.limits();
        // A worker's agents run on accounts of its own.
        let rotates = !off
            && worker.is_none()
            && limits.rotates(project_id).await?
            && limits.out(from.agent_id, Some(project_id)).await?.is_none();
        if !rotates {
            let besides = [from.agent_id.to_owned()];
            let accepts = |choice: Choice<'_>| {
                let was_tried = (tried.iter()).any(|(agent, model)| {
                    agent == choice.agent_id && model.as_deref() == choice.model
                });
                !was_tried && worker.is_none_or(|worker| worker.accepts(choice))
            };
            let ranking = Ranking {
                besides: &besides,
                accepts: worker.is_some().then_some(&accepts),
                project_id: Some(project_id),
                from: Some(from),
                ..Ranking::default()
            };
            return limits.free(ranking).await;
        }
        let picked = limits.pick(Pick {
            agent_id: from.agent_id,
            project_id: Some(project_id),
            thread_id: Some(thread_id),
            account_id: None,
            prefer_account_id: None,
            model: from.model,
            reserve: None,
        });
        Ok(Some(Takeover {
            agent_id: from.agent_id.to_owned(),
            model: from.model.map(str::to_owned),
            own_work: false,
            account_id: picked.await?.id,
            other_model: false,
        }))
    }

    async fn out(
        &self,
        agent_id: &str,
        account_id: Option<&str>,
        project_id: Option<&str>,
    ) -> Result<Option<Out>, ActError> {
        match account_id {
            None => self.limits().out(agent_id, project_id).await,
            Some(account) => self.limits().out_account(account).await,
        }
    }

    /// Carries on what waits, each as its time comes, looking again whenever something may have changed it.
    async fn carries_on(&self, looping: &Loop) {
        let mut tried = Tried::default();
        loop {
            // When it looks again: at once where something was done.
            let mut next = None;
            let looks = async {
                let due = self.next_due(&mut tried).await;
                let now = self.now();
                next = match due {
                    Ok(Some((at, due))) if at <= now => {
                        self.does(due, &mut tried).await;
                        Some(now)
                    }
                    Ok(next) => next.map(|(at, _)| at),
                    Err(error) => {
                        tracing::warn!(%error, "Could not read what waits for usage");
                        Some(now + NOT_YET_BACK)
                    }
                };
            };
            looping.round(Box::pin(looks)).await;
            let woken = match next {
                Some(at) if at <= self.now() => continue,
                None => looping.take(&self.changed).await,
                Some(at) => looping.take_until(&self.changed, at).await.map(drop),
            };
            if woken.is_err() {
                return;
            }
        }
    }

    fn now(&self) -> i64 {
        self.parts.agents.base.background.clock().now_millis()
    }

    /// What goes on first, and when.
    async fn next_due(&self, tried: &mut Tried) -> Result<Option<(i64, Due)>, ActError> {
        let reads = &self.parts.reads;
        let messages = reads.run(Lane::Background, waiting).await?;
        // A turn whose message no longer waits, its thread's latest now another, never waits again.
        (tried.given).retain(|turn| messages.iter().any(|one| &one.turn_id == turn));
        let mut due = Vec::new();
        for one in messages {
            if tried.given.contains(&one.turn_id) {
                continue;
            }
            // One whose agent's limit can't be read waits, left out until it can be.
            let Ok(out) = (self.out(&one.agent_id, one.account_id.as_deref(), None)).await else {
                continue;
            };
            // Waiting on an agent turned off since, it goes now, where its work goes.
            let off = self.limits().agent_off(&one.agent_id).await;
            let until = out.filter(|_| !off.unwrap_or(false));
            let at = until.map_or(Some(0), |out| date_parse(&out.until));
            due.extend(at.map(|at| (at, Due::Message(one))));
        }
        let standing = reads.run(Lane::Background, standing).await?;
        for (thread_id, session_id) in standing {
            let back = self.parts.sessions.back_at(&thread_id, &session_id).await;
            let at = back.unwrap_or_else(|error| {
                tracing::warn!(%error, "Could not read when a lead is back");
                None
            });
            let back = Due::Back {
                thread_id,
                session_id,
            };
            due.extend(at.map(|at| (at, back)));
        }
        let waits = |key: &str| due.iter().any(|(_, due)| due.key() == key);
        tried.failed.keeps(waits);
        let after = due.into_iter().map(|(at, due)| {
            let at = at.max(tried.failed.not_before(due.key()));
            (at, due)
        });
        Ok(after.min_by_key(|(at, _)| *at))
    }

    async fn does(&self, due: Due, tried: &mut Tried) {
        let key = due.key().to_owned();
        let done = match &due {
            Due::Message(waiting) => {
                let gives = self.gives(waiting).await;
                // Only once it went: an agent that couldn't start is tried again a while later.
                gives.map(|()| tried.given.insert(waiting.turn_id.clone()))
            }
            Due::Back {
                thread_id,
                session_id,
            } => {
                let sessions = &self.parts.sessions;
                let given = sessions.give_back(thread_id, session_id).await;
                given.map_err(SessionError::from)
            }
        };
        match done {
            Ok(true) => {
                tried.failed.passed(&key);
            }
            // It couldn't be queued back just now, as it was being handed over, or stopping.
            Ok(false) => {
                let again = self.now() + NOT_YET_BACK;
                tried.failed.rests(&key, again);
            }
            Err(error) => {
                tracing::warn!(%error, "What waited for usage couldn't go on");
                tried.failed.failed(&key, self.now());
            }
        }
    }

    /// A message that waited for an agent's reset goes to it then: to its session, or, after a restart, to one started for it.
    async fn gives(&self, waiting: &Waiting) -> Result<(), SessionError> {
        let sessions = &self.parts.sessions;
        let thread_id = waiting.thread_id.as_str();
        if sessions.on(thread_id).is_some() {
            // Another agent picked since has the message already.
            sessions.wake(thread_id);
            return Ok(());
        }
        sessions.may_run(thread_id).await?;
        sessions.start_last(thread_id).await.map(drop)
    }
}
