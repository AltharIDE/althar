//! Who is at work, and so holds the places (`atWorkOn`, packages/runtime/src/workflow/busy/busy.ts): what is on its way, what
//! the store says is under way, and the sessions in a turn or with something left running that works.

use std::collections::HashSet;

use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use rusqlite::Connection;

use super::Agent;
use super::minding::{Minds, Session};
use super::on_workers::{Placed, placed_on, worker_of};

/// Why an agent holds a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Starting,
    Turn,
    /// Its step and its turns are done: what it left running is at work.
    Background,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Turn => "turn",
            Self::Background => "background",
        }
    }
}

/// Who holds a place.
#[derive(Clone, Debug, PartialEq)]
pub struct Holder {
    pub agent: Agent,
    /// The thread its agent is on, where what it left running is stopped.
    pub thread_id: Option<String>,
    pub reason: Reason,
    /// The workspace's worker it runs on; none for this computer.
    pub worker_id: Option<String>,
}

impl Holder {
    /// Only what it left running keeps its place.
    pub fn is_kept(&self) -> bool {
        self.reason == Reason::Background
    }
}

/// The asides: the lead of one takes no place, and waits for none.
pub fn asides(connection: &Connection) -> Result<HashSet<String>, ReadError> {
    let asides = "SELECT id FROM tasks WHERE shelf = 'scratch'";
    let asides = rows(connection, asides, [], |row| row.get(0))?;
    Ok(asides.into_iter().collect())
}

/// Whether it is the lead of an aside.
pub fn is_chatting(agent: &Agent, asides: &HashSet<String>) -> bool {
    agent.is_lead() && asides.contains(&agent.task_id)
}

/// How far a task's run is, as far as its places go.
struct Ending {
    task_id: String,
    /// It ended, or stopped: a stale record of a step keeps no place.
    stale: bool,
    /// Nothing of its agents is under way any more: what they left running keeps none.
    finished: bool,
}

fn endings(connection: &Connection, tasks: &HashSet<&str>) -> Result<Vec<Ending>, ReadError> {
    let tasks: Vec<&str> = tasks.iter().copied().collect();
    let asked = serde_json::Value::from(tasks).to_string();
    rows(
        connection,
        "SELECT k.id, k.state, r.state AS run_state,
            EXISTS (SELECT 1 FROM workflow_executions e JOIN nodes n ON n.execution_id = e.id
              JOIN node_attempts a ON a.node_id = n.id WHERE e.run_id = r.id
                AND n.node_key = 'publish' AND a.state IN ('admitted', 'running', 'held')) AS publishing
          FROM tasks k LEFT JOIN runs r ON r.id = (
            SELECT id FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1
          ) WHERE k.id IN (SELECT value FROM json_each(?1))",
        [asked],
        |row| {
            let (state, run): (String, Option<String>) = (row.get(1)?, row.get(2)?);
            let ended = matches!(state.as_str(), "done" | "abandoned");
            let stale = ended || run.as_deref() == Some("suspended");
            let runs = run.is_none_or(|run| matches!(run.as_str(), "running" | "admitted"));
            Ok(Ending {
                task_id: row.get(0)?,
                stale,
                finished: stale || row.get::<_, bool>(3)? || !runs,
            })
        },
    )
}

/// The holders as they are found, an agent once.
struct Taking<'a> {
    holders: Vec<Holder>,
    asides: &'a HashSet<String>,
}

impl Taking<'_> {
    fn takes(&mut self, agent: &Agent, thread_id: Option<&str>, reason: Reason) {
        if is_chatting(agent, self.asides) {
            return;
        }
        let one = Holder {
            agent: agent.clone(),
            thread_id: thread_id.map(str::to_owned),
            reason,
            worker_id: None,
        };
        match self.holders.iter_mut().find(|held| held.agent == *agent) {
            None => self.holders.push(one),
            Some(held)
                if reason == Reason::Turn
                    || (held.thread_id.is_none() && reason == Reason::Starting) =>
            {
                *held = one;
            }
            Some(_) => {}
        }
    }
}

/// Who holds the places now, the sessions they were read from, and where their tasks run. `on_their_way` is asked before anything of the store is read (`Minds::on_their_way`):
/// a hold is let go of only once what holds the place next is so, which is found in what is read after it.
pub fn holders(
    connection: &Connection,
    minds: &dyn Minds,
    on_their_way: &[Agent],
    asides: &HashSet<String>,
) -> Result<(Vec<Holder>, Vec<Session>, Placed), ReadError> {
    let under = include_str!("../../sql/onItsWay.sql");
    let under = rows(connection, under, [], |row| {
        let agent = Agent {
            task_id: row.get(0)?,
            review: row.get::<_, i64>(2)? == 1,
            helper: row.get(3)?,
        };
        Ok((agent, row.get::<_, Option<String>>(1)?))
    })?;
    // A turn that began since the store was read is in a session here, and what the store says of it still stands.
    let sessions = minds.sessions();
    let (told, asking) = match sessions.is_empty() {
        true => (HashSet::new(), HashSet::new()),
        false => {
            let of = |id: fn(&Session) -> &String| {
                serde_json::json!(sessions.iter().map(id).collect::<Vec<_>>())
            };
            let told = include_str!("../../sql/toldInTurn.sql");
            let asking = include_str!("../../sql/askingThePerson.sql");
            let threads = of(|session| &session.thread_id).to_string();
            let ids = of(|session| &session.session_id).to_string();
            let named = |sql, given: String| -> Result<HashSet<String>, ReadError> {
                Ok(rows(connection, sql, [given], |row| row.get(0))?
                    .into_iter()
                    .collect())
            };
            (named(told, threads)?, named(asking, ids)?)
        }
    };
    let under_way = under.iter().map(|(agent, _)| agent);
    let tasks: HashSet<&str> = (on_their_way.iter())
        .chain(under_way)
        .chain(sessions.iter().map(|session| &session.agent))
        .map(|agent| agent.task_id.as_str())
        .collect();
    let endings = match tasks.is_empty() {
        true => Vec::new(),
        false => endings(connection, &tasks)?,
    };
    let of = |task_id: &str| endings.iter().find(|one| one.task_id == task_id);
    let is_stale = |task_id: &str| of(task_id).is_some_and(|one| one.stale);
    let is_finished = |task_id: &str| of(task_id).is_some_and(|one| one.finished);
    let mut taking = Taking {
        holders: Vec::new(),
        asides,
    };
    for agent in on_their_way {
        let live = sessions.iter().find(|session| session.agent == *agent);
        let thread = live.map(|session| session.thread_id.as_str());
        taking.takes(agent, thread, Reason::Starting);
    }
    for (agent, thread) in &under {
        if !is_stale(&agent.task_id) {
            taking.takes(agent, thread.as_deref(), Reason::Starting);
        }
    }
    // Those counted only for what the person said to them, still to be delivered.
    let mut told_only: HashSet<&Agent> = HashSet::new();
    for session in &sessions {
        let (agent, thread) = (&session.agent, Some(session.thread_id.as_str()));
        if session.in_turn && !asking.contains(&session.session_id) {
            taking.takes(agent, thread, Reason::Turn);
        } else if !session.in_turn && session.takes_turns && told.contains(&session.thread_id) {
            // What the person said to it, still to be delivered, is its next turn on its way.
            if taking.holders.iter().all(|held| held.agent != *agent) {
                told_only.insert(agent);
            }
            taking.takes(agent, thread, Reason::Starting);
        } else if session.left_works
            && session.left.iter().any(|left| left.ended.is_none())
            && !is_finished(&agent.task_id)
        {
            taking.takes(agent, thread, Reason::Background);
        }
    }
    let mut holders = one_a_task(taking.holders);
    // Where each runs: on the worker its task's plan placed it on, or here.
    let placed = placed_on(
        connection,
        holders.iter().map(|one| one.agent.task_id.as_str()),
    )?;
    for holder in &mut holders {
        holder.worker_id = worker_of(&holder.agent, &placed).map(str::to_owned);
    }
    // What the person said to a lead at rest on a worker waits to be let in there, as its fresh start would: it takes the
    // worker's room only once let in, so a follow-up never runs past a full worker. Here it keeps its place.
    holders.retain(|one| {
        let is_let_in = !told_only.contains(&one.agent) || on_their_way.contains(&one.agent);
        is_let_in || one.worker_id.is_none()
    });
    Ok((holders, sessions, placed))
}

/// One task, one place: what its agents left running counts once, and not at all beside an agent of its at work.
fn one_a_task(holders: Vec<Holder>) -> Vec<Holder> {
    let at_work = holders.iter().filter(|holder| !holder.is_kept());
    let mut placed: HashSet<String> = at_work.map(|one| one.agent.task_id.clone()).collect();
    let mut holders = holders;
    holders.retain(|holder| !holder.is_kept() || placed.insert(holder.agent.task_id.clone()));
    holders
}
