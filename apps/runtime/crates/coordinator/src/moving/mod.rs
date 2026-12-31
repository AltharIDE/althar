//! What the coordinator, a task's lead or the person through a card does to a task as a whole (`perform`, packages/runtime/src/
//! coordinator/taskActions.ts; ADR-086, ADR-097): the person's own buttons, through what they go through, so what applies where
//! the task stands is decided once. Each move reads where it stands first, so one that no longer applies does nothing, as a
//! second press does.

mod accepting;
mod answering;
mod parts;
mod plainly;
mod shaping;
mod steering;
mod words;

use std::sync::Arc;

use althar_kit::background::KeyedLock;
use althar_kit::errors::ErrorCode;
use althar_record::json::Json;
use althar_record::rusqlite::{Connection, Row};
use althar_record::{Envelope, Ledger, Writing};
use althar_rt_place::task_kinds::quick_in;
use althar_rt_read::Queries;
use althar_rt_read::thread::course::{Course, course};
use althar_rt_read::thread::held::HeldHere;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::errors::SessionError;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, Lane, ReadError};
use althar_rt_workflow::busy::Busy;
use althar_rt_workflow::changes::Changes;
use althar_rt_workflow::failed::Failed;
use althar_rt_workflow::plans::Plans;
use althar_rt_workflow::runs::Runs;
use althar_rt_workflow::runs::answering::StuckSaid;
use althar_rt_workflow::runs::checkouts::Checkouts;
use althar_rt_workflow::runs::stuck_info::StuckInfo;
use futures_util::future::BoxFuture;

use crate::picks::Picks;

pub use accepting::{Here, OpenChange};
pub(crate) use parts::{Part, Reads};
pub(crate) use shaping::Shaping;
pub use words::{cant_merge, push_refused, quoted};

/// What it is done through. Cloning it shares it.
#[derive(Clone)]
pub struct Moves {
    pub ledger: Ledger,
    pub queries: Queries,
    pub instance: Instance,
    pub sessions: Sessions,
    pub busy: Busy,
    pub plans: Plans,
    pub runs: Runs,
    pub checkouts: Checkouts,
    pub changes: Changes,
    pub picks: Picks,
    /// What went wrong with a change, in the words a call refused for it says.
    pub says: fn(Failed) -> String,
    /// A card is answered once, however often it is pressed.
    pub answering: Arc<KeyedLock>,
}

/// What can be done to a task: the person's own buttons, by what they do. Accepting a task without a pull request merges it here
/// (`MergeHere`), and pushing what merged is its own step (`PushHere`); a stuck step's card is answered as its buttons do:
/// accepted as it is or its review skipped, tried again on the agent it had, or handed to another agent and model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskMove {
    Stop,
    StopTurn,
    Hold,
    Restart,
    Done,
    Keep,
    Discard,
    MergeHere,
    PushHere,
    AsIs,
    SkipReview,
    Again,
    HandOn,
}

impl TaskMove {
    const ALL: [Self; 13] = [
        Self::Stop,
        Self::StopTurn,
        Self::Hold,
        Self::Restart,
        Self::Done,
        Self::Keep,
        Self::Discard,
        Self::MergeHere,
        Self::PushHere,
        Self::AsIs,
        Self::SkipReview,
        Self::Again,
        Self::HandOn,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::StopTurn => "stop_turn",
            Self::Hold => "hold",
            Self::Restart => "restart",
            Self::Done => "done",
            Self::Keep => "keep",
            Self::Discard => "discard",
            Self::MergeHere => "merge_here",
            Self::PushHere => "push_here",
            Self::AsIs => "as_is",
            Self::SkipReview => "skip_review",
            Self::Again => "again",
            Self::HandOn => "hand_on",
        }
    }

    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.as_str() == word)
    }
}

/// A task of the project, as the tools name it.
#[derive(Clone, Debug)]
pub struct Named {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub state: String,
    pub thread_id: String,
    pub parent: Option<String>,
}

impl Named {
    fn read(row: &Row<'_>) -> althar_record::rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            slug: row.get(1)?,
            title: row.get(2)?,
            state: row.get(3)?,
            thread_id: row.get(4)?,
            parent: row.get(5)?,
        })
    }
}

/// A task of a project, by its slug or its id.
pub fn task_of(
    connection: &Connection,
    project_id: &str,
    reference: &str,
) -> Result<Option<Named>, ReadError> {
    let task = "SELECT k.id, k.slug, k.title, k.state, t.id, k.parent_task_id
      FROM tasks k JOIN threads t ON t.task_id = k.id AND t.kind = 'task'
      WHERE k.project_id = ?1 AND (k.id = ?2 OR k.slug = ?2)";
    first(connection, task, [project_id, reference], Named::read)
}

/// What kind of task it is, as settling one asks.
#[derive(Clone, Copy, Debug, Default)]
pub struct Kind {
    /// A change, which is done once it merges.
    pub change: bool,
    /// A pull request of its own is open.
    pub pull_open: bool,
    /// It reviews someone's pull request, which was posted, and its lead answered since; and had a draft, whatever became of
    /// it: one that never had one has nothing ever to post.
    pub reviews: bool,
    answered: bool,
    drafted: bool,
}

impl Kind {
    pub fn read(connection: &Connection, task_id: &str) -> Result<Self, ReadError> {
        let quick = quick_in("k");
        let kind = format!(
            "SELECT NOT ({quick} OR EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'review')),
              EXISTS (SELECT 1 FROM external_links kl WHERE kl.task_id = k.id AND kl.kind = 'change'
                AND coalesce(kl.state, 'open') = 'open'),
              EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'review'),
              (EXISTS (SELECT 1 FROM review_drafts ad WHERE ad.task_id = k.id AND ad.state = 'posted')
                AND NOT EXISTS (SELECT 1 FROM review_drafts ad WHERE ad.task_id = k.id
                  AND ad.state IN ('pending', 'posting', 'failed', 'uncertain'))),
              EXISTS (SELECT 1 FROM review_drafts r WHERE r.task_id = k.id)
            FROM tasks k WHERE k.id = ?1"
        );
        let read = first(connection, &kind, [task_id], |row| {
            Ok(Self {
                change: row.get(0)?,
                pull_open: row.get(1)?,
                reviews: row.get(2)?,
                answered: row.get(3)?,
                drafted: row.get(4)?,
            })
        });
        Ok(read?.unwrap_or_default())
    }
}

/// Whether the word a move is made on still stands, asked just before it writes anything, and once a merge or push holds its
/// locks: a turn that ended, or an errand of that word paused or called off meanwhile, stops it.
pub type Word = Arc<dyn Fn() -> BoxFuture<'static, Result<(), Failed>> + Send + Sync>;

/// What a move needs beyond the task, from the call that asks it or the card it left.
#[derive(Clone, Default)]
pub struct Given {
    /// Each repository's head as whoever asks read it, by its slug: what merging it here goes up to, and where the branch it
    /// pushes must still be, where it says any.
    pub heads: Option<Vec<(String, String)>>,
    /// When the card answered was made: a plan changed since isn't the one it asked to start.
    pub shown_at: Option<String>,
    /// For a stuck step: the call it answers, and the answer.
    pub attention_id: Option<String>,
    pub answer: Option<StuckSaid>,
    pub stands: Option<Word>,
}

impl Given {
    async fn stands(&self) -> Result<(), Failed> {
        match &self.stands {
            Some(stands) => stands().await,
            None => Ok(()),
        }
    }
}

/// Done, or nothing to do and why: the task already stands so, or the move doesn't apply where it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done(String),
    Nothing(String),
}

/// Why a move wasn't made.
#[derive(Debug, thiserror::Error)]
pub enum NotMoved {
    #[error(transparent)]
    Failed(#[from] Failed),
    #[error(transparent)]
    Session(#[from] SessionError),
}

impl From<ActError> for NotMoved {
    fn from(error: ActError) -> Self {
        Self::Failed(error.into())
    }
}

impl From<ReadError> for NotMoved {
    fn from(error: ReadError) -> Self {
        Self::Failed(error.into())
    }
}

/// A call of a task's that a step waits on the person for.
#[derive(Clone, Debug)]
pub struct Stuck {
    pub id: String,
    pub info: StuckInfo,
}

/// The task's open stuck call, as its card shows it, where it has one.
pub fn stuck_of(connection: &Connection, task_id: &str) -> Result<Option<Stuck>, ReadError> {
    let call = "SELECT id, payload FROM attention_requests WHERE task_id = ?1 AND kind = 'stuck' AND state = 'open'
      ORDER BY created_at DESC LIMIT 1";
    let call: Option<(String, String)> = first(connection, call, [task_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let Some((id, payload)) = call else {
        return Ok(None);
    };
    let payload = Json::parse(&payload)
        .map_err(|error| ReadError::unreadable("what a step needs the person for", error))?;
    let info = StuckInfo::read(payload);
    Ok(Some(Stuck { id, info }))
}

impl Moves {
    pub async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        let read = (self.queries).read(Lane::Interactive, move |connection, _| read(connection));
        read.await
    }

    async fn write<T: Send + 'static>(
        &self,
        write: impl FnOnce(&Writing<'_>) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, ActError> {
        self.ledger.write(None, write).await
    }

    /// Where a task stands: its state, its plan waiting, its latest run, and whether an agent is on it.
    pub async fn standing(&self, task_id: &str) -> Result<Course, ActError> {
        let (held, task) = (HeldHere(self.sessions.clone()), task_id.to_owned());
        let standing = self.read(move |connection| course(connection, &task, &held));
        let standing = standing.await?;
        standing.ok_or_else(|| ActError::not_found("task", task_id))
    }

    /// Whether a task stands stopped: open, its latest run suspended, no agent on it.
    pub async fn is_stopped(&self, task_id: &str) -> Result<bool, ActError> {
        let standing = self.standing(task_id).await?;
        let open = matches!(standing.state.as_str(), "open" | "draft");
        Ok(open && standing.run_state.as_deref() == Some("suspended") && !standing.working)
    }

    /// A command of whoever makes the move, a new one each time.
    pub(crate) fn said(
        &self,
        kind: &'static str,
        payload: Json,
        actor_id: &str,
    ) -> Result<Envelope, ActError> {
        Ok(Envelope {
            command_id: self.ledger.making().id_as("cmd")?,
            command_type: kind,
            actor_id: actor_id.to_owned(),
            on_behalf_of: None,
            device_id: self.instance.device_id.clone(),
            aggregate_id: None,
            payload,
        })
    }

    /// Does a move, as the person's button does: what it did, or why there was nothing to do.
    pub async fn perform(
        &self,
        task: &Named,
        asked: TaskMove,
        actor_id: &str,
        given: Given,
    ) -> Result<Outcome, NotMoved> {
        let of = (task, asked, actor_id);
        match asked {
            TaskMove::MergeHere => Box::pin(self.merges_here((task, actor_id), given)).await,
            TaskMove::PushHere => Box::pin(self.pushes_here((task, actor_id), given)).await,
            TaskMove::AsIs | TaskMove::SkipReview | TaskMove::Again | TaskMove::HandOn => {
                Box::pin(self.answers_stuck(of, given)).await
            }
            TaskMove::Stop => self.stops(task, actor_id).await,
            TaskMove::StopTurn => self.stops_turn(task).await,
            TaskMove::Hold => self.holds(task, actor_id).await,
            TaskMove::Restart => Box::pin(self.restarts(task, actor_id, given)).await,
            TaskMove::Done => self.settles_done(task, actor_id, given).await,
            TaskMove::Keep => self.keeps(task, actor_id).await,
            TaskMove::Discard => self.discards(task, actor_id).await,
        }
    }
}

/// The code a failure refuses by, where it does.
fn code_of(error: &Failed) -> Option<&ErrorCode> {
    match error {
        Failed::Act(
            ActError::Refused(code) | ActError::Said { code, .. } | ActError::Called { code, .. },
        ) => Some(code),
        _ => None,
    }
}
