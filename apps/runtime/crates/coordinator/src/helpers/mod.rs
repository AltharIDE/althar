//! Helpers (packages/runtime/src/coordinator/helpers.ts; ADR-087, as "a task is a conversation plus parts" amends it). A
//! task's lead hands one of its changes to a helper, on any agent and model, to work on in the background while the person
//! keeps talking to the lead. It works in that change's worktree, the only one writing there until it reports, or in a copy
//! of its own of it ([`copies`]). It pushes nothing: the change ships with Ship, after its review.
//!
//! A helper has a session of its own, in a step thread of the task's (`helper:` and its id), briefed with what the lead
//! asked, whole ([`starting`]). Its last message, once its turn ends and it is done, is its result: kept on its thread and as
//! a file in the lead's scratch folder, then queued to the lead as quiet news, never the person's word, starting a lead that
//! stopped ([`ending`], and what it hears of its turns and its hour, [`following`]). Four of a task's at once, fifty in its
//! life, one level deep: a helper starts none, and asks the person nothing (the guards of [`althar_tools::guards`]).
//!
//! One done is kept, its session and its copy, until its task settles, so its lead can ask it more ([`asking`], DEV-225): it
//! is at work again, in the same conversation where its agent is still there, and its answer comes back as its result did.

mod asking;
mod copies;
mod ending;
mod following;
mod starting;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use althar_git::Git;
use althar_kit::background::{Background, KeyedLock, Scope};
use althar_record::rusqlite::{Connection, Row};
use althar_record::{Envelope, Ledger, Writing, fields};
use althar_rt_place::agents::accounts::limits::Limits;
use althar_rt_place::agents::accounts::usage::PlanUsage;
use althar_rt_place::workers::back::WorkBack;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::sessions::sending::Message;
use althar_rt_store::cards::touch_task;
use althar_rt_store::follow_ups::FollowUps;
use althar_rt_store::items::{At, Content, add_item};
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Instance, Lane, ReadError, Reads};

pub use starting::Start;

/// How many of a task's helpers may be at work or waiting for a place (four at work at once: workflow/src/busy), and in its
/// life.
pub const AT_WORK_OR_WAITING: usize = 10;
pub const IN_A_LIFE: i64 = 50;
/// How long a helper may work, from its start or from when it was last asked; then it is stopped and its lead told.
pub const HOUR: Duration = Duration::from_secs(60 * 60);
/// How long a done helper's agent is kept idle; then its session ends, and an ask starts it again from its thread so far. The
/// helper is kept all the same, its copy too, until its task settles.
pub const KEPT_IDLE: Duration = Duration::from_secs(30 * 60);
/// A failing service is tried again after each of these (ADR-060).
const PAUSES: [Duration; 3] = [
    Duration::from_secs(15),
    Duration::from_secs(60),
    Duration::from_secs(4 * 60),
];
/// Why a helper failed whose lead heard it in start_helper's answer, not as news.
const NOT_STARTED: &str = "Its agent couldn’t start.";
/// Why a helper failed whose agent went before it was done.
const AGENT_WENT: &str = "Its agent stopped before it was done.";
/// Why one stopped with its task.
const TASK_SETTLED: &str = "Its task settled.";
/// How a lead goes on where a helper can't be asked more.
const START_ANOTHER: &str =
    "start a new one with start_helper, its brief saying what it needs of what that one found";

/// What helpers stand on.
#[derive(Clone)]
pub struct Parts {
    pub ledger: Ledger,
    pub reads: Reads,
    pub instance: Instance,
    pub git: Git,
    pub sessions: Sessions,
    pub limits: Limits,
    pub plan_usage: PlanUsage,
    /// Tasks' work on their workers, brought back before a copy of it is made.
    pub work_back: WorkBack,
    pub follow_ups: FollowUps,
    pub background: Background,
    pub scope: Arc<Scope>,
}

/// The tasks' helpers. Cloning it shares it.
#[derive(Clone)]
pub struct Helpers(Arc<Inner>);

struct Inner {
    parts: Parts,
    /// Deliveries of a helper's result, one at a time by helper, and what else moves one done: an ask, its letting go.
    delivering: KeyedLock,
    /// Asks of a task's helpers, one at a time by task: each finds its places and worktrees as the one before left them.
    asking: KeyedLock,
    /// How many times each helper's failing service was tried again, for this run of Althar.
    tries: Mutex<HashMap<String, usize>>,
    /// Those at work as this launch began, which can only be an earlier one's: a new helper may still be starting as what was
    /// left is carried on.
    left_over: Vec<String>,
}

/// Who stops a helper: its lead, which knows why, or the person, which is said in the thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoppedBy {
    Lead,
    Person,
}

/// A helper, as what follows from it reads it.
#[derive(Clone, Debug)]
struct Helper {
    id: String,
    name: String,
    thread_id: String,
    agent_id: String,
    model: Option<String>,
    state: String,
    task_id: String,
    project_id: String,
    asks: i64,
}

const HELPER: &str =
    "id, name, thread_id, agent_id, model, state, task_id, project_id, asks FROM helpers";

fn helper_of(row: &Row<'_>) -> althar_record::rusqlite::Result<Helper> {
    Ok(Helper {
        id: row.get(0)?,
        name: row.get(1)?,
        thread_id: row.get(2)?,
        agent_id: row.get(3)?,
        model: row.get(4)?,
        state: row.get(5)?,
        task_id: row.get(6)?,
        project_id: row.get(7)?,
        asks: row.get(8)?,
    })
}

impl Helper {
    fn is_working(&self) -> bool {
        self.state == "working"
    }

    /// Its model as it was asked for; its agent, where none was.
    fn runs_on(&self) -> &str {
        self.model.as_deref().unwrap_or(&self.agent_id)
    }
}

/// The names of a task's helpers at work, the first started first.
fn working(connection: &Connection, task_id: &str) -> Result<Vec<String>, ReadError> {
    let names =
        "SELECT name FROM helpers WHERE task_id = ?1 AND state = 'working' ORDER BY started_at";
    rows(connection, names, [task_id], |row| row.get(0))
}

/// The task's helpers at work or waiting for a place, as many as may be: why no more starts, nor is asked.
fn at_the_most(at_work: &[String]) -> String {
    let names: Vec<String> = at_work.iter().map(|name| format!("\"{name}\"")).collect();
    format!(
        "{AT_WORK_OR_WAITING} helpers are at work or waiting for a place already ({}): wait for a result, or stop one with stop_helper.",
        names.join(", ")
    )
}

/// Whether a task is settled: what stops everything of it, its helpers too.
fn settled(connection: &Connection, task_id: &str) -> Result<bool, ReadError> {
    let at = "SELECT settled_at IS NOT NULL FROM tasks WHERE id = ?1";
    let settled = first(connection, at, [task_id], |row| row.get(0))?;
    Ok(settled.unwrap_or(false))
}

fn lead_thread(connection: &Connection, task_id: &str) -> Result<Option<String>, ReadError> {
    let lead = "SELECT id FROM threads WHERE task_id = ?1 AND kind = 'task'";
    first(connection, lead, [task_id], |row| row.get(0))
}

impl Helpers {
    /// Made before any helper can start, so what is at work now is an earlier launch's.
    pub async fn new(parts: Parts) -> Result<Self, ReadError> {
        let left_over = parts.reads.run(Lane::Interactive, |connection| {
            let left = "SELECT id FROM helpers WHERE state = 'working'";
            rows(connection, left, [], |row| row.get(0))
        });
        Ok(Self(Arc::new(Inner {
            left_over: left_over.await?,
            parts,
            delivering: KeyedLock::default(),
            asking: KeyedLock::default(),
            tries: Mutex::default(),
        })))
    }

    fn parts(&self) -> &Parts {
        &self.0.parts
    }

    fn sessions(&self) -> &Sessions {
        &self.0.parts.sessions
    }

    fn tries(&self) -> MutexGuard<'_, HashMap<String, usize>> {
        self.0.tries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> Result<T, ReadError> + Send + 'static,
    ) -> Result<T, ReadError> {
        self.parts().reads.run(Lane::Interactive, read).await
    }

    async fn write<T: Send + 'static>(
        &self,
        write: impl FnOnce(&Writing<'_>) -> Result<T, ActError> + Send + 'static,
    ) -> Result<T, ActError> {
        self.parts().ledger.write(None, write).await
    }

    async fn is_settled(&self, task_id: &str) -> Result<bool, ReadError> {
        let task_id = task_id.to_owned();
        self.read(move |connection| settled(connection, &task_id))
            .await
    }

    async fn lead_thread_of(&self, task_id: &str) -> Result<Option<String>, ReadError> {
        let task_id = task_id.to_owned();
        self.read(move |connection| lead_thread(connection, &task_id))
            .await
    }

    /// The state a helper is in now; none where it isn't there.
    async fn state_of(&self, id: &str) -> Result<Option<String>, ReadError> {
        let id = id.to_owned();
        let state = "SELECT state FROM helpers WHERE id = ?1";
        self.read(move |connection| first(connection, state, [id], |row| row.get(0)))
            .await
    }

    /// Moves a task's card, as something of its helpers' changed.
    async fn touch(&self, task_id: &str) -> Result<(), ActError> {
        let task_id = task_id.to_owned();
        self.write(move |writing| touch_task(writing, &task_id))
            .await
    }

    async fn say(&self, project_id: &str, thread_id: &str, said: Content) -> Result<(), ActError> {
        let at = At::of(project_id, thread_id);
        self.write(move |writing| add_item(writing, &at, &said).map(drop))
            .await
    }

    /// Something Althar tells a thread's agent, which its thread doesn't show: from Althar itself where `once` names it, so
    /// told again it is the same message, else under a command of its own.
    fn message(
        &self,
        thread_id: &str,
        body: &str,
        once: Option<&str>,
    ) -> Result<Message, ActError> {
        let Parts {
            ledger, instance, ..
        } = self.parts();
        let (command_id, actor_id) = match once {
            Some(once) => (once.to_owned(), &instance.system_id),
            None => (ledger.making().id_as("cmd")?, &instance.person_id),
        };
        let envelope = Envelope {
            command_id,
            command_type: "thread.send",
            actor_id: actor_id.clone(),
            on_behalf_of: None,
            device_id: instance.device_id.clone(),
            aggregate_id: None,
            payload: fields! { "threadId" => thread_id },
        };
        Ok(Message {
            quiet: true,
            ..Message::of(envelope, thread_id, body)
        })
    }
}
