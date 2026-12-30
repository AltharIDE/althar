//! What the coordinator, or a task's lead, does to a task as a whole (`act`, packages/runtime/src/coordinator/taskActions.ts;
//! ADR-097): done at once, in any turn, with a line in the caller's thread and in the task's saying who made it and why. What
//! can't be undone acts only on the person's own message in this turn, which the call names, and its lines quote it; in
//! another turn nothing happens, and it says so.

use std::sync::Arc;
use std::time::Duration;

use althar_domain::AggregateType;
use althar_kit::js;
use althar_record::json::Json as Kept;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, fields};
use althar_rt_read::tools::session;
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError, content};
use althar_rt_workflow::errands::stable;
use althar_rt_workflow::failed::Failed;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::planner::{Planner, Planning, parent_of, text};
use crate::moving::{Given, Moves, Named, NotMoved, Outcome, TaskMove, Word, quoted};

/// How long a lead told to discard its own task may take to end its turn, before it is discarded all the same.
const ENDS_WITHIN: Duration = Duration::from_secs(2 * 60);

/// What a move is asked with, beyond the task.
#[derive(Default)]
pub(super) struct Asked<'a> {
    /// It can't be undone, so it takes the person's word: their message in this turn, by its id where the call names one.
    pub word: Option<Option<&'a str>>,
    pub given: Given,
    /// Why the coordinator or lead did it, said in both threads where it didn't act on the person's word.
    pub why: Option<&'a str>,
    /// Stopping it, the task its work goes on in: its card then reads as folded into that one.
    pub into: Option<Named>,
}

/// Why a move was made, where it didn't act on the person's word: after the line, as the agent said it.
pub(super) fn because_of(why: Option<&str>) -> String {
    match js::trim(why.unwrap_or_default()) {
        "" => String::new(),
        why => format!(": {}", why.strip_suffix('.').unwrap_or(why)),
    }
}

/// A line in a thread, as Althar says what happened.
pub(super) fn line(title: String) -> Content {
    content!(Notice; "source" => "runtime", "severity" => "info", "title" => title)
}

/// Whether the caller's own thread says what it did to another task: the coordinator's does, as its record of the board; a
/// task lead's doesn't, as its chat shows only what is about its own task (its call is there already), and the other task's
/// does.
fn hears_of(access: &Access, task: &Named) -> bool {
    access.thread_id != task.thread_id && access.role != Role::Lead
}

/// Which threads carry the line a task action leaves, for the words a tool answers with.
pub(super) fn threads_saying(access: &Access, task: &Named) -> &'static str {
    match hears_of(access, task) {
        true => "Both threads have a line saying so",
        false => "Its thread has a line saying so",
    }
}

fn role_word(role: Role) -> &'static str {
    match role {
        Role::Coordinator => "coordinator",
        Role::Lead => "lead",
        Role::Reviewer => "reviewer",
    }
}

/// The tool a move that takes the person's word is made with, which an errand's steps name.
fn tool_of(asked: TaskMove) -> &'static str {
    match asked {
        TaskMove::Done | TaskMove::MergeHere => "accept_task",
        TaskMove::PushHere => "push_accepted_task",
        TaskMove::AsIs | TaskMove::SkipReview | TaskMove::Again | TaskMove::HandOn => {
            "answer_stuck_step"
        }
        asked => asked.as_str(),
    }
}

/// The person's words in the message named, where they stand for the move now (`stands`, connections/errands/errands.ts): the
/// turn is live and theirs, the message is one of its own, and no errand of it was paused or called off.
fn stands(
    connection: &Connection,
    access: &Access,
    (message, asked): (&str, TaskMove),
    task: (&str, &str),
) -> Result<Result<String, &'static str>, ReadError> {
    let turn = session::turn(connection, access)?;
    if turn.id.is_none() {
        return Ok(Err("An asked-for tool runs only during a live turn."));
    }
    let theirs = turn.by_person && turn.messages.iter().any(|one| one == message);
    if access.role == Role::Reviewer || !theirs {
        return Ok(Err(
            "This needs the person's message in this turn, from the window or a paired device. News and socket messages cannot give their word.",
        ));
    }
    let said = "SELECT body FROM user_inputs WHERE id = ?1";
    let said: Option<String> = first(connection, said, [message], |row| row.get(0))?;
    let held = "SELECT e.id FROM errands e JOIN errand_steps s ON s.errand_id = e.id
      WHERE e.project_id = ?1 AND e.thread_id = ?2 AND e.message_id = ?3
        AND e.state IN ('paused', 'cancelled') AND s.tool = ?4
        AND ((s.target = ?5 AND s.request = ?6) OR s.task_id = ?7)
      LIMIT 1";
    let request = stable(&fields! { "move" => asked.as_str() });
    let (task_id, slug) = task;
    let named = [
        &access.project_id,
        &access.thread_id,
        message,
        tool_of(asked),
        slug,
        &request,
        task_id,
    ];
    if first(connection, held, named, |_| Ok(()))?.is_some() {
        return Ok(Err(
            "This word’s errand was paused or called off. The person needs to say so again.",
        ));
    }
    Ok(Ok(said.unwrap_or_default()))
}

/// The word a move is made on, read again as it is asked.
async fn still(
    moves: &Moves,
    access: Access,
    (message, asked): (String, TaskMove),
    task: Named,
) -> Result<String, Failed> {
    let read = moves.read(move |connection| {
        stands(
            connection,
            &access,
            (&message, asked),
            (&task.id, &task.slug),
        )
    });
    read.await?.map_err(|why| Failed::Refused(why.into()))
}

impl Planner {
    /// Why a move wasn't made, in the runtime's words.
    pub(super) fn not_moved(&self, error: NotMoved) -> Failure {
        match error {
            NotMoved::Session(error) => self.session_failed(error),
            NotMoved::Failed(Failed::Refused(words)) => Failure::Refused(words.into_owned()),
            NotMoved::Failed(Failed::Act(error)) => self.failed(error),
            NotMoved::Failed(error) => Failure::Failed((self.says_change)(error)),
        }
    }

    /// Who a move is recorded as done by: the coordinator, or Althar for a lead.
    pub(super) fn actor_of(&self, access: &Access) -> String {
        let instance = &self.parts.instance;
        match access.role {
            Role::Lead => instance.system_id.clone(),
            _ => instance.coordinator_id.clone(),
        }
    }

    /// The task a call names, or, from a lead that names none, its own; the coordinator names one.
    pub(super) async fn named(
        &self,
        access: &Access,
        reference: Option<&str>,
    ) -> Result<Named, Failure> {
        let named = reference.filter(|named| !js::trim(named).is_empty());
        match named.or(parent_of(access)) {
            Some(reference) => self.task_of(access, reference).await,
            None => Err(Failure::Refused(
                "Name the task, by its slug as list_tasks shows it.".to_owned(),
            )),
        }
    }

    /// Who did a move, as the task's thread says it: its own lead, the coordinator, or the lead of the task it came from.
    pub(super) async fn who_of(&self, access: &Access, task: &Named) -> Result<String, Failure> {
        let Some(own) = parent_of(access) else {
            return Ok("The coordinator".to_owned());
        };
        if own == task.id {
            return Ok("Its lead".to_owned());
        }
        Ok(match self.own_title(access).await? {
            Some(title) => format!("The lead of “{title}”"),
            None => "Another task’s lead".to_owned(),
        })
    }

    /// A line in the caller's thread, where it says what it does to other tasks, and in the task's (`lines`); and a fact of the
    /// task, where the board reads one.
    pub(super) async fn says_both(
        &self,
        access: &Access,
        task: &Named,
        lines: Option<(String, String)>,
        fact: Option<(&'static str, Kept)>,
    ) -> Result<(), Failure> {
        let project_id = access.project_id.clone();
        let mut said = Vec::new();
        if let Some((what, here)) = lines {
            if hears_of(access, task) {
                said.push((At::of(&project_id, &access.thread_id), line(what)));
            }
            said.push((At::of(&project_id, &task.thread_id), line(here)));
        }
        let (id, by) = (task.id.clone(), self.actor_of(access));
        self.write(move |writing| {
            for (at, line) in said {
                add_item(writing, &at, &line)?;
            }
            let Some((kind, payload)) = fact else {
                return Ok(());
            };
            let revision = writing.read(|connection| {
                let revision = "SELECT revision FROM tasks WHERE id = ?1";
                first(connection, revision, [&id], |row| row.get(0)).map_err(ActError::from)
            })?;
            writing.record(&Fact {
                project_id: Some(&project_id),
                aggregate_type: AggregateType::Task,
                aggregate_id: &id,
                revision: revision.unwrap_or(1),
                kind,
                payload,
                actor_id: &by,
                command_id: None,
            })?;
            Ok(())
        })
        .await
    }

    /// The person's words for a move that can't be undone, and what asks again whether they stand. None in a turn of anything but
    /// a message of theirs: news, a lead, Althar or a socket started it.
    async fn word_of(
        &self,
        access: &Access,
        message: Option<&str>,
        (task, asked): (&Named, TaskMove),
    ) -> Result<Option<(String, Word)>, Failure> {
        let live = access.clone();
        let turn = self.read(move |connection| session::turn(connection, &live));
        let turn = turn.await?;
        if access.role == Role::Reviewer || !turn.by_person {
            return Ok(None);
        }
        let named = message.filter(|message| turn.messages.iter().any(|one| one == message));
        let Some(message) = named else {
            return Err(Failure::Refused(
                "Name the person's message in this turn that asks it (message, from read_turn): this acts only on their own word.".to_owned(),
            ));
        };
        let (moves, access) = (self.moves.clone(), access.clone());
        let (on, task) = ((message.to_owned(), asked), task.clone());
        let words = still(&moves, access.clone(), on.clone(), task.clone()).await;
        let words = words.map_err(|error| self.not_moved(error.into()))?;
        let stands: Word = Arc::new(move || {
            let (moves, access) = (moves.clone(), access.clone());
            let (on, task) = (on.clone(), task.clone());
            Box::pin(async move { still(&moves, access, on, task).await.map(drop) })
        });
        Ok(Some((words, stands)))
    }

    /// A lead discarding its own task: as its turn ends, as its agents stop then, so its word on it reaches the person.
    async fn discards_own(&self, access: &Access, task: Named) -> Result<Answer, Failure> {
        let standing = self.moves.standing(&task.id).await;
        let standing = standing.map_err(|error| self.failed(error))?;
        match standing.state.as_str() {
            "abandoned" => return Ok(Answer::Text("It is discarded already.".to_owned())),
            "done" => {
                return Ok(Answer::Text(
                    "It is done already: it is in Settled, so there is nothing to discard."
                        .to_owned(),
                ));
            }
            _ => {}
        }
        let (moves, by) = (self.moves.clone(), self.actor_of(access));
        let work = async move {
            moves
                .sessions
                .until_idle(&task.thread_id, ENDS_WITHIN)
                .await;
            let discarded = moves.perform(&task, TaskMove::Discard, &by, Given::default());
            if let Err(error) = discarded.await {
                tracing::warn!(%error, "Could not discard a task its lead was told to");
            }
        };
        (self.background).fork("TaskActions.discardsOwn", &self.scope, work);
        Ok(Answer::Text("It is discarded as your turn ends: it moves to Settled, its agents stop, and its work stays on this computer. End your turn with a sentence saying so.".to_owned()))
    }

    /// Does a move asked of the coordinator or a lead.
    pub(super) async fn acts(
        &self,
        access: &Access,
        task: &Named,
        asked: TaskMove,
        with: Asked<'_>,
    ) -> Result<String, Failure> {
        let slug = &task.slug;
        let word = match with.word {
            None => None,
            Some(message) => {
                let word = self.word_of(access, message, (task, asked)).await?;
                Some(word.ok_or_else(|| Failure::Refused(format!(
                    "This can't be undone, so it acts only on the person's own message in this turn, from the window or a paired device: nothing changed. Tell the person; they can do it from {slug}'s card themselves, or ask you in a message."
                )))?)
            }
        };
        let (words, stands) = word.unzip();
        let given = Given {
            stands,
            ..with.given
        };
        let by = self.actor_of(access);
        let moved = Box::pin(self.moves.perform(task, asked, &by, given)).await;
        let outcome = moved.map_err(|error| self.not_moved(error))?;
        let why = with.why.map(js::trim).filter(|why| !why.is_empty());
        // Stopped already, a stop that says why, or where its work went, says so on its card: nothing else changes.
        let noted = matches!(outcome, Outcome::Nothing(_))
            && asked == TaskMove::Stop
            && (why.is_some() || with.into.is_some())
            && (self.moves.is_stopped(&task.id).await).map_err(|error| self.failed(error))?;
        let said = match outcome {
            Outcome::Nothing(said) if !noted => return Ok(format!("Nothing changed: {said}")),
            Outcome::Done(said) | Outcome::Nothing(said) => said,
        };
        let suffix = match &words {
            Some(words) => format!(", as you asked: {}", quoted(words)),
            None => {
                let into = with.into.as_ref();
                let into = into.map(|into| format!(", its work going on in “{}”", into.title));
                format!("{}{}", into.unwrap_or_default(), because_of(why))
            }
        };
        let kind = match words {
            None => "task.moved",
            Some(_) => "task.moved_on_word",
        };
        let payload = fields! {
            "move" => asked.as_str(),
            "words" if words,
            "why" if why,
            "into" if with.into.as_ref().map(|into| into.id.as_str()),
            // Said of a task stopped already: a reason or a fold, never who stopped it.
            "noted" if noted.then_some(true),
            "by" => role_word(access.role),
            // The task whose lead did it, so its card can name that task.
            "from" if parent_of(access),
        };
        if noted {
            self.says_both(access, task, None, Some((kind, payload)))
                .await?;
            return Ok(match &with.into {
                None => format!("{slug} was stopped already: its card now says why."),
                Some(into) => format!(
                    "{slug} was stopped already: its card now says its work went on in {}.",
                    into.slug
                ),
            });
        }
        let lines = (
            format!("{}{suffix}", asked.did(&format!("“{}”", task.title))),
            format!(
                "{} {}{suffix}",
                self.who_of(access, task).await?,
                asked.did_here()
            ),
        );
        self.says_both(access, task, Some(lines), Some((kind, payload)))
            .await?;
        Ok(format!(
            "{said} {}; say it in a sentence.",
            threads_saying(access, task)
        ))
    }

    /// The same, for a call: what a lead may not do to its own task while it works on it is stopping or holding itself.
    /// Settling it is fine.
    async fn acts_for(
        &self,
        access: &Access,
        task: Named,
        asked: TaskMove,
        with: Asked<'_>,
    ) -> Result<Answer, Failure> {
        if parent_of(access) == Some(task.id.as_str()) {
            let refused = [
                TaskMove::Stop,
                TaskMove::StopTurn,
                TaskMove::Hold,
                TaskMove::Restart,
            ];
            if refused.contains(&asked) {
                return Err(Failure::Refused(format!(
                    "{} is your own task: you can't stop, hold or restart it from inside. End your turn instead, and say why.",
                    task.slug
                )));
            }
            if asked == TaskMove::Discard {
                return self.discards_own(access, task).await;
            }
        }
        let said = self.acts(access, &task, asked, with).await?;
        Ok(Answer::Text(said))
    }
}

/// A move of the task a call names, with why.
async fn asked_of(planning: Planning, call: Call, asked: TaskMove) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or(Json::Null);
    let named = text(&given, "task").unwrap_or_default();
    let task = planner.task_of(&call.access, named).await?;
    let with = Asked {
        why: text(&given, "why"),
        ..Asked::default()
    };
    Box::pin(planner.acts_for(&call.access, task, asked, with)).await
}

/// `stop_task`.
pub(super) async fn stop_task(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or(Json::Null);
    let access = &call.access;
    let named = text(&given, "task").unwrap_or_default();
    let into = text(&given, "into").filter(|into| !js::trim(into).is_empty());
    let into = match into {
        Some(into) => Some(planner.task_of(access, into).await?),
        None => None,
    };
    if into
        .as_ref()
        .is_some_and(|into| into.slug == js::trim(named))
    {
        return Err(Failure::Refused(
            "A task’s work can’t go on in itself: name the task it moves to.".to_owned(),
        ));
    }
    let task = planner.task_of(access, named).await?;
    let asked = match given.field("turn") {
        Some(Json::Bool(true)) => TaskMove::StopTurn,
        _ => TaskMove::Stop,
    };
    let with = Asked {
        why: text(&given, "why"),
        into,
        ..Asked::default()
    };
    Box::pin(planner.acts_for(access, task, asked, with)).await
}

/// `hold_task`.
pub(super) async fn hold_task(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(asked_of(planning, call, TaskMove::Hold)).await
}

/// `restart_task`.
pub(super) async fn restart_task(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(asked_of(planning, call, TaskMove::Restart)).await
}

/// `settle_task`.
pub(super) async fn settle_task(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let planner = planning.get()?;
    let given = call.input.unwrap_or(Json::Null);
    let access = &call.access;
    let target = planner.named(access, text(&given, "task")).await?;
    // A review's lead, which reads only, settles its own review and nothing else.
    if let Some(own) = parent_of(access).filter(|own| *own != target.id) {
        let kind = planner.moves.kind(own).await;
        if kind.map_err(|error| planner.failed(error))?.reviews {
            return Err(Failure::Refused(
                "A review’s lead settles only its own review.".to_owned(),
            ));
        }
    }
    let how = text(&given, "how").and_then(TaskMove::from_word);
    let how = how.filter(|how| matches!(how, TaskMove::Done | TaskMove::Keep | TaskMove::Discard));
    let Some(how) = how else {
        return Err(Failure::Refused(
            "Say how it settles: done, keep or discard.".to_owned(),
        ));
    };
    let with = Asked {
        why: text(&given, "why"),
        ..Asked::default()
    };
    Box::pin(planner.acts_for(access, target, how, with)).await
}
