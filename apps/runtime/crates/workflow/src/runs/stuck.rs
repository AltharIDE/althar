//! A step that needs the person (`stuckAsked`, `waitOnCause` and `sessionOnStep`, packages/runtime/src/workflow/runs/runs.ts;
//! docs/architecture/05): its attempt waits on them, and a call in the task says why. A run has one such call open at a time.

use althar_domain::{AggregateType, NodeAttemptState, kinds};
use althar_kit::clock::iso_of_millis;
use althar_record::rusqlite::Connection;
use althar_record::states::Move;
use althar_record::states::attention::open_attention;
use althar_record::states::node_attempts::{move_attempt, reopen_attempt};
use althar_record::{Writing, fields, set};
use althar_rt_place::agents::installs::start_cause::diagnose;
use althar_rt_place::connections::services::EVERY;
use althar_rt_place::scratch::{BuildsAs, builds_as};
use althar_rt_sessions::sessions::start_words::{SIGN_IN_ENDED, SIGNED_OUT};
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};

use super::record::Run;
use super::service::Inner;
use super::stuck_info::{StepKind, StuckInfo};

/// What a step's agent was last on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct WasOn {
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// The model and effort a step's agent last ran on, on the step's own thread.
pub(super) fn session_on_step(
    connection: &Connection,
    task_id: &str,
    step: StepKind,
    agent_id: &str,
) -> Result<WasOn, ReadError> {
    let kind = if step.is_the_leads() { "task" } else { "step" };
    let last = first(
        connection,
        "SELECT s.model, s.effort FROM provider_sessions s JOIN threads t ON t.id = s.thread_id
            WHERE t.task_id = ?1 AND t.kind = ?2 AND s.agent_id = ?3
            ORDER BY s.started_at DESC, s.rowid DESC LIMIT 1",
        [task_id, kind, agent_id],
        |row| {
            Ok(WasOn {
                model: row.get(0)?,
                effort: row.get(1)?,
            })
        },
    )?;
    Ok(last.unwrap_or_default())
}

/// Why an agent couldn't start, where signing it in again, or installing it, is the way on, which the call offers.
fn start_why(detail: Option<&str>) -> Option<&'static str> {
    let detail = detail?;
    match detail {
        SIGNED_OUT => Some("signed_out"),
        SIGN_IN_ENDED => Some("sign_in_ended"),
        _ if detail.contains(" isn't installed, or isn't on ") && detail.ends_with("'s PATH.") => {
            Some("not_installed")
        }
        _ => None,
    }
}

/// Another task of the project whose card asks the person about the same cause already.
fn asked_already(
    connection: &Connection,
    (project_id, task_id): (&str, &str),
    key: &str,
) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT k.title FROM attention_requests q JOIN tasks k ON k.id = q.task_id
              WHERE q.project_id = ?1 AND q.kind = 'stuck' AND q.state = 'open' AND q.task_id <> ?2
                AND json_extract(q.payload, '$.cause.key') = ?3
              ORDER BY q.created_at LIMIT 1",
        [project_id, task_id, key],
        |row| row.get(0),
    )
}

/// Whether what a step is asked about is still so.
pub(super) type Still = Box<dyn FnOnce(&Connection) -> Result<bool, ReadError> + Send>;

/// What came of asking the person about a step.
enum Asked {
    Now,
    /// Another task's call, by its title, asks about the same cause already.
    By(String),
    Not,
}

impl Inner {
    /// Asks the person about a step, or holds it on another task's call that says the same: whether it did. It doesn't where the
    /// step was asked about, or moved on, already.
    pub async fn stuck(
        &self,
        run: &Run,
        attempt_id: Option<&str>,
        asked: StuckInfo,
    ) -> Result<bool, ActError> {
        self.asks_about(run, attempt_id, (asked, false, None)).await
    }

    /// As [`Self::stuck`], of a step that needed the person and was let go on: it still waits on them as it stands, its call
    /// answered, and asks anew.
    pub async fn stuck_again(
        &self,
        run: &Run,
        attempt_id: &str,
        asked: StuckInfo,
    ) -> Result<bool, ActError> {
        self.asks_about(run, Some(attempt_id), (asked, true, None))
            .await
    }

    /// As [`Self::stuck`], where `still` says so as the call is kept.
    pub async fn stuck_while(
        &self,
        run: &Run,
        attempt_id: &str,
        asked: StuckInfo,
        still: Still,
    ) -> Result<bool, ActError> {
        self.asks_about(run, Some(attempt_id), (asked, false, Some(still)))
            .await
    }

    async fn asks_about(
        &self,
        run: &Run,
        attempt_id: Option<&str>,
        (asked, carried_on, still): (StuckInfo, bool, Option<Still>),
    ) -> Result<bool, ActError> {
        let mut told = asked;
        if told.why() == "failed_to_start"
            && let Some(why) = start_why(told.detail())
        {
            told = told.with("why", why);
        }
        // One that couldn't start, or whose service seemed to fail, for a reason on this computer stops for that (DEV-285).
        if matches!(told.why(), "failed_to_start" | "transient")
            && told.step() != StepKind::Publish
            && let Some(agent_id) = told.agent_id()
        {
            let said = told.detail().unwrap_or_default();
            let (base, accounts) = (&self.agents.base, &self.agents.accounts);
            if let Some(local) = diagnose(base, accounts, &run.task, agent_id, said).await {
                let cause = fields! { "key" => local.key, "path" if local.path };
                told = told
                    .with("why", "local_cause")
                    .with("detail", local.words)
                    .with("cause", cause);
            }
        }
        // The same cause on another task of the project, whose card says it already: this one waits on it, said once.
        let cause = match (told.why(), told.agent_id(), attempt_id, told.cause()) {
            ("local_cause", Some(_), Some(attempt_id), Some((key, _))) => {
                Some((attempt_id, key.to_owned()))
            }
            _ => None,
        };
        let (project, task) = (run.project.clone(), run.task.clone());
        let other = move |connection: &Connection, key: &str| {
            asked_already(connection, (&project, &task), key)
        };
        if let Some((attempt_id, key)) = cause.clone() {
            let other = other.clone();
            if let Some(title) = self.read(move |connection| other(connection, &key)).await? {
                let attempt = (attempt_id, carried_on);
                return self.waits_on_cause(run, attempt, &told, &title).await;
            }
        }
        // The model it was on, so handing the step on can leave out the one that failed.
        if told.step() != StepKind::Publish
            && !told.has("model")
            && let Some(agent_id) = told.agent_id().map(str::to_owned)
        {
            let (task, step) = (run.task.clone(), told.step());
            let on = self
                .read(move |connection| session_on_step(connection, &task, step, &agent_id))
                .await?;
            told = told
                .with_some("model", on.model)
                .with_some("effort", on.effort);
        }
        let named = match told.agent_id().filter(|_| told.why() == "local_cause") {
            None => None,
            Some(agent_id) => Some(self.limits().named(agent_id, None, None).await?.agent),
        };
        let (of, attempt) = (run.clone(), attempt_id.map(str::to_owned));
        let (system, person) = (
            self.instance.system_id.clone(),
            self.instance.person_id.clone(),
        );
        let (about, key) = (told.clone(), cause.as_ref().map(|(_, key)| key.clone()));
        let opened = self.write(move |writing| {
            let (run, told) = (of, about);
            if let Some(still) = still
                && !writing.read(|connection| still(connection).map_err(ActError::from))?
            {
                return Ok(Asked::Not);
            }
            // Asked by another's step meanwhile, as of two placed at once.
            if let Some(key) = key
                && let Some(title) =
                    writing.read(|connection| other(connection, &key).map_err(ActError::from))?
            {
                return Ok(Asked::By(title));
            }
            let of = (attempt.as_deref(), carried_on);
            if !asks(writing, &run, of, &told, (&system, &person))? {
                return Ok(Asked::Not);
            }
            touch_card(writing, &run.task)?;
            if let Some(agent) = named {
                said_once(writing, &run, &told, &agent, &person)?;
            }
            Ok(Asked::Now)
        });
        match (opened.await?, cause) {
            (Asked::By(title), Some((attempt_id, _))) => {
                self.waits_on_cause(run, (attempt_id, carried_on), &told, &title)
                    .await
            }
            (Asked::Now, _) => {
                // Its path is looked at from now on, as it may go with no one pressing anything.
                if told.why() == "local_cause" {
                    self.holds_changed.offer(());
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// A step whose agent can't start for the local cause another task of the project already asks the person about (DEV-285):
    /// it waits on that one, held as for the connection, rather than asking again; its thread says it once. It goes on once
    /// the cause is gone, or the other task's call is answered.
    async fn waits_on_cause(
        &self,
        run: &Run,
        (attempt_id, carried_on): (&str, bool),
        told: &StuckInfo,
        title: &str,
    ) -> Result<bool, ActError> {
        let agent_id = told.agent_id().unwrap_or_default().to_owned();
        let agent = self.limits().named(&agent_id, None, None).await?.agent;
        let words = told.detail().unwrap_or_default().to_owned();
        let (key, path) = told.cause().unwrap_or_default();
        let (key, path) = (key.to_owned(), path.map(str::to_owned));
        let model = told.model().map(str::to_owned);
        let said = content! { Notice;
            "source" => "runtime",
            "severity" => "info",
            "title" => format!("{agent} can't start: {words}"),
            "description" => format!("The same stops “{title}”, whose card offers the fix. This task goes on once it’s gone."),
        };
        let (run, attempt) = (run.clone(), attempt_id.to_owned());
        let system = self.instance.system_id.clone();
        let held = self.write(move |writing| {
            // Only a step still at work: both the agent's warning and its turn's end look into one failure, and the second to see
            // it finds the step held already, or gone on.
            if !run.is_at_work(writing, &attempt, carried_on)? || !run.reads_going(writing)? {
                return Ok(false);
            }
            let until = iso_of_millis(writing.millis() + EVERY.as_millis() as i64);
            let hold = fields! {
                "heldFor" => agent_id.clone(),
                "until" => until.clone(),
                "model" => model,
                "offline" => false,
                "tries" => 0,
                "service" => agent,
                "failure" => words.clone(),
                "local" => fields! { "words" => words, "key" => key.clone(), "path" if path },
            };
            let held = Move {
                to: NodeAttemptState::Held,
                set: set!("node_attempts";
                    "hold_reason" => "agent_unavailable".to_owned(),
                    "output" => hold.text(),
                ),
                by: "Runs.waitOnCause",
            };
            let revision = move_attempt(writing, &attempt, held)?;
            let payload = fields! {
                "reason" => "agent_unavailable",
                "agentId" => agent_id,
                "until" => until,
                "local" => key,
            };
            let of = (AggregateType::NodeAttempt, attempt.as_str(), revision);
            run.record(writing, &system, of, ("node_attempt.held", payload))?;
            run.say(writing, &said)?;
            touch_card(writing, &run.task)?;
            Ok(true)
        });
        let held = held.await?;
        if held {
            self.holds_changed.offer(());
        }
        Ok(held)
    }
}

/// Has a step wait on the person, with a call that says why: whether it did.
fn asks(
    writing: &Writing<'_>,
    run: &Run,
    (attempt_id, carried_on): (Option<&str>, bool),
    told: &StuckInfo,
    (system, person): (&str, &str),
) -> Result<bool, ActError> {
    let open = writing.read(|connection| {
        let open = "SELECT 1 FROM attention_requests WHERE task_id = ?1 AND kind = 'stuck' AND state = 'open'";
        first(connection, open, [&run.task], |_| Ok(())).map_err(ActError::from)
    })?;
    if open.is_some() {
        return Ok(false);
    }
    // An aside made a task just before its call to be made one was kept waits for nothing.
    if told.is_to_be_task() {
        let builds = |connection: &Connection| builds_as(connection, &run.task);
        if writing.read(|connection| builds(connection).map_err(ActError::from))? != BuildsAs::Never
        {
            return Ok(false);
        }
    }
    let state = match attempt_id {
        None => None,
        Some(id) => run.state_of(writing, id)?,
    };
    let state = state.as_deref().unwrap_or_default();
    // A run its task's stop suspended, or a step it cut short, asks nothing of the person: they stopped it.
    if !run.reads_going(writing)? || state == "cancelled" {
        return Ok(false);
    }
    // A local cause is asked about only for a step still at work: the second look into one failure finds it held on another
    // task's call, or asked about, already.
    if told.why() == "local_cause"
        && let Some(attempt_id) = attempt_id
        && !run.is_at_work(writing, attempt_id, carried_on)?
    {
        return Ok(false);
    }
    if let Some(attempt_id) = attempt_id {
        // One that couldn't start, failed at work, or was held for a limit and whose handover didn't go through, waits on the
        // person; one the hand-over ended, as a review's or publishing's, waits again as when the person's answer fails to carry
        // on, unless another attempt took its place: then there is nothing to ask about it. One that ended otherwise meanwhile
        // moved on.
        let revision = match state {
            "failed" => reopen_attempt(writing, attempt_id, "Runs.stuckAsked")?,
            "admitted" | "running" | "held" | "waiting_attention" => {
                let waits = Move {
                    to: NodeAttemptState::WaitingAttention,
                    set: set!("node_attempts"; "hold_reason" => None::<String>),
                    by: "Runs.stuckAsked",
                };
                Some(move_attempt(writing, attempt_id, waits)?)
            }
            _ => None,
        };
        let Some(revision) = revision else {
            return Ok(false);
        };
        let of = (AggregateType::NodeAttempt, attempt_id, revision);
        let waits = ("node_attempt.waiting_attention", told.json().clone());
        run.record(writing, system, of, waits)?;
    }
    let id = writing.id::<kinds::AttentionRequest>()?;
    let call = set!("attention_requests";
        "id" => id.clone(),
        "project_id" => run.project.clone(),
        "task_id" => run.task.clone(),
        "node_attempt_id" => attempt_id.map(str::to_owned),
        "kind" => "stuck".to_owned(),
        "addressee_actor_id" => person.to_owned(),
        "payload" => told.json().text(),
        "created_at" => writing.timestamp()?,
    );
    open_attention(writing, call, "Runs.stuckAsked")?;
    let of = (AggregateType::AttentionRequest, id.as_str(), 1);
    let opened = ("attention_request.opened", told.json().clone());
    run.record(writing, system, of, opened)?;
    Ok(true)
}

/// A local cause is said once for the project, in the coordinator's thread, where the person looks across tasks.
fn said_once(
    writing: &Writing<'_>,
    run: &Run,
    told: &StuckInfo,
    agent: &str,
    person: &str,
) -> Result<(), ActError> {
    let (home, title): (Option<String>, Option<String>) = writing.read(|connection| {
        let home = "SELECT id FROM threads WHERE project_id = ?1 AND kind = 'coordinator' AND owner_actor_id = ?2";
        let home = first(connection, home, [run.project.as_str(), person], |row| {
            row.get(0)
        })?;
        let title = "SELECT title FROM tasks WHERE id = ?1";
        let title = first(connection, title, [&run.task], |row| row.get(0))?;
        Ok::<_, ActError>((home, title))
    })?;
    let Some(home) = home else {
        return Ok(());
    };
    let title = title.as_deref().unwrap_or("a task");
    let said = content! { Notice;
        "source" => "runtime",
        "severity" => "error",
        "title" => format!("{agent} can't start: {}", told.detail().unwrap_or_default()),
        "description" => format!("It stopped “{title}” without retrying, and stops any other task here the same way. Its card offers the coordinator’s fix."),
    };
    add_item(writing, &At::of(&run.project, &home), &said).map(drop)
}
