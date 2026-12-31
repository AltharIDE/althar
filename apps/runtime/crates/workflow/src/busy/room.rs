//! Whether an agent has a place now (`roomFor`, packages/runtime/src/workflow/busy/busy.ts), as one decision has the places
//! given out so far.

use std::collections::HashSet;

use althar_record::rusqlite::Connection;
use althar_rt_read::standing::line::at_work::{Holder, is_chatting};
use althar_rt_read::standing::line::minding::Standings;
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
}

impl<'a> Taken<'a> {
    pub fn of(holders: &'a [Holder]) -> Self {
        let left = holders.iter().filter(|holder| holder.is_kept());
        Self {
            at: holders.iter().map(|holder| holder.agent.clone()).collect(),
            left: left.map(|holder| holder.agent.clone()).collect(),
            holders,
        }
    }

    /// How many are taken for what waits for one: none while no agent is at work, so the first that waits has a place,
    /// whatever was left running and whatever memory or the CPU says. What was left running never takes the last place.
    pub fn beside_agents(&self) -> usize {
        match self.at.iter().any(|agent| !self.left.contains(agent)) {
            true => self.at.len(),
            false => 0,
        }
    }

    /// Whether anything of a task holds a place.
    pub fn holds(&self, task_id: &str) -> bool {
        (self.holders.iter()).any(|holder| holder.agent.task_id == task_id)
    }

    /// The place a task holds only by what its agents left running, which its next work takes.
    pub fn kept_place(&self, task_id: &str) -> Option<&'a Agent> {
        let mut its = (self.holders.iter()).filter(|holder| holder.agent.task_id == task_id);
        match (its.next(), its.next()) {
            (Some(one), None) if one.is_kept() => Some(&one.agent),
            _ => None,
        }
    }

    /// Whether a task's place kept by what it left running is lent, no longer its own: let go once it holds none.
    pub fn lent_out(&self, kept: &mut Kept, task_id: &str) -> bool {
        if !self.holds(task_id) {
            kept.lent.remove(task_id);
        }
        kept.lent.contains(task_id)
    }

    /// Whether an agent has its place already: at work, or in one its task keeps by what it left running and hasn't lent.
    pub fn has_place(&self, kept: &Kept, agent: &Agent) -> bool {
        let lent = self.left.contains(agent) && kept.lent.contains(&agent.task_id);
        self.at.contains(agent) && !lent
    }

    /// Work let in with no agent at work, where what was left running would have filled every place it may have: the places
    /// kept so, but its own task's, are lent to it. Its own task's are its own again.
    pub fn lend(&self, kept: &mut Kept, task_id: &str, filled: bool) {
        kept.lent.remove(task_id);
        if !filled {
            return;
        }
        for Holder { agent, .. } in self.holders {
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
    pub standings: Standings,
    /// Everything that waits, but this agent's own.
    pub waiting: Vec<Waiter>,
}

/// Whether a task's agent has a place now: what the person did always has; its agent at work already has; so has its task's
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
    let taken = Taken::of(&places.holders);
    let lends = taken.lent_out(kept, &agent.task_id);
    if taken.has_place(kept, agent) || asked == Order::Person {
        return Ok(true);
    }
    // Offline, it waits for the computer to be back rather than start into a dead connection.
    if !places.online || taken.helpers_full(agent) {
        return Ok(false);
    }
    if agent.helper.is_none() && !lends && taken.kept_place(&agent.task_id).is_some() {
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
    let most = places.capacity.count;
    let mine = small_of(connection, [agent.task_id.as_str()])?;
    let (busy, here) = (taken.beside_agents() as i64, taken.at.len() as i64);
    // Every place of the number taken, only a small task's lead has room, in the quick lane beyond it.
    let (beyond, room) = (busy >= most, up_to(most, agent, &mine));
    if beyond && busy >= room {
        return Ok(false);
    }
    // No agent at work, it has a place, though what was left running fills every one it may have: those are lent to it.
    let filled = busy == 0 && here >= room;
    // This stands after all else of its rank, unless the person put it somewhere in Up next: then it stands there. What
    // waits on an agent at work, or is on its way, takes no place, nor what its kind's limit holds back.
    let project = "SELECT project_id FROM tasks WHERE id = ?1";
    let project = first(connection, project, [&agent.task_id], |row| row.get(0))?;
    let mut all = ground.waiting;
    all.push(Waiter {
        waits: Waits::Turn,
        id: String::new(),
        project_id: project.unwrap_or_default(),
        agent: agent.clone(),
        order: asked,
        how: None,
        settles: false,
        since: LAST.to_owned(),
        session_id: None,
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
        other != agent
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
    taken.lend(kept, &agent.task_id, filled);
    Ok(true)
}

pub(super) fn task_of(one: &Ranked) -> &str {
    &one.waiter.agent.task_id
}
