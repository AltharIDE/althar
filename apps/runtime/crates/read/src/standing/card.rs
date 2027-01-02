//! A task's card (`standingFor`, packages/runtime/src/read/queries/standing.ts): where the task stands, worked out from its
//! plan, its run, the calls waiting and what git says of its work.
//!
//! No session runs here: an agent is on a task only as far as the store has one on its way.

use althar_rt_store::ReadError;
use althar_rt_store::external_waits::external_wait_of;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::replied::replied_at;
use rusqlite::Connection;
use serde_json::{Map, Value, json};

use super::BETWEEN_AGENTS;
use super::branches::{ahead_of_open, first_hold, unshipped};
use super::checks::{appearing, fixing, hands_of, ran_too_long};
use super::conflict::{self, Conflict};
use super::errand_words::{carries_merge, errand_card_lines};
use super::errands::{Of, kept_steps};
use super::facts::Facts;
use super::line::{Places, place_of, queued};
use super::links::{Links, links, said, state_of};
use super::on_it::{OnIt, last_turn};
use super::parts;
use super::reviews;
use super::runs::{before_start, reviewer_change};
use super::stands::Stands;
use super::stops::{Stopped, stopped};
use super::task::{Task, task};
use super::team::leads;
use super::trees::{Wants, on_git};
use super::unshipped::Unshipped;
use crate::json::{parse, text, text_or_none};
use crate::merge_needs::{Change, by_itself, check_failures, is_mergeable};
use crate::presets;

/// How long what the person asked of a lead is under way with no turn that takes it.
pub(super) const ASKED: i64 = 10 * 60_000;

pub(super) fn put(card: &mut Map<String, Value>, key: &str, value: impl Into<Value>) {
    card.insert(key.to_owned(), value.into());
}

/// A key said only where there is something to say.
fn put_some<T: Into<Value>>(card: &mut Map<String, Value>, key: &str, value: Option<T>) {
    if let Some(value) = value {
        put(card, key, value);
    }
}

/// A key said only where it is so.
pub(super) fn put_true(card: &mut Map<String, Value>, key: &str, is: bool) {
    put_some(card, key, is.then_some(true));
}

/// What waits on a task's branch for Ship: whether it is held at all, and, where git was asked, since its first hold and how
/// many commits, those ahead of its open pull requests and those in none yet (`after`, where it has had one).
fn held(
    facts: &Facts<'_>,
    task_id: &str,
    after: Option<usize>,
) -> Result<(bool, Option<Value>), ReadError> {
    let Some(since) = first_hold(facts, task_id)? else {
        return Ok((false, None));
    };
    if !facts.details {
        return Ok((true, None));
    }
    let after = match after {
        Some(after) => after,
        None => unshipped(facts, task_id)?.commits,
    };
    let commits = ahead_of_open(facts, task_id)? + after as u64;
    // Held with nothing left to send, as where the person pushed it by hand, it waits on nothing.
    let held = (commits > 0).then(|| json!({ "since": since, "commits": commits }));
    Ok((commits > 0, held))
}

/// Whether the coordinator's turn that made a task covers its making: over or still open, and still open.
fn made_in(connection: &Connection, task: &Task) -> Result<(bool, bool), ReadError> {
    let found = first(
        connection,
        "SELECT
          EXISTS (SELECT 1 FROM turn_deliveries d
            WHERE d.thread_id = h.id AND d.requested_at <= ?2 AND coalesce(d.ended_at, '9999') >= ?2) AS madeInTurn,
          EXISTS (SELECT 1 FROM turn_deliveries d
            WHERE d.thread_id = h.id AND d.requested_at <= ?2 AND d.ended_at IS NULL) AS madeInOpenTurn
        FROM threads h WHERE h.project_id = ?1 AND h.kind = 'coordinator' LIMIT 1",
        (&task.project_id, &task.created_at),
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    Ok(found.unwrap_or_default())
}

/// Since when the person's Fix it, on a review after a merge, waits for a turn that takes it.
pub(super) fn fix_asked(connection: &Connection, task: &Task) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT r.updated_at FROM merge_reviews r WHERE r.task_id = ?1 AND r.state = 'fixing'
            AND NOT EXISTS (SELECT 1 FROM turn_deliveries d WHERE d.thread_id = ?2
              AND d.ended_at IS NOT NULL AND d.ended_at >= r.updated_at)
            ORDER BY r.updated_at DESC LIMIT 1",
        (&task.id, &task.thread_id),
        |row| row.get(0),
    )
}

/// Its last agent gone a moment ago, no turn of its cut short: the next is on its way.
fn between(facts: &Facts<'_>, task: &Task, at_work: bool) -> Result<bool, ReadError> {
    let runs = matches!(task.run_state.as_deref(), None | Some("running"));
    if at_work || !runs || !facts.is_within(task.last_ended.as_deref(), BETWEEN_AGENTS) {
        return Ok(false);
    }
    Ok(last_turn(facts.connection, task)?.as_deref() != Some("interrupted"))
}

/// How many changes it holds, and, where they have names of their own, how each stands by its latest pull request.
fn marks(
    connection: &Connection,
    task_id: &str,
    links: &Links,
) -> Result<(usize, Vec<Value>), ReadError> {
    let named: Vec<(String, Option<String>, String)> = rows(
        connection,
        "SELECT id, name, branch FROM folders WHERE task_id = ?1 AND access = 'write' AND reviewing IS NULL
          AND state NOT IN ('failed', 'preparing') ORDER BY created_at, rowid",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let name = |name: &Option<String>| name.clone().unwrap_or_default();
    let several = named
        .iter()
        .any(|(_, own, _)| name(own) != name(&named[0].1));
    if !several {
        return Ok((named.len(), Vec::new()));
    }
    let marks = named.iter().map(|(id, name, branch)| {
        let of = |change: &&Change| {
            change.get("change").and_then(|of| text_or_none(of, "id")) == Some(id)
        };
        let stands = links
            .changes
            .iter()
            .rev()
            .find(of)
            .map_or("unshipped", |pull| {
                let running = |checks: &Value| text(checks, "outcome") == "running";
                match state_of(pull) {
                    "merged" => "merged",
                    "closed" => "closed",
                    _ if check_failures(pull).outcome == "failed" => "failing",
                    _ if pull.get("draft") == Some(&Value::Bool(true)) => "draft",
                    _ if pull.get("checks").is_some_and(running) => "checking",
                    _ => "ready",
                }
            });
        json!({ "name": name.as_ref().unwrap_or(branch), "stands": stands })
    });
    Ok((named.len(), marks.collect()))
}

/// What its pull request goes on to by itself, before anything is the person's: not checks that ran too long, or that
/// Althar gave up on or can't read (ADR-041).
fn going(
    facts: &Facts<'_>,
    task: &Task,
    shown: Option<&Change>,
    failures_go: bool,
) -> Result<Option<&'static str>, ReadError> {
    if !task.run_is("succeeded") {
        return Ok(None);
    }
    let head = shown
        .and_then(|shown| shown.get("head"))
        .and_then(Value::as_str);
    let checks = shown
        .and_then(|shown| shown.get("checks"))
        .unwrap_or(&Value::Null);
    let none_yet = checks.is_null() || text(checks, "outcome") == "none";
    let appears = match (shown, head) {
        (Some(shown), Some(head)) if none_yet => {
            appearing(facts, &task.id, said(shown, "url"), head)?
        }
        _ => false,
    };
    let going = by_itself(shown, failures_go, appears);
    if going == Some("checks_running") && ran_too_long(facts, &task.id, head)? {
        return Ok(None);
    }
    Ok(going)
}

/// How a task another waits for stands, from its card (`blockerStands`).
fn blocker_stands(card: &Map<String, Value>) -> &'static str {
    let open = (card.get("change")).is_some_and(|change| text(change, "state") == "open");
    match said(card, "phase") {
        "running" if open => "review",
        "running" => "working",
        "waiting" | "stopped" => "stuck",
        "ready" | "kept" => "review",
        "settled" => "merged",
        _ => "planned",
    }
}

/// A task's card, none where there is no such task. `shallow` leaves out what it waits for in turn, as a task that waits
/// for it reads it.
pub fn card(
    facts: &Facts<'_>,
    places: &Places,
    task_id: &str,
    shallow: bool,
) -> Result<Option<Map<String, Value>>, ReadError> {
    card_with(facts, places, task_id, &links(facts, task_id)?, shallow)
}

/// The same, with its links, where whoever asks read them already.
pub fn card_with(
    facts: &Facts<'_>,
    places: &Places,
    task_id: &str,
    links: &Links,
    shallow: bool,
) -> Result<Option<Map<String, Value>>, ReadError> {
    let connection = facts.connection;
    let Some(task) = task(connection, &facts.instance.device_id, task_id)? else {
        return Ok(None);
    };
    let settled = task.is("done") || task.is("abandoned");
    let shown = links.shown().map(|at| &links.changes[at]);
    let pulls: i64 = first(
        connection,
        "SELECT count(*) FROM external_links WHERE task_id = ?1 AND kind = 'change'",
        [task_id],
        |row| row.get(0),
    )?
    .unwrap_or(0);
    // Commits after its last pull request merged or closed, in none yet: something for the person to ship (ADR-034).
    let after = if facts.details && pulls > 0 && !task.is("abandoned") {
        unshipped(facts, task_id)?
    } else {
        Unshipped::default()
    };
    let (held_waits, held) = held(facts, task_id, (pulls > 0).then_some(after.commits))?;
    let report: Option<(Value, i64)> = first(
        connection,
        "SELECT content, sequence FROM thread_items WHERE thread_id = ?1 AND kind = 'step_result'
          AND step IN ('implement', 'settle') ORDER BY sequence DESC LIMIT 1",
        [&task.thread_id],
        |row| Ok((parse(&row.get::<_, String>(0)?), row.get(1)?)),
    )?;
    let conflict = conflict::standing(facts, task_id)?;
    let hands = if task.run_is("succeeded") {
        hands_of(facts, task_id)?
    } else {
        Default::default()
    };
    let fixing = if task.is("open") {
        Some(fixing(facts, task_id)?)
    } else {
        None
    };
    let on = OnIt::read(places, &task);
    let busy = on.is_busy();
    let usage_waits = on.usage_waits();
    let waits_for_place = task.held_for("machine_busy")
        || task.round_waits > 0
        || task.answers_wait > 0
        || task.turn_waits > 0;
    let (queue, place) = if waits_for_place && !task.is("abandoned") {
        let queue = queued(connection, places, task_id)?;
        let place = match queue {
            Some(_) => place_of(connection, places, &task.project_id, task_id)?,
            None => None,
        };
        (queue, place)
    } else {
        (None, None)
    };
    let waits_for_checkout = if task.held_for("checkout") {
        let kept = task.held.as_deref().map_or(Value::Null, parse);
        kept.get("waits").filter(|waits| !waits.is_null()).cloned()
    } else {
        None
    };
    // Held for a usage limit or the connection, or for its checkout, it goes on by itself: up next too.
    let paused = !waits_for_place
        && !busy
        && (task.held_for("usage_limit")
            || task.held_for("agent_unavailable")
            || waits_for_checkout.is_some()
            || usage_waits.is_some());
    let after_merge = reviews::after_merge(connection, task_id)?;
    let reviewing = reviews::brief(connection, task_id)?;
    let errands = kept_steps(connection, Of::Task(task_id))?;
    let failures_go = fixing.as_ref().is_some_and(|fixing| fixing.failures_go);
    // Drafted, and before its plan: no run, no turn, never an agent. While the turn that made it runs its plan is on its way.
    let (made_in_turn, made_in_open_turn) = made_in(connection, &task)?;
    let unplanned = task.is("draft") && task.plan_state.is_none() && task.run_state.is_none();
    let drafting = unplanned
        && task.turns == 0
        && task.first_session.is_none()
        && facts.is_within(Some(&task.created_at), super::DRAFTING_MS)
        && (made_in_open_turn || !made_in_turn);
    // Its lead's next turn waits for it: not while its lead is in a turn, which a setup begun meanwhile doesn't stop.
    let setting_up = task.setting_up.is_some() && !on.is_lead_in_turn();
    let stands = Stands {
        busy,
        queued: waits_for_place,
        on_it: on.is_on_it(connection, &task, waits_for_place)?,
        asked: on.is_asked(facts, &task)?,
        opening: places.opens_next(task_id),
        drafting,
        made_in_open_turn,
        setting_up,
        unstarted: task.turns == 0 && (task.accepted() || task.run_is("running")),
        between: between(facts, &task, busy || waits_for_place || on.lead.is_some())?,
        draft_waits: !reviewing.is_null() && reviews::draft_waits(connection, task_id)?,
        held_waits,
        unshipped: (after.commits > 0).then_some(after),
        replied: replied_at(connection, task_id)?,
        seeing: hands.seeing,
        checks_run: (hands.seeing && hands.running)
            || fixing.as_ref().is_some_and(|fixing| fixing.running),
        fixing,
        conflict,
        goes: going(facts, &task, shown, failures_go)?,
        carried: carries_merge(&errands, shown),
    };
    let found = after_merge
        .as_ref()
        .is_some_and(|review| text(review, "state") == "found");
    let ready = stands.phase(&task, &reviewing, found);
    // Finished and kept for later by the person: out of Needs you as it is. Not while a pull request of its own is open.
    let open = links
        .changes
        .iter()
        .any(|change| state_of(change) == "open");
    let kept = ready == "ready" && task.kept_at.is_some() && !open;
    let phase = if kept { "kept" } else { ready };

    let mut card = Map::new();
    put(&mut card, "taskId", task_id);
    // Nothing the card's word, chip or checks say already.
    let lines = errand_card_lines(&errands, shown, phase == "ready");
    put(&mut card, "errands", lines);
    put(&mut card, "threadId", task.thread_id.as_str());
    put(&mut card, "title", task.title.as_str());
    put(&mut card, "slug", task.slug.as_str());
    put(&mut card, "phase", phase);
    if phase == "stopped" {
        let stopped = stopped(
            facts,
            &Stopped {
                task_id,
                thread_id: &task.thread_id,
                parent_id: task.parent_id.as_deref(),
                run_state: task.run_state.as_deref(),
                run_at: task.run_at.as_deref(),
                first_session: task.first_session.as_deref(),
                created_at: &task.created_at,
            },
        )?;
        put(&mut card, "stopped", stopped);
        put_true(&mut card, "mergeable", is_mergeable(shown));
    }
    let setting_up = task
        .setting_up
        .filter(|_| setting_up)
        .map(|kept| if kept == 1 { "kept" } else { "install" });
    put_some(&mut card, "settingUp", setting_up);
    // What it makes: its plan and its pull requests say so, whatever it wrote; for a review, git does too.
    let reads = !reviewing.is_null() && links.changes.is_empty();
    let made = reads && facts.details && {
        let said = on_git(
            facts,
            task_id,
            Wants {
                changed: true,
                ..Wants::default()
            },
        )?;
        said.commits > 0 || !said.files.is_empty()
    };
    let ends_in_change = ["draft", "ready", "none"].contains(&task.said("end"));
    let kind = if reads && !made {
        "review"
    } else if task.says("here") && links.changes.is_empty() && !ends_in_change {
        "plain"
    } else {
        "change"
    };
    put(&mut card, "kind", kind);
    // Started by another task's lead: that task, which the card names.
    if let (Some(parent), Some([slug, title, thread])) = (&task.parent_id, &task.parent) {
        let by = json!({ "taskId": parent, "slug": slug, "title": title, "threadId": thread });
        put(&mut card, "startedBy", by);
    }
    put_some(
        &mut card,
        "workerId",
        task.worker().filter(|_| task.accepted()),
    );
    let handed = match kind {
        "plain" => parts::handed(connection, &task, report.as_ref().map(|(report, _)| report))?,
        _ => Value::Null,
    };
    put(&mut card, "handed", handed);
    put(&mut card, "reviewing", reviewing);
    let planned = parts::planned(&task.parameters);
    if task.accepted() && task.is("open") {
        put(
            &mut card,
            "reviewerChange",
            reviewer_change(connection, task_id)?,
        );
        if !task.says("reads") {
            let offer = reviews::offer(connection, task_id, &planned, shown.map(state_of))?;
            put_some(&mut card, "reviewOffer", offer);
        }
    }

    // How hard its lead thinks: what its session is on, once started; until then the plan's, while its lead is the plan's.
    let implement = planned.iter().find(|step| text(step, "key") == "implement");
    let changed = Some(task.said("leadChanged")).filter(|changed| !changed.is_empty());
    let team = match implement.filter(|_| task.accepted()) {
        Some(implement) => Some(leads(
            connection,
            &task.thread_id,
            implement,
            changed.or(task.proposed_at.as_deref()),
            on.lead,
        )?),
        None => None,
    };
    let steps = (planned.iter())
        .map(|step| match &team {
            Some(team) if text(step, "key") == "implement" => team.next.clone(),
            _ => step.clone(),
        })
        .collect();
    let before = before_start(connection, task_id)?;
    let plan = parts::plan(facts, &task, &planned, steps, before.waits)?;
    put(&mut card, "plan", plan);
    put(&mut card, "issue", links.issue.clone());
    if links.issues.len() > 1 {
        put(&mut card, "fromIssues", links.issues.clone());
    }
    put(
        &mut card,
        "change",
        shown.cloned().map_or(Value::Null, Value::Object),
    );
    let earlier = (0..links.changes.len())
        .rev()
        .filter(|at| Some(*at) != links.shown());
    let earlier: Vec<Value> = earlier
        .map(|at| Value::Object(links.changes[at].clone()))
        .collect();
    put(&mut card, "earlier", earlier);
    let unshipped = stands
        .unshipped
        .map(|after| json!({ "commits": after.commits, "add": after.add, "del": after.del }));
    put(&mut card, "unshipped", unshipped.unwrap_or_default());
    put_some(&mut card, "held", held);
    put_some(&mut card, "replied", stands.replied.as_deref());
    put_some(&mut card, "afterMerge", after_merge);
    let (count, marks) = marks(connection, task_id, links)?;
    if count > 1 {
        put(&mut card, "changeCount", count);
        put(&mut card, "changeMarks", marks);
    }
    let summary = report.as_ref().map(|(report, _)| text(report, "summary"));
    put_true(&mut card, "scratch", task.scratch);
    if task.artifact_chat {
        put(
            &mut card,
            "artifact",
            json!({ "canvasId": task.artifact_canvas_id }),
        );
    }
    if task.issue_drafts + task.issue_changes > 0 {
        let issues = json!({ "drafts": task.issue_drafts, "changes": task.issue_changes });
        put(&mut card, "issues", issues);
    }
    if task.scratch {
        let report = report
            .as_ref()
            .map(|(report, at)| (text(report, "summary"), *at));
        let aside = parts::aside(connection, &task, report)?;
        put_some(&mut card, "latest", aside.latest);
        put_true(&mut card, "unsaid", aside.unsaid);
        put_some(&mut card, "answer", aside.answer);
    }
    put(&mut card, "step", stands.step(&task, phase, shown));
    let ship_at = task
        .ship_at
        .as_deref()
        .filter(|at| ["ready", "merge"].contains(at));
    let publishes = task.step.as_deref() == Some("publish");
    put_some(&mut card, "shipAt", ship_at.filter(|_| publishes));
    let follow_up = (task.run_is("running") && task.run_plan.is_none()) || stands.asked;
    put(&mut card, "followUp", follow_up);
    put(
        &mut card,
        "summary",
        summary.filter(|summary| !summary.is_empty()),
    );

    let current = team.as_ref().and_then(|team| team.current.as_ref());
    let of_plan = |key: &str| implement.and_then(|step| text_or_none(step, key));
    let agent = of_plan("agentId").filter(|agent| !agent.is_empty());
    let (lead, model, effort) = match current {
        Some(current) => (
            text_or_none(current, "agentId"),
            text_or_none(current, "model"),
            text_or_none(current, "effort"),
        ),
        None => {
            let own = task.lead.as_deref();
            let on_plan = own.is_none()
                || (own == of_plan("agentId") && task.lead_model.as_deref() == of_plan("model"));
            let model = if own.is_none() {
                of_plan("model")
            } else {
                task.lead_model.as_deref()
            };
            let effort = task.lead_effort.as_deref();
            (
                own.or(agent),
                model,
                effort.or(of_plan("effort").filter(|_| on_plan)),
            )
        }
    };
    put(&mut card, "lead", lead);
    put(&mut card, "leadModel", model);
    put(&mut card, "leadEffort", effort);
    put(&mut card, "branch", task.branch.as_deref());
    let started = task.attempt_at.as_deref().or(task.run_at.as_deref());
    put(
        &mut card,
        "startedAt",
        started.or(task.first_session.as_deref()),
    );
    put_true(&mut card, "local", task.local > 0);
    let checkout = waits_for_checkout.is_some();
    put_some(&mut card, "waitsForCheckout", waits_for_checkout);
    put_some(&mut card, "toward", task.toward.as_deref());
    let waits = match task.held_for("usage_limit") {
        true => parts::waits(task.held.as_deref()),
        false => usage_waits.unwrap_or_default(),
    };
    put(&mut card, "waits", waits);
    if task.held_for("agent_unavailable") {
        put(
            &mut card,
            "reconnects",
            parts::reconnects(task.held.as_deref()),
        );
    }
    let external = external_wait_of(task.held.as_deref()).filter(|_| task.held_for("external"));
    if let Some(wait) = external {
        let said = json!({
            "reason": wait.reason,
            "deadline": wait.deadline.to_string(),
            "lastCheck": wait.last_check.map(|at| at.to_string()),
            "nextCheck": wait.next_check.to_string(),
            "error": wait.error,
        });
        put(&mut card, "externalWait", said);
    }
    if !shallow {
        // What it waits for, before it starts, and what waits for it.
        if task.run_state.is_none() && !settled {
            let blockers = parts::blockers(connection, task_id, |blocker| {
                let card = self::card(facts, places, blocker, true).ok().flatten();
                card.as_ref().map_or("planned", blocker_stands)
            })?;
            put_some(
                &mut card,
                "waitsFor",
                Some(blockers).filter(|all| !all.is_empty()),
            );
        }
        let waiters = parts::waiters(connection, task_id)?;
        put_some(
            &mut card,
            "waitedBy",
            Some(waiters).filter(|all| !all.is_empty()),
        );
    }
    put(&mut card, "queued", queue.unwrap_or_default());
    // Its plan's first step waits for a place, or Local for its checkout, nothing of it begun: its plan can still change,
    // and it can be held, out of the line.
    let first_waits = waits_for_place || checkout;
    put_true(&mut card, "planWaits", first_waits && before.waits);
    put_true(&mut card, "holdable", first_waits && before.holdable);
    let turn_waits = task.turn_waits > 0 && !busy && !task.is("abandoned");
    put_true(&mut card, "turnWaits", turn_waits);
    match place {
        None => put_true(&mut card, "continues", paused),
        Some(place) => {
            put(
                &mut card,
                if place.continues {
                    "continues"
                } else {
                    "inLine"
                },
                true,
            );
            put(&mut card, "place", place.place);
            put_true(&mut card, "reordered", place.reordered && !place.continues);
        }
    }
    let is_ready = phase == "ready";
    put_some(
        &mut card,
        "handedBack",
        stands.handed_back().filter(|_| is_ready),
    );
    let back = stands
        .fixing
        .as_ref()
        .and_then(|fixing| fixing.why.as_deref());
    put_some(&mut card, "checksBack", back.filter(|_| is_ready));
    if let Some(Conflict::Unsent(why)) = &stands.conflict {
        put(&mut card, "conflictUnsent", why.as_str());
    }
    if let Some(Conflict::Unchecked(why)) = &stands.conflict {
        put(&mut card, "conflictUnchecked", why.as_str());
    }
    // Its lead's work on its worker that couldn't come back, and why, beside Try again: nothing of it ships or merges until it does.
    // Its worker away, nothing to try: it comes back by itself once it's back, and its card says so.
    let on_worker = task.accepted() && task.is("open") && task.worker().is_some();
    if let Some(not_back) = facts.not_back.of(task_id).filter(|_| on_worker) {
        put(&mut card, "notInWorkspace", not_back.on_card());
        if not_back.is_away() {
            let since = facts.not_back.away_since(task_id).unwrap_or_default();
            put(&mut card, "notInWorkspaceAwaySince", since);
        }
    }
    put_some(&mut card, "keptAt", task.kept_at.as_deref());
    put_true(&mut card, "discarded", task.is("abandoned"));
    // Drafted, and its plan didn't come: the person's, to plan or discard, not to resume.
    let no_plan = phase == "stopped" || (phase == "drafting" && !stands.made_in_open_turn);
    put_true(&mut card, "unplanned", no_plan && unplanned);
    put(
        &mut card,
        "automation",
        parts::automation(connection, task_id)?,
    );
    let offer = presets::offer_on(connection, task_id)?;
    put_some(
        &mut card,
        "presetOffer",
        offer.map(|offer| parse(&offer.text())),
    );
    Ok(Some(card))
}
