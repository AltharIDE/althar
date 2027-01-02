//! The person asks the coordinator to fix what stops a task's agent on this computer, from its card (`askToFix`, packages/
//! runtime/src/agents/installs/startCause.ts): the call says when, so its card shows it, the task's thread says so, and the
//! coordinator's news is written, with the cause, the checkout, the tasks that wait on the same, and how to go on.

use althar_domain::AggregateType;
use althar_git::said::home_shortened;
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Fact, Writing, fields, set};
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, ReadError, content};

use super::service::Runs;
use super::stuck_info::StuckInfo;

/// What the coordinator is told of it, and on which thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskedToFix {
    pub thread_id: String,
    pub body: String,
}

/// What stands around the call asked about.
struct Around {
    project: String,
    task: String,
    info: StuckInfo,
    slug: String,
    /// The task's thread.
    thread: Option<String>,
    /// The coordinator's.
    home: String,
    checkout: Option<String>,
    /// The tasks that wait on the same cause.
    waiting: Vec<String>,
}

/// The key a cause is known by on another task; none where the call kept none.
fn key_of(info: &StuckInfo) -> Option<&str> {
    info.json().get("cause")?.text_of("key")
}

fn around(connection: &Connection, id: &str) -> Result<Around, ActError> {
    let call = "SELECT project_id, task_id, payload, state FROM attention_requests WHERE id = ?1 AND kind = 'stuck'";
    let call: Option<(String, String, String, String)> = first(connection, call, [id], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })?;
    let Some((project, task, payload, state)) = call else {
        return Err(ActError::not_found("attention_request", id));
    };
    let payload = Json::parse(&payload)
        .map_err(|error| ReadError::unreadable("what a step needs the person for", error))?;
    let info = StuckInfo::read(payload);
    // Asking fails out loud, so the card offers it again: a call answered meanwhile, or one that isn't for a local cause.
    if state != "open" || info.why() != "local_cause" {
        return Err(ErrorCode::AttentionClosed.into());
    }
    let of =
        "SELECT k.slug, (SELECT id FROM threads WHERE task_id = k.id AND kind = 'task' LIMIT 1)
      FROM tasks k WHERE k.id = ?1";
    let of: Option<(String, Option<String>)> = first(connection, of, [&task], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let (slug, thread) = of.ok_or_else(|| ActError::not_found("task", &task))?;
    let home = "SELECT id FROM threads WHERE project_id = ?1 AND kind = 'coordinator' ORDER BY created_at LIMIT 1";
    let home = first(connection, home, [&project], |row| row.get(0))?;
    let home = home.ok_or_else(|| ActError::not_found("coordinator", &project))?;
    let checkout = "SELECT path FROM folders WHERE task_id = ?1 AND state = 'ready' ORDER BY created_at, rowid LIMIT 1";
    let checkout = first(connection, checkout, [&task], |row| row.get(0))?;
    let waiting = "SELECT DISTINCT k.slug FROM node_attempts a JOIN nodes n ON n.id = a.node_id
      JOIN workflow_executions e ON e.id = n.execution_id JOIN runs r ON r.id = e.run_id JOIN tasks k ON k.id = r.task_id
      WHERE r.project_id = ?1 AND r.state = 'running' AND a.state = 'held' AND a.hold_reason = 'agent_unavailable'
        AND json_extract(a.output, '$.local.key') = ?2";
    let key = key_of(&info).unwrap_or_default();
    let waiting = rows(connection, waiting, [&project, key], |row| row.get(0))?;
    Ok(Around {
        project,
        task,
        slug,
        thread,
        home,
        checkout,
        waiting,
        info,
    })
}

impl Around {
    /// The coordinator's news of it.
    fn words(&self, home: &str) -> String {
        let (slug, waiting) = (&self.slug, self.waiting.join(", "));
        let agent = self.info.agent_id().unwrap_or("its agent");
        let detail = self.info.detail().unwrap_or_default();
        let mut lines = vec![format!(
            "Althar's news (the person pressed “Let the coordinator fix it” on {slug}'s card; not their own words): {agent} can't start on {slug}: {detail}"
        )];
        if let Some(path) = &self.checkout {
            lines.push(format!("Its checkout: {}.", home_shortened(path, home)));
        }
        if !waiting.is_empty() {
            lines.push(format!("Waiting on the same cause: {waiting}."));
        }
        let others = match waiting.is_empty() {
            true => "",
            false => " and each task waiting on it",
        };
        lines.extend([
            "Althar stopped it without retrying: this is on this computer, not the provider. Diagnose it from the error and the checkout.".to_owned(),
            "Where it is in the person’s checkout or on this computer and not in the repository’s tracked files (a stray or git-ignored file, a lock, a permission), fix it there: that is outside your folder, so ask the person first, as for anything outside it.".to_owned(),
            format!("Where it is in the repository’s tracked files, plan a small fix task (propose_plan, Small change) on an agent the cause doesn’t stop (not {agent}, where it is that agent’s own folder). Once it merges, bring main into {slug}{others} (update_branch), as their worktrees still hold the file till then."),
            format!("Once the cause is gone, try {slug}'s step again (answer_stuck_step, again); the tasks waiting on the same cause go on by themselves once theirs is gone too. Tell the person in a line what you found and what you did."),
        ]);
        lines.join("\n")
    }

    /// The call says when the coordinator was asked, and the task's thread that it was.
    fn asks(&self, writing: &Writing<'_>, id: &str, said: &Envelope) -> Result<(), ActError> {
        let key = key_of(&self.info);
        let mut cause = match self.info.json().get("cause") {
            Some(cause) if key.is_some() => cause.clone(),
            _ => fields! { "key" => "" },
        };
        cause.set_before("askedAt", writing.timestamp()?, &[]);
        let payload = self.info.clone().with("cause", cause).json().text();
        let revision = writing.change(id, &set!("attention_requests"; "payload" => payload))?;
        writing.record(&Fact {
            project_id: Some(&self.project),
            aggregate_type: AggregateType::AttentionRequest,
            aggregate_id: id,
            revision,
            kind: "attention_request.fix_asked",
            payload: fields! { "cause" if key },
            actor_id: &said.actor_id,
            command_id: Some(&said.command_id),
        })?;
        if let Some(thread) = &self.thread {
            let line = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => "Asked the coordinator to fix it.",
            );
            add_item(writing, &At::of(&self.project, thread), &line)?;
        }
        touch_card(writing, &self.task)
    }
}

impl Runs {
    /// Asks the coordinator, as `said`, to fix what a task's open call says stops its agent here: what it is to be told.
    /// Refused where the call isn't open, or is for something else.
    pub async fn ask_to_fix(
        &self,
        attention_id: &str,
        said: &Envelope,
    ) -> Result<AskedToFix, ActError> {
        let home = self.0.agents.base.computer.home.clone();
        let (id, said) = (attention_id.to_owned(), said.clone());
        let asked = self.0.write(move |writing| {
            let around = writing.read(|connection| around(connection, &id))?;
            around.asks(writing, &id, &said)?;
            Ok(AskedToFix {
                body: around.words(&home),
                thread_id: around.home,
            })
        });
        asked.await
    }
}
