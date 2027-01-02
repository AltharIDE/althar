//! A session as this runtime has it while it lasts (`Running`, packages/runtime/src/sessions/state.ts): its agent, what it
//! is decided and spoken to by, how its turn stands, and what it has in hand between them.

use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use althar_agents::connection::{AgentInfo, Closed, Connection, ProcessInfo, Session};
use althar_agents::registry::Agent;
use althar_kit::background::{Latch, Queue, Scope};
use althar_kit::machine::groups::StopReport;
use althar_kit::machine::reader::list_processes;
use althar_kit::machine::stopping::{GRACE, Seen, stop_processes};
use althar_kit::machine::tree::{parents_of, tree_of};
use althar_record::fields;
use althar_record::json::Json;
use althar_rt_place::agents::accounts::Account;
use althar_rt_place::policy::permissions::RequestContext;
use althar_rt_place::worktrees::on_disk;
use althar_rt_store::items::recorder::{BetweenTurns, ContextTrail, Recorder};
use althar_rt_store::live::{LeftShown, TurnStopper};
use althar_tools::server::Granted;
use tokio::sync::{OnceCell, watch};

use super::Core;
use super::delivering::Unended;
use super::interrupting::StopNext;
use super::laid_skills::LaidSkills;
use super::left_running::{InHand, LeftRunning, still_busy};
use super::on_worker::There;
use super::ports::{Place, Times};
use super::readings::Reading;
use crate::briefs::compact::ContextUsed;
use crate::lead_choice::LeadChoice;
use crate::state::context::{ContextKept, LastUse, Occupied};
use crate::state::limits::LEFT_STOPS_WITHIN;
use crate::state::thread::{Brief, Starting, ThreadContext};
use crate::turns::thread_moves::Moves;

/// Why a session is stopped by whoever asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// Something stopped it: who, as they say; none, where Althar did for work of its own.
    Stopped(Option<TurnStopper>),
    /// The runtime closes: the next launch carries on what waits.
    Shutdown,
    /// Its task settled.
    Settled,
    /// It rested long enough: it starts again when it is spoken to.
    Idle,
}

impl StopReason {
    /// Its name, as the record keeps it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stopped(_) => "stopped",
            Self::Shutdown => "shutdown",
            Self::Settled => "settled",
            Self::Idle => "idle",
        }
    }
}

/// How a session is to end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StopRequest {
    Completed(StopReason),
    /// Its agent went, or lost its connection.
    Lost,
    /// Another took its thread: by its id.
    Superseded(String),
}

impl StopRequest {
    /// The state it leaves its session in.
    pub fn state(&self) -> &'static str {
        match self {
            Self::Completed(_) => "completed",
            Self::Lost => "lost",
            Self::Superseded(_) => "superseded",
        }
    }

    /// As its record says it.
    pub fn said(&self) -> Json {
        match self {
            Self::Completed(reason) => {
                let by = match reason {
                    StopReason::Stopped(by) => *by,
                    _ => None,
                };
                fields! {
                    "state" => "completed",
                    "reason" => reason.as_str(),
                    "stoppedBy" if by.map(|by| by.as_str()),
                }
            }
            Self::Lost => fields! { "state" => "lost" },
            Self::Superseded(by) => fields! { "state" => "superseded", "by" => by.clone() },
        }
    }
}

/// Why a failed delivery waits, rather than being tried again by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// Its service was out of reach: an explicit retry, or new words.
    Transient,
    /// Its account is out until its reset.
    UsageLimit,
    /// An interrupted undo is to be recovered first.
    Recovery,
}

/// One input a turn was given, as it goes back to wait where the turn never had it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Given {
    pub id: String,
    /// It waits to go with another, and starts no turn of its own.
    pub noted: bool,
    /// It is the compaction the person asked for (`COMPACT`).
    pub compacts: bool,
    /// The person's own words, sent from their window or a paired device.
    pub persons: bool,
    /// Said in the turn as it went, its agent didn't take it, and it couldn't be recorded as put back: the turn's end puts
    /// it back, however it ends.
    pub untaken: bool,
}

/// A brief that couldn't be written as its turn was made: no turn goes out without it.
#[derive(Clone, Copy, Debug, Default)]
pub struct BriefTrouble {
    /// How many times running it couldn't: each waits longer before it is tried again.
    pub failed: u32,
    /// The session is to be woken for another try: one at a time, however many messages wake it before then.
    pub retrying: bool,
    /// The thread says its history can't be read: once, until it can be again.
    pub said: bool,
}

/// The turn running: from the moment its input is its own until its agent's work on it is over.
pub struct TurnNow {
    pub id: String,
    /// Open once its prompt has reached the agent: before, there is nothing for an interrupt to stop.
    pub prompt_sent: Arc<Latch>,
    /// Asked to stop: one whose prompt hasn't gone out never does.
    pub stop_asked: bool,
    /// Who stopped it, where they said: its end says so, and the person's in the thread.
    pub stopped_by: Option<TurnStopper>,
    /// Where the thread's line stood as it was asked to stop, by its newest input's place: what was said by then, of a turn
    /// that never went out, is let go only by words said after.
    pub stopped_after: Option<i64>,
    /// Its prompt goes out, or has: a stop from here is its agent's to answer.
    pub out: bool,
    /// What records its events, once it does.
    pub recording: Option<Recorder>,
    pub started_at: i64,
    /// What it was given: its own input, and what was said in it since.
    pub inputs: Vec<Given>,
    /// Words may be said in it (`turns::steering`): once its prompt goes out, and not in a compaction.
    pub steerable: bool,
    /// What its agent says next goes after what was just said in it.
    pub split: bool,
    /// It carries something shown in the thread, which makes it the person's.
    pub by_person: bool,
    /// It is a turn of Althar's own for the thread's goal.
    pub goal_round: bool,
}

/// How a session stands now.
#[derive(Default)]
pub struct Now {
    pub turn: Option<TurnNow>,
    /// A turn is being made ready: a lead chosen from here is taken up by the turn after it.
    pub lead_held: bool,
    /// A stop asked for while a turn was being made ready, which calls it off as it is claimed.
    pub(super) stop_next: Option<StopNext>,
    /// What a turn that broke down in Althar before its prompt went out was to give, by id: whatever wakes the session's
    /// deliveries, only words said since send it, or the person trying again, as it may break down the same way.
    pub broke_on: Option<HashSet<String>>,
    /// A turn that is over whose end couldn't be recorded: recorded before anything else is given.
    pub(super) unended: Option<Arc<Unended>>,
    /// The place kept for the turn about to begin, let go of as it does.
    pub place: Option<Place>,
    /// Since when its turn has asked for a place it hasn't been given.
    pub asked_for_place: Option<i64>,
    /// How many times in a row a turn couldn't be recorded as delivered, though there was room.
    pub unrecorded: u32,
    pub stopping: bool,
    /// The person's stop is on its way to it.
    pub leaving: bool,
    /// What was last said to it that starts a turn: where it ends without having read it, an agent is started again on it.
    pub said: Option<Said>,
    /// The first intent to stop it, which survives a crash while it is carried out and can't be replaced.
    pub stop_intent: Option<StopRequest>,
    pub held: Option<Held>,
    /// The failed turn whose input waits, so a later word of the person's resumes it.
    pub held_turn: Option<String>,
    /// Input an earlier session already dispatched, or that was held for the person: left aside until their own word.
    pub blocked: Option<HashSet<String>>,
    /// The brief the first turn starts with.
    pub brief: Option<Brief>,
    /// A failed first turn with no input still has its brief to try again.
    pub retry_brief: Option<Brief>,
    /// How writing its brief as its turn is made has gone, where it couldn't be.
    pub brief_trouble: BriefTrouble,
    pub context: ContextKept,
    pub background: Vec<LeftRunning>,
    /// The ports its agent's tree listened on as its last turn began: none of them is a server's that turn starts.
    pub listening_before: Arc<BTreeSet<u16>>,
    /// Tool calls it began outside a turn Althar sent, and hasn't finished.
    pub calls_open: HashSet<String>,
    pub last: LastUse,
    /// When something it left running ended between turns, if it hasn't spoken since.
    pub wake_at: Option<i64>,
    /// Who leads it next, and where it stands with its task's moves.
    pub moves: Moves,
    /// It took its thread with a lead picked as it started, for its first turn to take up.
    pub adopted_lead: bool,
    /// Its agent was turned off, and its thread couldn't be handed on: tried once.
    pub off_tried: bool,
    /// Its agent is being set to a model or effort now.
    pub setting_lead: bool,
    /// Another session is taking its place: it takes no turns until that is ready, or failed.
    pub handing_over: bool,
    /// An aside opened with + with nothing said in it yet: its brief waits for the person's first words.
    pub waits_for_words: bool,
    /// Briefed as an aside: told a lead's whole brief once it becomes work, with what its sandbox lets through.
    pub aside: Option<Aside>,
    /// What the agent last said its session cost.
    pub cost: Option<f64>,
    /// What its next turn spent before it was delivered.
    pub before: Spent,
    /// Until when its account has nothing left, as its card was last told while its turn waits for that.
    pub usage_out: Option<String>,
}

/// What a turn spends before it is delivered, in milliseconds: its session's start or handover, which only its first counts,
/// and its wait for a place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spent {
    pub session: i64,
    pub starting: Option<Starting>,
    pub place: i64,
}

/// What an aside's lead wasn't told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Aside {
    pub sandbox: Option<String>,
}

/// A session on its thread.
pub struct Running {
    pub session_id: String,
    pub agent: Arc<Agent>,
    /// The account it runs on (ADR-012).
    pub account: Account,
    pub thread: ThreadContext,
    /// What its permission requests are decided by.
    pub request: RequestContext,
    pub session: Session,
    pub info: AgentInfo,
    pub process: Option<ProcessInfo>,
    pub(super) closed: Closed,
    /// Its own work: its deliveries, what it hears, what watches what it left running.
    pub(super) scope: Arc<Scope>,
    /// Its connection and what else it holds, let go of once.
    pub(super) holds: Mutex<Option<Holds>>,
    /// Althar's tools: dropped, its token opens nothing more.
    pub(super) tools: Mutex<Option<Granted>>,
    pub(super) let_go: OnceCell<Option<StopReport>>,
    pub(super) wake: Queue<()>,
    /// Held while a turn is delivered, so stopping waits for the turn to be recorded.
    pub(super) delivering: tokio::sync::Mutex<()>,
    /// Held while its agent is set to a model or effort, so two choices never cross.
    pub(super) lead_lock: tokio::sync::Mutex<()>,
    /// Held while a turn's end is recorded and said: its session's own end is recorded after.
    pub(super) finishing: Arc<tokio::sync::Mutex<()>>,
    /// Whether a turn's end waits for room on the disk: nobody who stops the session waits for that.
    pub(super) no_room: watch::Sender<bool>,
    /// What its agent says of what it costs and of its account's plan, to be kept in the order it was said.
    pub(super) readings: Queue<Reading>,
    pub(super) stop: Queue<StopRequest>,
    /// Open once the first stop intent's durable write has finished: a shutdown waits for it before it interrupts anything.
    pub(super) stop_recorded: Latch,
    pub(super) ended: Latch,
    /// What records what it says between turns.
    pub(super) between: BetweenTurns,
    pub(super) between_items: Recorder,
    /// What its agent said of how full its context is, for each recorder of the session.
    pub(super) trail: ContextTrail,
    pub(super) now: Mutex<Now>,
}

/// What a session holds of the computer until it is let go of.
pub(super) struct Holds {
    pub connection: Connection,
    pub skills: LaidSkills,
    /// Its agent on its task's worker, where it runs there: kept until its connection is closed.
    pub there: Option<There>,
}

/// A session as it stands, for what reads its thread (`RunningSummary`, packages/runtime/src/sessions/state.ts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub session_id: String,
    /// When the turn running started, and when its last ended, in milliseconds.
    pub turn_started_at: Option<i64>,
    pub turn_ended_at: Option<i64>,
    /// How full its context is; none until its agent says.
    pub context: Option<ContextUsed>,
    /// What it left running in the background.
    pub background: Vec<LeftShown>,
    /// On its way out, not one to carry on with.
    pub stopping: bool,
    /// Who leads from its next turn, where that was changed.
    pub next_lead: Option<LeadChoice>,
    /// Another is taking its thread over.
    pub handing_over: bool,
    /// Its folder moved under it, or is moving.
    pub moved: bool,
    /// Its turn is tried again only once the person says so.
    pub held_for_recovery: bool,
    /// Its agent runs on its task's worker, in the copy made there as it started.
    pub on_worker: bool,
}

impl Running {
    /// How it stands now.
    pub fn summary(&self) -> Summary {
        let on_worker = {
            let holds = self.holds.lock().unwrap_or_else(PoisonError::into_inner);
            holds.as_ref().is_some_and(|holds| holds.there.is_some())
        };
        let now = self.now();
        Summary {
            session_id: self.session_id.clone(),
            turn_started_at: now.turn.as_ref().map(|turn| turn.started_at),
            turn_ended_at: now.last.turn_ended_at,
            context: now.context.used,
            background: now.background.iter().map(LeftRunning::shown).collect(),
            stopping: now.stopping,
            next_lead: now.moves.next_lead.clone(),
            handing_over: now.handing_over,
            moved: now.moves.moved || now.moves.moving,
            held_for_recovery: now.held == Some(Held::Recovery),
            on_worker,
        }
    }

    pub fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn thread_id(&self) -> &str {
        self.thread.thread_id()
    }

    pub fn project_id(&self) -> &str {
        self.thread.project_id()
    }

    /// Whether its turn runs now.
    pub fn in_turn(&self) -> bool {
        self.now().turn.is_some()
    }

    /// Whether the turn's prompt goes out from here, in one step with whether it was asked to stop: a stop before never
    /// sees it sent, and one after is for its agent. What is sent now may be said in it as it goes; not in a compaction,
    /// which is the agent's command.
    pub(super) fn goes_out(&self, compacting: bool) -> bool {
        let mut now = self.now();
        let Some(turn) = now.turn.as_mut().filter(|turn| !turn.stop_asked) else {
            return false;
        };
        turn.out = true;
        turn.steerable = !compacting;
        true
    }

    /// Whether its agent is still at work, though its turn may have ended.
    pub fn is_busy(&self, now: i64, times: &Times) -> bool {
        let state = self.now();
        let hand = InHand {
            turn_running: state.turn.is_some(),
            background: &state.background,
            calls_open: state.calls_open.len(),
            worked_at: state.last.worked_at,
            wake_at: state.wake_at,
        };
        still_busy(hand, now, times.quiet, times.wake)
    }

    /// Asks it to end so; the first asked counts.
    pub(super) fn ask_to_stop(&self, request: StopRequest) {
        self.stop.offer(request);
    }

    /// Over once a turn's end waits for room on the disk.
    pub(super) async fn out_of_room(&self) {
        // Its sender is the session's own, which is here as long as this is asked.
        let _ = self.no_room.subscribe().wait_for(|full| *full).await;
    }

    /// Takes back Althar's tools from it.
    pub(super) fn revoke_tools(&self) {
        let _ = self
            .tools
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

/// Something said to a session, with the thread's stops as it was: one since calls off starting an agent on it.
#[derive(Clone, Copy, Debug)]
pub struct Said {
    pub stops: u64,
    /// The session was stopping.
    pub stopping: bool,
}

impl Now {
    /// The person's word came: what was held for them goes with it.
    pub fn words_came(&mut self) {
        self.blocked = None;
        if matches!(self.held, Some(Held::Transient | Held::Recovery)) {
            self.held = None;
        }
    }

    /// Whether its brief starts no turn by itself: an aside's opened with + and a chat's started again wait for a message or
    /// a goal.
    pub fn waits_to_be_asked(&self) -> bool {
        self.waits_for_words || (self.brief.as_ref()).is_some_and(|brief| brief.waits_for_words)
    }

    /// Whether an input is left aside until the person's own word.
    pub fn is_blocked(&self, input_id: &str) -> bool {
        (self.blocked.as_ref()).is_some_and(|blocked| blocked.contains(input_id))
    }

    /// What it has to do or waits on that its agent isn't asked to compact beside.
    pub fn occupied(&self) -> Occupied {
        Occupied {
            stopping: self.stopping,
            briefed_next: self.brief.is_some(),
            changing_lead: self.moves.next_lead.is_some() || self.setting_lead,
            moved: self.moves.moved || self.moves.moving,
            handing_over: self.handing_over,
            held: self.held.is_some(),
            calls_open: !self.calls_open.is_empty(),
        }
    }
}

/// Stops what an agent's process started, before it exits and they are given to another parent: detached commands too, which
/// never reported an output file.
async fn stop_descendants(pid: u32) {
    let below = on_disk(move || {
        let listing = list_processes()?;
        let mut tree = tree_of(&parents_of(&listing), &[pid]);
        tree.remove(&pid);
        let tree = tree.into_iter();
        let seen = tree.map(|pid| Seen::in_listing(&listing, pid));
        Some(seen.collect::<Vec<Seen>>())
    });
    stop_left(&below.await.flatten().unwrap_or_default()).await;
}

/// Stops the processes of what an agent left running, and says which wouldn't stop; whether all did.
pub(super) async fn stop_left(seen: &[Seen]) -> bool {
    let outlived = stop_processes(seen, GRACE).await;
    if !outlived.is_empty() {
        tracing::warn!(pids = ?outlived, "What an agent left running would not stop");
    }
    outlived.is_empty()
}

impl Core {
    /// Lets go of all a session holds, once: its own work stops, then what it left running, then its agent with all it
    /// started, and its skills are thrown away. How stopping its process went. Whoever asks after the first waits for it.
    pub(super) async fn let_go(&self, running: &Arc<Running>) -> Option<StopReport> {
        let clock = self.background.clock().clone();
        let going = running.clone();
        let work = async move {
            let all = going.let_go.get_or_init(|| async {
                going.scope.close().await;
                going.between.close().await;
                // The last of them: what keeps them is over once it has them all.
                going.readings.offer(Reading::Over);
                // Windows keeps them in the agent's own job, which goes with it.
                if let Some(pid) = going
                    .process
                    .as_ref()
                    .map(|process| process.pid)
                    .filter(|_| cfg!(unix))
                {
                    tokio::select! {
                        () = stop_descendants(pid) => {}
                        () = clock.sleep(LEFT_STOPS_WITHIN) => {}
                    }
                }
                let held = going
                    .holds
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take();
                let Holds {
                    connection,
                    skills,
                    there,
                } = held?;
                going.revoke_tools();
                let report = connection.close().await;
                drop(there);
                skills.away().await;
                report
            });
            *all.await
        };
        // Behind whoever asks, so one that gives up waiting never leaves it half closed.
        let work = self.background.fork("Sessions.letGo", &self.closing, work);
        work.join().await.done().flatten()
    }
}
