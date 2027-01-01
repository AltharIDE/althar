//! Whether an agent has a place now (`roomFor`, packages/runtime/src/workflow/busy/busy.ts), as one decision has the places
//! given out so far.

use std::collections::{HashMap, HashSet};

use althar_record::rusqlite::Connection;
use althar_rt_read::standing::line::at_work::{Holder, is_chatting};
use althar_rt_read::standing::line::minding::{Minding, Standings};
use althar_rt_read::standing::line::on_workers::{
    OnWorkers, Placed, Seat, placed_on, seats, worker_of,
};
use althar_rt_read::standing::line::queue::{self, Order, Ranked, Waiter, Waits};
use althar_rt_read::standing::line::{Agent, Places};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};

use super::mind::Kept;
use super::quick_lane::{QUICK_LANE, planned_small};

/// How many of a task's helpers are at work at once (ADR-087); more wait for a place.
const HELPERS_AT_ONCE: usize = 4;

/// How many automations' tasks may be at work at once: one, so nothing of the person's waits behind them.
const AUTOMATIONS_AT_ONCE: usize = 1;

/// After every time there is, as they are written.
const LAST: &str = "\u{ffff}";

/// The places as a decision has them.
pub(super) struct Taken<'a> {
    /// Each agent with a place.
    pub at: HashSet<Agent>,
    /// Those whose place only what they left running keeps.
    pub left: HashSet<Agent>,
    pub holders: &'a [Holder],
    /// Where the agents at work and those that wait run: the worker each task's plan placed it on, or here.
    pub placed: Placed,
    /// The tasks whose leads are starting on each worker.
    pub claims: HashMap<String, HashSet<String>>,
}

impl<'a> Taken<'a> {
    pub fn of(places: &'a Places, claims: HashMap<String, HashSet<String>>) -> Self {
        let holders = places.holders.as_slice();
        let left = holders.iter().filter(|holder| holder.is_kept());
        Self {
            at: holders.iter().map(|holder| holder.agent.clone()).collect(),
            left: left.map(|holder| holder.agent.clone()).collect(),
            holders,
            placed: places.placed.clone(),
            claims,
        }
    }

    /// Learns where these agents' tasks run too.
    pub fn place<'b>(
        &mut self,
        connection: &Connection,
        agents: impl Iterator<Item = &'b Agent>,
    ) -> Result<(), ReadError> {
        let tasks = agents.map(|agent| agent.task_id.as_str());
        let more = placed_on(
            connection,
            tasks.filter(|task| !self.placed.contains_key(*task)),
        )?;
        self.placed.extend(more);
        Ok(())
    }

    /// The worker an agent runs on; none for this computer.
    pub fn worker_of(&self, agent: &Agent) -> Option<&str> {
        worker_of(agent, &self.placed)
    }

    /// Those at work on this computer: what runs on a worker takes none of its places.
    fn at_here(&self) -> impl Iterator<Item = &Agent> {
        self.at
            .iter()
            .filter(|agent| self.worker_of(agent).is_none())
    }

    /// How many are at work on this computer.
    pub fn here(&self) -> usize {
        self.at_here().count()
    }

    /// How many are taken for what waits for one here: none while no agent is at work, so the first that waits has a place,
    /// whatever was left running and whatever memory or the CPU says. What was left running never takes the last place.
    pub fn beside_agents(&self) -> usize {
        match self.at_here().any(|agent| !self.left.contains(agent)) {
            true => self.here(),
            false => 0,
        }
    }

    pub fn on_workers(&self) -> OnWorkers<'_> {
        OnWorkers {
            placed: &self.placed,
            claims: &self.claims,
        }
    }

    /// Whether the worker an agent runs on has no room for it; `live` is a turn of one whose session there is still open.
    pub fn is_worker_taken(
        &self,
        worker_id: &str,
        agent: &Agent,
        seats: &HashMap<String, Seat>,
        live: bool,
    ) -> bool {
        let on = self.on_workers();
        on.is_taken(worker_id, &agent.task_id, &self.at, seats, live)
    }

    /// Whether anything of a task holds a place.
    pub fn holds(&self, task_id: &str) -> bool {
        (self.holders.iter()).any(|holder| holder.agent.task_id == task_id)
    }

    /// The place a task holds only by what its agents left running, which its next work takes where that runs too: here, or on
    /// the worker it held.
    pub fn kept_place(&self, agent: &Agent) -> Option<&'a Agent> {
        let mut its = (self.holders.iter()).filter(|holder| holder.agent.task_id == agent.task_id);
        let runs = self.worker_of(agent);
        match (its.next(), its.next()) {
            (Some(one), None) if one.is_kept() && one.worker_id.as_deref() == runs => {
                Some(&one.agent)
            }
            _ => None,
        }
    }

    /// Whether a task's place kept by what it left running is lent, no longer its own: let go once it holds none here.
    pub fn lent_out(&self, kept: &mut Kept, task_id: &str) -> bool {
        let mut here = self.holders.iter().filter(|one| one.worker_id.is_none());
        if here.all(|one| one.agent.task_id != task_id) {
            kept.lent.remove(task_id);
        }
        kept.lent.contains(task_id)
    }

    /// Whether an agent has its place already: at work, or in one its task keeps by what it left running and hasn't lent.
    pub fn has_place(&self, kept: &Kept, agent: &Agent) -> bool {
        let lent = self.left.contains(agent) && kept.lent.contains(&agent.task_id);
        self.at.contains(agent) && !lent
    }

    /// Work let in here with no agent at work, where what was left running would have filled every place it may have: the places
    /// kept so, but its own task's, are lent to it. Its own task's are its own again.
    pub fn lend(&self, kept: &mut Kept, task_id: &str, filled: bool) {
        kept.lent.remove(task_id);
        if !filled {
            return;
        }
        let here = self.holders.iter().filter(|one| one.worker_id.is_none());
        for Holder { agent, .. } in here {
            if agent.task_id != task_id && self.left.contains(agent) {
                kept.lent.insert(agent.task_id.clone());
            }
        }
    }

    /// Whether a task's helpers take as many places as they may: another waits its turn, however many are free.
    pub fn helpers_full(&self, agent: &Agent) -> bool {
        let its = |one: &&Agent| one.helper.is_some() && one.task_id == agent.task_id;
        agent.helper.is_some() && self.at.iter().filter(its).count() >= HELPERS_AT_ONCE
    }

    /// Whether as many automations' runs are at work as may be (ADR-061): another takes no new place.
    pub fn automations_full(&self, order: Order, automated: &HashSet<String>) -> bool {
        let tasks = self.at.iter().map(|agent| &agent.task_id);
        let at_work: HashSet<&String> = tasks.filter(|task| automated.contains(*task)).collect();
        order == Order::Automation && at_work.len() >= AUTOMATIONS_AT_ONCE
    }
}

/// The tasks automations' runs started that are still under way: their work waits after everything else.
pub(super) fn automated(connection: &Connection) -> Result<HashSet<String>, ReadError> {
    let automated = "SELECT DISTINCT task_id FROM automation_occurrences WHERE task_id IS NOT NULL AND state = 'running'";
    let automated = rows(connection, automated, [], |row| row.get(0))?;
    Ok(automated.into_iter().collect())
}

/// Which of these tasks are planned small, by the plan of their run under way: their leads have the quick lane.
pub(super) fn small_of<'a>(
    connection: &Connection,
    tasks: impl IntoIterator<Item = &'a str>,
) -> Result<HashSet<String>, ReadError> {
    let tasks: HashSet<&str> = tasks.into_iter().collect();
    let asked = serde_json::Value::from(tasks.into_iter().collect::<Vec<_>>()).to_string();
    let runs = rows(
        connection,
        "SELECT task_id, parameters FROM runs WHERE plan_id IS NOT NULL AND state IN ('admitted', 'running')
                AND task_id IN (SELECT value FROM json_each(?1))",
        [asked],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
    )?;
    let small = runs.into_iter().filter(|(_, plan)| planned_small(plan));
    Ok(small.map(|(task_id, _)| task_id).collect())
}

/// The most at work that leaves room for an agent: the number, and for a small task's lead the quick lane beyond it.
pub(super) fn up_to(most: i64, agent: &Agent, small: &HashSet<String>) -> i64 {
    match agent.is_lead() && small.contains(&agent.task_id) {
        true => most + QUICK_LANE,
        false => most,
    }
}

/// Whether nothing of a task has had an agent yet: no turn of any of its agents reached one.
pub(super) fn is_untouched(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let reached = "SELECT 1 FROM turn_deliveries d JOIN threads h ON h.id = d.thread_id
            WHERE h.task_id = ?1 AND d.delivered_at IS NOT NULL LIMIT 1";
    Ok(first(connection, reached, [task_id], |_| Ok(()))?.is_none())
}

/// What a decision is made from beside what is kept: read first, so nothing that is kept is held while the store is read.
pub(super) struct Ground<'a> {
    pub connection: &'a Connection,
    pub places: &'a Places,
    pub minding: &'a Minding,
    /// It is a turn of an agent whose session is still open.
    pub is_live: bool,
    pub standings: Standings,
    /// Everything that waits, but this agent's own.
    pub waiting: Vec<Waiter>,
}

/// Whether a task's agent has a place now: what the person did always has here; its agent at work already has; so has its task's
/// place kept only by what its agents left running; otherwise one free, with nothing waiting that stands before it.
pub(super) fn has_room(
    ground: Ground<'_>,
    kept: &mut Kept,
    agent: &Agent,
    asked: Order,
) -> Result<bool, ReadError> {
    let (connection, places) = (ground.connection, ground.places);
    if is_chatting(agent, &places.asides) {
        return Ok(true);
    }
    let mut taken = Taken::of(places, kept.claims.clone());
    let lends = taken.lent_out(kept, &agent.task_id);
    if taken.has_place(kept, agent) {
        return Ok(true);
    }
    taken.place(connection, std::iter::once(agent))?;
    let worker = taken.worker_of(agent).map(str::to_owned);
    // On the worker its plan placed it on, none of this computer's places, nor its memory or CPU, holds it: only its worker
    // having no room for it.
    let is_worker_taken = match &worker {
        Some(worker) => {
            let seats = seats(connection, ground.minding, &[&agent.task_id])?;
            taken.is_worker_taken(worker, agent, &seats, ground.is_live)
        }
        None => false,
    };
    // What the person did never waits for a place here; on a worker it waits as anything placed there does: a lead whose session
    // is still open takes a place there as one started afresh would.
    if asked == Order::Person {
        return Ok(!is_worker_taken);
    }
    // Offline, it waits for the computer to be back rather than start into a dead connection.
    if !places.online || taken.helpers_full(agent) {
        return Ok(false);
    }
    if agent.helper.is_none() && !lends && taken.kept_place(agent).is_some() {
        return Ok(true);
    }
    let automated = automated(connection)?;
    let order = match automated.contains(&agent.task_id) {
        true => Order::Automation,
        false => asked,
    };
    if taken.automations_full(order, &automated) {
        return Ok(false);
    }
    if is_worker_taken {
        return Ok(false);
    }
    let most = places.capacity.count;
    let (mut beyond, mut filled) = (false, false);
    if worker.is_none() {
        let mine = small_of(connection, [agent.task_id.as_str()])?;
        let (busy, here) = (taken.beside_agents() as i64, taken.here() as i64);
        // Every place of the number taken, only a small task's lead has room, in the quick lane beyond it.
        let room = up_to(most, agent, &mine);
        beyond = busy >= most;
        if beyond && busy >= room {
            return Ok(false);
        }
        // No agent at work, it has a place, though what was left running fills every one it may have: those are lent to it.
        filled = busy == 0 && here >= room;
    }
    // This stands after all else of its rank, unless the person put it somewhere in Up next: then it stands there. What
    // waits on an agent at work, or is on its way, takes no place, nor what its kind's limit holds back, nor what runs elsewhere:
    // waiting for nothing of this computer's, what may stand before it is what waits for its worker.
    let project = "SELECT project_id FROM tasks WHERE id = ?1";
    let project = first(connection, project, [&agent.task_id], |row| row.get(0))?;
    let mut all = ground.waiting;
    taken.place(connection, all.iter().map(|one| &one.agent))?;
    all.push(Waiter {
        waits: Waits::Turn,
        id: String::new(),
        project_id: project.unwrap_or_default(),
        agent: agent.clone(),
        order: asked,
        how: None,
        since: LAST.to_owned(),
        session_id: None,
        worker: None,
    });
    let queue = queue::rank(connection, &places.asides, &ground.standings, all)?;
    let Some(mine) = queue.iter().find(|one| one.waiter.id.is_empty()) else {
        return Ok(false);
    };
    let small = match beyond {
        true => small_of(connection, queue.iter().map(task_of))?,
        false => HashSet::new(),
    };
    let stands_before = |one: &Ranked| {
        let other = &one.waiter.agent;
        let is_beside = match &worker {
            Some(_) => other.task_id != agent.task_id,
            None => other != agent,
        };
        is_beside
            && taken.worker_of(other) == worker.as_deref()
            && !taken.has_place(kept, other)
            && one.standing <= mine.standing
            && !taken.helpers_full(other)
            && !taken.automations_full(one.order, &automated)
            // In the quick lane, only what could take its place stands before it.
            && (!beyond || up_to(most, other, &small) > most)
    };
    if queue.iter().any(stands_before) {
        return Ok(false);
    }
    if worker.is_none() {
        taken.lend(kept, &agent.task_id, filled);
    }
    Ok(true)
}

pub(super) fn task_of(one: &Ranked) -> &str {
    &one.waiter.agent.task_id
}
