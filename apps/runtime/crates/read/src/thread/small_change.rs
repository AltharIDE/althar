//! A small change's card (`smallChangeOfThread`, packages/runtime/src/read/queries/thread.ts), read from the task as it
//! stands: its plan's start, the lead's report, the pull request's checks and merge, and the review its merge started.
//! Nothing is stored for it, so it never goes stale.

use althar_rt_place::policy::rules::ProjectRules;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use althar_wire::generated::{AfterMergeRule, ThreadItem};
use rusqlite::{Connection, Params};
use serde_json::{Value, json};

use super::small_words::{
    Pass, Size, SmallChange, before_ship_step, changed_words, small_change_of, small_change_skips,
};
use crate::change::change_of;
use crate::json::{is_true, parse, text, text_or_none};
use crate::merge_needs::{Change, check_failures};
use crate::nulls::SaysNulls;
use crate::standing::facts::Facts;
use crate::worktrees::worktrees_of;

struct Task {
    id: String,
    title: String,
    slug: String,
    project_id: String,
    started_at: Option<String>,
}

/// The review a small change made a full task was given.
struct Reviewed {
    task_id: String,
    slug: String,
    title: String,
    thread_id: String,
}

impl Reviewed {
    fn said(&self) -> Value {
        json!({ "taskId": self.task_id, "slug": self.slug, "threadId": self.thread_id, "title": self.title })
    }
}

/// Its review after its merge, once one is owed.
struct AfterMerge {
    state: String,
    findings: i64,
    verdict: Option<String>,
    brings_back: Option<String>,
    updated_at: String,
}

impl AfterMerge {
    fn is_under_way(&self) -> bool {
        ["owed", "running"].contains(&self.state.as_str())
    }

    /// Reviewed, with only what the rule keeps in the thread.
    fn is_quiet(&self) -> bool {
        self.verdict.as_deref() == Some("changes_requested") && self.findings > 0
    }

    fn at(&self) -> Option<&str> {
        (!self.is_under_way()).then_some(self.updated_at.as_str())
    }

    fn step(&self) -> Value {
        let what = match self.state.as_str() {
            "found" => format!("Review found {}", self.findings),
            _ if self.is_under_way() => "Reviewing".to_owned(),
            "stopped" => "Review stopped".to_owned(),
            "clear" if self.is_quiet() => "Reviewed, nothing major".to_owned(),
            _ => "Reviewed".to_owned(),
        };
        json!({ "key": "review", "what": what, "at": self.at(), "done": !self.is_under_way() })
    }

    fn said(&self, item: Option<&str>) -> Value {
        let state = match self.state.as_str() {
            _ if self.is_under_way() => "running",
            known @ ("found" | "stopped" | "fixing" | "left") => known,
            _ if self.is_quiet() => "quiet",
            _ => "clear",
        };
        json!({ "state": state, "findings": self.findings, "at": self.at(), "item": item })
    }
}

/// When something was last said in a thread.
fn said_at(
    connection: &Connection,
    sql: &str,
    params: impl Params,
) -> Result<Option<String>, ReadError> {
    first(connection, sql, params, |row| row.get(0))
}

/// What a review after the merge brings back: by the project's rule and the task's own word over it.
struct Rule {
    project: AfterMergeRule,
    task: Option<String>,
}

impl Rule {
    fn of(connection: &Connection, project_id: &str, task_id: &str) -> Result<Self, ReadError> {
        let rules: Option<String> = first(
            connection,
            "SELECT rules FROM policies WHERE project_id = ?1 ORDER BY revision DESC LIMIT 1",
            [project_id],
            |row| row.get(0),
        )?;
        let rules = rules.and_then(|rules| ProjectRules::read(&rules).ok());
        let project = rules.and_then(|rules| rules.after_merge_review);
        let set: Option<String> = first(
            connection,
            "SELECT payload FROM record_events WHERE aggregate_type = 'task' AND aggregate_id = ?1
        AND type = 'task.after_merge_review_set' ORDER BY sequence DESC LIMIT 1",
            [task_id],
            |row| row.get(0),
        )?;
        let said = set.map_or(Value::Null, |set| parse(&set));
        let own = text_or_none(&said, "review").filter(|own| ["review", "none"].contains(own));
        Ok(Self {
            project: project.unwrap_or(AfterMergeRule::Major),
            task: own.map(str::to_owned),
        })
    }

    /// What holds of the two: a review over a rule of none brings back what `major` does.
    fn holds(&self) -> &str {
        match self.task.as_deref() {
            Some("none") => "none",
            Some("review") if self.project == AfterMergeRule::None => "major",
            _ => self.project.as_str(),
        }
    }
}

/// What a task's review after its merge would bring back now (`afterMergeNow`): by its project's rule and its own word.
pub fn after_merge_now(
    connection: &Connection,
    (project_id, task_id): (&str, &str),
) -> Result<String, ReadError> {
    let rule = Rule::of(connection, project_id, task_id)?;
    Ok(rule.holds().to_owned())
}

fn reviewed_by(connection: &Connection, url: &str) -> Result<Option<Reviewed>, ReadError> {
    first(
        connection,
        "SELECT k.id AS taskId, k.slug, k.title, t.id AS threadId
        FROM external_links x JOIN tasks k ON k.id = x.task_id JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
        WHERE x.kind = 'review' AND x.url = ?1
        ORDER BY k.created_at DESC, k.rowid DESC LIMIT 1",
        [url],
        |row| {
            Ok(Reviewed {
                task_id: row.get(0)?,
                slug: row.get(1)?,
                title: row.get(2)?,
                thread_id: row.get(3)?,
            })
        },
    )
}

fn after_merge(connection: &Connection, url: &str) -> Result<Option<AfterMerge>, ReadError> {
    first(
        connection,
        "SELECT state, json_array_length(findings) AS findings, verdict, json_extract(reviewer, '$.bringsBack') AS bringsBack,
          updated_at AS updatedAt FROM merge_reviews
        WHERE url = ?1",
        [url],
        |row| {
            Ok(AfterMerge {
                state: row.get(0)?,
                findings: row.get::<_, Option<i64>>(1)?.unwrap_or(0),
                verdict: row.get(2)?,
                brings_back: row.get(3)?,
                updated_at: row.get(4)?,
            })
        },
    )
}

/// How its own review before Ship last went.
fn before_ship(connection: &Connection, task_id: &str) -> Result<Option<Pass>, ReadError> {
    first(
        connection,
        "SELECT a.state, a.ended_at, json_extract(a.output, '$.verdict') AS verdict, json_extract(a.output, '$.skipped') AS skipped,
          json_array_length(a.output, '$.findings') AS findings FROM node_attempts a JOIN nodes n ON n.id = a.node_id
        JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id
        WHERE r.task_id = ?1 AND n.node_key = 'review' ORDER BY a.admitted_at DESC, a.rowid DESC LIMIT 1",
        [task_id],
        |row| {
            Ok(Pass {
                state: row.get(0)?,
                ended_at: row.get(1)?,
                verdict: row.get(2)?,
                skipped: row.get::<_, Option<i64>>(3)? == Some(1),
                findings: row.get::<_, Option<i64>>(4)?.unwrap_or(0),
            })
        },
    )
}

/// Where the full task's review stands: its draft, where it drafted one, else whether its run is still going.
fn full_review(connection: &Connection, reviewed: &Reviewed) -> Result<Value, ReadError> {
    let draft: Option<(Option<String>, Option<i64>, String)> = first(
        connection,
        "SELECT json_extract(content, '$.suggested') AS suggested, json_array_length(content, '$.comments') AS comments,
          created_at AS at
        FROM thread_items WHERE thread_id = ?1 AND kind = 'review_draft' ORDER BY sequence DESC LIMIT 1",
        [&reviewed.thread_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    if let Some((suggested, comments, at)) = draft {
        let comments = comments.unwrap_or(0);
        let found = suggested.as_deref() != Some("approved") && comments > 0;
        let (state, findings) = if found {
            ("found", comments)
        } else {
            ("clear", 0)
        };
        return Ok(json!({ "state": state, "findings": findings, "at": at }));
    }
    let run: Option<String> = first(
        connection,
        "SELECT state FROM runs WHERE task_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 1",
        [&reviewed.task_id],
        |row| row.get(0),
    )?;
    let going = run.is_none_or(|state| state == "running");
    let state = if going { "running" } else { "stopped" };
    Ok(json!({ "state": state, "findings": 0, "at": null }))
}

/// Its own pass before Ship, without a full task's separate review. One held or asking keeps the truthful step text; the
/// card draws it waiting rather than reading.
fn own_review(pass: &Pass) -> Option<Value> {
    let state = match (pass.state.as_str(), pass.verdict.as_deref()) {
        ("held" | "waiting_attention", _) => return None,
        ("admitted" | "running", _) => "running",
        ("succeeded", Some("pass")) => "clear",
        ("succeeded", Some("changes_requested")) => "found",
        _ => "stopped",
    };
    Some(json!({ "state": state, "findings": pass.findings, "at": pass.ended_at }))
}

/// What it changed, in a few words: one file's name read from its worktree, or the pull request's numbers.
fn changed(facts: &Facts<'_>, task_id: &str, change: Option<&Change>) -> Result<String, ReadError> {
    let number = |key: &str| {
        let number = change.and_then(|change| change.get(key));
        number.and_then(Value::as_f64)
    };
    let mut size = Size {
        files: Vec::new(),
        additions: number("additions"),
        deletions: number("deletions"),
        changed_files: number("changedFiles"),
    };
    if size.changed_files == Some(1.0) {
        let worktrees = worktrees_of(facts.connection, facts.instance, task_id)?;
        let first = worktrees.into_iter().next();
        if let Some((path, Some(base))) = first.map(|one| (one.path, one.base_commit)) {
            size.files = facts.asked.changed(path, base);
        }
    }
    Ok(changed_words(&size))
}

fn small_task(
    connection: &Connection,
    thread_id: &str,
) -> Result<Option<(Task, SmallChange, String)>, ReadError> {
    let task = first(
        connection,
        "SELECT k.id, k.title, k.slug, k.project_id AS projectId,
          (SELECT min(r.created_at) FROM runs r WHERE r.task_id = k.id) AS startedAt
        FROM threads t JOIN tasks k ON k.id = t.task_id WHERE t.id = ?1 AND t.kind = 'task'",
        [thread_id],
        |row| {
            Ok(Task {
                id: row.get(0)?,
                title: row.get(1)?,
                slug: row.get(2)?,
                project_id: row.get(3)?,
                started_at: row.get(4)?,
            })
        },
    )?;
    let Some(task) = task else {
        return Ok(None);
    };
    let plan: Option<(String, String)> = first(
        connection,
        "SELECT parameters, proposed_at AS proposedAt FROM task_plans WHERE task_id = ?1
        ORDER BY proposed_at DESC, rowid DESC LIMIT 1",
        [&task.id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let Some((parameters, proposed_at)) = plan else {
        return Ok(None);
    };
    Ok(small_change_of(Some(&parameters)).map(|small| (task, small, proposed_at)))
}

/// The card; none where the thread isn't a task's, or the task is no small change.
pub fn card(facts: &Facts<'_>, thread_id: &str) -> Result<Option<ThreadItem>, ReadError> {
    let connection = facts.connection;
    let Some((task, small, proposed_at)) = small_task(connection, thread_id)? else {
        return Ok(None);
    };
    let link: Option<(String, String, i64)> = first(
        connection,
        "SELECT product, snapshot, listening FROM external_links WHERE task_id = ?1 AND kind = 'change'
        ORDER BY created_at DESC, rowid DESC LIMIT 1",
        [&task.id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let change = link.and_then(|(product, snapshot, listening)| {
        change_of(&parse(&snapshot), &product, listening == 1)
    });
    let of_change = |key: &str| {
        let said = change.as_ref().and_then(|change| change.get(key));
        said.and_then(Value::as_str).unwrap_or_default()
    };
    let url = of_change("url").to_owned();
    let merged = of_change("state") == "merged";
    let reviewed = reviewed_by(connection, &url)?;
    let review = after_merge(connection, &url)?;
    let skipped = small
        .review
        .as_ref()
        .is_none_or(|one| is_true(one, "skipped"));
    let before = !small.after_merge && !skipped;
    let pass = if before {
        before_ship(connection, &task.id)?
    } else {
        None
    };
    // What its review after the merge brings back: as the rule and its own word say now, and once owed, as it was kept then.
    let rule = Rule::of(connection, &task.project_id, &task.id)?;
    let holds = match &review {
        None => rule.holds(),
        Some(review) if review.brings_back.as_deref() == Some("all") => "all",
        Some(_) => "major",
    };
    let reported = said_at(
        connection,
        "SELECT created_at AS at FROM thread_items WHERE thread_id = ?1 AND kind = 'step_result'
          AND step = 'implement' ORDER BY sequence LIMIT 1",
        [thread_id],
    )?;
    let checks = said_at(
        connection,
        "SELECT created_at AS at FROM thread_items WHERE thread_id = ?1 AND kind = 'arrival'
          AND json_extract(content, '$.kind') = 'checks' AND coalesce(json_extract(content, '$.failed'), 0) = 0
        ORDER BY sequence DESC LIMIT 1",
        [thread_id],
    )?;
    let merged_at = said_at(
        connection,
        "SELECT created_at AS at FROM thread_items WHERE thread_id = ?1 AND kind = 'arrival'
          AND json_extract(content, '$.kind') = 'merged' ORDER BY sequence DESC LIMIT 1",
        [thread_id],
    )?;
    // Its review's report, where its findings are: the latest review report in this thread on the change that merged.
    let verdict = match &review {
        None => None,
        Some(_) => said_at(
            connection,
            "SELECT id FROM thread_items WHERE thread_id = ?1 AND kind = 'step_result'
          AND step = 'review' AND json_extract(content, '$.afterMerge.url') = ?2
        ORDER BY sequence DESC LIMIT 1",
            [thread_id, &url],
        )?,
    };
    let what = match reported {
        None => "Changing the code".to_owned(),
        Some(_) => format!("Changed {}", changed(facts, &task.id, change.as_ref())?),
    };
    // Only checks its host doesn't require failed: they pass, as far as merging goes (#1117).
    let outcome = change.as_ref().map(|change| check_failures(change).outcome);
    let outcome = outcome.as_deref().unwrap_or("none");
    let at = (task.started_at.as_deref()).unwrap_or(proposed_at.as_str());
    let mut steps = vec![
        json!({ "key": "started", "what": "Started", "at": at, "done": true }),
        json!({ "key": "changed", "what": what, "at": reported, "done": reported.is_some() }),
    ];
    if before {
        steps.push(before_ship_step(pass.as_ref()));
    }
    let checks_say = match outcome {
        "failed" => "Checks failed",
        "passed" => "Checks pass",
        _ => "Checks",
    };
    steps.push(
        json!({ "key": "checks", "what": checks_say, "at": checks, "done": outcome == "passed" }),
    );
    steps.push(json!({ "key": "merged", "what": "Merged", "at": merged_at, "done": merged }));
    // Its review after the merge, in the task itself.
    steps.extend(review.as_ref().map(AfterMerge::step));

    let model = |step: &Value| step.get("model").cloned().unwrap_or_default();
    let mut lead =
        json!({ "agentId": text(&small.implement, "agentId"), "model": model(&small.implement) });
    if let Some(effort) = small.implement.get("effort") {
        lead["effort"] = effort.clone();
    }
    // Only Make it a full task gives a small change a review task of its own.
    let reads = small
        .review
        .as_ref()
        .filter(|_| reviewed.is_none() || merged);
    let reviewer = small
        .review
        .as_ref()
        .filter(|_| small.after_merge || !skipped);
    let mut content = json!({
        "taskId": task.id,
        "threadId": thread_id,
        "slug": task.slug,
        "title": task.title,
        "lead": lead,
        "skips": small_change_skips(reads, holds, small.after_merge),
        "reviewAfterMerge": small.after_merge,
        "steps": steps,
        "reviewer": reviewer.map(|one| json!({ "agentId": text(one, "agentId"), "model": model(one) })),
    });
    content["change"] = change.map_or(Value::Null, Value::Object);
    match &reviewed {
        Some(reviewed) => {
            if merged {
                content["review"] = reviewed.said();
            }
            content["fullTask"] = reviewed.said();
            content["reviewBefore"] = full_review(connection, reviewed)?;
        }
        None => {
            if let Some(own) = pass.as_ref().and_then(own_review) {
                content["reviewBefore"] = own;
            }
        }
    }
    if small.after_merge || review.is_some() {
        content["afterMerge"] =
            json!({ "project": rule.project.as_str(), "task": rule.task, "holds": holds });
    }
    if let Some(review) = &review {
        content["reviewAfter"] = review.said(verdict.as_deref());
    }
    let item = json!({
        "id": format!("small-change:{}", task.id),
        "sequence": 0,
        "agentId": null,
        "createdAt": at,
        "kind": "small_change",
        "content": &content,
    });
    let mut read: ThreadItem = serde_json::from_value(item)
        .map_err(|error| ReadError::unreadable(format!("the small change {}", task.id), error))?;
    if let ThreadItem::SmallChangeItem(read) = &mut read {
        read.content.say_nulls(&content);
    }
    Ok(Some(read))
}
