//! The same coordinator for conversation and permission judgments (packages/runtime/src/agents/models/coordinatorChoice.ts):
//! what was last picked or used here, else the last agent used, of those not turned off.

use althar_agents::registry::Agent;
use althar_agents::sign_in::SignInStatus;
use althar_record::Lane;
use althar_rt_store::cards::touch_project;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError};
use rusqlite::Connection;
use serde::Deserialize;

use super::preferences::{agents_off, blocked_models};
use crate::agents::accounts::limits::Limits;

/// The agent a project's coordinator runs on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Coordinator {
    /// Its thread.
    pub thread_id: String,
    /// The agent.
    pub agent_id: String,
    /// Its name.
    pub agent_name: String,
    /// The model; none for its own default.
    pub model: Option<String>,
    /// The effort; none for its own.
    pub effort: Option<String>,
    /// It can run here.
    pub available: bool,
}

struct Last {
    agent_id: String,
    model: Option<String>,
    effort: Option<String>,
}

/// What a fact of a session's says of who leads next.
#[derive(Deserialize)]
struct Said {
    choice: Option<Choice>,
    resolved: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Choice {
    agent_id: String,
    model: Option<String>,
    effort: Option<String>,
}

/// What the person picked of a session it never took: one that ended in the middle of a turn, as Althar quit or crashed, ended
/// before its pick. As it ran where the agent took it or wouldn't, or another session took the thread with it.
fn picked_on(connection: &Connection, session_id: &str, ran: Last) -> Result<Last, ReadError> {
    let facts = "SELECT payload FROM record_events WHERE aggregate_type = 'provider_session' AND aggregate_id = ?1
        AND type = 'provider_session.lead_choice_changed' ORDER BY sequence DESC";
    let facts = rows(connection, facts, [session_id], |row| {
        row.get::<_, String>(0)
    })?;
    for fact in facts {
        let Ok(said) = serde_json::from_str::<Said>(&fact) else {
            break;
        };
        if said.resolved == Some(true) {
            break;
        }
        if let Some(picked) = said.choice {
            let own = Some(&ran).filter(|ran| ran.agent_id == picked.agent_id);
            return Ok(Last {
                model: picked.model.or_else(|| own?.model.clone()),
                effort: picked.effort.or_else(|| own?.effort.clone()),
                agent_id: picked.agent_id,
            });
        }
    }
    Ok(ran)
}

const OF: &str = "SELECT agent_id, model, effort, id FROM provider_sessions WHERE thread_id = ?1
    ORDER BY started_at DESC, rowid DESC LIMIT 1";
const ANY: &str = "SELECT agent_id, model, effort FROM provider_sessions
    ORDER BY started_at DESC, rowid DESC LIMIT 1";

/// The one to suggest for a project; none where every agent is turned off. Its agent's sign-in is checked first, which may wait
/// for the first screen and then for the agent's own command: for what is about to run on it.
pub async fn suggested_coordinator(
    limits: &Limits,
    project_id: &str,
) -> Result<Option<Coordinator>, ActError> {
    Ok(suggested(limits, project_id, true).await?.0)
}

/// The same for a screen, at once, by the sign-ins as they were last known: one never checked is taken to be signed in, as one
/// that can't say is. What is no longer sure is checked after, and the windows read the project again where that says otherwise.
pub async fn suggested_at_once(
    limits: &Limits,
    project_id: &str,
) -> Result<Option<Coordinator>, ActError> {
    let (said, sure) = suggested(limits, project_id, false).await?;
    if !sure && limits.checked_after().insert(project_id.to_owned()) {
        let (base, checking) = (limits.base(), Checking::of(limits, project_id));
        let (said, gate) = (said.clone(), base.after_open.clone());
        let checked = async move {
            if let Err(error) = checking.tells_apart(said).await {
                tracing::warn!(%error, "Could not check who a coordinator would run on");
            }
        };
        (base.background).after_open("Coordinator.signIn", &base.scope, gate, checked);
    }
    Ok(said)
}

/// A project whose coordinator's sign-in is being checked behind an answer: over once this is let go of.
struct Checking {
    limits: Limits,
    project_id: String,
}

impl Checking {
    fn of(limits: &Limits, project_id: &str) -> Self {
        Self {
            limits: limits.clone(),
            project_id: project_id.to_owned(),
        }
    }

    /// Checks it, and has the windows read the project again where it isn't as they were told.
    async fn tells_apart(&self, said: Option<Coordinator>) -> Result<(), ActError> {
        if suggested_coordinator(&self.limits, &self.project_id).await? == said {
            return Ok(());
        }
        let project_id = self.project_id.clone();
        let ledger = &self.limits.base().ledger;
        ledger
            .write(None, move |writing| touch_project(writing, &project_id))
            .await
    }
}

impl Drop for Checking {
    fn drop(&mut self) {
        self.limits.checked_after().remove(&self.project_id);
    }
}

/// Which it is, and whether every sign-in it was told by is sure still; `checks` them where they aren't.
async fn suggested(
    limits: &Limits,
    project_id: &str,
    checks: bool,
) -> Result<(Option<Coordinator>, bool), ActError> {
    let base = limits.base();
    let of = [project_id.to_owned(), base.instance.person_id.to_string()];
    let read = base.reads.run(Lane::Interactive, move |connection| {
        let thread = first(
            connection,
            "SELECT id FROM threads WHERE project_id = ?1 AND kind = 'coordinator' AND owner_actor_id = ?2",
            [&of[0], &of[1]],
            |row| row.get::<_, String>(0),
        )?;
        let thread = thread.ok_or_else(|| ReadError::not_found("project", &of[0]))?;
        let last = |row: &rusqlite::Row<'_>| {
            Ok(Last {
                agent_id: row.get(0)?,
                model: row.get(1)?,
                effort: row.get(2)?,
            })
        };
        let here = |row: &rusqlite::Row<'_>| Ok((last(row)?, row.get::<_, String>(3)?));
        let last = match first(connection, OF, [&thread], here)? {
            Some((ran, session_id)) => Some(picked_on(connection, &session_id, ran)?),
            None => first(connection, ANY, [], last)?,
        };
        Ok((thread, last, agents_off(connection)?))
    });
    let (thread_id, last, off) = read.await?;
    let sign_ins = &limits.parts().sign_ins;
    let status = async |agent: &Agent| match checks {
        true => (sign_ins.of(&agent.id, false).await, true),
        false => sign_ins.last(&agent.id).await,
    };
    let mut sure = true;
    // Never one the person turned off. Where the last is off or gone, the first of the rest that can run here (installed, and
    // not signed out), in the agents' order; where there is no last, the first installed, signed out or not, as the person is
    // asked to sign it in or pick another. With none, the first not off, which says it isn't available. One the person left on
    // is kept as it was, available or not, as the judge then asks the person rather than another model.
    let mut on = base.agents.all();
    on.retain(|agent| !off.contains(&agent.id));
    let was = |agent: &&std::sync::Arc<Agent>| {
        last.as_ref().is_some_and(|last| last.agent_id == agent.id)
    };
    let mut entry = on.iter().find(was);
    // Where none of the rest can run, the one named is a fallback that failed those checks: never said to be available.
    let mut failed = false;
    if entry.is_none() {
        for agent in &on {
            if !limits.is_installed(agent).await {
                continue;
            }
            if last.is_some() {
                let (status, known) = status(agent).await;
                sure &= known;
                if status == SignInStatus::SignedOut {
                    continue;
                }
            }
            entry = Some(agent);
            break;
        }
        failed = entry.is_none();
    }
    let Some(agent) = entry.or_else(|| on.first()) else {
        return Ok((None, sure));
    };
    let (status, known) = status(agent).await;
    sure &= known;
    let id = agent.id.clone();
    let blocked = base.reads.run(Lane::Interactive, move |connection| {
        blocked_models(connection, &id)
    });
    let blocked = blocked.await?;
    let again = last.filter(|last| {
        let is_blocked = last
            .model
            .as_ref()
            .is_some_and(|model| blocked.contains(model));
        last.agent_id == agent.id && !is_blocked
    });
    let (model, effort) = again.map_or((None, None), |last| (last.model, last.effort));
    let coordinator = Coordinator {
        thread_id,
        agent_id: agent.id.clone(),
        agent_name: agent.name.clone(),
        model,
        effort,
        available: !failed && status != SignInStatus::SignedOut,
    };
    Ok((Some(coordinator), sure))
}
