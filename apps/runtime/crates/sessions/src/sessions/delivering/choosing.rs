//! What a turn is made of, chosen of what waits on its thread: the inputs said in it, whether it compacts, and whether it
//! goes on with the thread's goal. Every turn is chosen here, and claimed after ([`super::claiming`]).

use std::sync::Arc;

use althar_record::rusqlite::Connection;
use althar_rt_store::reads::rows;
use althar_rt_store::{ActError, Lane, ReadError};
use althar_wire::generated::ThreadGoal;

use super::super::Core;
use super::super::interrupting::StopNext;
use super::super::running::{Given, Held, Running};
use super::super::sending::{input_waiting, release_held};
use crate::briefs::compact::COMPACT;
use crate::goals::rounds::end_goal_round;
use crate::goals::runnable_goal;
use crate::state::context::{can_compact_while_idle, idle_long_enough};
use crate::state::prompt::Disposition;
use crate::state::thread::ThreadContext;

/// An input that waits on a thread for a turn, or for the turn of another.
#[derive(Clone, Debug)]
pub(super) struct Input {
    pub id: String,
    /// Its place in the thread's line.
    pub sequence: i64,
    pub body: String,
    pub disposition: Disposition,
    pub dictated: bool,
    /// The kind of its author.
    author: String,
    sender_kind: String,
    pub news: bool,
    /// Its thread shows it.
    pub shown: bool,
    /// An earlier turn gave it to an agent already: its thread shows it where that one read it.
    pub given: bool,
    /// The agent whose usage ran out as it had it last, by its id.
    pub cut_by: Option<String>,
    /// It waits to go with another, and starts no turn of its own.
    pub noted: bool,
}

/// Whether an input is the person's own word: what they sent from a window or a paired device.
pub(in crate::sessions) fn is_persons_word(author: &str, sender_kind: &str) -> bool {
    author == "person" && matches!(sender_kind, "window" | "paired_device")
}

impl Input {
    pub fn is_persons_word(&self) -> bool {
        is_persons_word(&self.author, &self.sender_kind)
    }

    pub fn is_by_person(&self) -> bool {
        self.author == "person"
    }

    pub fn given(&self) -> Given {
        Given {
            id: self.id.clone(),
            noted: self.noted,
            compacts: self.body == COMPACT,
            persons: self.is_persons_word(),
            untaken: false,
        }
    }
}

/// What waits on a thread, in the order it was said.
fn waiting_on(connection: &Connection, thread_id: &str) -> Result<Vec<Input>, ReadError> {
    rows(
        connection,
        "SELECT i.id, i.body, i.disposition, i.dictated, i.sender_kind, i.input_origin, i.state, a.kind AS author,
          EXISTS (SELECT 1 FROM thread_items ti WHERE ti.user_input_id = i.id) AS shown,
          EXISTS (SELECT 1 FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
            WHERE di.user_input_id = i.id AND d.delivered_at IS NOT NULL) AS given,
          (SELECT s.agent_id FROM turn_delivery_inputs di JOIN turn_deliveries d ON d.id = di.delivery_id
            JOIN provider_sessions s ON s.id = d.provider_session_id
            WHERE di.user_input_id = i.id AND d.error_class = 'usage_limit' ORDER BY d.requested_at DESC LIMIT 1) AS cut_by, i.sequence
        FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
        WHERE i.thread_id = ?1 AND i.state IN ('queued', 'noted')
        ORDER BY i.sequence",
        [thread_id],
        |row| {
            Ok(Input {
                id: row.get(0)?,
                body: row.get(1)?,
                disposition: Disposition::read(&row.get::<_, String>(2)?),
                dictated: row.get(3)?,
                sender_kind: row.get(4)?,
                news: row.get::<_, String>(5)? == "news",
                noted: row.get::<_, String>(6)? == "noted",
                author: row.get(7)?,
                shown: row.get(8)?,
                given: row.get(9)?,
                cut_by: row.get(10)?,
                sequence: row.get(11)?,
            })
        },
    )
}

/// What a turn is to be.
#[derive(Clone, Debug)]
pub(super) struct Chosen {
    /// Althar asks its agent to compact its context as it rests.
    pub idle: bool,
    /// It only compacts its agent's context: so, or because the person asked for it.
    pub compacting: bool,
    pub inputs: Vec<Input>,
    /// All that waited and wasn't left aside, by id, as it was chosen: claimed only while it is still so.
    pub waited: Vec<String>,
    /// The goal it works on.
    pub goal: Option<ThreadGoal>,
    /// It is a turn of Althar's own for the goal: nothing was said that starts one.
    pub goal_round: bool,
}

impl Chosen {
    /// Whether a stop calls it off, asked for before it was claimed: not one that gives something said since, nor one of
    /// nobody's words that wasn't being made ready yet.
    pub fn is_called_off(&self, stop: StopNext) -> bool {
        let said_by_then = self.inputs.iter().all(|one| one.sequence <= stop.after);
        said_by_then && (stop.readied || !self.inputs.is_empty())
    }

    /// The goal it works on, by its number, and whether it is a turn of Althar's own for it.
    pub fn works_on(&self) -> Option<(i64, bool)> {
        let goal = self.goal.as_ref()?;
        Some((goal.revision, self.goal_round))
    }
}

impl Core {
    /// Whether its agent is to compact its context as it rests: it is full, and nothing else is under way.
    pub(in crate::sessions) fn is_to_compact(&self, running: &Running) -> bool {
        let now = running.now();
        let compacts = running.agent.strategy.compacts;
        can_compact_while_idle(&running.thread, &now.context, compacts, now.occupied())
    }

    /// Whether an idle compaction is due: it is to compact, and has rested long enough.
    pub(in crate::sessions) fn idle_due(&self, running: &Running) -> bool {
        let last = running.now().last;
        self.is_to_compact(running)
            && idle_long_enough(last, self.now(), self.times.compaction_idle)
    }

    /// Whether an idle compaction can start: due, with nothing said and no goal to go on with.
    pub(super) fn idle_can_start(
        &self,
        connection: &Connection,
        running: &Running,
    ) -> Result<bool, ReadError> {
        let thread_id = running.thread_id();
        if self.batches.pending(thread_id)
            || !self.idle_due(running)
            || input_waiting(connection, thread_id)?
        {
            return Ok(false);
        }
        let leads = matches!(running.thread, ThreadContext::Task(_));
        Ok(!leads || runnable_goal(connection, thread_id)?.is_none())
    }

    /// The same, read by itself.
    pub(super) async fn could_compact(
        self: &Arc<Self>,
        running: &Arc<Running>,
    ) -> Result<bool, ReadError> {
        let (core, of) = (self.clone(), running.clone());
        self.reads
            .run(Lane::Interactive, move |connection| {
                core.idle_can_start(connection, &of)
            })
            .await
    }

    /// The goal a turn of a lead's can work on now. One out of rounds ends here.
    pub(super) async fn goal_of(&self, running: &Running) -> Result<Option<ThreadGoal>, ActError> {
        let ThreadContext::Task(task) = &running.thread else {
            return Ok(None);
        };
        if task.helper.is_some() {
            return Ok(None);
        }
        let thread = running.thread_id().to_owned();
        let read = move |connection: &Connection| runnable_goal(connection, &thread);
        let Some(goal) = self.reads.run(Lane::Interactive, read).await? else {
            return Ok(None);
        };
        if goal.rounds < goal.round_limit {
            return Ok(Some(goal));
        }
        let thread = running.thread_id().to_owned();
        let ended = self.ledger.write(None, move |writing| {
            end_goal_round(writing, &thread, goal.revision, None)
        });
        ended.await.map(|()| None)
    }

    /// Chooses the next turn of what waits. None where there is none to give: nothing waits that starts one, or what does is
    /// left aside for the person's own word.
    pub(super) async fn choose(
        self: &Arc<Self>,
        running: &Arc<Running>,
        idle: bool,
        goal: Option<ThreadGoal>,
    ) -> Result<Option<Chosen>, ActError> {
        let thread = running.thread_id().to_owned();
        let read = move |connection: &Connection| waiting_on(connection, &thread);
        let waiting = self.reads.run(Lane::Interactive, read).await?;
        self.let_theirs_go(running, &waiting).await?;
        let queued: Vec<Input> = {
            let now = running.now();
            let ours = waiting.iter().filter(|input| !now.is_blocked(&input.id));
            ours.cloned().collect()
        };
        // Compacting the agent's context is a turn of its own, said bare as the agent's own command: what was said before it
        // goes first, and what after, next. A brief not yet read waits for the turn after, so nothing is left behind it.
        // Notes before it start nothing, so they wait for the turn after it.
        let compact_at = queued.iter().position(|input| input.body == COMPACT);
        let before = &queued[..compact_at.unwrap_or(queued.len())];
        let asked_to_compact = compact_at.filter(|_| before.iter().all(|input| input.noted));
        if idle && (goal.is_some() || waiting.iter().any(|input| !input.noted)) {
            return Ok(None);
        }
        let compacting = idle || asked_to_compact.is_some();
        let inputs = match (idle, asked_to_compact) {
            (true, _) => Vec::new(),
            (false, Some(at)) => vec![queued[at].clone()],
            (false, None) => before.to_vec(),
        };
        // Notes alone start no turn: they are read with the next one, whatever starts it.
        let asking = idle || inputs.iter().any(|input| !input.noted);
        let goal = goal.filter(|_| !compacting);
        let goal_round = goal.is_some() && !asking;
        if !asking {
            let mut now = running.now();
            // Starting for an unsent message doesn't authorize another queued input, or a brief alone if that message was
            // withdrawn.
            if now.blocked.is_some() {
                let mut held = waiting.iter().filter(|input| !input.noted);
                if held.any(|input| now.is_blocked(&input.id)) {
                    now.held = Some(Held::Recovery);
                }
                return Ok(None);
            }
            let briefs = (now.brief.as_ref()).is_some_and(|brief| !brief.only_for_goal);
            // An aside opened with + waits for the person's first message or goal, and a chat started again for the next: what
            // its brief replays was asked before. The coordinator only answers messages.
            let waits = matches!(running.thread, ThreadContext::Coordinator(_))
                || (now.waits_to_be_asked() && !goal_round);
            if waits || !(goal_round || briefs) {
                return Ok(None);
            }
        }
        Ok(Some(Chosen {
            idle,
            compacting,
            inputs,
            waited: queued.into_iter().map(|input| input.id).collect(),
            goal,
            goal_round,
        }))
    }

    /// While connecting, `send` has no session to tell. The person's word accepted meanwhile, from their window or a paired
    /// device, is the durable request to go on: it survives another restart, while what was dispatched before, what the
    /// person said that waits for their word again, quiet news and a socket's message never let anything be sent again.
    async fn let_theirs_go(&self, running: &Running, waiting: &[Input]) -> Result<(), ActError> {
        let fresh = {
            let now = running.now();
            let word = |input: &Input| {
                input.is_persons_word() && !input.given && !now.is_blocked(&input.id)
            };
            now.blocked.is_some() && waiting.iter().any(word)
        };
        if !fresh {
            return Ok(());
        }
        // What was held for them goes with their word, as theirs: no longer held, as a usage limit putting it back would
        // keep it.
        let (thread, person) = (
            running.thread_id().to_owned(),
            self.instance.person_id.clone(),
        );
        let released = self
            .ledger
            .write(None, move |writing| release_held(writing, &thread, &person));
        released.await?;
        running.now().words_came();
        Ok(())
    }
}
