//! What a session needs of the parts of the runtime that stand beside it: the agents as this computer has them (their
//! accounts, models and programs), what a session is given beside its brief (skills, the person's servers, what its sandbox
//! lets through), and the setups its folders wait for. Each is a trait here, as a test has its own.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use althar_agents::connection::{ConfigOption, McpServer, ServerNotice, Transport};
use althar_agents::registry::{Agent, NoLaunch};
use althar_agents::system::Variables;
use althar_agents::usage::UsageWindow;
use althar_record::rusqlite::Connection;
use althar_rt_place::agents::accounts::Account;
use althar_rt_place::agents::reaching::Start;
use althar_rt_place::agents::tools::HeldSkills;
use althar_rt_place::policy::permissions::Reach;
use althar_rt_store::reads::first;
use althar_rt_store::worker_wait::WorkerHold;
use althar_rt_store::{ActError, ReadError};
use althar_wire::generated::ToolRole;
use futures_util::future::BoxFuture;

use super::errors::SessionFailed;
use super::worker_waits::WorkerWait;
use crate::lead_choice::LeadChoice;
use crate::stand_in::StandIn;

/// What an account is picked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picking {
    pub agent_id: String,
    pub project_id: String,
    pub thread_id: String,
    /// The one asked for, where one was.
    pub account_id: Option<String>,
    /// The one it ran on before it went to sleep, kept where it can be.
    pub prefer_account_id: Option<String>,
    pub model: Option<String>,
}

/// An agent and its model as a person knows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Named {
    pub agent: String,
    pub model: Option<String>,
}

/// Work asked of an agent, that may not be able to take it: its model, or the agent itself, may be turned off.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Routing {
    pub agent_id: String,
    pub model: Option<String>,
    pub project_id: String,
    /// The lead a review reviews, which it never goes to.
    pub reviewing: Option<LeadChoice>,
}

/// Where work goes instead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Onward {
    pub agent_id: String,
    /// None on the agent it was asked of: the account asked for stays.
    pub account_id: Option<String>,
    pub model: Option<String>,
    /// The agent it was asked of can take no work at all, turned off or left with no account.
    pub off: bool,
}

/// Where work asked of an agent runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Route {
    /// There, as asked.
    Here,
    /// The same model through another agent with room; where none has it, the agent's own strongest other one. With what the
    /// thread says of it.
    Onward { to: Onward, said: String },
    /// Nowhere: why, with what to do.
    Refused(String),
}

/// A model an agent stopped listing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gone {
    pub agent_id: String,
    pub model: String,
    pub project_id: String,
    pub reviewing: Option<LeadChoice>,
    /// The agents that turned out not to list it either.
    pub besides: Vec<String>,
}

/// Another agent that offers a model gone from one's list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Further {
    pub to: Onward,
    /// Its name.
    pub agent: String,
    /// What the thread says once it takes the work.
    pub said: String,
}

/// Whether two choices of lead run the same model, whichever agents offer it.
pub type SameModel = Box<dyn Fn(&LeadChoice, &LeadChoice) -> bool + Send + Sync>;

/// The agents on this computer: their accounts, what each offers, and how each is reached.
pub trait AgentsHere: Send + Sync {
    /// One by its id, as the registry or the person has it.
    fn agent(&self, agent_id: &str) -> Result<Arc<Agent>, ActError>;

    /// The account a session runs on, or why none can take it.
    fn pick(&self, picking: Picking) -> BoxFuture<'_, Result<Account, ActError>>;

    /// What the account adds to its agent's environment: its own home.
    fn env(&self, account: &Account) -> Variables;

    /// The account's folder: its own home, or the agent's usual one.
    fn home(&self, agent: &Agent, account: &Account) -> String;

    /// Makes the account's home ready for a session.
    fn prepare<'a>(&'a self, account: &'a Account) -> BoxFuture<'a, ()>;

    /// The way to an agent. None is started yet, but for Althar's own. Its environment is what every agent's is, `reaching`'s
    /// over that beneath (`althar_rt_place::agents::reaching`): git as Althar has it, whose settings the lead's guard counts
    /// on from there, and signed out where it reads what a stranger wrote.
    fn reach(&self, agent: Arc<Agent>, start: Start) -> BoxFuture<'_, Result<Transport, NoLaunch>>;

    /// Downloads its own program at its first use: whether it was brought, or why not.
    fn install<'a>(&'a self, agent: &'a Agent) -> BoxFuture<'a, Result<bool, String>>;

    /// Reads again what Althar holds of the agent: its sign-in, and the models it lists.
    fn refresh<'a>(&'a self, agent_id: &'a str) -> BoxFuture<'a, ()>;

    /// Whether the agent listed the model lately, whatever it lists now.
    fn listed_lately<'a>(&'a self, agent_id: &'a str, model: &'a str) -> BoxFuture<'a, bool>;

    /// The account's agent stopped listing the model, and still didn't when asked again for a while.
    fn model_gone<'a>(&'a self, account: &'a Account, model: &'a str) -> BoxFuture<'a, ()>;

    /// An agent and a model by their names.
    fn named<'a>(&'a self, agent_id: &'a str, model: Option<&'a str>) -> BoxFuture<'a, Named>;

    /// Where work asked of an agent runs.
    fn route(&self, routing: Routing) -> BoxFuture<'_, Result<Route, ActError>>;

    /// Another agent with room that offers a model gone from its own agent's list: never one the person turned it off for.
    fn past_gone(&self, gone: Gone) -> BoxFuture<'_, Option<Further>>;

    /// Reads the agents' models as they are now, to say whether two choices run the same one.
    fn same_model(&self) -> BoxFuture<'_, Result<SameModel, ActError>>;

    /// Until when the account a lead ran on, or every one it could run on, has nothing left; none where it has usage.
    fn spent<'a>(
        &'a self,
        lead: &'a StandIn,
        project_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, ActError>>;

    /// What a thread says as the lead a session stood in for leads again.
    fn back_words<'a>(
        &'a self,
        given: &'a StandIn,
        stood_in: &'a LeadChoice,
        account_id: Option<&'a str>,
    ) -> BoxFuture<'a, String>;

    /// The model a session started on its agent's own default goes to where that is one the person switched off (ADR-015):
    /// none where it stays; refused where every other is off too.
    fn instead_of_switched_off<'a>(
        &'a self,
        agent: &'a Agent,
        project_id: &'a str,
        options: &'a [ConfigOption],
    ) -> BoxFuture<'a, Result<Option<String>, Box<SessionFailed>>>;

    /// The person's default effort for a model.
    fn default_effort<'a>(
        &'a self,
        agent_id: &'a str,
        model: &'a str,
    ) -> BoxFuture<'a, Option<String>>;

    /// Whether the account's usage reads as needing its sign-in again.
    fn sign_in_fault<'a>(&'a self, account: &'a Account) -> BoxFuture<'a, bool>;

    /// The plan's windows as the agent said them with what it streams.
    fn heard<'a>(&'a self, account: &'a Account, windows: Vec<UsageWindow>) -> BoxFuture<'a, ()>;

    /// Whether the person turned the agent off as a whole.
    fn is_off<'a>(&'a self, agent_id: &'a str) -> BoxFuture<'a, Result<bool, ActError>>;

    /// Until when an account has nothing left; none where it has usage.
    fn out_until<'a>(
        &'a self,
        account: &'a Account,
    ) -> BoxFuture<'a, Result<Option<String>, ActError>>;

    /// When the window that leaves an agent nearly out resets; none where none does, or its account doesn't say.
    fn nearly_out<'a>(
        &'a self,
        lead: &'a StandIn,
        project_id: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, ActError>>;

    /// A turn reached the account's limit, and its agent said no reset: its usage is read again, so the reset is known
    /// before the limit is said. What it last read stays where it can't be.
    fn reached_its_limit<'a>(&'a self, account: &'a Account) -> BoxFuture<'a, ()>;
}

/// Which threads an agent can run on. While this runtime hasn't all that follows from some threads' turns, nothing starts
/// on those and nothing is said to them: each is refused, by the part it needs (`ReadError::Owed`), before anything is done.
pub trait MayRun: Send + Sync {
    fn may_run<'a>(&'a self, thread_id: &'a str) -> BoxFuture<'a, Result<(), ActError>>;
}

/// Whether a thread is one this runtime runs agents on: a coordinator's, a task's own, where its lead works, or its review's;
/// none where there is no such thread.
pub fn runs_here(connection: &Connection, thread_id: &str) -> Result<Option<bool>, ReadError> {
    let sql = "SELECT kind IN ('coordinator', 'task') OR (kind = 'step' AND node_key = 'review') FROM threads WHERE id = ?1";
    first(connection, sql, [thread_id], |row| {
        Ok(row.get::<_, Option<bool>>(0)?.unwrap_or(false))
    })
}

/// Every thread.
#[derive(Clone, Copy, Debug, Default)]
pub struct AnyThread;

impl MayRun for AnyThread {
    fn may_run<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<(), ActError>> {
        Box::pin(async { Ok(()) })
    }
}

/// Skills laid out for a session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GivenSkills {
    /// The folder they are laid out in, thrown away with the session.
    pub folder: PathBuf,
    /// The session they were laid out for.
    pub session_id: String,
    /// Those it is given, each by id and its version's tree hash (ADR-008).
    pub given: Vec<GivenSkill>,
    /// Those this agent can't use.
    pub omitted: Vec<OmittedSkill>,
}

/// A skill an agent can't use, and what it lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OmittedSkill {
    pub id: String,
    pub missing: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GivenSkill {
    pub id: String,
    pub tree_hash: String,
}

/// Whose session something is given to.
pub struct ForSession<'a> {
    pub role: ToolRole,
    pub project_id: &'a str,
    pub session_id: &'a str,
    pub agent: &'a Agent,
    /// The folders its agent works in.
    pub folders: Vec<String>,
}

/// What a session is given beside its brief and Althar's tools.
pub trait Outfit: Send + Sync {
    /// The skills the person chose for it, but those `held` names, laid out: none where it has none; or why they couldn't be.
    fn skills<'a>(
        &'a self,
        session: ForSession<'a>,
        held: BTreeSet<String>,
    ) -> BoxFuture<'a, Result<Option<GivenSkills>, String>>;

    /// Throws a session's skills away.
    fn skills_over<'a>(&'a self, skills: &'a GivenSkills) -> BoxFuture<'a, ()>;

    /// The skills turned off for the role or the project (ADR-097): by name, left out of those laid out, and as the agent
    /// itself holds the person's own back.
    fn held_skills<'a>(&'a self, session: ForSession<'a>) -> BoxFuture<'a, HeldSkills>;

    /// The person's own servers ticked for the role (ADR-097); `repositorys` where the repository's own may be given too.
    fn servers<'a>(
        &'a self,
        session: ForSession<'a>,
        http: bool,
        repositorys: bool,
    ) -> BoxFuture<'a, Vec<McpServer>>;

    /// What a session said of one of the person's servers, and why, for Settings' list of them.
    fn server_said(&self, server: &ServerNotice, why: &str);

    /// What a project's lead would ask to run outside its sandbox from the start, a task's from its own folders, before the
    /// rules say what goes; none where that can't be told.
    fn reach<'a>(
        &'a self,
        project_id: &'a str,
        task_id: Option<&'a str>,
    ) -> BoxFuture<'a, Option<Reach>>;
}

/// A session given nothing beside its brief and Althar's tools.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bare;

impl Outfit for Bare {
    fn skills<'a>(
        &'a self,
        _: ForSession<'a>,
        _: BTreeSet<String>,
    ) -> BoxFuture<'a, Result<Option<GivenSkills>, String>> {
        Box::pin(async { Ok(None) })
    }

    fn skills_over<'a>(&'a self, _: &'a GivenSkills) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    fn held_skills<'a>(&'a self, _: ForSession<'a>) -> BoxFuture<'a, HeldSkills> {
        Box::pin(async { HeldSkills::default() })
    }

    fn servers<'a>(&'a self, _: ForSession<'a>, _: bool, _: bool) -> BoxFuture<'a, Vec<McpServer>> {
        Box::pin(async { Vec::new() })
    }

    fn server_said(&self, _: &ServerNotice, _: &str) {}

    fn reach<'a>(&'a self, _: &'a str, _: Option<&'a str>) -> BoxFuture<'a, Option<Reach>> {
        Box::pin(async { Some(Reach::default()) })
    }
}

/// A task's folders as its session finds them.
pub trait FoldersReady: Send + Sync {
    /// The task's folders that were removed come back before an agent starts in them, and are set up again (ADR-056).
    fn bring_back<'a>(&'a self, thread_id: &'a str) -> BoxFuture<'a, Result<(), ActError>>;

    /// Over once the task's folders are set up, or their setup failed: a lead's first turn waits for it.
    fn set_up<'a>(&'a self, task_id: &'a str) -> BoxFuture<'a, ()>;

    /// How its folders were set up, for its lead's brief; none where there is nothing to say.
    fn told<'a>(&'a self, task_id: &'a str) -> BoxFuture<'a, Option<String>>;
}

/// A lead's or a reviewer's turn, about to ask for a place among the agents at work here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlaceAsked {
    pub task_id: String,
    pub thread_id: String,
    pub session_id: String,
    pub review: bool,
    /// A helper's of the task's lead, by its own thread.
    pub helper: bool,
    /// The person started or switched to the agent: its first turn is theirs.
    pub by_person: bool,
}

/// A place kept for a turn that is about to begin: let go of as it does, when its session counts by itself, or as it turns
/// out not to.
pub type Place = Box<dyn Send + Sync>;

/// A task's worker that has no room for its lead's start now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldBy {
    pub worker_id: String,
    /// The task it runs, where it is known.
    pub task_id: Option<String>,
    pub hold: WorkerHold,
}

/// A turn that carries what the person said to a task's lead.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PersonsTurn {
    pub task_id: String,
    pub thread_id: String,
    pub session_id: String,
    pub turn_id: String,
}

/// What stands around a task's turns: the places agents take on this computer, and what its runs keep as a turn begins.
pub trait AroundTurns: Send + Sync {
    /// Whether another task's run on a lead's worker is its to wait for in Up next.
    fn gates_starts(&self) -> bool {
        false
    }

    /// Before a task's lead starts: what lets its worker go for others once the start ends, dropped however it ends; or what
    /// holds the worker, when the lead starts there once it is free. Where its task runs here, nothing holds it.
    fn start_gate<'a>(
        &'a self,
        _task_id: &'a str,
        _thread_id: &'a str,
    ) -> BoxFuture<'a, Result<Place, HeldBy>> {
        Box::pin(async { Ok(Box::new(()) as Place) })
    }

    /// A place for it, where there is one now. None waits for one: `Sessions::wake` says there may be, and it asks again,
    /// keeping its turn in the line.
    fn place(&self, asked: PlaceAsked) -> BoxFuture<'_, Option<Place>>;

    /// The session on a thread was looked at and has no turn to give now, as where what waited was taken back: a place kept
    /// for one is let go of.
    fn asks_no_more(&self, _thread_id: &str) {}

    /// A lead's turn is about to go out: what the person committed by hand since its last is held before it reads anything,
    /// so it can't commit on top of it first.
    fn lead_turn<'a>(&'a self, task_id: &'a str, thread_id: &'a str) -> BoxFuture<'a, ()>;

    /// What the person said is in a turn of a task's lead: where its worktrees stand is kept, so what it commits can wait for
    /// Ship.
    fn persons_turn(&self, turn: PersonsTurn) -> BoxFuture<'_, ()>;
}

/// Turns with nothing around them: each has a place at once.
#[derive(Clone, Copy, Debug, Default)]
pub struct Alone;

impl AroundTurns for Alone {
    fn place(&self, _: PlaceAsked) -> BoxFuture<'_, Option<Place>> {
        Box::pin(async { Some(Box::new(()) as Place) })
    }

    fn lead_turn<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(async {})
    }

    fn persons_turn(&self, _: PersonsTurn) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

/// How long things of a session take, as a test makes them short.
#[derive(Clone, Debug)]
pub struct Times {
    /// How long an agent has to end its turn when asked, before it is stopped with its process.
    pub stop_grace: Duration,
    /// How long a task is under way after its last agent went or its lead's turn ended, before its card is read again.
    pub between_agents: Duration,
    /// How often, and how long, a start looks for the program Althar brings for its agent.
    pub program_wait: Waits,
    /// How often, and how long, a start asks its agent again for a model it listed lately and doesn't list now.
    pub model_wait: Waits,
    /// How long an agent must say nothing outside a turn Althar sent to be taken as done.
    pub quiet: Duration,
    /// How long an agent is given to wake once something it left running ended.
    pub wake: Duration,
    /// How long after a turn ends what the agent says is still that turn's.
    pub trails: Duration,
    /// How long the coordinator rests with nothing to do before its session is let go of.
    pub coordinator_idle: Duration,
    /// How long a session rests before its agent is asked to compact a full context.
    pub compaction_idle: Duration,
    /// How a lead's start waits for its task's worker.
    pub worker_wait: WorkerWait,
}

/// Every so often, for a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waits {
    pub every: Duration,
    pub within: Duration,
}

impl Waits {
    /// How many times that is: at least once.
    pub(super) fn tries(self) -> u128 {
        (self.within.as_millis())
            .div_ceil(self.every.as_millis().max(1))
            .max(1)
    }
}

impl Default for Times {
    fn default() -> Self {
        let seconds = Duration::from_secs;
        Self {
            stop_grace: seconds(10),
            between_agents: seconds(30),
            program_wait: Waits {
                every: seconds(3),
                within: seconds(60),
            },
            model_wait: Waits {
                every: seconds(30),
                within: seconds(6 * 60),
            },
            quiet: seconds(30),
            wake: seconds(5 * 60),
            trails: seconds(1),
            coordinator_idle: seconds(30 * 60),
            compaction_idle: seconds(60 * 60),
            worker_wait: WorkerWait::default(),
        }
    }
}
