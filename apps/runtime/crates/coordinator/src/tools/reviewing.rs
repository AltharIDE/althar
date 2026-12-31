//! `review_pull_request`: a review of someone else's pull request (`review`, packages/runtime/src/coordinator/coordinator.ts), a
//! task whose lead reads a read-only copy of it and drafts a review, which the person posts. Its plan, of its lead alone,
//! starts after the countdown, so the person can hold it or pick another lead first, as for any planned task. Asked again, it
//! says the task already reviewing it.
//!
//! `add_review`: one a task takes on beside its own work (`addReview`, taskActions.ts there). `run_it`: a reviewed pull request's
//! code run by its lead, on the person's word (workflow/reviews/reviews.ts).

use althar_kit::errors::ErrorCode;
use althar_kit::js;
use althar_record::json::sha256_hex;
use althar_record::{Envelope, Writing, fields};
use althar_rt_place::reviewing::Trust;
use althar_rt_store::ActError;
use althar_rt_store::cards::touch_task;
use althar_rt_store::reads::first;
use althar_rt_workflow::plans::Proposal;
use althar_rt_workflow::reviews::of_others::{
    Asked, Beside, Lead, Leading, Made, RunIt, Started, Trusting,
};
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::json::written;
use althar_tools::registry::{Answer, Call};

use super::drafting::said_in;
use super::planner::{Child, NotStarted, Planner, Planning, text};
use super::words::persons_words;
use crate::moving::is_expected;
use crate::picks::{Asked as Picking, Pick, Step};

/// What a lead is told of a pull request's code it may not run: how far it is trusted is the person's to say, never its own.
const NOT_ON_ITS_OWN: &str = "Running it is the person's to say, in a message of theirs or at the top of this task, under its title: nothing changed. Tell them, and what running it would show.";
const NOT_FULLY: &str = "Trusting an outside author's code fully is the person's own press: Trust fully, at the top of this task. Nothing changed. Tell them; you're started afresh to run it once they do.";
const HOW_FAR: &str = "The person hasn’t said how far to trust it. Ask them: Run safely (its packages installed with their install scripts off, run offline), and you call run_it with how safe; or Trust fully (as the team’s code, with the network), which they press themselves, at the top of this task.";

/// Why a lead's word isn't enough to run what it reviews, `asked` where a message of the person's started its turn; none where
/// it goes as far as they said themselves.
fn not_run(trusting: Trusting, how: Option<Trust>, asked: bool) -> Option<&'static str> {
    if !asked {
        return Some(NOT_ON_ITS_OWN);
    }
    let is_theirs = !trusting.outside || trusting.setting == Some(Trust::Full);
    (how == Some(Trust::Full) && !is_theirs).then_some(NOT_FULLY)
}

/// The pull request a call names, by its link or its number.
fn pull_request_of(given: &Json) -> String {
    let named = given.field("pull_request").unwrap_or(&Json::Null);
    match named {
        named if named.text().is_some() => js::trim(named.text().unwrap_or_default()).to_owned(),
        named => written(named),
    }
}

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
        let named = pull_request_of(&given);
        let asked = self.review_asked(&access, &named, &lead).await?;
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

impl Planner {
    fn unreviewed(&self, error: ActError) -> Failure {
        self.unstarted(NotStarted::Act(error))
    }

    async fn adds_review(self, call: Call) -> Result<Answer, Failure> {
        let (access, given) = (call.access, call.input.unwrap_or(Json::Null));
        let task = self.named(&access, text(&given, "task")).await?;
        let mut named = pull_request_of(&given);
        if given.field("pull_request").and_then(Json::text).is_none() {
            named.insert(0, '#');
        }
        let actor_id = self.actor_of(&access);
        let added = self.reviews.review_in(Beside {
            task_id: &task.id,
            pull_request: &named,
            actor_id: &actor_id,
        });
        let added = Box::pin(added).await;
        let added = added.map_err(|error| match is_expected(&error) {
            true => {
                let words = self.words_of(error);
                Failure::Refused(format!("Nothing changed for {}: {words}", task.slug))
            }
            false => self.failed(error),
        })?;
        let (id, slug) = (task.id, task.slug);
        self.write(move |writing| touch_task(writing, &id)).await?;
        let (name, path) = (added.name, added.path);
        Ok(Answer::Text(match added.already {
            true => format!("{slug} reviews {name} already: its copy is in {path}."),
            false => format!(
                "{slug} reviews {name} now, beside its own work: a read-only copy of its head is in {path}. Its lead reads it and drafts the review with draft_review; nothing is posted until the person posts it."
            ),
        }))
    }

    /// Runs what the lead reviews, in a turn a message of the person's started, and no further than they said themselves: the
    /// team's own as theirs runs, an outside author's safely, or as their setting answers. A lead that has read an outside
    /// author's words is never the one who says to trust them fully.
    async fn runs_it(self, call: Call) -> Result<Answer, Failure> {
        let access = call.access;
        // Its reading leaves the word alone, or nothing where it names neither.
        let how = call.input.as_ref().and_then(Json::text).and_then(Trust::of);
        let task_id = access.task_id.clone().unwrap_or_default();
        let trusting = self.reviews.trusting(&task_id).await;
        let trusting = trusting.map_err(|error| self.failed(error))?;
        if let Some(trusting) = trusting {
            let said = self.read(move |connection| persons_words(connection, &access));
            if let Some(words) = not_run(trusting, how, said.await?.is_some()) {
                return Err(Failure::Refused(words.to_owned()));
            }
        }
        let ran = (self.reviews).run_it(&self.setups, None, (&task_id, how));
        match Box::pin(ran).await {
            Ok(RunIt::Asks) => Ok(Answer::Text(HOW_FAR.to_owned())),
            Ok(RunIt::Ran { said, .. }) => Ok(Answer::Text(said)),
            Err(error) => Err(self.unreviewed(error)),
        }
    }
}

/// `add_review`.
pub(super) async fn add_review(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(planning.get()?.adds_review(call)).await
}

/// `run_it`.
pub(super) async fn run_it(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(planning.get()?.runs_it(call)).await
}

/// `review_pull_request`.
pub(super) async fn review_pull_request(planning: Planning, call: Call) -> Result<Answer, Failure> {
    Box::pin(planning.get()?.review(call)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lead_runs_what_it_reviews_no_further_than_the_person_said() {
        let safe = Some(Trust::Safe);
        let full = Some(Trust::Full);
        let of = |outside, setting| Trusting { outside, setting };
        // Nobody asked: not even the team's own.
        for trusting in [of(true, None), of(true, full), of(false, None)] {
            for how in [None, safe, full] {
                assert_eq!(not_run(trusting, how, false), Some(NOT_ON_ITS_OWN));
            }
        }
        // Asked, an outside author's is never trusted fully on the lead's word, only on the person's own setting.
        for setting in [None, safe] {
            assert_eq!(not_run(of(true, setting), full, true), Some(NOT_FULLY));
            assert_eq!(not_run(of(true, setting), safe, true), None);
            assert_eq!(not_run(of(true, setting), None, true), None);
        }
        assert_eq!(not_run(of(true, full), full, true), None);
        assert_eq!(not_run(of(false, None), full, true), None);
    }
}
