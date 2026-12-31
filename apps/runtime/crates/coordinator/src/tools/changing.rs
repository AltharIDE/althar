//! `make_it_a_change`: a quick task made a change by its lead, as the person asked (`makeChange`,
//! packages/runtime/src/coordinator/coordinator.ts): renamed for what it does now, reviewed by the model named or by none, and
//! ending in a pull request, a draft or one ready for review.
//!
//! One that isn't a quick task any more, a prototype, a change made one before or one with a pull request, takes its review and
//! its ending where it stands ([`super::in_place`]).

use althar_domain::{AggregateType, kinds};
use althar_kit::js;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Fact, Writing, fields};
use althar_rt_place::task_kinds::quick_in;
use althar_rt_read::thread::is_hosted;
use althar_rt_sessions::briefs::news::ModelNames;
use althar_rt_store::cards::touch_card;
use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::task_title::{TITLE_LENGTH, retitle_task};
use althar_rt_store::{ActError, Lane, ReadError, content};
use althar_rt_workflow::runs::rounds::{MadeChange, make_change};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::planner::{NotStarted, Planner, Planning, text};
use crate::picks::{Asked, Pick, Step};

/// What names a reviewer's model, as a lead making its task a change is told where it named one Althar can't use.
const REVIEWER: &str = "make_it_a_change's review";

/// A task its lead may make a change.
#[derive(Clone)]
pub(super) struct Task {
    pub id: String,
    pub title: String,
    pub project: String,
    pub thread: String,
}

/// A task as its lead asks to make it a change.
enum Asking {
    /// A quick task still: its plan stays on this computer, and it has no pull request.
    Quick(Task),
    /// Planned, made a change before, or with a pull request.
    Planned(Task),
    /// It can't be one: why, in words.
    Never(&'static str),
}

fn asking(connection: &Connection, task_id: &str) -> Result<Asking, ReadError> {
    let quick = quick_in("k");
    let task = format!(
        "SELECT k.id, k.title, k.project_id, t.id AS thread_id, {quick} AS quick,
              EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'review') AS reviews
            FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task' WHERE k.id = ?1"
    );
    let task = first(connection, &task, [task_id], |row| {
        let task = Task {
            id: row.get(0)?,
            title: row.get(1)?,
            project: row.get(2)?,
            thread: row.get(3)?,
        };
        let kinds: (bool, bool) = (row.get(4)?, row.get(5)?);
        Ok((task, kinds))
    })?;
    Ok(match task {
        None => {
            Asking::Never("Only the lead of one of the project’s tasks makes its task a change.")
        }
        Some((task, (true, _))) => Asking::Quick(task),
        Some((_, (false, true))) => Asking::Never(
            "This task reviews someone else’s pull request: it has no work of its own to make a change of. To fix what it found here, add_part takes a worktree for it.",
        ),
        Some((task, _)) => Asking::Planned(task),
    })
}

/// What the change is, as its lead said it and as its project allows.
pub(super) struct Change {
    pub title: String,
    pub review: Option<Step>,
    /// How it ends; nothing for its branch here, where its repository is on no host Althar knows.
    pub end: Option<String>,
    /// Its reviewer's model, as people know it.
    pub named: Option<String>,
}

impl Change {
    pub fn who(&self) -> String {
        match &self.named {
            None => "with no review".to_owned(),
            Some(named) => format!("reviewed by {named}"),
        }
    }

    /// Its line in the task's thread: Althar's own housekeeping, kept with the lead's work.
    fn line(&self) -> String {
        let who = self.who();
        let ends = match self.end.as_deref() {
            None => "it ends on its branch".to_owned(),
            Some("ready") => "it opens a pull request ready for review when it’s done".to_owned(),
            Some(_) => "it opens a draft pull request when it’s done".to_owned(),
        };
        format!("This task is a change now: {who}, {ends}.")
    }

    /// What its lead is told, `opened` where its work goes on in a run.
    fn answer(&self, opened: bool) -> String {
        let title = &self.title;
        if !opened {
            return format!(
                "The task is a change now, called “{title}”, but Althar couldn't open a round of work for it: tell the person, who can write to you to carry on."
            );
        }
        let next = match (self.end.as_deref(), &self.named) {
            (None, None) => {
                "It ends on its branch: its repository isn't on a code host Althar knows."
                    .to_owned()
            }
            (None, Some(named)) => format!(
                "{named} reviews it next, and it ends on its branch: its repository isn't on a code host Althar knows."
            ),
            (Some(end), named) => {
                let first = match named {
                    None => "Then".to_owned(),
                    Some(named) => format!("{named} reviews it next, then"),
                };
                let opens = match end {
                    "ready" => "its pull request, ready for review",
                    _ => "its pull request as a draft",
                };
                format!("{first} Althar opens {opens}. Don't push or open it yourself.")
            }
        };
        format!(
            "The task is a change now, called “{title}”. Commit your work, and call finish_step when it's ready, with what it built, your evidence and its pull request's description. {next}"
        )
    }
}

fn read_now(writing: &Writing<'_>, task_id: &str) -> Result<Asking, ActError> {
    writing.read(|connection| asking(connection, task_id).map_err(ActError::from))
}

/// Makes it one, in the transaction that calls it: whether a run of it is under way.
fn made(
    writing: &Writing<'_>,
    (system, device): (&str, &str),
    task: &Task,
    (change, asked): (&MadeChange, &Change),
) -> Result<bool, NotStarted> {
    // Read again where it is written: made a change meanwhile, it isn't made twice.
    match read_now(writing, &task.id)? {
        Asking::Quick(_) => {}
        Asking::Planned(_) => {
            let meanwhile =
                "This task was made a change meanwhile: call make_it_a_change again.".to_owned();
            return Err(NotStarted::Refused(meanwhile));
        }
        Asking::Never(why) => return Err(NotStarted::Refused(why.to_owned())),
    }
    let payload = fields! { "taskId" => task.id.as_str(), "title" => asked.title.as_str() };
    let envelope = Envelope {
        command_id: writing.id::<kinds::Command>().map_err(ActError::from)?,
        command_type: "task.rename",
        actor_id: system.to_owned(),
        on_behalf_of: None,
        device_id: device.to_owned(),
        aggregate_id: None,
        payload,
    };
    // Made a change now, it has no pull request yet to follow its title.
    retitle_task(writing, &envelope, &task.id, &asked.title)?;
    let under_way = make_change(writing, change)?;
    let line = content!(Notice;
        "source" => "runtime",
        "severity" => "info",
        "title" => asked.line(),
        "role" => "aside",
    );
    add_item(writing, &At::of(&task.project, &task.thread), &line)?;
    // What the coordinator hears at its next turn: what it is called now and was, who reviews it, and how it ends.
    let revision: Option<i64> = writing.read(|connection| {
        let revision = "SELECT revision FROM tasks WHERE id = ?1";
        first(connection, revision, [&task.id], |row| row.get(0)).map_err(ActError::from)
    })?;
    let payload = fields! {
        "title" => asked.title.as_str(),
        "was" => task.title.as_str(),
        "review" => change.review.clone(),
        "end" => change.end.clone(),
    };
    let fact = writing.record(&Fact {
        project_id: Some(&task.project),
        aggregate_type: AggregateType::Task,
        aggregate_id: &task.id,
        revision: revision.unwrap_or(1),
        kind: "task.made_change",
        payload,
        actor_id: system,
        command_id: None,
    });
    fact.map_err(ActError::from)?;
    Ok(under_way)
}

impl Planner {
    /// The title a change is given: what it does, in a few words.
    pub(super) fn titled(&self, given: &Json) -> Result<String, Failure> {
        let title = js::trim(text(given, "title").unwrap_or_default()).to_owned();
        if title.is_empty() {
            return Err(Failure::Refused(
                "Give it a title: what the change does, in a few words.".to_owned(),
            ));
        }
        if js::length(&title) > TITLE_LENGTH {
            return Err(Failure::Refused(format!(
                "That title is {} characters. Keep it to {TITLE_LENGTH}: what the change does, in a few words.",
                js::length(&title)
            )));
        }
        Ok(title)
    }

    /// What its lead asks for, its title one it can have, its reviewer one that can be used, and its ending where it is hosted.
    pub(super) async fn asked_for(
        &self,
        access: &Access,
        given: &Json,
        task: &Task,
    ) -> Result<Change, Failure> {
        let title = self.titled(given)?;
        let review = match given.field("review") {
            None | Some(Json::Null) => None,
            Some(review) => {
                let asked = Asked {
                    used: Some(REVIEWER),
                    ..Asked::default()
                };
                let project = &access.project_id;
                Some(
                    self.picks
                        .step_of(project, &Pick::of(review), asked)
                        .await?,
                )
            }
        };
        // A pull request where its repositories are on a host Althar knows; else it ends on its branch, as a planned task there
        // does.
        let (project, id) = (access.project_id.clone(), task.id.clone());
        let hosted = (self.queries).read_cards(Lane::Background, move |connection, reading| {
            is_hosted(connection, reading, (&project, &id))
        });
        let hosted = hosted.await.map_err(|error| self.failed(error))?;
        let output = text(given, "output").unwrap_or("draft");
        let named = match &review {
            None => None,
            Some(review) => {
                let names = ModelNames::read(&self.picks.limits).await;
                let names = names.map_err(|error| self.failed(error))?;
                Some(names.of(&review.agent_id, review.model.as_deref()))
            }
        };
        Ok(Change {
            title,
            review,
            end: hosted.then(|| output.to_owned()),
            named,
        })
    }

    async fn makes_change(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let id = access.task_id.clone().unwrap_or_default();
        let task = match self.read(move |connection| asking(connection, &id)).await? {
            Asking::Quick(task) => task,
            Asking::Planned(task) => return self.changes_in_place(&access, &given, &task).await,
            Asking::Never(why) => return Err(Failure::Refused(why.to_owned())),
        };
        let asked = self.asked_for(&access, &given, &task).await?;
        // Its branch first, where its worktree has none, so all its lead did is on one before its plan ends in a pull request.
        let branched = self.runs.branches_change(&task.id).await;
        branched.map_err(|error| self.failed(error))?;
        let start = self.runs.start_of_work(&task.id).await;
        let instance = self.parts.instance.clone();
        let change = MadeChange {
            task_id: task.id.clone(),
            review: asked.review.as_ref().map(|review| review.planned("review")),
            end: asked.end.clone(),
            actor_id: instance.system_id.clone(),
            start: start.map_err(|error| self.failed(error))?,
        };
        let of = task.clone();
        let written = self.parts.ledger.write(None, move |writing| {
            let by = (instance.system_id.as_str(), instance.device_id.as_str());
            made(writing, by, &of, (&change, &asked)).map(|under_way| (under_way, asked))
        });
        let (under_way, asked) = written.await.map_err(|error| match error {
            NotStarted::Refused(why) => Failure::Refused(why),
            NotStarted::Act(error) => self.failed(error),
        })?;
        // Its last run had ended, and nothing reopened it: a round of its own, on this lead's session, with the new ending.
        let opened = match under_way {
            true => true,
            false => {
                let opened = self.runs.made_round(&task.id, &access.session_id).await;
                opened.map_err(|error| self.failed(error))?
            }
        };
        let id = task.id.clone();
        let touch = self
            .parts
            .ledger
            .write(None, move |writing| touch_card(writing, &id));
        touch.await.map_err(|error: ActError| self.failed(error))?;
        Ok(Answer::Text(asked.answer(opened)))
    }
}

/// `make_it_a_change`.
pub(super) async fn make_it_a_change(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(planning.get()?.makes_change(call)).await
}
