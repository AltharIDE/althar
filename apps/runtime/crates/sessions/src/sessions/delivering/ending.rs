//! A turn's end: how its agent's work on it went, recorded with what follows from it in one transaction, what the agent
//! never had put back to wait, and what the person should know said in the thread.

use std::sync::Arc;
use std::time::Duration;

use althar_domain::AggregateType;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::follow_ups::{End, Owed, TurnEnd};
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::reserve::OutOfRoom as _;
use althar_rt_store::{ActError, Lane};

use super::super::Core;
use super::super::handing_over::Afresh;
use super::super::running::{Given, Held, Running, Spent, TurnNow};
use super::super::sending::{input_fact, input_waiting};
use super::choosing::is_persons_word;
use super::giving::Turning;
use super::outcome::{Outcome, Went};
use super::telling::Ready;
use crate::briefs::compact::COMPACT;
use crate::goals::rounds::end_goal_round;
use crate::state::thread::ThreadContext;
use crate::turns::times::TurnTimings;

/// How soon a prompt its agent refused is tried again.
const REFUSED_AGAIN: Duration = Duration::from_secs(1);

/// What recording a turn's end gave.
pub(super) struct Recorded {
    owed: Option<Owed>,
    /// What it was given that waits for the person's own word, by id.
    held_theirs: Vec<String>,
}

/// Gives what follows from a turn's recorded end, as Live says it ended, in one step nothing interrupts: as it is let go
/// of, so that a line of its thread that can't be said, or a panic as it is, never keeps it from its followers.
struct Follows {
    core: Arc<Core>,
    owed: Option<Owed>,
    end: TurnEnd,
}

impl Drop for Follows {
    fn drop(&mut self) {
        if let Some(owed) = self.owed.take() {
            self.core.follow_ups.release(owed);
        }
        self.core.live.tell(LiveEvent::TurnEnded(self.end.clone()));
    }
}

/// What of a turn's end its transaction writes.
pub(super) struct Ending {
    pub turn_id: String,
    pub outcome: Outcome,
    pub end: TurnEnd,
    /// Where its time went, where that is known.
    pub timings: Option<String>,
    /// The goal it worked on, and whether it was a turn of Althar's own for it.
    pub goal: Option<(i64, bool)>,
    /// What it was given, as its session kept it.
    pub given: Vec<Given>,
}

/// A turn that is over, whose end is to be recorded, and what follows from that done.
#[derive(Clone)]
pub(in crate::sessions) struct Unended {
    pub(super) ready: Arc<Ready>,
    pub(super) spent: Spent,
    pub(super) ending: Arc<Ending>,
}

impl Core {
    /// Ends a turn: whether what waits is to be looked at again at once.
    pub(super) async fn finish_turn(
        self: &Arc<Self>,
        running: &Arc<Running>,
        turning: Turning,
        mut went: Went,
    ) -> Result<bool, ActError> {
        let turn_id = turning.id().to_owned();
        let chosen = &turning.ready.chosen;
        // What the turn left open is kept as far as it came: the message being written, and any command's output.
        let ended = turning.items.end().await;
        self.keep_or_say(ended, "Could not record the end of a message", &mut went);
        if matches!(running.thread, ThreadContext::Task(_)) {
            let kept = self.undo.checkpoints().after_turn(&turn_id).await;
            if let Err(error) = kept {
                tracing::warn!(%error, "Could not finish a chat checkpoint");
            }
        }
        let ended_at = self.now();
        let over = {
            let mut now = running.now();
            if !(chosen.idle && went.prevented) {
                now.last.turn_ended_at = Some(ended_at);
            }
            now.turn.take()
        };
        // Its copies made fresh again for its next turn now, while the person reads and writes, rather than as they wait.
        if turning.ready.copies.is_some() {
            self.copies.after_turn(running.project_id());
        }
        let timings = self.timings(running, &turning, &went, ended_at).await;
        let (given, stopped) = match over {
            Some(TurnNow {
                inputs,
                stopped_by,
                stopped_after,
                ..
            }) => (inputs, (stopped_by, stopped_after)),
            None => Default::default(),
        };
        let outcome = Outcome::of(went, chosen.compacting, stopped);
        {
            let mut now = running.now();
            now.held = outcome.held;
            now.held_turn = outcome.held.map(|_| turn_id.clone());
        }
        self.say_compaction(running, &turning, &outcome).await;
        let ending = Arc::new(Ending {
            end: outcome.end(running, &turn_id),
            timings: Some(timings.json().text()),
            goal: chosen.works_on(),
            turn_id,
            outcome,
            given,
        });
        let unended = Unended {
            ready: turning.ready.clone(),
            spent: turning.spent,
            ending: ending.clone(),
        };
        self.records_end(running, unended).await?;
        let outcome = &ending.outcome;
        if outcome.is_lost() {
            return Ok(false);
        }
        let again = chosen.idle || !(outcome.went.prevented || outcome.is_refused());
        let held = running.now().held == Some(Held::Recovery) || outcome.held.is_some();
        // Out of usage outside a run, its queue is looked at once more, so its card says it waits for the reset whoever wakes
        // it next. In a run, its step says what it waits for, and carries it on.
        if outcome.held == Some(Held::UsageLimit)
            && !running.now().stopping
            && !self.is_in_run(running).await.unwrap_or(true)
        {
            running.wake.offer(());
        }
        Ok(again && !held)
    }

    /// Records a turn's end, and does what there is to once it is. Where it can't be, it is kept to be recorded before
    /// anything else is given (`ends_what_is_over`): until then the thread's turn would read as running.
    pub(super) async fn records_end(
        self: &Arc<Self>,
        running: &Arc<Running>,
        unended: Unended,
    ) -> Result<(), ActError> {
        let ending = &unended.ending;
        let recorded = match self.record_turn_end(running, ending).await {
            Ok(recorded) => recorded,
            Err(error) => {
                running.now().unended = Some(Arc::new(unended));
                return Err(error);
            }
        };
        self.settles(running, &unended.ready, unended.spent, ending, recorded)
            .await;
        if ending.outcome.is_lost() {
            let said = ending.outcome.said.clone().unwrap_or_default();
            self.hand_over(running, Afresh::Lost(said));
        }
        Ok(())
    }

    /// Records the end of a turn that is over, where it couldn't be as it ended.
    pub(super) async fn ends_what_is_over(
        self: &Arc<Self>,
        running: &Arc<Running>,
    ) -> Result<(), ActError> {
        let Some(unended) = running.now().unended.take() else {
            return Ok(());
        };
        let finishing = running.finishing.clone().lock_owned().await;
        let (core, of) = (self.clone(), running.clone());
        // Whole, though its session ends meanwhile: that waits for it, as for any turn's end.
        let ends = async move {
            let _finishing = finishing;
            // Its session's end records the turns left open too.
            match core.is_open(&unended.ending.turn_id).await {
                Ok(true) => core.records_end(&of, Unended::clone(&unended)).await,
                Ok(false) => Ok(()),
                Err(error) => {
                    of.now().unended = Some(unended);
                    Err(error)
                }
            }
        };
        let ends = (self.background).fork("Sessions.finishTurn", &self.closing, ends);
        ends.join().await.done().unwrap_or(Ok(()))
    }

    /// What there is to do once a turn's end is recorded: what its agent never read goes back, its thread says what the person
    /// should know, and what follows from it is given.
    pub(super) async fn settles(
        self: &Arc<Self>,
        running: &Arc<Running>,
        ready: &Ready,
        spent: Spent,
        ending: &Ending,
        recorded: Recorded,
    ) {
        let follows = Follows {
            core: self.clone(),
            owed: recorded.owed,
            end: ending.end.clone(),
        };
        let (turn_id, outcome) = (ending.turn_id.as_str(), &ending.outcome);
        self.put_back(running, ready, spent, outcome, recorded.held_theirs);
        if let Err(error) = self.say_ended(running, turn_id, outcome).await {
            tracing::warn!(%error, "Could not say how a turn ended");
        }
        self.log_turn_end(running, turn_id, outcome);
        drop(follows);
    }

    async fn timings(
        &self,
        running: &Running,
        turning: &Turning,
        went: &Went,
        ended_at: i64,
    ) -> TurnTimings {
        let spent = turning.spent;
        // A session started for a step that waited for a place counts that wait in its first turn.
        let waited = match spent.starting {
            None => 0,
            Some(_) => self.waited(&running.session_id).await.max(0),
        };
        // In a task of several changes, how many commits it made in each, from where each stood as it began.
        let mut changes = Vec::new();
        for head in &turning.heads {
            let since = format!("{}..HEAD", head.commit);
            let count = self
                .git
                .git(&head.path, ["rev-list", "--count", &since])
                .await;
            let commits = count
                .ok()
                .and_then(|count| count.trim().parse::<i64>().ok());
            if let Some(commits) = commits.filter(|commits| *commits > 0) {
                changes.push((head.name.clone(), commits));
            }
        }
        TurnTimings {
            place: spent.place + waited,
            session: spent.starting.map_or(0, |_| spent.session),
            starting: spent.starting,
            work: (ended_at - turning.started_at).max(0),
            tools: went.tools.total(ended_at),
            ready: Some(turning.readied),
            copies: (turning.ready.copies.as_ref()).map(|copies| copies.took),
            first: went.first,
            changes: (!changes.is_empty()).then_some(changes),
        }
    }

    async fn waited(&self, session_id: &str) -> i64 {
        let session = session_id.to_owned();
        let read = self.reads.run(Lane::Interactive, move |connection| {
            first(
                connection,
                "SELECT json_extract(f.payload, '$.waited') FROM record_events f
                JOIN node_attempts a ON a.id = f.aggregate_id AND f.aggregate_type = 'node_attempt'
                WHERE a.provider_session_id = ?1 AND f.type = 'node_attempt.admitted'
                  AND json_extract(f.payload, '$.waited') IS NOT NULL
                ORDER BY f.sequence DESC LIMIT 1",
                [session],
                |row| row.get::<_, i64>(0),
            )
        });
        read.await.ok().flatten().unwrap_or(0)
    }

    /// Records it. Until it is written the turn reads as running, and no other can begin on the thread: written as soon as
    /// it can be.
    pub(super) async fn record_turn_end(
        self: &Arc<Self>,
        running: &Arc<Running>,
        ending: &Arc<Ending>,
    ) -> Result<Recorded, ActError> {
        let write = || {
            let (core, running, ending) = (self.clone(), running.clone(), ending.clone());
            self.ledger.write(None, move |writing| {
                core.writes_end(writing, &running, &ending)
            })
        };
        match self.reserve.written(write).await {
            // Its session may end meanwhile, and whoever stops it waits for no room.
            Err(error) if error.out_of_room() => {
                running.no_room.send_replace(true);
                let recorded = self.reserve.kept(write).await;
                running.no_room.send_replace(false);
                recorded
            }
            recorded => recorded,
        }
    }

    fn writes_end(
        &self,
        writing: &Writing<'_>,
        running: &Running,
        ending: &Ending,
    ) -> Result<Recorded, ActError> {
        let (outcome, turn_id) = (&ending.outcome, ending.turn_id.as_str());
        let went = &outcome.went;
        let stop_reason = went.ended.as_ref().map(|ended| ended.stop_reason.clone());
        let usage = went.ended.as_ref().and_then(|ended| ended.usage.as_ref());
        let usage = usage.and_then(|usage| serde_json::to_string(usage).ok());
        let never = went.prevented.then_some(None::<String>);
        let set = set!("turn_deliveries";
            "state" => outcome.state.to_owned(),
            "stop_reason" => stop_reason.clone(),
            "usage" => usage,
            "error_class" => outcome.error_class.map(str::to_owned),
            "delivered_at" if never,
            "ended_at" => writing.timestamp()?,
            "timings" => ending.timings.clone(),
        );
        let revision = writing.change(turn_id, &set)?;
        writing.record(&Fact {
            project_id: Some(running.project_id()),
            aggregate_type: AggregateType::TurnDelivery,
            aggregate_id: turn_id,
            revision,
            kind: match outcome.state {
                "interrupted" => "turn_delivery.interrupted",
                "failed" => "turn_delivery.failed",
                _ => "turn_delivery.completed",
            },
            payload: fields! {
                "stopReason" if stop_reason,
                "errorClass" if outcome.error_class,
                // Whose stop it was, which Try again reads.
                "stoppedBy" if ending.end.stopped_by.clone(),
            },
            actor_id: &self.instance.system_id,
            command_id: None,
        })?;
        // What follows from the turn's end is owed with it: a launch that stops before it is done leaves it to the next. Where
        // its agent went, that follows from its session's end, which comes next and says how: asked of both, it is done twice.
        let owed = if outcome.error_class == Some("agent_exited") {
            None
        } else {
            let end = End::TurnEnded(ending.end.clone());
            Some((self.follow_ups).owe(writing, running.project_id(), end)?)
        };
        if let Some((goal, round)) = ending.goal.filter(|_| !went.prevented) {
            let why = self.goal_stopped(writing, running, outcome, round)?;
            end_goal_round(writing, running.thread_id(), goal, why)?;
        }
        let held_theirs = self.give_inputs_back(writing, running, ending)?;
        Ok(Recorded { owed, held_theirs })
    }

    /// Why a turn's end stops its goal; none where it goes on.
    fn goal_stopped(
        &self,
        writing: &Writing<'_>,
        running: &Running,
        outcome: &Outcome,
        round: bool,
    ) -> Result<Option<&'static str>, ActError> {
        let going = {
            let now = running.now();
            !now.stopping && !now.handing_over
        };
        let waiting = writing.read(|connection| {
            input_waiting(connection, running.thread_id()).map_err(ActError::from)
        })?;
        let ended = outcome.went.ended.as_ref();
        let refused = ended.is_some_and(|ended| ended.stop_reason == "refusal");
        if refused || (outcome.state == "interrupted" && going && !waiting) {
            return Ok(Some("The agent stopped without working on the goal."));
        }
        let waits = match outcome.held {
            None => false,
            Some(Held::Transient) => !round,
            Some(_) => true,
        };
        let failed = outcome.state == "failed" && !outcome.is_lost() && !waits;
        Ok(failed.then_some("The agent could not continue. Resume the goal to try again."))
    }

    /// Puts back what its agent never had, or can't have now: refused, nothing was delivered; out of usage, or its service
    /// out of reach, what the person said waits for the agent that carries on, while Althar's own prompts are given again by
    /// what carries the work on. What is held for the person's own word, by id.
    fn give_inputs_back(
        &self,
        writing: &Writing<'_>,
        running: &Running,
        ending: &Ending,
    ) -> Result<Vec<String>, ActError> {
        let outcome = &ending.outcome;
        let back = outcome.went.prevented
            || outcome.is_refused()
            || outcome.is_lost()
            || outcome.held.is_some();
        let untaken = |id: &str| (ending.given.iter()).any(|input| input.untaken && input.id == id);
        if !back && !ending.given.iter().any(|input| input.untaken) {
            return Ok(Vec::new());
        }
        // Read of its record, with what was said in it as it went.
        let given: Vec<(Given, i64)> = writing.read(|connection| {
            rows(
                connection,
                "SELECT i.id, i.body, i.sender_kind, a.kind, i.sequence FROM turn_delivery_inputs di
                JOIN user_inputs i ON i.id = di.user_input_id JOIN actors a ON a.id = i.author_actor_id
                WHERE di.delivery_id = ?1 AND i.state IN ('queued', 'noted', 'delivered') ORDER BY di.position",
                [&ending.turn_id],
                |row| {
                    let (id, body): (String, String) = (row.get(0)?, row.get(1)?);
                    let (sender, author): (String, String) = (row.get(2)?, row.get(3)?);
                    let noted = ending.given.iter().any(|one| one.id == id && one.noted);
                    let given = Given {
                        noted,
                        compacts: body == COMPACT,
                        persons: is_persons_word(&author, &sender),
                        untaken: untaken(&id),
                        id,
                    };
                    Ok((given, row.get(4)?))
                },
            )
            .map_err(ActError::from)
        })?;
        let mut held_theirs = Vec::new();
        for (input, sequence) in given {
            // Of a turn that had its own, only what its agent said it couldn't take.
            if !back && !input.untaken {
                continue;
            }
            // A compaction isn't wanted of a fresh session.
            if outcome.is_lost() && input.compacts {
                continue;
            }
            // What the person said, out of reach, is held for them, on the input: only their own word lets it go, whatever
            // else starts or resumes the thread meanwhile.
            let called_off = outcome.calls_off(sequence);
            // Called off, whoever's words they are, a turn's wait for the person's.
            let held = match called_off {
                true => !input.noted,
                false => input.persons && outcome.held == Some(Held::Transient),
            };
            let set = set!("user_inputs";
                // A note goes back to being one: it still starts no turn of its own.
                "state" => if input.noted { "noted" } else { "queued" }.to_owned(),
                "held_for_person" if held.then_some(1),
            );
            let revision = writing.change(&input.id, &set)?;
            let by = (self.instance.system_id.as_str(), None);
            let kind = "user_input.requeued";
            input_fact(writing, running.project_id(), &input.id, revision, kind, by)?;
            if held || called_off {
                held_theirs.push(input.id);
            }
        }
        if let Some(after) = outcome.stopped_after.filter(|_| outcome.is_called_off()) {
            held_theirs.extend(self.hold_what_waits(writing, running, after)?);
        }
        Ok(held_theirs)
    }

    /// What else the person had said as they called a turn off, waiting for the turn after it, waits for their word with it:
    /// it would send what they stopped. By id.
    fn hold_what_waits(
        &self,
        writing: &Writing<'_>,
        running: &Running,
        after: i64,
    ) -> Result<Vec<String>, ActError> {
        let waiting: Vec<String> = writing.read(|connection| {
            rows(
                connection,
                "SELECT i.id FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
                WHERE i.thread_id = ?1 AND i.state = 'queued' AND i.held_for_person = 0 AND i.sequence <= ?2
                  AND a.kind = 'person' AND i.sender_kind IN ('window', 'paired_device')
                ORDER BY i.sequence",
                (running.thread_id(), after),
                |row| row.get(0),
            )
            .map_err(ActError::from)
        })?;
        for id in &waiting {
            let revision = writing.change(id, &set!("user_inputs"; "held_for_person" => 1))?;
            let by = (self.instance.system_id.as_str(), None);
            let kind = "user_input.requeued";
            input_fact(writing, running.project_id(), id, revision, kind, by)?;
        }
        Ok(waiting)
    }

    /// What its agent never read of what it was told goes with the next turn: refused, or out of usage before it began. A
    /// compaction left the brief where it was.
    fn put_back(
        self: &Arc<Self>,
        running: &Arc<Running>,
        ready: &Ready,
        spent: Spent,
        outcome: &Outcome,
        held_theirs: Vec<String>,
    ) {
        let (prevented, refused) = (outcome.went.prevented, outcome.is_refused());
        let mut now = running.now();
        // What the person said waits aside from here, as it does for any session the thread starts later.
        if !held_theirs.is_empty() {
            now.blocked.get_or_insert_default().extend(held_theirs);
        }
        if (prevented || refused || outcome.held.is_some()) && !outcome.compacting {
            now.brief.clone_from(&ready.brief);
            // So does the time it was told first, after a gap: its turn has ended since, so it isn't owed it by the gap any
            // more.
            let before = ready.before.time.clone();
            now.context.time_told = before.filter(|_| !ready.before.time_again);
            now.context
                .instructions_told
                .clone_from(&ready.before.instructions);
        }
        // Refused, its prompt never went: what it spent before is the turn's that tries again.
        if refused {
            now.before = spent;
        }
        if outcome.is_called_off() {
            now.held = Some(Held::Recovery);
        }
        let tried = outcome.state == "failed" && !outcome.compacting;
        now.retry_brief = ready.brief.clone().filter(|_| tried);
        let read = outcome.state == "completed"
            || (outcome.went.received && outcome.state == "interrupted");
        if let Some(after) = ready.records_after.filter(|_| read && !prevented) {
            now.context.told_records(after);
        }
        drop(now);
        if refused {
            self.wake_after(running, REFUSED_AGAIN);
        }
    }
}
