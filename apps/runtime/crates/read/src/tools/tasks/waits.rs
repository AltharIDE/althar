//! What a task waits for before it goes on, as `read_task` says it to an agent: a place among the agents at work, in Up next
//! (packages/runtime/src/coordinator/upNextWords.ts, DEV-323), and the person's checkout, for one that works Local
//! (checkoutWaits.ts, ADR-091). A task that waits says nothing on its own, so the coordinator, seeing none of it, started
//! another for the same work, which waited on the same thing (DEV-322).

use std::collections::{HashMap, HashSet};

use althar_rt_store::ReadError;
use althar_rt_store::live::LeftShown;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::{CheckoutAsk, CheckoutAskHoldup, PlacesWhy};
use serde_json::Value;

use crate::json::{decoded, parse, text, text_or_none};
use crate::standing::line::at_work::{Holder, Reason};
use crate::standing::line::on_workers::{Load, enrolled_name, loads};
use crate::standing::line::{place_of, places, queue};
use crate::{Connection, Reading};

/// How many of a checkout's changed files are named, before the rest are counted.
const NAMED: usize = 5;
/// How many files in the way of a switch are.
const IN_THE_WAY: usize = 3;

/// A list as a sentence says it: a, b and c.
fn listed(parts: &[String]) -> String {
    match parts.split_last() {
        Some((last, before)) if !before.is_empty() => format!("{} and {last}", before.join(", ")),
        _ => parts.concat(),
    }
}

/// A task that waits in Up next, with what there is of places.
struct UpNext {
    /// Where it stands in its project's order, from 0; none where it isn't in it.
    nth: Option<usize>,
    offline: bool,
    /// How many may work at a time for now, of the person's number.
    at_once: i64,
    configured: i64,
    /// Why it is held back for now, where it would have a place by the person's number.
    held: Option<PlacesWhy>,
    /// Who holds the places, each in words.
    who: Vec<String>,
    /// The other automations' runs at work, where it is an automation's.
    automations: Vec<String>,
    worker: Option<ForWorker>,
}

/// The worker a task waits for, and how busy it is.
struct ForWorker {
    name: String,
    load: Option<Load>,
    /// Of an older release, whose folder it holds, by name, where that isn't this task's: none within where it says none.
    holds: Option<Option<String>>,
}

impl ForWorker {
    fn words(&self, place: &str, who: &[String]) -> String {
        let (name, load) = (&self.name, self.load.as_ref());
        if load.is_some_and(|load| load.is_updating) {
            return format!(
                "{place}, waiting for {name}, which is updating. It starts there once {name} is back."
            );
        }
        let there = load.map_or(0, |load| load.running.len());
        let is_older = load.is_some_and(|load| !load.is_side_by_side);
        if let Some(holds) = self.holds.as_ref().filter(|_| is_older && there == 0) {
            let why = match holds {
                None => "it says it is busy, though with none of this workspace's tasks".to_owned(),
                Some(task) => {
                    format!("it still holds {task}'s folder, until that task's run ends")
                }
            };
            return format!(
                "{place}, waiting for {name}, an older release that runs one task at a time: {why}. It starts there once {name} lets it go."
            );
        }
        let at_once = load.map_or(1, |load| load.at_once.count);
        let are = if there == 1 { "is" } else { "are" };
        let who = match who.is_empty() {
            true => String::new(),
            false => format!(": {}", listed(who)),
        };
        format!(
            "{place}, waiting for {name}: {there} of the {at_once} it runs at once {are} at work there{who}. It starts there once {name} has room."
        )
    }
}

/// Who holds the places: each agent at work, then each task that keeps one only by what it left running, with what.
fn who_of(
    holders: &[&Holder],
    named: &HashMap<String, String>,
    left: impl Fn(&str) -> Vec<LeftShown>,
) -> Vec<String> {
    let (kept, at_work): (Vec<&Holder>, Vec<&Holder>) =
        holders.iter().partition(|holder| holder.is_kept());
    let name = |holder: &Holder| {
        let task_id = &holder.agent.task_id;
        named.get(task_id).unwrap_or(task_id).clone()
    };
    let at_work = at_work.into_iter().map(|holder| {
        let role = match (&holder.agent.helper, holder.agent.review) {
            (Some(_), _) => "helper",
            (None, true) => "reviewer",
            (None, false) => "lead",
        };
        let does = match holder.reason {
            Reason::Turn => "in a turn",
            _ => "starting",
        };
        format!("{}'s {role} is {does}", name(holder))
    });
    let kept = kept.into_iter().map(|holder| {
        let left = holder.thread_id.as_deref().map(&left).unwrap_or_default();
        let left: Vec<String> = (left.into_iter().filter(|one| one.ended.is_none()))
            .map(|one| one.name.unwrap_or(one.label))
            .collect();
        let what = match left.is_empty() {
            true => String::new(),
            false => format!(" ({})", left.join(", ")),
        };
        format!(
            "{} keeps a place only by what it left running{what}",
            name(holder)
        )
    });
    at_work.chain(kept).collect()
}

impl UpNext {
    fn words(&self) -> String {
        let place = match self.nth {
            None => "It waits in Up next".to_owned(),
            Some(0) => "It is first in Up next".to_owned(),
            Some(nth) => format!("It is number {} in Up next", nth + 1),
        };
        if let Some(worker) = &self.worker {
            return worker.words(&place, &self.who);
        }
        if self.offline {
            return format!("{place}, waiting for this computer to be back online.");
        }
        if self.held.is_none() && !self.automations.is_empty() {
            let who = listed(&self.automations);
            return format!(
                "{place}, waiting for another automation's run, as automations' runs work one at a time: {who}. It starts by itself once that is done."
            );
        }
        let (at_once, configured) = (self.at_once, self.configured);
        let time = if at_once < configured {
            format!("this computer lets {at_once} of the person's {configured} at a time for now")
        } else {
            format!("this computer runs {at_once} at a time")
        };
        let who = match self.who.is_empty() {
            true => String::new(),
            false => format!(" {}.", listed(&self.who)),
        };
        match self.held {
            Some(why) => {
                let frees = match why {
                    PlacesWhy::Memory => "memory",
                    PlacesWhy::Cpu => "the CPU",
                };
                format!(
                    "{place}, held back until {frees} frees up: {time}.{who} It starts as that frees up; start_anyway starts it now."
                )
            }
            None => format!(
                "{place}, waiting for a free agent: {time}.{who} It starts by itself as one of them is done."
            ),
        }
    }
}

/// Where a task waits in Up next for a place, and what holds it: how many this computer lets work at a time, of the person's
/// number, and whether memory or the CPU holds it back; with the agents at work, a task that keeps a place only by what it
/// left running named apart, with what that is; and what starts it. Empty where nothing of it waits, or an agent of it is
/// at work, where what else of it waits goes on beside that.
pub fn up_next_words(
    connection: &Connection,
    reading: &Reading,
    project_id: &str,
    task_id: &str,
) -> Result<String, ReadError> {
    let minds = reading.minding.now();
    let places = places(connection, reading.config.machine, &reading.minding)?;
    let waiters = queue::waiters(connection, minds, Some(project_id))?;
    let waits = waiters.iter().any(|one| one.agent.task_id == task_id);
    if !waits || places.working().contains(task_id) {
        return Ok(String::new());
    }
    let automated: Vec<String> = rows(
        connection,
        "SELECT DISTINCT task_id FROM automation_occurrences WHERE task_id IS NOT NULL AND state = 'running'",
        [],
        |row| row.get(0),
    )?;
    let automated: HashSet<String> = automated.into_iter().collect();
    let worker = minds.waits_for_worker(task_id);
    let load = match &worker {
        Some(worker) => loads(connection, &reading.minding, &places.holders)?.remove(worker),
        None => None,
    };
    let holders: Vec<&Holder> = places.holders.iter().collect();
    // An automation's run waits for the others' at work, which take one place at a time.
    let others = |holder: &&Holder| {
        holder.agent.task_id != task_id && automated.contains(&holder.agent.task_id)
    };
    let automations: Vec<&Holder> = match automated.contains(task_id) {
        true => holders.iter().copied().filter(others).collect(),
        false => Vec::new(),
    };
    let mut named = HashMap::new();
    let holds = load.as_ref().and_then(|load| load.holds.clone());
    let held = holds.iter().flatten();
    for id in (holders.iter())
        .map(|holder| &holder.agent.task_id)
        .chain(held)
    {
        let slug = "SELECT slug FROM tasks WHERE id = ?1";
        if let Some(slug) = first(connection, slug, [id], |row| row.get(0))? {
            named.insert(id.clone(), slug);
        }
    }
    let sessions = minds.sessions();
    let left = |thread_id: &str| {
        let on = sessions.iter().find(|one| one.thread_id == thread_id);
        on.map_or_else(Vec::new, |on| on.left.clone())
    };
    let place = place_of(connection, &places, project_id, task_id)?;
    let theirs = holders.iter().copied();
    let theirs: Vec<&Holder> = theirs.filter(|one| one.worker_id == worker).collect();
    let name = |task: &String| named.get(task).unwrap_or(task).clone();
    let is_other = |holds: &Option<String>| holds.as_deref() != Some(task_id);
    let worker = worker.map(|worker| ForWorker {
        name: enrolled_name(reading.minding.workers(), &worker),
        holds: (holds.filter(is_other)).map(|holds| holds.as_ref().map(name)),
        load,
    });
    let waiting = UpNext {
        nth: place.map(|place| place.place - 1),
        offline: !places.online,
        at_once: places.capacity.count,
        configured: places.configured,
        held: minds.held_back(task_id),
        who: who_of(&theirs, &named, left),
        automations: who_of(&automations, &named, left),
        worker,
    };
    Ok(waiting.words())
}

/// A step of git's, as it is said: `git am` by its name, and one Althar can't name, plainly.
fn step_of(midway: &str) -> &str {
    match midway {
        "unknown" => "step of git's",
        "am" => "git am",
        step => step,
    }
}

/// Files in a sentence: the first three, and how many more.
fn files_listed(files: &[String]) -> String {
    let shown = &files[..files.len().min(IN_THE_WAY)];
    match files.len() - shown.len() {
        0 => listed(shown),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

/// What a Local task waits for of its checkout before it starts, in a few sentences: the person's answer, as its card asks
/// it, or the checkout itself: taken by another task, waiting for the person's commit or for the step of git's they are in
/// the middle of, or for files git doesn't track there that it won't switch over. Empty where it waits for nothing of it.
pub fn checkout_wait_words(connection: &Connection, task_id: &str) -> Result<String, ReadError> {
    let call: Option<String> = first(
        connection,
        "SELECT payload FROM attention_requests WHERE task_id = ?1 AND kind = 'checkout' AND state = 'open'
      ORDER BY created_at DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let asked: Option<CheckoutAsk> = call.and_then(|call| decoded(Some(&parse(&call))));
    if let Some(asked) = asked {
        return Ok(asked_words(&asked));
    }
    let held: Option<Option<String>> = first(
        connection,
        "SELECT a.output FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
      JOIN runs r ON r.id = e.run_id
      WHERE r.task_id = ?1 AND r.state = 'running' AND a.state = 'held' AND a.hold_reason = 'checkout' LIMIT 1",
        [task_id],
        |row| row.get(0),
    )?;
    let held = held.flatten().map_or(Value::Null, |held| parse(&held));
    Ok(held.get("waits").map(held_words).unwrap_or_default())
}

/// What a step held for its checkout says it waits for (`CheckoutWait`).
fn held_words(waits: &Value) -> String {
    let repository = text(waits, "repository");
    match text(waits, "why") {
        "taken" => {
            let by = waits.get("by").map(|by| text(by, "title"));
            let by = by.unwrap_or_default();
            return format!(
                "It hasn't started: it works Local, and waits for {by}, which works in the person's checkout now. It starts by itself once that is settled."
            );
        }
        "changes" => {}
        _ => return String::new(),
    }
    let overwrites = waits.get("overwrites").and_then(Value::as_array);
    let overwrites: Vec<String> = (overwrites.into_iter().flatten())
        .filter_map(|file| file.as_str().map(str::to_owned))
        .collect();
    if !overwrites.is_empty() {
        let files = files_listed(&overwrites);
        let are = match overwrites.len() {
            1 => "it is",
            _ => "they are",
        };
        return format!(
            "It hasn't started: git won't switch {repository}'s checkout to the task's branch over {files}, which git doesn't track there and the branch has. It starts by itself once {are} moved or removed."
        );
    }
    let until = match text_or_none(waits, "midway") {
        Some(midway) => format!(
            "the {} in {repository}'s checkout is finished",
            step_of(midway)
        ),
        None => format!("the changes in {repository}'s checkout are committed"),
    };
    format!(
        "It hasn't started: it waits, as the person chose, until {until}. It starts by itself then."
    )
}

/// What its card asks the person, and that it waits for their answer.
fn asked_words(ask: &CheckoutAsk) -> String {
    let answer = "It starts once they answer: don't start another task for the same work.";
    let (repository, branch) = (&ask.repository, ask.branch.as_deref());
    if ask.holdup == CheckoutAskHoldup::Branch {
        let branch = branch.unwrap_or("a commit");
        return format!(
            "It hasn't started: {repository}'s checkout is on {branch}, a branch of the person's, and its card asks them whether to switch it to the task's branch, start from theirs, or start in a worktree. {answer}"
        );
    }
    let on = branch.map_or_else(String::new, |branch| format!(" on {branch}"));
    let count = ask.files.len();
    let named = ask.files[..count.min(NAMED)].join(", ");
    let more = if count > NAMED { ", …" } else { "" };
    let s = if count == 1 { "" } else { "s" };
    let files = format!("{count} file{s} git tracks");
    // In the middle of a step of git's, the card asks whether to wait until it's finished, whatever else changed.
    let midway = (ask.midway.as_ref()).map(|midway| match midway.is_known() {
        true => midway.as_str(),
        false => "unknown",
    });
    let midway = midway.or_else(|| ask.files.is_empty().then_some("unknown"));
    let (what, until) = match midway {
        Some(midway) => {
            let changed = match count {
                0 => String::new(),
                _ => format!(", with {files} changed ({named}{more})"),
            };
            let step = step_of(midway);
            let what = format!("is in the middle of a {step}{on}{changed}");
            (what, "it is finished")
        }
        None => {
            let what = format!("has uncommitted changes{on} ({files}: {named}{more})");
            (what, "they are committed")
        }
    };
    format!(
        "It hasn't started: {repository}'s checkout {what}, and its card asks the person whether to wait until {until}, or start in a worktree. {answer}"
    )
}

#[cfg(test)]
mod tests;
