//! What the coordinator, or another task's lead, does of a task's lead with the window's buttons (ADR-097, "Matching the window";
//! packages/runtime/src/coordinator/coordinator.ts and passedAnswers.ts): passes a message on, the person's answer among them,
//! tries its last turn again, has it compact its context, and gives its task another title.

use althar_kit::errors::{ErrorCode, TaskRefusal};
use althar_kit::js;
use althar_record::fields;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_sessions::state::prompt::Disposition;
use althar_rt_sessions::state::words::passed_on;
use althar_rt_store::decided_from::DecidedFrom;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::redact::redact_credentials;
use althar_rt_store::task_title::TITLE_LENGTH;
use althar_rt_store::{ActError, content};
use althar_rt_workflow::runs::answering::{Answering, StuckSaid, waits_on_person};
use althar_rt_workflow::runs::carrying::StepAnswer;
use althar_rt_workflow::tasks;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::{Failure, Fault, sentence};
use althar_tools::registry::{Answer, Call};

use super::planner::{Named, Planner, Planning, parent_of, text, turn_of};
use super::words::persons_words;

/// What of a message passed on may have closed the question its task's lead waits on the person for.
struct Passed {
    /// It did, and the lead carries on.
    answered: bool,
    /// The question still open, as whoever passes the message on is told.
    open: String,
}

/// Whether the caller's own thread says what it did to another task: the coordinator's does, as its record of the board; a
/// task lead's doesn't, as its chat shows only what is about its own task (its call is there already), and the other task's
/// does.
fn hears_of(access: &Access, task: &Named) -> bool {
    access.thread_id != task.thread_id && access.role != Role::Lead
}

/// Which threads carry the line a task action leaves, for the words a tool answers with.
fn threads_saying(access: &Access, task: &Named) -> &'static str {
    match hears_of(access, task) {
        true => "Both threads have a line saying so",
        false => "Its thread has a line saying so",
    }
}

/// An error's name, as its class has it.
fn tag_of(error: &SessionError) -> &'static str {
    match error {
        SessionError::Act(ActError::Refused(code) | ActError::Called { code, .. }) => code.tag(),
        _ => "SessionFailed",
    }
}

impl Planner {
    /// The title of the task a lead works on, which what it passes on is signed with.
    async fn own_title(&self, access: &Access) -> Result<Option<String>, Failure> {
        let Some(own) = parent_of(access).map(str::to_owned) else {
            return Ok(None);
        };
        self.read(move |connection| {
            let title = "SELECT title FROM tasks WHERE id = ?1";
            first(connection, title, [&own], |row| row.get(0))
        })
        .await
    }

    /// A line in the caller's thread and the task's, as the moves say what they did. None of these needs the person's word, so
    /// none quotes them: it says why, where the call did (ADR-086).
    async fn said_on(
        &self,
        access: &Access,
        given: &Json,
        task: &Named,
        (what, here): (String, &str),
    ) -> Result<(), Failure> {
        let why = js::trim(text(given, "why").unwrap_or_default());
        let why = match why.strip_suffix('.').unwrap_or(why) {
            "" if why.is_empty() => String::new(),
            why => format!(": {why}"),
        };
        let own = parent_of(access) == Some(task.id.as_str());
        let by = match (own, access.role) {
            (true, _) => "Its lead".to_owned(),
            (false, Role::Lead) => {
                let title = self.own_title(access).await?;
                format!(
                    "The lead of “{}”",
                    title.as_deref().unwrap_or("another task")
                )
            }
            (false, _) => "The coordinator".to_owned(),
        };
        let line = |title: String| content!(Notice; "source" => "runtime", "severity" => "info", "title" => title);
        let project = access.project_id.as_str();
        let mine = hears_of(access, task).then(|| {
            (
                At::of(project, &access.thread_id),
                line(format!("{what}{why}")),
            )
        });
        let theirs = (
            At::of(project, &task.thread_id),
            line(format!("{by} {here}{why}")),
        );
        self.write(move |writing| {
            for (at, line) in mine.into_iter().chain([theirs]) {
                add_item(writing, &at, &line)?;
            }
            Ok(())
        })
        .await
    }

    /// A message passed on to a task's lead that may be the person's answer to what it waits on them for: given in a turn of
    /// theirs, it closes the question as their own words in the task would, and its lead carries on. Anything else leaves the
    /// question theirs, and says so to whoever passes it on.
    async fn passes_answer(
        &self,
        access: &Access,
        task: &Named,
        (note, answers): (&str, bool),
    ) -> Result<Passed, Failure> {
        let (id, of) = (task.id.clone(), access.clone());
        let asked = self.read(move |connection| {
            let waits = waits_on_person(connection, &id)?;
            Ok((waits, persons_words(connection, &of)?.is_some()))
        });
        let (waits, by_person) = asked.await?;
        let mut passed = Passed {
            answered: false,
            open: String::new(),
        };
        let Some((attention_id, question)) = waits else {
            return Ok(passed);
        };
        if !(by_person && answers) {
            let how = match by_person {
                true => ": if they have given it, pass it on with answers_question",
                false => ", which only a turn the person started can pass on",
            };
            passed.open =
                format!(" Its lead still waits for the person's answer to “{question}”{how}.");
            return Ok(passed);
        }
        let payload = fields! { "threadId" => task.thread_id.as_str(), "note" => note };
        let envelope = self.command("thread.send", payload).await?;
        let answering = Answering {
            from: DecidedFrom::of(None, &envelope),
            envelope,
            attention_id,
            said: StuckSaid::Goes(StepAnswer::Tell {
                note: note.to_owned(),
                quiet: true,
            }),
            sender: None,
        };
        passed.answered = match Box::pin(self.runs.answer_stuck(answering)).await {
            Ok(()) => true,
            // Answered meanwhile: passed on as any message is.
            Err(SessionError::Act(ActError::Refused(code)))
                if *code == ErrorCode::AttentionClosed =>
            {
                false
            }
            Err(error) => return Err(self.session_failed(error)),
        };
        Ok(passed)
    }

    fn session_failed(&self, error: SessionError) -> Failure {
        match error {
            SessionError::Act(error) => self.failed(error),
            SessionError::Failed(failed) => Failure::Failed(Fault {
                words: Some(failed.summary.clone()),
                ..Fault::of("SessionFailed", &failed.summary)
            }),
        }
    }

    /// Why a lead couldn't start, in a sentence for an agent; nothing where nothing says so.
    fn unstarted_words(&self, error: SessionError) -> String {
        let why = match error {
            SessionError::Failed(failed) => failed.summary.clone(),
            SessionError::Act(error) => {
                let Fault { words, message, .. } = (self.parts.says.0)(error);
                words.or(message).unwrap_or_default()
            }
        };
        match js::trim(&redact_credentials(&why)) {
            "" => String::new(),
            why => sentence(why),
        }
    }

    async fn passes(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let named = text(&given, "task").unwrap_or_default();
        let task = self.task_of(&access, named).await?;
        let (slug, thread) = (&task.slug, task.thread_id.as_str());
        if access.task_id.as_deref() == Some(task.id.as_str()) {
            return Err(Failure::Refused(format!(
                "{slug} is your own task: there is nobody else to pass this to."
            )));
        }
        let is = |name| matches!(given.field(name), Some(Json::Bool(true)));
        let body = text(&given, "message").unwrap_or_default();
        // From a lead, signed with its task's title, so the other lead knows who asks.
        let from = self.own_title(&access).await?;
        let words = passed_on(body, from.as_deref());
        let answers = (words.as_str(), is("answers_question"));
        let Passed { answered, open } = self.passes_answer(&access, &task, answers).await?;
        if answered {
            return Ok(Answer::Text(format!(
                "Passed the person's answer on to {slug}'s lead: its question is closed, and it carries on."
            )));
        }
        let leads = self.sessions.summary(thread).is_some();
        // Its thread says it once the lead has it: a lead mid-turn reads it only once that turn ends.
        let payload = fields! { "threadId" => thread, "body" => body };
        let message = Message {
            quiet: true,
            disposition: match is("now") {
                true => Disposition::InterruptAndContinue,
                false => Disposition::AfterCurrent,
            },
            ..Message::of(self.command("thread.send", payload).await?, thread, &words)
        };
        let sent = self.sessions.send(message).await;
        sent.map_err(|error| self.failed(error))?;
        let started = match leads {
            true => Ok(true),
            false => self.sessions.start_last(thread).await,
        };
        let leads = match started {
            Ok(leads) => leads,
            // The message waits in its thread whether or not its lead starts: told it failed, whoever passes it on would say it
            // again.
            Err(error) if self.sessions.summary(thread).is_none() => {
                let why = match self.unstarted_words(error) {
                    why if why.is_empty() => ".".to_owned(),
                    why => format!(": {why}"),
                };
                return Ok(Answer::Text(format!(
                    "Your message waits for {slug}'s lead, which reads it as it starts: don't pass it on again. It couldn't start now{why} Tell the person.{open}"
                )));
            }
            Err(_) => true,
        };
        Ok(Answer::Text(match leads {
            true => format!("Passed on to {slug}'s lead.{open}"),
            false => format!(
                "No lead is running on {slug}, so nobody reads this yet; its lead will when one starts. Tell the person."
            ),
        }))
    }

    /// Tries a task lead's last turn again where it failed, as its Try again does: what was said in it goes again, but the
    /// person's words.
    async fn tries_again(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let named = text(&given, "task").unwrap_or_default();
        let task = self.task_of(&access, named).await?;
        let (slug, thread) = (&task.slug, task.thread_id.as_str());
        let nothing = || {
            Answer::Text(format!(
                "Nothing changed: {slug}'s lead's last turn didn't fail."
            ))
        };
        // What goes again counts as the person's word: on theirs, in this turn, it goes as their Try again would; asked
        // otherwise, as by a socket's message or news, only a failed turn with none of theirs in it or waiting, as a socket's
        // own Try again.
        let by_person = (access.turn.as_ref()).is_some_and(|turn| turn.by_person);
        let theirs = access.role != Role::Reviewer && by_person && turn_of(&access).is_some();
        // Never a lead the person stopped, or whose work is done: only what failed is tried again here.
        if !(self.sessions.has_failed(thread).await).unwrap_or(false) {
            return Ok(nothing());
        }
        if !theirs {
            let nothing_of_theirs = self.sessions.retries_nothing_of_theirs(thread).await;
            if !nothing_of_theirs.unwrap_or(false) {
                return Err(Failure::Refused(format!(
                    "Trying {slug}'s lead's last turn again would send what the person said there as their word: only their own message, or their Try again, sends it. Tell them it waits for them."
                )));
            }
        }
        let again = self.sessions.try_failed_again(thread, theirs).await;
        let again = again.map_err(|error| {
            let tag = tag_of(&error);
            Failure::Refused(format!("Althar couldn't try {slug} again: {tag}."))
        })?;
        if !again {
            return Ok(nothing());
        }
        let what = format!("Tried “{}” again", task.title);
        let said = (what, "tried its lead’s last turn again");
        self.said_on(&access, &given, &task, said).await?;
        Ok(Answer::Text(format!(
            "{slug}'s lead's last turn goes again. {}.",
            threads_saying(&access, &task)
        )))
    }

    /// Has a task's lead compact its context, as the task's Compact does: a turn of its own, after what it was told before.
    async fn compacts(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let named = text(&given, "task").unwrap_or_default();
        let task = self.task_of(&access, named).await?;
        let (slug, thread) = (&task.slug, task.thread_id.as_str());
        let payload = fields! { "threadId" => thread };
        let envelope = self.command("thread.compact", payload).await?;
        let compacted = self.sessions.compact(envelope, thread).await;
        compacted.map_err(|_| Failure::Refused(format!("No agent is on {slug} to compact.")))?;
        let what = format!("Compacted the context of “{}”", task.title);
        let said = (what, "had its lead compact its context");
        self.said_on(&access, &given, &task, said).await?;
        Ok(Answer::Text(format!(
            "{slug}'s lead compacts its context after what it was told before."
        )))
    }

    /// Gives a task another title, as the person can: when its title no longer says what it does. Its slug and branch stay, and
    /// what the person asked stays in its thread.
    async fn renames(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let named = text(&given, "task_id").unwrap_or_default();
        let task = self.task_of(&access, named).await?;
        let title = text(&given, "title").unwrap_or_default().to_owned();
        let trimmed = js::trim(&title).to_owned();
        let payload = fields! { "taskId" => task.id.as_str(), "title" => trimmed.as_str() };
        let envelope = self.command("task.rename", payload).await?;
        let id = task.id.clone();
        let renamed = self.parts.ledger.write(None, move |writing| {
            tasks::rename(writing, &envelope, &id, &title)
        });
        renamed.await.map_err(|error: ActError| match &error {
            ActError::Refused(code) => match &**code {
                ErrorCode::TaskRefused { why } => Failure::Refused(match why {
                    TaskRefusal::TitleTooLong => format!(
                        "That title is {} characters. Keep it to {TITLE_LENGTH}: what the task does, in a few words.",
                        js::length(&trimmed)
                    ),
                    _ => "Give it a title: what the task does, in a few words.".to_owned(),
                }),
                _ => self.failed(error),
            },
            _ => self.failed(error),
        })?;
        let slug = &task.slug;
        Ok(Answer::Text(match trimmed == task.title {
            true => format!("{slug} is called that already."),
            false => format!(
                "Renamed {slug} to “{trimmed}”. Its slug and branch stay as they were; the person sees the new title on its card."
            ),
        }))
    }
}

/// `message_lead`.
pub(super) async fn message_lead(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(planning.get()?.passes(call)).await
}

/// `try_again`.
pub(super) async fn try_again(planning: Planning, call: Call) -> Result<Answer, Failure> {
    planning.get()?.tries_again(call).await
}

/// `compact_lead`.
pub(super) async fn compact_lead(planning: Planning, call: Call) -> Result<Answer, Failure> {
    planning.get()?.compacts(call).await
}

/// `rename_task`.
pub(super) async fn rename_task(planning: Planning, call: Call) -> Result<Answer, Failure> {
    planning.get()?.renames(call).await
}
