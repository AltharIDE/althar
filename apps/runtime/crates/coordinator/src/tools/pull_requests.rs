//! A task attached to an open pull request it didn't open (ADR-052), as the person can from the task (`attachTool`,
//! packages/runtime/src/coordinator/coordinator.ts): then it follows it. What else is read and done of pull requests is
//! [`althar_rt_workflow::pull_requests::tools`]'s.

use althar_kit::errors::ErrorCode;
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

/// A pull request as an agent named it: its link, or its number.
pub(super) fn words_or_number(asked: &Json) -> String {
    (asked.text()).map_or_else(|| written(asked), str::to_owned)
}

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
        let asked = given.field("pull_request").map(words_or_number);
        let asked = asked.unwrap_or_default();
        let attached = self.attaching(&task.id, asked, start).await?;
        Ok(answer(&task.slug, &attached))
    }

    /// Attaches a task to a pull request by its link or its number, as the coordinator: one it can't is refused in the runtime's
    /// words.
    pub(super) async fn attaching(
        &self,
        task_id: &str,
        pull_request: String,
        start: bool,
    ) -> Result<Attached, Failure> {
        let changes = &self.moves.changes;
        let attached = changes.attach_as_coordinator(task_id.to_owned(), pull_request, start);
        let attached = Box::pin(attached).await;
        attached.map_err(|error| self.unattached(error))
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
