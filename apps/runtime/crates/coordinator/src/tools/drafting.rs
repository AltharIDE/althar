//! `draft_task`: a task made with no plan yet, from what the coordinator or a lead wrote of it (`drafting` and `draft`,
//! packages/runtime/src/coordinator/coordinator.ts).

use althar_kit::errors::ErrorCode;
use althar_kit::js;
use althar_record::json::sha256_hex;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Writing, fields};
use althar_rt_place::projects::tasks::{CreatedTask, NewTask, Shelf};
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_sessions::siblings::{Sibling, also_planned, siblings_of};
use althar_rt_store::drafts::Drafted;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::task_title::TITLE_LENGTH;
use althar_rt_store::{ActError, ReadError};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::catalog::Role;
use althar_tools::failure::Failure;
use althar_tools::registry::{Answer, Call};

use super::issues::{From, from_words};
use super::planner::{NotStarted, Planner, Planning, text, turn_of};
use super::pull_requests::words_or_number;
use super::whereabouts::Placing;

/// How a task is drafted beside what was written of it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Kind {
    /// One started with no plan: its worktrees have no branch until its lead changes the repository.
    pub plain: bool,
    /// One the coordinator starts at once: made on Scratch, so its copy is never set up (no install, no setup, no fetch).
    pub aside: bool,
}

/// What the person said in the turn the session is on, by id, in the order the turn read it: what they asked for, not what
/// they sent since.
pub(super) fn said_in(
    connection: &Connection,
    session_id: &str,
) -> Result<Vec<(String, String)>, ReadError> {
    let said = "SELECT u.id, u.body FROM turn_deliveries d
        JOIN turn_delivery_inputs di ON di.delivery_id = d.id JOIN user_inputs u ON u.id = di.user_input_id
      WHERE d.provider_session_id = ?1
        AND d.requested_at = (SELECT max(requested_at) FROM turn_deliveries WHERE provider_session_id = ?1)
      ORDER BY di.position";
    rows(connection, said, [session_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })
}

/// Why a task wasn't made, in the tool's words where the coordinator can put it right.
fn refused(planner: &Planner, error: ActError) -> Failure {
    let ActError::Refused(code) = &error else {
        return planner.failed(error);
    };
    Failure::Refused(match &**code {
        ErrorCode::BranchNotFound { repository, branch } => format!(
            "{repository} has no branch {branch} on its remote, so the task wasn't drafted. Check the name with the person; create_branch makes one, when they ask for it."
        ),
        // A project of several repositories needs to hear which the task changes: said so, with the ones it has.
        ErrorCode::RepositoriesNeeded { unknown, choices } if !unknown.is_empty() => format!(
            "The project has no repository called {}. Its repositories: {}.",
            unknown.join(" or "),
            choices.join(", ")
        ),
        ErrorCode::RepositoriesNeeded { choices, .. } => format!(
            "Say which of the project's repositories the task changes, as repositories: {}.",
            choices.join(", ")
        ),
        _ => return planner.failed(error),
    })
}

impl Planner {
    /// Drafts a task: the task made, or the one this session made under that title before.
    pub(super) async fn drafting(
        &self,
        access: &Access,
        given: &Json,
        kind: Kind,
    ) -> Result<(CreatedTask, Vec<From>), Failure> {
        // The same title from the same session is the same command: an agent that calls again, unsure the first worked, gets
        // the first task.
        let lower = js::trim(text(given, "title").unwrap_or_default()).to_lowercase();
        let digest = sha256_hex(&format!("{}\0{lower}", access.session_id));
        let envelope = Envelope {
            command_id: format!("cmd_{}", &digest[..32]),
            ..self
                .command("task.create", fields! { "title" => lower })
                .await?
        };
        let command_id = envelope.command_id.clone();
        let drafted = self.drafted_once(access, given, kind, envelope);
        self.planning.with_lock(&command_id, drafted).await
    }

    async fn drafted_once(
        &self,
        access: &Access,
        given: &Json,
        kind: Kind,
        envelope: Envelope,
    ) -> Result<(CreatedTask, Vec<From>), Failure> {
        // A title is read at a glance, in a line on every screen: the rest of what was asked goes in the description.
        let title = text(given, "title").unwrap_or_default();
        let trimmed = js::trim(title);
        let length = js::length(trimmed);
        if length > TITLE_LENGTH {
            return Err(Failure::Refused(format!(
                "That title is {length} characters. Keep it to {TITLE_LENGTH}: what should change, in a few words. The rest belongs in the description."
            )));
        }
        // The issues it comes from are read first: the first one's key goes in the task's branch.
        let issues = self.issues_named(access, given).await?;
        // The images and files they sent with it are the task's too, referred to where their messages keep them.
        let session_id = access.session_id.clone();
        let said = self
            .read(move |connection| said_in(connection, &session_id))
            .await?;
        let (inputs, bodies): (Vec<String>, Vec<String>) = said.into_iter().unzip();
        let request = (!inputs.is_empty()).then(|| bodies.join("\n\n"));
        // Called again, it makes no task and tells nobody of one.
        let (by, command) = (envelope.actor_id.clone(), envelope.command_id.clone());
        let again = self.read(move |connection| {
            let receipt = "SELECT 1 FROM command_receipts WHERE actor_id = ?1 AND command_id = ?2";
            first(connection, receipt, [&by, &command], |_| Ok(()))
        });
        let again = again.await?.is_some();
        let repositories = given.field("repositories").and_then(Json::array);
        let repositories = repositories.unwrap_or_default().iter();
        let toward = text(given, "toward").filter(|toward| !js::trim(toward).is_empty());
        let task = NewTask {
            description: text(given, "description").map(str::to_owned),
            draft: true,
            // Drafted in the coordinator's own thread, its card takes its place there with the task, in the transaction that
            // makes it, and keeps it: the live draft fills it in, then its plan, or its saying it has none. An aside's comes
            // with its plan, as ever.
            card: !kind.aside && self.is_coordinators(&access.thread_id).await?,
            repositories: repositories
                .filter_map(|one| one.text().map(str::to_owned))
                .collect(),
            // Sent with no words, its images and files are still what they asked for.
            request: request.clone(),
            request_inputs: inputs,
            plain: kind.plain,
            // An aside is on Scratch from the moment it is made: its worktree's setup, begun as it is made, never runs.
            shelf: if kind.aside {
                Shelf::Scratch
            } else {
                Shelf::Board
            },
            // Where it works: as the coordinator said, else the project's default (ADR-091).
            local: self
                .works_local(&access.project_id, text(given, "works_in"))
                .await?,
            // What it works toward: as the coordinator said, else the project's Work toward (ADR-093).
            toward: toward.map(|toward| Some(toward.to_owned())),
            issue_key: issues.first().map(|one| one.read.issue.key.clone()),
            ..NewTask::called(envelope, &access.project_id, title)
        };
        let adopts = Self::starts(access, trimmed);
        let also = |writing: &Writing<'_>, child: &CreatedTask| adopts(writing, child.into());
        let created = self.tasks.create_also(None, task, also).await;
        let created = created.map_err(|error| match error {
            NotStarted::Refused(words) => Failure::Refused(words),
            NotStarted::Act(error) => refused(self, error),
        })?;
        self.ties(access, &created.task_id, &issues).await?;
        if !again && request.is_some() {
            self.tell_siblings(access, &created).await?;
        }
        Ok((created, issues))
    }

    async fn is_coordinators(&self, thread_id: &str) -> Result<bool, Failure> {
        let project = self.drafting.project_of(thread_id).await;
        Ok(project.map_err(|error| self.failed(error))?.is_some())
    }

    /// The leads already at work on tasks from this message hear of this one: their opening briefs were written before it was
    /// made. Althar's words, not the coordinator's, so not passed on as its: the thread would show them as something it relayed.
    async fn tell_siblings(&self, access: &Access, created: &CreatedTask) -> Result<(), Failure> {
        let task = self.task_of(access, &created.task_id).await?;
        let id = task.id.clone();
        let others = self
            .read(move |connection| siblings_of(connection, &id))
            .await?;
        let this = Sibling {
            task_id: task.id,
            slug: task.slug,
            title: task.title,
            thread_id: task.thread_id,
            state: task.state,
            heard: false,
        };
        let body = also_planned(&[this], true);
        for other in (others.iter()).filter(|other| other.heard && other.state == "open") {
            let payload =
                fields! { "threadId" => other.thread_id.as_str(), "body" => body.as_str() };
            let message = Message {
                quiet: true,
                ..Message::of(
                    self.command("thread.send", payload).await?,
                    &other.thread_id,
                    &body,
                )
            };
            let sent = self.sessions.send(message).await;
            sent.map_err(|error| self.failed(error))?;
        }
        Ok(())
    }

    /// Where an agent said a task runs, where it said so: found first, so a worker that can't be used drafts nothing.
    pub(super) async fn placing_of(
        &self,
        access: &Access,
        given: &Json,
    ) -> Result<Option<Placing>, Failure> {
        match text(given, "runs_on") {
            Some(said) => self.placing_in(&access.project_id, said).await.map(Some),
            None => Ok(None),
        }
    }

    async fn draft(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        // Work on a pull request names it; asked only to review one, the person gets a review task.
        let pull_request = given.field("pull_request").map(words_or_number);
        if pull_request.is_none() {
            self.parts.not_a_review(&access).await?;
        }
        let placing = self.placing_of(&access, &given).await?;
        let (created, issues) = self.drafting(&access, &given, Kind::default()).await?;
        if let Some(placing) = &placing {
            self.place_draft(&access.project_id, &created.task_id, placing)
                .await?;
        }
        if access.role == Role::Coordinator {
            let turn = turn_of(&access).unwrap_or(&access.thread_id);
            self.coordinator
                .drafted(turn, &created.task_id, &created.slug);
            self.drafting.made(
                &access.thread_id,
                Drafted {
                    task_id: &created.task_id,
                    slug: &created.slug,
                    title: text(&given, "title").unwrap_or_default(),
                },
            );
        }
        // Its plan comes in this turn. If it never does, every open board is told when its moment ends, so the draft shows in
        // Needs you then: a board reads again only when the feed says something changed.
        self.drafting.surfaces(&created.task_id);
        let runs = placing.map_or_else(String::new, |placing| {
            format!(" Its plan runs on {}.", placing.name)
        });
        let (slug, from) = (&created.slug, from_words(&issues));
        let Some(pull_request) = pull_request else {
            return Ok(Answer::Text(format!(
                "Drafted {slug}{from}.{runs} Now propose its plan with propose_plan."
            )));
        };
        // A new task has nothing of its own to lose: it starts on the pull request's head. One drafted before under the same
        // title, and at work since, starts there only as the person says, which attach_pull_request asks.
        let start = self.task_of(&access, &created.task_id).await?.state == "draft";
        let why = match self.attaching(&created.task_id, pull_request, start).await {
            Ok(attached) if !attached.asks => None,
            Ok(_) => Some("its branch could not start from its head.".to_owned()),
            Err(Failure::Refused(why)) => Some(why),
            Err(error) => return Err(error),
        };
        Ok(Answer::Text(match why {
            None => format!(
                "Drafted {slug}{from}, on that pull request's head: it follows it, and its work goes there when it publishes, with no new pull request.{runs} Now propose its plan with propose_plan."
            ),
            Some(why) => format!(
                "Drafted {slug}{from}, but it doesn't follow that pull request: {why}{runs} Fix that with attach_pull_request, or propose its plan with propose_plan as it is."
            ),
        }))
    }
}

/// `draft_task`.
pub(super) async fn draft_task(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(planning.get()?.draft(call)).await
}
