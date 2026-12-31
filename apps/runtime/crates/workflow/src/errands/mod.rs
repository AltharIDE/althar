//! What the person asked for that takes more than one turn (ADR-081, task 4; packages/runtime/src/connections/errands/
//! errands.ts): each kept as an errand of steps with what every one waits for, so it goes on over turns, sessions and restarts.
//! So far those kept from a press of the person's in the window, whose steps Althar takes itself; keeping, resuming and calling
//! off an errand from an agent's tools come with those tools.

pub mod kept;
pub mod taking;
pub mod word;

use std::collections::BTreeSet;

use althar_domain::AggregateType;
use althar_kit::background::KeyedLock;
use althar_kit::clock::SharedClock;
use althar_record::json::{Json, sha256_hex};
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Ledger, Writing, fields, set, sql};
use althar_rt_place::errands::notes::{
    OfTask, Standing, called_off_note, held_note, kept_note, merges_left,
};
use althar_rt_place::errands::step_notes::StepNote;
use althar_rt_place::errands::step_words::{Plain, SaidStep};
use althar_rt_read::standing::errands::{TaskWaits, awaits_a_task, task_waits};
use althar_rt_store::cards::touch_task;
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads, content};

pub use self::kept::{CALLED_OFF, PRESSED, Row, State, Step, ToKeep, Wait, stable};
use self::kept::{errand_of, steps_of};
use crate::changes::records::json_of;
use crate::outward::Outside;

/// Why an errand is held whose task can't come to what it waits for any more, before the reason itself.
const UNREACHABLE: &str = "An errand step can no longer be reached.";

/// A step's waits for its task's results, as they stand: those met, and what to wake a thread with.
#[derive(Clone, Debug, Default)]
pub struct TaskNews {
    /// Each step whose task's results have all come: `<errand>/<step>`.
    pub ready: Vec<String>,
    pub wakes: Vec<(String, String)>,
}

/// The errands kept, and what becomes of them.
pub struct Errands {
    pub(super) ledger: Ledger,
    pub(super) reads: Reads,
    pub(super) instance: Instance,
    pub(super) outside: Outside,
    pub(super) clock: SharedClock,
    /// One call at a time on the same intent.
    pub(super) locks: KeyedLock,
}

impl Errands {
    pub fn new(ledger: Ledger, instance: Instance, launch_id: String, clock: SharedClock) -> Self {
        let outside = Outside {
            ledger: ledger.clone(),
            launch_id,
            system_id: instance.system_id.clone(),
        };
        Self {
            reads: Reads::new(ledger.store().clone()),
            ledger,
            instance,
            outside,
            clock,
            locks: KeyedLock::default(),
        }
    }

    /// Keeps an errand from a press of the person's in the window, in `thread_id`: the press is their word, so its steps are
    /// taken by Althar itself as they come due, with no agent's turn. A press sent again adopts the errand it kept. Kept only
    /// where `stands` says so in the transaction that keeps it: none where it doesn't.
    pub async fn keep_pressed(
        &self,
        (project_id, thread_id): (String, String),
        press_id: &str,
        words: &'static str,
        steps: Vec<ToKeep>,
        stands: impl FnOnce(&Writing<'_>) -> Result<bool, ActError> + Send + 'static,
    ) -> Result<Option<String>, ActError> {
        let message_id = format!("{PRESSED}{press_id}");
        let system = self.instance.system_id.clone();
        let keeping = move |writing: &Writing<'_>| {
            if !stands(writing)? {
                return Ok(None);
            }
            let on: BTreeSet<String> = steps.iter().map(|step| step.task_id.clone()).collect();
            let steps: Vec<Json> = steps.iter().map(ToKeep::json).collect();
            let asked = Json::List(vec![message_id.as_str().into(), Json::List(steps.clone())]);
            let id = format!("errand_{}", sha256_hex(&stable(&asked)));
            let there = seen_in(writing, |connection| errand_of(connection, &id))?;
            if there.is_some() {
                return Ok::<_, ActError>(Some(id));
            }
            let at = writing.timestamp()?;
            writing.insert(&set!("errands";
                "id" => id.clone(),
                "project_id" => project_id.clone(),
                "thread_id" => thread_id.clone(),
                "message_id" => message_id.clone(),
                "words" => words.to_owned(),
                "state" => "open".to_owned(),
                "reason" => None::<String>,
                "created_at" => at.clone(),
                "news_at" => at,
            ))?;
            for (at, step) in (1_i64..).zip(&steps) {
                let text = |name: &str| step.text_of(name).map(str::to_owned);
                let kept = |name: &str| stable(step.get(name).unwrap_or(&Json::Null));
                writing.insert(&set!("errand_steps";
                    "errand_id" => id.clone(),
                    "project_id" => project_id.clone(),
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
            let payload =
                fields! { "messageId" => message_id.as_str(), "steps" => Json::List(steps) };
            let of = (project_id.as_str(), id.as_str(), 1);
            fact(writing, of, "errand.kept", payload, &system)?;
            let Some(row) = seen_in(writing, |connection| errand_of(connection, &id))? else {
                return Ok(None);
            };
            let said = said_of(&seen_in(writing, |connection| steps_of(connection, &id))?);
            // A press says what it keeps, not what the person said: they pressed it.
            let kept = StepNote {
                details: None,
                ..kept_note(words, &said)
            };
            say(writing, &row, &kept, true)?;
            // Once more for its card, as the TypeScript's is told.
            for task_id in on {
                touch_task(writing, &task_id)?;
            }
            Ok(Some(id))
        };
        self.ledger.write(None, keeping).await
    }

    /// Calls an errand off from the runtime, with why, where it can't go on as asked: a press's merge whose checks failed, say.
    pub async fn call_off(&self, errand_id: &str, reason: &str) -> Result<(), ActError> {
        self.end(errand_id, State::Cancelled, reason).await
    }

    /// Calls one off as the person's own press says (Don't merge), which its line says plainly.
    pub async fn call_off_for_them(&self, errand_id: &str) -> Result<(), ActError> {
        self.end(errand_id, State::Cancelled, CALLED_OFF).await
    }

    /// Holds an open errand until the person's word.
    pub async fn pause(&self, errand_id: &str, reason: &str) -> Result<(), ActError> {
        self.end(errand_id, State::Paused, reason).await
    }

    /// Its host was read as no longer set to do what was asked of it at `target`, so a merge it had only taken didn't land: asked
    /// for again, it is asked anew rather than waited for.
    pub async fn let_go(&self, project_id: &str, target: &str) -> Result<(), ActError> {
        let (project, target) = (project_id.to_owned(), target.to_owned());
        let settling = move |writing: &Writing<'_>| {
            let taken: Vec<(String, String)> = seen_in(writing, |connection| {
                rows(
                    connection,
                    "SELECT id, work_item_id FROM mutation_receipts WHERE project_id = ?1 AND target = ?2 AND operation = ?3
                        AND state = 'uncertain' AND json_extract(response, '$.pending') = 1",
                    [project.as_str(), &target, taking::MERGE],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
            })?;
            for (receipt, work) in taken {
                let at = writing.timestamp()?;
                writing.change(
                    &receipt,
                    &set!("mutation_receipts";
                        "state" => "failed".to_owned(),
                        "said_at" => None::<String>,
                        "response" => None::<String>,
                    ),
                )?;
                let work_failed =
                    set!("work_items"; "state" => "failed".to_owned(), "updated_at" => at);
                writing.change(&work, &work_failed)?;
            }
            Ok::<_, ActError>(())
        };
        self.ledger.write(None, settling).await
    }

    async fn end(&self, errand_id: &str, state: State, reason: &str) -> Result<(), ActError> {
        let (id, reason) = (errand_id.to_owned(), reason.to_owned());
        let system = self.instance.system_id.clone();
        let ending = move |writing: &Writing<'_>| {
            let Some(row) = seen_in(writing, |connection| errand_of(connection, &id))? else {
                return Ok(());
            };
            let goes = match state {
                State::Paused => row.state == State::Open,
                _ => matches!(row.state, State::Open | State::Paused),
            };
            if goes {
                move_to(writing, &row, state, (Some(&reason), None), &system)?;
            }
            Ok::<_, ActError>(())
        };
        self.ledger.write(None, ending).await
    }

    /// How the next steps' waits for their tasks' results stand, read before the merge line and the release watchers run. One
    /// that can't be met any more holds its errand, saying why. A step of any other tool is due once they are met: its thread is
    /// woken for it each hour it isn't taken, where agents run here (`hears`).
    pub async fn task_news(&self, project_id: &str, hears: bool) -> Result<TaskNews, ActError> {
        let project = project_id.to_owned();
        let due = self
            .reads
            .run(Lane::Background, move |connection| {
                let steps: Vec<(String, String)> = rows(
                    connection,
                    "SELECT e.id, s.step_key FROM errands e JOIN errand_steps s ON s.errand_id = e.id
                        WHERE e.project_id = ?1 AND e.state = 'open' AND s.state = 'waiting'
                          AND NOT EXISTS (SELECT 1 FROM errand_steps earlier WHERE earlier.errand_id = e.id
                            AND earlier.position < s.position AND earlier.state <> 'done')
                        ORDER BY e.created_at, e.rowid",
                    [project],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )?;
                let mut due = Vec::new();
                for (id, key) in steps {
                    let step = steps_of(connection, &id)?.into_iter().find(|step| step.key == key);
                    if step.is_some_and(|step| awaits_a_task(&step.waits)) {
                        due.push((id, key));
                    }
                }
                Ok(due)
            })
            .await?;
        if due.is_empty() {
            return Ok(TaskNews::default());
        }
        let system = self.instance.system_id.clone();
        let reading = move |writing: &Writing<'_>| {
            let mut news = TaskNews::default();
            for (id, key) in due {
                let found = seen_in(writing, |connection| {
                    let row = errand_of(connection, &id)?.filter(|row| row.state == State::Open);
                    let step = steps_of(connection, &id)?
                        .into_iter()
                        .find(|step| step.key == key && !step.done);
                    let Some((row, step)) = row.zip(step) else {
                        return Ok(None);
                    };
                    let waits = task_waits(connection, &row.project_id, &step.waits)?;
                    Ok(Some((row, step, waits)))
                });
                let Some((row, step, waits)) = found? else {
                    continue;
                };
                match waits {
                    TaskWaits::Unreachable(why) => {
                        let reason = format!("{UNREACHABLE} {why}");
                        let plain = Plain {
                            why,
                            can: Some("Ask again with a different wait.".to_owned()),
                        };
                        let why = (Some(reason.as_str()), Some(&plain));
                        move_to(writing, &row, State::Paused, why, &system)?;
                    }
                    TaskWaits::Waiting => {}
                    TaskWaits::Ready => {
                        news.ready.push(format!("{id}/{key}"));
                        if let Some(body) = taking::due_now(writing, &row, &step, hears)? {
                            news.wakes.push((row.thread_id, body));
                        }
                    }
                }
            }
            Ok::<_, ActError>(news)
        };
        self.ledger.write(None, reading).await
    }
}

/// Reads the store as a write sees it.
pub(crate) fn seen_in<T>(
    writing: &Writing<'_>,
    read: impl FnOnce(&Connection) -> Result<T, ReadError>,
) -> Result<T, ActError> {
    writing.read(|connection| read(connection).map_err(ActError::from))
}

/// A step as kept, for the lines the person reads.
pub(super) fn said_of(steps: &[Step]) -> Vec<SaidStep> {
    steps.iter().map(|step| step.said.clone()).collect()
}

fn fact(
    writing: &Writing<'_>,
    (project_id, id, revision): (&str, &str, i64),
    kind: &'static str,
    payload: Json,
    system_id: &str,
) -> Result<(), ActError> {
    writing.record(&Fact {
        project_id: Some(project_id),
        aggregate_type: AggregateType::Errand,
        aggregate_id: id,
        revision,
        kind,
        payload,
        actor_id: system_id,
        command_id: None,
    })?;
    Ok(())
}

/// Moves an errand to `state`, with why, and says so in its line: what is left of it, and why in words the person knows; the
/// reason itself stays on the errand, for the agents. Done, its last step's note says so.
pub(super) fn move_to(
    writing: &Writing<'_>,
    row: &Row,
    state: State,
    (reason, plain): (Option<&str>, Option<&Plain>),
    system_id: &str,
) -> Result<(), ActError> {
    let mut set = set!("errands";
        "state" => state.word().to_owned(),
        "reason" => reason.map(str::to_owned),
    );
    if state == State::Paused {
        let last = "SELECT coalesce(max(sequence), 0) FROM user_inputs WHERE thread_id = ?1";
        let last: Option<i64> = seen_in(writing, |connection| {
            first(connection, last, [&row.thread_id], |row| row.get(0))
        })?;
        // Held anew, it reminds the person once more.
        set = set
            .with("paused_after_sequence", last.unwrap_or_default())
            .with("reminded_at", None::<String>);
    }
    let revision = writing.change(&row.id, &set)?;
    let kind = match state {
        State::Open => "errand.open",
        State::Paused => "errand.paused",
        State::Done => "errand.done",
        State::Cancelled => "errand.cancelled",
    };
    let payload = fields! { "reason" => reason.map_or(Json::Null, Json::from) };
    let of = (row.project_id.as_str(), row.id.as_str(), revision);
    fact(writing, of, kind, payload, system_id)?;
    let steps = seen_in(writing, |connection| steps_of(connection, &row.id))?;
    let left: Vec<Step> = steps.into_iter().filter(|step| !step.done).collect();
    let left = said_of(&left);
    match state {
        State::Paused => say(writing, row, &held_note(&left, reason, plain), false),
        State::Cancelled => {
            let theirs = reason == Some(CALLED_OFF);
            say(writing, row, &called_off_note(&left, reason, theirs), false)
        }
        State::Open | State::Done => Ok(()),
    }
}

/// An errand's line, in its thread and its tasks'. In its own thread, one of an errand that only merges says what is left to
/// merge, so the thread can fold it into its merging line; `quiet` where it only says the errand moved on, not what needs the
/// person. Called off, nothing is left: the line stays, and the merging line lets go of it. Its tasks' threads, which hold no
/// merge card of their own, get it as a plain line, so what became of the merge stays there to read.
pub(super) fn say(
    writing: &Writing<'_>,
    row: &Row,
    note: &StepNote,
    quiet: bool,
) -> Result<(), ActError> {
    let (standing, tasks) = seen_in(writing, |connection| {
        let state = errand_of(connection, &row.id)?.map(|now| now.state);
        let gone = state == Some(State::Cancelled);
        let mut standing = Vec::new();
        for step in steps_of(connection, &row.id)? {
            let task = match step.task_id {
                None => None,
                Some(id) => {
                    let titled = "SELECT title FROM tasks WHERE id = ?1";
                    let title = first(connection, titled, [&id], |row| row.get(0))?;
                    Some(OfTask { id, title })
                }
            };
            standing.push(Standing {
                step: step.said,
                done: step.done || gone,
                task,
            });
        }
        let tasks: Vec<(String, String)> = rows(
            connection,
            "SELECT DISTINCT s.task_id, t.id AS thread_id FROM errand_steps s
                JOIN threads t ON t.task_id = s.task_id AND t.kind = 'task' WHERE s.errand_id = ?1",
            [&row.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok((standing, tasks))
    })?;
    let merges = merges_left(&standing);
    let errand = merges.map(|merges| {
        let merges = merges.iter().map(json_of).collect();
        fields! { "id" => row.id.as_str(), "quiet" => quiet, "merges" => Json::List(merges) }
    });
    let place = At::of(&row.project_id, &row.thread_id);
    add_item(writing, &place, &content_of(note, errand))?;
    for (task_id, thread_id) in tasks {
        if thread_id != row.thread_id {
            let place = At::of(&row.project_id, &thread_id);
            add_item(writing, &place, &content_of(note, None))?;
        }
        touch_task(writing, &task_id)?;
    }
    Ok(())
}

fn content_of(note: &StepNote, errand: Option<Json>) -> Content {
    let links = (!note.links.is_empty()).then(|| json_of(&note.links));
    content!(Notice;
        "source" => "runtime",
        "severity" => "info",
        "title" => note.title.as_str(),
        "description" => Json::Null,
        "links" if links,
        "details" if note.details.as_deref(),
        "errand" if errand,
    )
}

/// A step is done.
pub(super) fn step_done(writing: &Writing<'_>, id: &str, key: &str) -> Result<(), ActError> {
    let done =
        sql!("UPDATE errand_steps SET state = 'done' WHERE errand_id = ?1 AND step_key = ?2");
    writing.run(done, [id, key])?;
    Ok(())
}
