//! What a task's lead calls of its run (packages/runtime/src/workflow/runs/runTools.ts): the report that ends its step, a
//! reviewer's of its review, the report
//! on its goal, the task's visual collection, and the pictures it shows in its thread, which the coordinator shows too. What each tool is, its words
//! and its input, is the catalog's (`althar_tools::catalog`), and so is who may call it.

mod asking;
mod descriptions;
mod finishing;
mod gallery;
mod reported;
mod reporting;
mod settling;
mod showing;
mod waiting;

use std::sync::{Arc, OnceLock};

use althar_kit::files::TaskRoot;
use althar_kit::js::is_space;
use althar_record::Writing;
use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_sessions::goals::rounds::{Reporter, goal_report_of, report_goal};
use althar_rt_store::artifacts::handed::Keeper;
use althar_rt_store::evidence::handing::Refusal;
use althar_rt_store::{ActError, ReadError};
use althar_tools::access::Access;
use althar_tools::failure::{Failure, Says};
use althar_tools::json::written;
use althar_tools::registry::{Answer, Call, Handlers};

use self::descriptions::GivenBefore;
use self::reported::Reported;
pub(crate) use self::reporting::{NO_REVIEW, followed};
use super::service::{Inner, Runs};

/// What the tools of a run stand on beside the runs.
pub struct Parts {
    pub runs: Runs,
    /// What keeps the pictures a lead hands.
    pub keeper: Keeper,
    /// Where tasks' worktrees and the coordinators' copies are.
    pub worktree_root: TaskRoot,
    /// The runtime's words for what fails under one.
    pub says: Says,
}

/// The tools of a run, over the runs once there are any: they are served before all they stand on is made. Cloning it shares it.
#[derive(Clone, Default)]
pub struct RunTools(Arc<OnceLock<Tools>>);

impl RunTools {
    /// The runtime has all of it.
    pub fn stand_on(&self, parts: Parts) {
        let tools = Tools {
            runs: parts.runs.0,
            keeper: parts.keeper,
            worktree_root: parts.worktree_root,
            says: parts.says,
            before: Arc::default(),
            reported: Arc::default(),
        };
        // The runtime makes one; a second would change nothing.
        let _ = self.0.set(tools);
    }

    /// What a call does over them, its input as the record keeps it.
    async fn done<F, Fut>(self, call: Call, does: F) -> Result<Answer, Failure>
    where
        F: FnOnce(Tools, Access, Json) -> Fut,
        Fut: Future<Output = Result<String, ActError>>,
    {
        let Some(tools) = self.0.get().cloned() else {
            return refused("Althar is still starting. Call it again.");
        };
        // What an agent sent is JSON, so it reads as what the record keeps.
        let given = (call.input.as_ref()).and_then(|input| Json::parse(&written(input)).ok());
        let says = tools.says;
        let done = does(tools, call.access, given.unwrap_or(Json::Null)).await;
        done.map(Answer::Text).map_err(|error| told(says, error))
    }
}

fn refused<T>(words: &str) -> Result<T, Failure> {
    Err(Failure::Refused(words.to_owned()))
}

/// Why a call failed: what a tool refuses in its own words is told as it is.
fn told(says: Says, error: ActError) -> Failure {
    match error {
        ActError::Read(ReadError::Refused {
            by: TOOL_REFUSED,
            words,
        }) => Failure::Refused(words),
        error => says.failed(error),
    }
}

/// The name of what a tool refuses, in the TypeScript.
const TOOL_REFUSED: &str = "ToolRefused";

/// A call refused, in the tool's own words.
pub(crate) fn refuses(words: impl Into<String>) -> ActError {
    let words = words.into();
    let by = TOOL_REFUSED;
    ActError::Read(ReadError::Refused { by, words })
}

/// A line of words, each run of space in it one.
pub(super) fn in_a_line(words: &str) -> String {
    let words = words.split(is_space).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

fn not_kept(Refusal(words): Refusal) -> ActError {
    refuses(words)
}

/// The tools done here, with what each answers.
pub fn handlers<A>(tools: &RunTools) -> Handlers<A> {
    let [ends, goal, collection, asks, waits, shows, reviews] =
        std::array::from_fn(|_| tools.clone());
    Handlers::default()
        .with("finish_step", move |call| {
            ends.clone().done(call, Tools::finish_step)
        })
        .with("report_goal", move |call| {
            goal.clone().done(call, Tools::report_goal)
        })
        .with("read_gallery", move |call| {
            collection.clone().done(call, Tools::read_gallery)
        })
        .with("wait_for_person", move |call| {
            asks.clone().done(call, Tools::wait_for_person)
        })
        .with("wait_for", move |call| {
            waits.clone().done(call, Tools::wait_for)
        })
        .with("show_pictures", move |call| {
            shows.clone().done(call, Tools::show_pictures)
        })
        .with("report_review", move |call| {
            reviews.clone().done(call, Tools::report_review)
        })
}

/// What one call works with. Cloning it shares it.
#[derive(Clone)]
struct Tools {
    runs: Arc<Inner>,
    keeper: Keeper,
    worktree_root: TaskRoot,
    says: Says,
    /// The descriptions given in a call sent back.
    before: Arc<GivenBefore>,
    reported: Arc<Reported>,
}

impl Tools {
    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ActError> {
        self.runs.read(read).await
    }

    async fn write<T: Send + 'static>(
        &self,
        write: impl FnOnce(&Writing<'_>) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, ActError> {
        self.runs.write(write).await
    }

    /// `report_goal`: only the live turn that was given the goal as it stands may report on it.
    async fn report_goal(self, access: Access, given: Json) -> Result<String, ActError> {
        let report = goal_report_of(&given)?;
        let by = Reporter {
            thread_id: access.thread_id,
            session_id: access.session_id,
            turn_id: access.turn.and_then(|turn| turn.id),
        };
        let kept = self.write(move |writing| report_goal(writing, &by, &report));
        Ok(kept.await?.to_owned())
    }
}
