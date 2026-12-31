//! `review_pull_request`: a review of someone else's pull request (`review`, packages/runtime/src/coordinator/coordinator.ts), a
//! task whose lead reads a read-only copy of it and drafts a review, which the person posts. Its plan, of its lead alone,
//! starts after the countdown, so the person can hold it or pick another lead first, as for any planned task. Asked again, it
//! says the task already reviewing it.

use althar_kit::errors::ErrorCode;
use althar_kit::js;
use althar_record::json::sha256_hex;
use althar_record::{Envelope, Writing, fields};
use althar_rt_store::ActError;
use althar_rt_store::reads::first;
use althar_rt_workflow::plans::Proposal;
use althar_rt_workflow::reviews::of_others::{Asked, Lead, Leading, Made, Started};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::json::written;
use althar_tools::registry::{Answer, Call};

use super::drafting::said_in;
use super::planner::{Child, NotStarted, Planner, Planning, text};
use crate::picks::{Asked as Picking, Pick, Step};

/// What one that wouldn't start, or has already, is told; none where its plan is to be proposed.
fn told(started: &Started) -> Option<String> {
    let Started {
        slug,
        name,
        title,
        author,
        ..
    } = started;
    if started.done {
        return Some(format!(
            "{slug} reviewed {author}'s {name} already, and it's over. Asked again in another message, a new review starts."
        ));
    }
    if started.already {
        return Some(format!(
            "{slug} already reviews {author}'s {name}; message its lead to ask it more."
        ));
    }
    (started.leading == Leading::No).then(|| {
        format!(
            "Made {slug} to review {author}'s {name}, \"{title}\", but Althar couldn't make a copy of its code to read: its thread says so. Tell the person."
        )
    })
}

/// What one planned is told: when it starts, how far it reaches, and who posts it.
fn planned(started: &Started) -> String {
    let Started {
        slug,
        name,
        title,
        author,
        ..
    } = started;
    let reach = match started.outside {
        true => "It comes from outside the project, so its lead reads it with no network, and Approve is the person's to choose.".to_owned(),
        false => format!("{author} is one of the repository's people."),
    };
    let posting = match started.posts {
        true => {
            "The person has their team's reviews posted without asking, so it posts itself once drafted."
        }
        false => "Nothing is posted until the person posts it from its card.",
    };
    format!(
        "Planned {slug}: its lead will review {author}'s {name}, \"{title}\", from a read-only copy of its code, running nothing of it. It starts in 25 seconds unless the person holds or changes it; they see it as a card, so there's no need to describe the plan again. {reach} {posting}"
    )
}

impl Planner {
    fn unstarted(&self, error: NotStarted) -> Failure {
        match error {
            NotStarted::Refused(words) => Failure::Refused(words),
            // Why it can't be reviewed is the coordinator's to say, or to put right.
            NotStarted::Act(ActError::Refused(code))
                if matches!(*code, ErrorCode::ReviewRefused { .. }) =>
            {
                Failure::Refused(self.words_of(ActError::Refused(code)))
            }
            NotStarted::Act(error) => self.failed(error),
        }
    }

    /// The review asked for, by the pull request and the turn. The same pull request in the same turn is the same command:
    /// called again, unsure the first worked, it starts nothing twice. Asked again in another turn, it is a request of its own:
    /// the review still open answers it, and once that one is over, a new review starts.
    async fn review_asked(
        &self,
        access: &Access,
        pull_request: &str,
        lead: &Step,
    ) -> Result<Asked, Failure> {
        let session_id = access.session_id.clone();
        let read = self.read(move |connection| {
            let turn = "SELECT id FROM turn_deliveries WHERE provider_session_id = ?1
              ORDER BY requested_at DESC, rowid DESC LIMIT 1";
            let turn: Option<String> = first(connection, turn, [&session_id], |row| row.get(0))?;
            Ok((said_in(connection, &session_id)?, turn))
        });
        // What the person said in the turn the coordinator is on is what they asked for: the task's thread opens with it.
        let (said, turn) = read.await?;
        let lower = pull_request.to_lowercase();
        let turn = turn.unwrap_or_default();
        let digest = sha256_hex(&format!("{}\0{turn}\0review\0{lower}", access.session_id));
        let envelope = Envelope {
            command_id: format!("cmd_{}", &digest[..32]),
            ..self
                .command("task.review", fields! { "pullRequest" => lower })
                .await?
        };
        let bodies: Vec<String> = said.into_iter().map(|(_, body)| body).collect();
        Ok(Asked {
            envelope,
            project_id: access.project_id.clone(),
            pull_request: pull_request.to_owned(),
            lead: Lead {
                agent_id: lead.agent_id.clone(),
                model: lead.model.clone(),
                effort: lead.effort.clone(),
            },
            request: (!bodies.is_empty()).then(|| bodies.join("\n\n")),
            since: None,
            planned: true,
            after_merge: false,
            posts: None,
        })
    }

    async fn review(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let project_id = access.project_id.as_str();
        let pick = given.field("lead").unwrap_or(&Json::Null);
        let picked = Pick::of(pick);
        let lead = (self.picks).step_of(project_id, &picked, Picking::default());
        let lead = lead.await?;
        let named = given.field("pull_request").unwrap_or(&Json::Null);
        let named = match named.text() {
            Some(link) => link.to_owned(),
            None => written(named),
        };
        let asked = self.review_asked(&access, js::trim(&named), &lead).await?;
        let of_a_lead = access.clone();
        let also = move |writing: &Writing<'_>, made: &Made<'_>| {
            let child = Child {
                task_id: made.task_id,
                slug: made.slug,
                thread_id: made.thread_id,
            };
            Self::starts(&of_a_lead, made.title)(writing, child)
        };
        let started = self
            .reviews
            .start(asked, |_: &Writing<'_>, _: &str| Ok(()), also);
        let started = Box::pin(started)
            .await
            .map_err(|error| self.unstarted(error))?;
        if let Some(told) = told(&started) {
            return Ok(Answer::Text(told));
        }
        let plan = Proposal {
            project_id: project_id.to_owned(),
            task_id: started.task_id.clone(),
            steps: vec![lead.planned("implement")],
            reason: text(pick, "reason").map(str::to_owned),
            actor_id: self.parts.instance.coordinator_id.clone(),
            reads: true,
            ..Proposal::default()
        };
        let proposed = Box::pin(self.plans.propose(plan)).await;
        proposed.map_err(|error| self.failed(error))?;
        Ok(Answer::Text(planned(&started)))
    }
}

/// `review_pull_request`.
pub(super) async fn review_pull_request(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(planning.get()?.review(call)).await
}
