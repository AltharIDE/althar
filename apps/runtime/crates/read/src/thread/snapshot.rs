//! A task's thread as its screen opens on it (`thread`, packages/runtime/src/read/queries/thread.ts): the task's head, the
//! session on it, a page of its items, and beside them its steps' reports and the screenshots they handed.

use althar_rt_place::agents::Agents;
use althar_rt_place::agents::accounts::limits::SameModels;
use althar_rt_sessions::goals::read_goal;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use althar_wire::generated::{
    CoordinatorSnapshotAccepting, LinkedTask, ThreadItem, ThreadSnapshot, ThreadSnapshotProject,
};
use rusqlite::Connection;
use serde_json::{Map, Value, json};
use std::sync::Arc;

use super::course::{Course, course};
use super::gallery::gallery;
use super::head::{Head, beside, head};
use super::held::HeldSessions;
use super::host::{host_for, ship_route};
use super::lines::{lines, merged};
use super::links::links;
use super::page::{Asking, page};
use super::rounds::{Graphed, rounds};
use super::runnables::runnables;
use super::session::{self, NeedsModels};
use super::ship::under_way;
use super::spending::{Paying, SpendingOf, spending};
use super::{call, session::session};
use crate::cards::{Cards, whole};
use crate::items::shown::shown;
use crate::items::{Where, item_rows};
use crate::json::{made, text, text_or_none};
use crate::nulls::with_nulls;
use crate::standing::branches::nothing_built;
use crate::standing::card::card_with;
use crate::standing::facts::Facts;
use crate::standing::line::{place_of, places};
use crate::standing::on_git::OnTrees;
use crate::standing::reviews::brief;
use crate::standing::trees::{Wants, on_git};
use crate::{Queries, Reading, feed, standing};

/// How many of its steps' reports a thread reads beside its page, newest first: far more than a task's rounds have.
const REPORTS: i64 = 200;

/// What a thread is read with, beside the record.
#[derive(Clone)]
pub struct Beside {
    pub paying: Paying,
    /// What tells whether two agents offer the same model.
    pub limits: althar_rt_place::agents::accounts::limits::Limits,
    /// The sessions this runtime holds.
    pub held: Arc<dyn HeldSessions>,
}

/// A thread, and whether what is kept of the screenshots its lead handed is behind them: to be kept again, as a write.
pub struct Opened {
    pub snapshot: ThreadSnapshot,
    pub gallery_behind: bool,
}

/// The thread, a page of it at a time: with where each log stood, as a client watches from it, unless it is a page of what
/// came earlier.
pub async fn thread(
    queries: &Queries,
    lane: Lane,
    beside: &Beside,
    thread_id: String,
    asking: Asking,
) -> Result<Opened, ActError> {
    let mut models: Option<Arc<SameModels>> = None;
    let (mut opened, task_id) = loop {
        let (like, held) = (thread_id.clone(), beside.held.clone());
        let thread_id = thread_id.clone();
        let agents = beside.paying.agents.clone();
        let asked = models.clone();
        let read = queries.read_cards_like(lane, &like, move |connection, reading| {
            let opening = Opening {
                thread_id: &thread_id,
                asking,
                agents: &agents,
                held: &*held,
                models: asked.as_deref(),
            };
            opening.read(connection, reading)
        });
        match read.await? {
            Ok(opened) => break opened,
            Err(NeedsModels) => {
                models = Some(Arc::new(beside.limits.same_models().await?));
            }
        }
    };
    // What it used of each account its agents ran on: a reading that fails leaves it out, never the thread (ADR-084).
    let used = spending(queries, lane, &beside.paying, SpendingOf::Task(task_id)).await;
    let used = used.unwrap_or_else(|error| {
        tracing::warn!(error = %error, "Could not read what a task used of its accounts");
        Vec::new()
    });
    opened.snapshot.usage = Some(made(|| "a task's usage".to_owned(), used.into())?);
    Ok(opened)
}

struct Opening<'a> {
    thread_id: &'a str,
    asking: Asking,
    agents: &'a Agents,
    held: &'a dyn HeldSessions,
    models: Option<&'a SameModels>,
}

/// What a card says, by its fields; nothing where the task has none.
#[derive(Clone, Copy)]
struct Shown<'a>(Option<&'a Map<String, Value>>);

impl<'a> Shown<'a> {
    fn get(self, key: &str) -> Option<&'a Value> {
        self.0?.get(key)
    }

    /// A field with something in it.
    fn some(self, key: &str) -> Option<&'a Value> {
        self.get(key).filter(|value| !value.is_null())
    }

    fn text(self, key: &str) -> &'a str {
        self.get(key).and_then(Value::as_str).unwrap_or("")
    }

    fn is(self, key: &str) -> bool {
        self.get(key) == Some(&Value::Bool(true))
    }

    fn end(self) -> Option<&'a str> {
        text_or_none(self.some("plan")?, "end")
    }
}

impl Opening<'_> {
    fn read(
        &self,
        connection: &Connection,
        reading: &Reading,
    ) -> Result<Result<(Opened, String), NeedsModels>, ReadError> {
        let now = reading.clock.now_millis();
        let facts = Facts::new(connection, &reading.instance, now, &reading.asked, true);
        let (cursor, positions) = feed::standing_now(connection, &reading.instance)?;
        let head = head(&facts, self.thread_id)?;
        let (held, handing_over) = (
            self.held.on(self.thread_id),
            self.held.handing_over(self.thread_id),
        );
        let with = session::Beside {
            agents: self.agents,
            held: held.as_ref(),
            handing_over: handing_over.as_ref(),
            models: self.models,
        };
        let mut session = match session(connection, self.thread_id, &with)? {
            Ok(session) => session,
            Err(needs) => return Ok(Err(needs)),
        };
        let accepting = session::accepting(connection, self.thread_id, held.as_ref())?;
        if let Some(session) = &mut session {
            session.insert("accepting".to_owned(), accepting.as_str().into());
        }
        let cards = Cards::new(connection, reading)?;
        let page = page(&facts, &cards, self.thread_id, self.asking)?;
        let gallery = gallery(connection, self.thread_id)?;
        let on = On {
            opening: self,
            facts: &facts,
            head: &head,
            places: &places(connection, reading.config.machine, &reading.minding)?,
            session: session.as_ref(),
        };
        let mut task = Value::Object(on.task()?);
        whole(&mut task);
        let mut turns = Value::Array(page.turns);
        whole(&mut turns);
        let snapshot = ThreadSnapshot {
            accepting: Some(match accepting.as_str() {
                "now" => CoordinatorSnapshotAccepting::Now,
                _ => CoordinatorSnapshotAccepting::Queued,
            }),
            attention: call::waiting(connection, &head.task_id)?,
            conversation_version: Some(self.conversation_version(connection)?),
            cursor,
            earlier: page.earlier,
            gallery: Some(made(|| self.of("the screenshots"), gallery.shown())?),
            host: made(|| self.of("the host"), host_for(&facts, &head.project_id)?)?,
            items: page.items,
            positions: self.asking.before.is_none().then_some(positions),
            project: ThreadSnapshotProject {
                id: head.project_id.clone(),
                name: head.project_name.clone(),
                ..Default::default()
            },
            reports: self.reports(&facts, &cards)?,
            retryable: Some(session::retryable(
                connection,
                self.thread_id,
                held.as_ref(),
            )?),
            session: match session {
                Some(session) => Some(read_with_nulls(self.of("the session"), &session.into())?),
                None => None,
            },
            started: Some(started(connection, &head.task_id)?),
            task: read_with_nulls(self.of("the task"), &task)?,
            thread_id: self.thread_id.to_owned(),
            turns: Some(made(|| self.of("the turns"), turns)?),
            undoable: Some(self.undoable(connection)?),
            usage: None,
            extra: Map::new(),
        };
        let opened = Opened {
            snapshot,
            gallery_behind: gallery.behind,
        };
        Ok(Ok((opened, head.task_id)))
    }

    /// A part of it, for what says it doesn't read.
    fn of(&self, part: &str) -> String {
        format!("{part} of thread {}", self.thread_id)
    }

    fn conversation_version(&self, connection: &Connection) -> Result<i64, ReadError> {
        let version = first(
            connection,
            "SELECT conversation_version AS version FROM threads WHERE id = ?1",
            [self.thread_id],
            |row| row.get(0),
        )?;
        Ok(version.unwrap_or(1))
    }

    /// The messages the person can undo to: each opens a turn whose files were all kept before and after it.
    fn undoable(&self, connection: &Connection) -> Result<Vec<String>, ReadError> {
        rows(
            connection,
            "SELECT i.id FROM thread_items i
          WHERE i.thread_id = ?1 AND i.kind = 'user_message' AND i.undone_at IS NULL
            AND EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
              WHERE di.user_input_id = i.user_input_id AND d.checkpoints IS NOT NULL
                AND d.undone_at IS NULL AND d.state NOT IN ('pending', 'delivered')
                AND i.sequence = (SELECT min(first.sequence) FROM turn_delivery_inputs batch
                  JOIN thread_items first ON first.user_input_id = batch.user_input_id
                  WHERE batch.delivery_id = d.id AND first.undone_at IS NULL)
                AND json_array_length(d.checkpoints) > 0
                AND NOT EXISTS (SELECT 1 FROM json_each(d.checkpoints) c WHERE json_extract(c.value, '$.after') IS NULL))",
            [self.thread_id],
            |row| row.get(0),
        )
    }

    /// Its steps' reports, whatever page they are on: the task's finished view is read from the lead's, its graph from all.
    fn reports(&self, facts: &Facts<'_>, cards: &Cards<'_>) -> Result<Vec<ThreadItem>, ReadError> {
        let which = Where {
            reports: true,
            limit: REPORTS,
            ..Where::default()
        };
        let (rows, _) = item_rows(facts.connection, facts.instance, self.thread_id, &which)?;
        let mut reports = Vec::new();
        for row in &rows {
            reports.extend(shown(cards, row)?);
        }
        Ok(reports)
    }
}

fn read_with_nulls<T: crate::nulls::SaysNulls>(what: String, said: &Value) -> Result<T, ReadError> {
    with_nulls(said).map_err(|error| ReadError::unreadable(what, error))
}

/// The tasks its lead started, all of them: its thread's page may not reach the line that says so.
fn started(connection: &Connection, task_id: &str) -> Result<Vec<LinkedTask>, ReadError> {
    rows(
        connection,
        "SELECT k.id AS task_id, k.slug AS slug, k.title AS title, t.id AS thread_id
        FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE k.parent_task_id = ?1 ORDER BY k.created_at, k.id",
        [task_id],
        |row| {
            Ok(LinkedTask {
                task_id: row.get(0)?,
                slug: row.get(1)?,
                title: row.get(2)?,
                thread_id: row.get(3)?,
                extra: Map::new(),
            })
        },
    )
}

/// The task a thread is of, as its head is worked out.
struct On<'a> {
    opening: &'a Opening<'a>,
    facts: &'a Facts<'a>,
    head: &'a Head,
    places: &'a crate::standing::line::Places,
    session: Option<&'a Map<String, Value>>,
}

/// The fields a thread's task has as its card has them: always, null where the card has none.
const ALWAYS: [&str; 11] = [
    "checksBack",
    "conflictUnchecked",
    "conflictUnsent",
    "handedBack",
    "notInWorkspace",
    "phase",
    "queued",
    "startedAt",
    "step",
    "unshipped",
    "waits",
];

/// Those it has only where the card says something.
const WHERE_SAID: [&str; 15] = [
    "afterMerge",
    "externalWait",
    "held",
    "kind",
    "local",
    "mergeable",
    "notInWorkspaceAwaySince",
    "place",
    "reconnects",
    "replied",
    "scratch",
    "stopped",
    "toward",
    "waitedBy",
    "waitsFor",
];

impl On<'_> {
    fn task(&self) -> Result<Map<String, Value>, ReadError> {
        let (facts, head) = (self.facts, self.head);
        let connection = facts.connection;
        let task_id = head.task_id.as_str();
        let mut said = head.said();
        beside(facts, task_id, &mut said)?;
        // Its links are read once: its kind, and where it opens, depend on its pull requests.
        let its = standing::links::links(facts, task_id)?;
        let found = card_with(facts, self.places, task_id, &its, false)?;
        said.extend(links(facts, task_id, self.opening.thread_id, its.changes)?);
        let card = Shown(found.as_ref());
        for key in ALWAYS {
            said.insert(
                key.to_owned(),
                card.get(key).cloned().unwrap_or(Value::Null),
            );
        }
        let whens = WHERE_SAID.iter().chain(&["waitsForCheckout"]);
        for key in whens {
            if let Some(value) = card.some(key) {
                said.insert((*key).to_owned(), value.clone());
            }
        }
        let on_trees = on_git(
            facts,
            task_id,
            Wants {
                changed: true,
                here: true,
                fresh: self.opening.asking.fresh,
            },
        )?;
        let none_opened = said["changes"].as_array().is_none_or(Vec::is_empty);
        let mut put = |key: &str, value: Value| said.insert(key.to_owned(), value);
        put(
            "goal",
            json!(read_goal(connection, self.opening.thread_id)?),
        );
        let plan = card.some("plan");
        let steps = plan.and_then(|plan| plan.get("steps")).cloned();
        put("steps", steps.unwrap_or_else(|| json!([])));
        put("end", card.end().into());
        put("followUp", card.is("followUp").into());
        put("lead", self.lead(plan)?);
        put("stepAt", step_at(connection, task_id)?.into());
        if self.goes_first(card)? {
            put("front", true.into());
        }
        // Its graph is a part of its own: one that can't be read leaves the face out, not the thread.
        let graphed = Graphed {
            project_id: &head.project_id,
            task_id,
            thread_id: self.opening.thread_id,
        };
        match rounds(facts, graphed) {
            Ok(rounds) => {
                put("graph", rounds.into());
            }
            Err(error) => tracing::warn!(error = %error, "Could not read a task's graph"),
        }
        if let Some(lines) = lines(facts, task_id)? {
            put("lines", lines.into());
        }
        if self.has_nothing_built(card, &on_trees)? {
            put("nothingBuilt", true.into());
        }
        let left = review_left(connection, task_id)?;
        put(
            "skipReview",
            (left && card.text("step") != "publish").into(),
        );
        if waits_to_ship(card, &on_trees, none_opened) {
            put("shipRoute", ship_route(facts, &head.project_id, task_id)?);
        }
        if let Some(shipping) = shipping(connection, task_id)? {
            put("shipping", shipping);
        }
        if can_be_a_change(card) {
            put("toChange", true.into());
        }
        let course = self.course()?;
        put("actions", self.actions(card, &course)?.into());
        put("planId", course.plan_id.into());
        let runs = runnables(facts, &head.project_id, Some(task_id))?;
        put("runnables", runs.into());
        // What Althar runs in its worktrees isn't the record's: whoever answers with this says it.
        put("launches", json!([]));
        put("review", brief(connection, task_id)?);
        put("files", json!(on_trees.files));
        put("commits", on_trees.commits.into());
        put("here", on_trees.here.into());
        put("merged", on_trees.merged.into());
        Ok(said)
    }

    /// Who leads it: as planned, with the account its last lead ran on where that is who led; else the last lead that
    /// actually started. A failed replacement isn't its lead.
    fn lead(&self, plan: Option<&Value>) -> Result<Value, ReadError> {
        let held = self.session.filter(|one| one["held"] == true);
        let held = held.and_then(|session| session.get("id")?.as_str());
        let last: Option<(String, Option<String>, Option<String>)> = first(
            self.facts.connection,
            "SELECT s.agent_id, s.model, a.name AS account FROM provider_sessions s LEFT JOIN agent_accounts a ON a.id = s.account_id
        WHERE s.thread_id = ?1 AND (s.id = ?2 OR EXISTS (
          SELECT 1 FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
            AND f.type = 'provider_session.active'))
        ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1",
            [self.opening.thread_id, held.unwrap_or_default()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let steps = plan.and_then(|plan| plan.get("steps")?.as_array());
        let planned = steps
            .into_iter()
            .flatten()
            .find(|step| text(step, "key") == "implement");
        Ok(match (planned, last) {
            (Some(planned), last) => {
                let (agent, model) = (text(planned, "agentId"), text_or_none(planned, "model"));
                let its = last.filter(|(on, ran, _)| on == agent && ran.as_deref() == model);
                let account = its.and_then(|(_, _, account)| account);
                json!({ "agentId": agent, "model": model, "account": account })
            }
            (None, Some((agent, model, account))) => {
                json!({ "agentId": agent, "model": model, "account": account })
            }
            (None, None) => Value::Null,
        })
    }

    /// Whether the person can put it first from here: in Up next behind another of its project's tasks, continuing or in
    /// the line; or a plan waiting to start.
    fn goes_first(&self, card: Shown<'_>) -> Result<bool, ReadError> {
        if (card.is("inLine") || card.is("continues")) && card.some("queued").is_some() {
            let (project, task) = (&self.head.project_id, &self.head.task_id);
            let place = place_of(self.facts.connection, self.places, project, task)?;
            return Ok(place.is_some_and(|place| place.place > 1));
        }
        Ok(["planned", "held"].contains(&card.text("phase")))
    }

    /// As the board reads it: a ready change whose branch holds nothing and whose pull request, if any, closed.
    fn has_nothing_built(&self, card: Shown<'_>, on: &OnTrees) -> Result<bool, ReadError> {
        let no_change =
            (card.some("change")).is_none_or(|change| text(change, "state") == "closed");
        let nothing = card.text("phase") == "ready"
            && card.text("kind") == "change"
            && card.some("unshipped").is_none()
            && no_change
            && on.is_nothing();
        Ok(nothing && nothing_built(self.facts, &self.head.task_id)?)
    }

    fn course(&self) -> Result<Course, ReadError> {
        let (connection, task_id) = (self.facts.connection, &self.head.task_id);
        let course = course(connection, task_id, self.opening.held)?;
        course.ok_or_else(|| ReadError::NotFound {
            kind: "task",
            id: task_id.clone(),
        })
    }

    /// With commits after its last pull request in none yet, a merged task abandons them, leaving them out, and stays
    /// merged: an open one only where every repository of it is merged, as settling it asks.
    fn actions(&self, card: Shown<'_>, course: &Course) -> Result<Vec<&'static str>, ReadError> {
        let unshipped = card.some("unshipped").is_some();
        let merged =
            self.head.state == "open" && unshipped && merged(self.facts, &self.head.task_id)?;
        Ok(course.actions(unshipped, merged))
    }
}

/// Whether something of it waits for Ship: held, or commits for a pull request still to open, as the card reads it, all it
/// holds before its first.
fn waits_to_ship(card: Shown<'_>, on: &OnTrees, none_opened: bool) -> bool {
    let commits = match card.some("unshipped") {
        _ if none_opened => on.commits,
        Some(unshipped) => unshipped["commits"].as_u64().unwrap_or(0),
        None => 0,
    };
    let opens = matches!(card.end(), Some("draft" | "ready"));
    card.some("held").is_some() || (opens && commits > 0)
}

/// Since when the step it is on has run, or been held.
fn step_at(connection: &Connection, task_id: &str) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT a.admitted_at FROM node_attempts a JOIN nodes n ON n.id = a.node_id JOIN workflow_executions e ON e.id = n.execution_id
        JOIN runs r ON r.id = e.run_id
        WHERE r.id = (SELECT id FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1)
          AND a.state IN ('admitted', 'running', 'held') ORDER BY a.admitted_at DESC LIMIT 1",
        [task_id],
        |row| row.get(0),
    )
}

/// Whether its run under way still has a review to come or under way, which the person can skip (ADR-034).
fn review_left(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let left: Option<i64> = first(
        connection,
        "SELECT count(*) AS left FROM runs r, json_each(r.parameters, '$.steps') s
        WHERE r.id = (SELECT id FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1)
          AND r.state = 'running' AND json_extract(s.value, '$.key') = 'review' AND NOT json_extract(s.value, '$.skipped')",
        [task_id],
        |row| row.get(0),
    )?;
    Ok(left.unwrap_or(0) > 0)
}

/// Its Ship under way: the route, as changed since, and the stop it is at. One whose step waits for the person (a push that
/// failed, to try again) isn't: it does nothing until they answer, and its card says so.
fn shipping(connection: &Connection, task_id: &str) -> Result<Option<Value>, ReadError> {
    let run: Option<(String, Option<String>, Option<String>)> = first(
        connection,
        "SELECT r.parameters,
          (SELECT n.node_key FROM node_attempts a JOIN nodes n ON n.id = a.node_id WHERE n.execution_id = e.id
            AND a.state IN ('admitted', 'running', 'held', 'waiting_attention') ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1) AS step,
          (SELECT a.state FROM node_attempts a JOIN nodes n ON n.id = a.node_id WHERE n.execution_id = e.id
            AND a.state IN ('admitted', 'running', 'held', 'waiting_attention') ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1)
            AS step_state
        FROM runs r JOIN workflow_executions e ON e.run_id = r.id
        WHERE r.id = (SELECT id FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1)
          AND r.state = 'running' AND json_type(r.parameters, '$.ships') = 'object'",
        [task_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    Ok(run
        .filter(|(_, _, state)| state.as_deref() != Some("waiting_attention"))
        .and_then(|(parameters, step, _)| under_way(&parameters, step.as_deref())))
}

/// Begun, of its own work, not merged, and ending with no pull request: Make it a change gives it both at once.
fn can_be_a_change(card: Shown<'_>) -> bool {
    let merged = (card.some("change")).is_some_and(|change| text(change, "state") == "merged");
    let phase = card.text("phase");
    card.some("plan").is_some()
        && card.some("reviewing").is_none()
        && !matches!(card.end(), Some("draft" | "ready"))
        && !merged
        && !["", "drafting", "planned", "held", "settled"].contains(&phase)
}
