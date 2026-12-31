//! A task attached to an open pull request it didn't open (ADR-052), as the person can from the task (`attachTool`,
//! packages/runtime/src/coordinator/coordinator.ts): then it follows it. What else is read and done of pull requests is
//! [`althar_rt_workflow::pull_requests::tools`]'s.

use althar_kit::errors::ErrorCode;
use althar_record::ledger::Cause;
use althar_rt_store::ActError;
use althar_rt_workflow::changes::Attached;
use althar_rt_workflow::failed::Failed;
use althar_rules::json::Json;
use althar_tools::access::Access;
use althar_tools::failure::Failure;
use althar_tools::json::written;
use althar_tools::registry::{Answer, Call};

use super::planner::{Planner, Planning, text};
use super::words::persons_words;

/// So many commits, as its answer says them of the task.
pub(super) fn its_own(count: u64) -> String {
    match count {
        1 => "one commit".to_owned(),
        count => format!("{count} commits"),
    }
}

/// What came of it, for the agent that asked.
fn answer(slug: &str, attached: &Attached) -> String {
    let Attached {
        name,
        own,
        started,
        asks,
        ..
    } = attached;
    let commits = its_own(*own);
    if *asks {
        let keeps = match own {
            0 => "loses nothing: it has no commits of its own".to_owned(),
            _ => format!("keeps its {commits} of its own, on top of the head"),
        };
        return format!(
            "Nothing changed yet: {slug}'s branch isn't based on {name}'s head. Starting it from there {keeps}. Ask the person; once they agree, call attach_pull_request again with start_from_head: true."
        );
    }
    let started = match (started, own) {
        (false, _) => String::new(),
        (true, 0) => ", its branch started from its head".to_owned(),
        (true, _) => format!(", its branch started from its head with its {commits} on top"),
    };
    format!(
        "{slug} follows {name} now{started}: its reviews, comments, checks and conflicts are heard, its lead's pull request tools act on it, and its work goes to that pull request's branch, with no new pull request. The person sees it on the task."
    )
}

impl Planner {
    /// Where the task's branch isn't based on that pull request's head, nothing changes until the person says to start it from
    /// there; asking in this turn is their word for that too, as the task's own commits are kept on top of it.
    async fn attaches(&self, access: &Access, given: &Json) -> Result<String, Failure> {
        let task = text(given, "task").unwrap_or_default();
        let task = self.task_of(access, task).await?;
        let of = access.clone();
        let said = self.read(move |connection| persons_words(connection, &of));
        let agreed = matches!(given.field("start_from_head"), Some(Json::Bool(true)));
        let start = said.await?.is_some() || agreed;
        let asked = given.field("pull_request").map(|asked| match asked.text() {
            Some(asked) => asked.to_owned(),
            None => written(asked),
        });
        let asked = asked.unwrap_or_default();
        let cause = Cause {
            actor_id: self.parts.instance.coordinator_id.clone(),
            command_id: None,
        };
        let changes = &self.moves.changes;
        let attached = Box::pin(changes.attach(cause, task.id.clone(), asked, start));
        let attached = attached.await.map_err(|error| self.unattached(error))?;
        Ok(answer(&task.slug, &attached))
    }

    fn unattached(&self, error: Failed) -> Failure {
        let refused = matches!(&error, Failed::Act(ActError::Refused(code))
            if matches!(**code, ErrorCode::AttachRefused { .. }));
        let fault = (self.says_change)(error);
        match fault.words.clone().filter(|_| refused) {
            Some(words) => Failure::Refused(words),
            None => Failure::Failed(fault),
        }
    }
}

/// `attach_pull_request`.
pub(super) async fn attach_pull_request(planning: Planning, call: Call) -> Result<Answer, Failure> {
    let (planner, given) = (planning.get()?, call.input.unwrap_or(Json::Null));
    let said = planner.attaches(&call.access, &given).await;
    said.map(Answer::Text)
}
