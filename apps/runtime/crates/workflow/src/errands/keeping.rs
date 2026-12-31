//! An errand kept (`keep`, packages/runtime/src/connections/errands/errands.ts), from an agent's turn on the person's own
//! message in it, or from a press of theirs: its steps, each with what it waits for, checked and written in one transaction.
//! The same words and steps kept again adopt the errand there is.

use althar_kit::js::trim;
use althar_record::json::{Json, sha256_hex};
use althar_record::rusqlite::Connection;
use althar_record::{Writing, fields, set};
use althar_rt_place::errands::notes::kept_note;
use althar_rt_place::errands::step_notes::StepNote;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};
use althar_tools::access::Access;

use super::kept::{errand_of, steps_of};
use super::taking::MERGE;
use super::watched::{OF_A_TASK, WATCHED, kinds_of, of_a_release, unwatched_step};
use super::word::said_in;
use super::{Errands, fact, said_of, say, seen_in, stable};
use crate::failed::{Failed, refusal};

/// An errand to write.
pub(super) struct Keeping<'a> {
    pub project_id: &'a str,
    pub thread_id: &'a str,
    pub message_id: &'a str,
    pub words: &'a str,
    pub steps: &'a [Json],
    /// Kept from a press, which says what it keeps, not what the person said: they pressed it.
    pub pressed: bool,
}

impl Keeping<'_> {
    /// Its id, and whether it is written now rather than there already.
    pub(super) fn keep(
        self,
        writing: &Writing<'_>,
        system: &str,
    ) -> Result<(String, bool), ActError> {
        let steps = Json::List(self.steps.to_vec());
        let asked = Json::List(vec![self.message_id.into(), steps.clone()]);
        let id = format!("errand_{}", sha256_hex(&stable(&asked)));
        if seen_in(writing, |connection| errand_of(connection, &id))?.is_some() {
            return Ok((id, false));
        }
        let at = writing.timestamp()?;
        writing.insert(&set!("errands";
            "id" => id.clone(),
            "project_id" => self.project_id.to_owned(),
            "thread_id" => self.thread_id.to_owned(),
            "message_id" => self.message_id.to_owned(),
            "words" => self.words.to_owned(),
            "state" => "open".to_owned(),
            "reason" => None::<String>,
            "created_at" => at.clone(),
            "news_at" => at,
        ))?;
        for (at, step) in (1_i64..).zip(self.steps) {
            let text = |name: &str| step.text_of(name).map(str::to_owned);
            let kept = |name: &str| stable(step.get(name).unwrap_or(&Json::Null));
            writing.insert(&set!("errand_steps";
                "errand_id" => id.clone(),
                "project_id" => self.project_id.to_owned(),
                "step_key" => text("key"),
                "position" => at,
                "tool" => text("tool"),
                "task_id" => text("taskId"),
                "target" => text("target"),
                "says" => text("says"),
                "head" => text("head"),
                "target_branch" => text("branch"),
                "request" => kept("request"),
                "waits" => kept("waits"),
                "state" => "waiting".to_owned(),
            ))?;
        }
        let payload = fields! { "messageId" => self.message_id, "steps" => steps };
        let of = (self.project_id, id.as_str(), 1);
        fact(writing, of, "errand.kept", payload, system)?;
        let Some(row) = seen_in(writing, |connection| errand_of(connection, &id))? else {
            return Ok((id, true));
        };
        let said = said_of(&seen_in(writing, |connection| steps_of(connection, &id))?);
        let kept = kept_note(self.words, &said);
        let kept = StepNote {
            details: kept.details.filter(|_| !self.pressed),
            ..kept
        };
        say(writing, &row, &kept, true)?;
        Ok((id, true))
    }
}

/// A task of a project by its slug or its id, and which it is.
fn task_named(
    connection: &Connection,
    project_id: &str,
    named: &str,
) -> Result<Option<String>, ReadError> {
    let task = "SELECT id FROM tasks WHERE project_id = ?1 AND (id = ?2 OR slug = ?2)";
    first(connection, task, [project_id, named], |row| row.get(0))
}

/// The steps as they are kept, each task by its id; else why they can't be.
fn checked(
    connection: &Connection,
    project_id: &str,
    mut steps: Vec<Json>,
) -> Result<Result<Vec<Json>, String>, ReadError> {
    for step in &mut steps {
        let Some(named) = step.text_of("taskId").map(str::to_owned) else {
            continue;
        };
        let Some(id) = task_named(connection, project_id, &named)? else {
            return Ok(Err(no_task(&named)));
        };
        step.set_before("taskId", id, &[]);
    }
    let mut keys: Vec<&str> = steps
        .iter()
        .filter_map(|step| step.text_of("key"))
        .collect();
    keys.sort_unstable();
    keys.dedup();
    if steps.is_empty() || keys.len() != steps.len() {
        return Ok(Err("An errand needs steps with distinct keys.".to_owned()));
    }
    for step in &steps {
        if let Some(why) = wrong_with(connection, project_id, step)? {
            return Ok(Err(why));
        }
    }
    Ok(Ok(steps))
}

fn no_task(named: &str) -> String {
    format!("This project has no task {named}. list_tasks shows them.")
}

/// Why a step can't be kept; none where it can.
fn wrong_with(
    connection: &Connection,
    project_id: &str,
    step: &Json,
) -> Result<Option<String>, ReadError> {
    let text = |name: &str| step.text_of(name).unwrap_or_default();
    let (tool, target, task) = (text("tool"), text("target"), step.text_of("taskId"));
    let kinds = kinds_of(step);
    if target.is_empty() || tool.is_empty() || text("key").is_empty() || kinds.is_empty() {
        let why = "Each step needs a tool, target and what it waits on.";
        return Ok(Some(why.to_owned()));
    }
    if let Some(slug) = target.strip_prefix("task:") {
        let bound = step.get("head").is_some() || step.get("branch").is_some();
        if tool != MERGE || task.is_none() || bound {
            return Ok(Some("A task PR merge uses tool merge_pull_request, taskId, target task:<slug>, request {method?, now?}, and no head or branch.".to_owned()));
        }
        if task_named(connection, project_id, slug)?.as_deref() != task {
            let why = "The task target must name the same task as taskId.";
            return Ok(Some(why.to_owned()));
        }
        if !merges(step.get("request").unwrap_or(&Json::Null)) {
            return Ok(Some("A task PR merge request is {method?: \"merge\" | \"squash\" | \"rebase\", now?: boolean}.".to_owned()));
        }
        let other = |kind: &&str| *kind != "task_pull_request" && !OF_A_TASK.contains(kind);
        if kinds.iter().all(|kind| WATCHED.contains(kind)) && kinds.iter().any(other) {
            let why = "A task PR merge waits on task_pull_request, targeting that task’s slug.";
            return Ok(Some(why.to_owned()));
        }
    }
    let Some(Json::List(waits)) = step.get("waits") else {
        return Ok(None);
    };
    for wait in waits {
        let kind = wait.text_of("kind").unwrap_or_default();
        let on = wait.text_of("target").unwrap_or_default();
        if !WATCHED.contains(&kind) {
            let watched = WATCHED.join(", ");
            return Ok(Some(format!(
                "Althar cannot watch wait kind \"{kind}\". Watched kinds: {watched}."
            )));
        }
        if trim(on).is_empty() {
            return Ok(Some("Each wait needs a nonempty target.".to_owned()));
        }
        if OF_A_TASK.contains(&kind) {
            if task_named(connection, project_id, on)?.is_none() {
                return Ok(Some(no_task(on)));
            }
            continue;
        }
        if matches!(kind, "task_pull_request" | "task_merged") {
            let waited = task_named(connection, project_id, on)?;
            let its = |waited: String| task.is_none_or(|task| task == waited);
            if !waited.is_some_and(its) {
                let why = "The wait must name this step’s task in this project, by slug or id.";
                return Ok(Some(why.to_owned()));
            }
            if kind == "task_pull_request" && (tool != MERGE || !target.starts_with("task:")) {
                return Ok(Some(
                    "task_pull_request watches a merge_pull_request step with target task:<slug>."
                        .to_owned(),
                ));
            }
            if kind == "task_merged" && tool != "push_tag" {
                let why = "task_merged watches a push_tag step after the task’s merge.";
                return Ok(Some(why.to_owned()));
            }
        }
        match of_a_release(tool) {
            Some(its) if !its.contains(&kind) => {
                let its = its.join(", ");
                return Ok(Some(format!(
                    "Althar cannot watch {kind} for {tool}. Use: {its}."
                )));
            }
            None if matches!(kind, "post-merge" | "run" | "draft") => {
                return Ok(Some(format!(
                    "{kind} watches a release step: push_tag, approve_release_run or publish_release."
                )));
            }
            _ => {}
        }
    }
    Ok(None)
}

/// Whether a merge of a task's asks only what one may.
fn merges(request: &Json) -> bool {
    (request.fields().unwrap_or_default().iter()).all(|(name, value)| match name.as_str() {
        "method" => {
            matches!(value, Json::Text(method) if ["merge", "squash", "rebase"].contains(&method.as_str()))
        }
        "now" => matches!(value, Json::Bool(_)),
        _ => false,
    })
}

impl Errands {
    /// `keep_errand`: keeps what the person asked for in their message of the turn at hand. A step nothing of Althar's would
    /// watch is refused, with why, rather than kept to sit on hold.
    pub async fn keep(
        &self,
        access: &Access,
        message_id: &str,
        steps: Vec<Json>,
    ) -> Result<String, Failed> {
        for step in &steps {
            if let Some(why) = unwatched_step(step) {
                let key = step.text_of("key").unwrap_or_default();
                let words = format!("Step {key}: {why} Nothing was kept.");
                return Err(Failed::Refused(words.into()));
            }
        }
        self.keep_watched(access, message_id, steps).await
    }

    /// Keeps what the person asked for, whose steps something of Althar's watches as they are: the merge line's own, bound to a
    /// pull request at the head that was read.
    pub(crate) async fn keep_watched(
        &self,
        access: &Access,
        message_id: &str,
        steps: Vec<Json>,
    ) -> Result<String, Failed> {
        let (access, message) = (access.clone(), message_id.to_owned());
        let system = self.instance.system_id.clone();
        let keeping = move |writing: &Writing<'_>| {
            let words = seen_in(writing, |connection| said_in(connection, &access, &message))?;
            let words = words.map_err(refusal)?;
            let project = access.project_id.as_str();
            let steps = seen_in(writing, |connection| checked(connection, project, steps))?;
            let steps = steps.map_err(refusal)?;
            let (id, _) = Keeping {
                project_id: project,
                thread_id: &access.thread_id,
                message_id: &message,
                words: &words,
                steps: &steps,
                pressed: false,
            }
            .keep(writing, &system)?;
            Ok::<_, ActError>(id)
        };
        Ok(self.ledger.write(None, keeping).await?)
    }
}
