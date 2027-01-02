//! The agent last on a thread started again (`startLast`, packages/runtime/src/sessions/sessions.ts): on what the task's team
//! says now, which may have changed since; and where the last lead stood in for another, that one where it has usage again,
//! else the stand-in, standing in still.

use std::sync::Arc;

use althar_record::rusqlite::Connection;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::plan_parameters::{PlanStep, StepKey};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError, content};

use super::Core;
use super::errors::SessionError;
use super::starting::{Asked, Starts};
use super::worker_waits::{KeptAsk, PICK_CHANGED, kept_ask};
use crate::lead_choice::LeadChoice;
use crate::stand_in::{StandIn, StandsInWhy, is_back, stand_in_of};
use crate::team_lead::{HeldLead, as_step, team_leads_of};

/// The session last on a thread, as it ran.
#[derive(Clone, Debug)]
struct Last {
    session_id: String,
    project_id: String,
    account_id: Option<String>,
    lead: LeadChoice,
    started_at: String,
}

/// Who starts a thread again.
enum Found {
    /// No agent was ever on it, nor asked for.
    Nobody,
    /// The agent a start that waited for its worker was asked for.
    Asked(Asked, Option<KeptAsk>),
    /// The last on it, on the team it is on now, and whether a plan names one; with what such a start kept.
    Last(Box<(Last, LeadChoice, bool)>, Option<KeptAsk>),
}

fn last_of(connection: &Connection, thread_id: &str) -> Result<Option<Last>, ReadError> {
    first(
        connection,
        "SELECT s.id, s.project_id, s.agent_id, s.account_id, s.model, s.effort, s.started_at
        FROM provider_sessions s
        WHERE s.thread_id = ?1
        ORDER BY (SELECT max(f.sequence) FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id) DESC,
          s.started_at DESC, s.rowid DESC LIMIT 1",
        [thread_id],
        |row| {
            Ok(Last {
                session_id: row.get(0)?,
                project_id: row.get(1)?,
                account_id: row.get(3)?,
                started_at: row.get(6)?,
                lead: LeadChoice {
                    agent_id: row.get(2)?,
                    model: row.get(4)?,
                    effort: row.get(5)?,
                },
            })
        },
    )
}

/// The lead its task's plan names, and when it last named one.
fn planned_of(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<(PlanStep, Option<String>)>, ReadError> {
    let found: Option<Option<(PlanStep, Option<String>)>> = first(
        connection,
        "SELECT coalesce(json_extract(p.parameters, '$.leadChanged'), p.proposed_at) AS at, json_extract(s.value, '$.agentId') AS agent_id,
          json_extract(s.value, '$.model') AS model, json_extract(s.value, '$.effort') AS effort
        FROM threads t JOIN task_plans p ON p.task_id = t.task_id AND p.state IN ('proposed', 'accepted'),
          json_each(p.parameters, '$.steps') s
        WHERE t.id = ?1 AND t.kind = 'task' AND json_extract(s.value, '$.key') = 'implement'
        ORDER BY p.proposed_at DESC LIMIT 1",
        [thread_id],
        |row| {
            let (at, agent): (Option<String>, Option<String>) = (row.get(0)?, row.get(1)?);
            let (model, effort) = (row.get(2)?, row.get(3)?);
            Ok(agent.map(|agent_id| {
                let step = PlanStep {
                    key: StepKey::Implement,
                    agent_id,
                    model,
                    effort,
                    skipped: false,
                };
                (step, at)
            }))
        },
    )?;
    Ok(found.flatten())
}

impl Core {
    /// Starts the agent last on the thread again, on the team every view shows; false where none ever was.
    /// Read again from the start where the agent the person asked for changed between reading it and starting.
    pub(super) async fn start_last(
        self: &Arc<Self>,
        thread_id: &str,
        recovering: Option<String>,
        goal_revision: Option<i64>,
        goes_on: bool,
        since: u64,
    ) -> Result<bool, SessionError> {
        loop {
            let again = recovering.clone();
            let started = self.start_last_once(thread_id, again, goal_revision, goes_on, since);
            if let Some(started) = started.await? {
                return Ok(started);
            }
        }
    }

    /// The same, once: none where what it read had changed as it started.
    async fn start_last_once(
        self: &Arc<Self>,
        thread_id: &str,
        recovering: Option<String>,
        goal_revision: Option<i64>,
        goes_on: bool,
        since: u64,
    ) -> Result<Option<bool>, SessionError> {
        let held = self.held_lead(thread_id);
        let thread = thread_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            let last = last_of(connection, &thread)?;
            let planned = planned_of(connection, &thread)?;
            let has_plan = planned.is_some();
            // A start that waited for its worker starts with the agent it was asked for, unless its lead was changed since.
            let kept = kept_ask(connection, &thread)?;
            let changed = planned.as_ref().and_then(|(_, at)| at.as_ref());
            let newest = kept.as_ref().filter(|kept| {
                let since = last.as_ref().is_none_or(|last| kept.at >= last.started_at);
                since && changed.is_none_or(|changed| kept.at >= *changed)
            });
            // The first on its thread too, which no session was on before.
            if let Some(asked) = newest.and_then(|kept| kept.asked(&thread)) {
                return Ok(Found::Asked(asked, kept));
            }
            let Some(last) = last else {
                return Ok(Found::Nobody);
            };
            let leads = match planned {
                Some((step, at)) => {
                    team_leads_of(connection, &thread, step, at.as_deref(), held.as_ref())?
                }
                // With no plan to name one, the last on the thread, on what was picked of it that it never took: a session that
                // ended in the middle of a turn, as Althar quit or crashed, ended before its pick.
                None => {
                    let next_lead = held
                        .filter(|held| held.session_id == last.session_id)
                        .and_then(|held| held.next_lead);
                    let held = HeldLead {
                        session_id: last.session_id.clone(),
                        next_lead,
                    };
                    team_leads_of(
                        connection,
                        &thread,
                        as_step(last.lead.clone()),
                        None,
                        Some(&held),
                    )?
                }
            };
            let on = LeadChoice {
                agent_id: leads.next.agent_id,
                model: leads.next.model,
                effort: leads.next.effort,
            };
            Ok::<_, ReadError>(Found::Last(Box::new((last, on, has_plan)), kept))
        });
        let (kept, asked, last) = match read.await? {
            Found::Nobody => return Ok(Some(false)),
            Found::Asked(asked, kept) => (kept, Some(asked), None),
            Found::Last(last, kept) => (kept, None, Some(*last)),
        };
        let starting = |asked, stands_in| Starts {
            asked,
            recovering: recovering.clone(),
            goal_revision,
            goes_on,
            since,
            stands_in,
            again: Some(kept.clone()),
            ..Starts::default()
        };
        if let Some(asked) = asked {
            let started = self.start(starting(asked, None)).await?;
            return Ok((started != PICK_CHANGED).then_some(true));
        }
        let Some((last, on, has_plan)) = last else {
            return Ok(Some(false));
        };
        let starts = |lead: LeadChoice, stands_in| {
            let asked = Asked {
                thread_id: thread_id.to_owned(),
                agent_id: lead.agent_id,
                model: lead.model,
                effort: lead.effort,
                account_id: None,
            };
            starting(asked, stands_in)
        };
        // The last lead stood in for the one a usage limit stopped: that one leads again where it has usage again, after a stop
        // or a restart too; else the stand-in carries on standing in.
        let same = on.agent_id == last.lead.agent_id && on.model == last.lead.model;
        let mut on = on;
        let standing = if same || !has_plan {
            self.stands_in(&last.session_id).await?
        } else {
            None
        };
        // Queued back to the lead it stood in for as it stopped, it stands in still: nobody picked another since.
        if standing.is_some() && !has_plan {
            on = last.lead.clone();
        }
        match standing {
            Some(given) if self.back_from(&given, &last.project_id).await? => {
                let lead = LeadChoice {
                    agent_id: given.agent_id.clone(),
                    model: given.model.clone(),
                    effort: given.effort.clone(),
                };
                if self.start(starts(lead, None)).await? == PICK_CHANGED {
                    return Ok(None);
                }
                self.say_back(thread_id, &last, &given).await?;
            }
            standing => {
                if self.start(starts(on, standing)).await? == PICK_CHANGED {
                    return Ok(None);
                }
            }
        }
        Ok(Some(true))
    }

    /// Who a session stands in for, while it does.
    pub(super) async fn stands_in(&self, session_id: &str) -> Result<Option<StandIn>, ActError> {
        let session = session_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            stand_in_of(connection, &session)
        });
        let Some(standing) = read.await? else {
            return Ok(None);
        };
        if !standing.needs_models() {
            return Ok(standing.read(|_, _| false));
        }
        let same = self.agents.same_model().await?;
        Ok(standing.read(same))
    }

    /// Whether the lead a session stands in for is back: its usage again, or the step it failed over.
    pub(super) async fn back_from(
        &self,
        given: &StandIn,
        project_id: &str,
    ) -> Result<bool, ActError> {
        let out = self.agents.spent(given, project_id).await?;
        let (given, now) = (given.clone(), self.now());
        let read = self.reads.run(Lane::Interactive, move |connection| {
            is_back(connection, &given, now, |_| Ok(out))
        });
        Ok(read.await?)
    }

    async fn say_back(
        &self,
        thread_id: &str,
        last: &Last,
        given: &StandIn,
    ) -> Result<(), ActError> {
        let title = self
            .agents
            .back_words(given, &last.lead, last.account_id.as_deref())
            .await;
        let at = At {
            project_id: last.project_id.clone(),
            thread_id: thread_id.to_owned(),
            session_id: None,
            delivery_id: None,
        };
        let stall = given.why == Some(StandsInWhy::Stall);
        let content = content! { Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => title,
            "about" => if stall { "stall" } else { "limit" },
            "handover" => true,
        };
        self.ledger
            .write(None, move |writing| {
                add_item(writing, &at, &content).map(drop)
            })
            .await
    }
}
