//! A claimed turn given to its agent: its thread as it stands kept first, the turn recorded as delivered before its prompt
//! goes out, as one delivered may have acted, and all its agent says of it heard to its end.

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use althar_agents::connection::{CompactionStatus, SessionEvent, ToolCallStatus, Turn};
use althar_agents::failures::{AgentError, Classified};
use althar_domain::AggregateType;
use althar_kit::background::{Exit, Latch, Loop, panic_said};
use althar_record::ledger::Table;
use althar_record::rusqlite::Connection;
use althar_record::{Fact, Writing, fields, set};
use althar_rt_store::cards::touch_task;
use althar_rt_store::follow_ups::{End, Owed, TurnStart};
use althar_rt_store::items::add_item;
use althar_rt_store::items::recorder::{Place, Recorder};
use althar_rt_store::live::LiveEvent;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::reserve::OutOfRoom;
use althar_rt_store::{ActError, Lane, content};
use futures_util::FutureExt as _;

use super::super::Core;
use super::super::ports::PersonsTurn;
use super::super::running::{Running, Spent};
use super::super::sending::{input_fact, input_waiting};
use super::super::sent::{Shown, show_where_read};
use super::breaking::Broken;
use super::claiming::Claimed;
use super::outcome::Went;
use super::streaming::Stream;
use super::telling::Ready;
use crate::goals::rounds::start_goal_round;
use crate::state::thread::ThreadContext;

/// How long a turn whose agent has gone waits for its session to end with it.
const ENDS_WITHIN: Duration = Duration::from_secs(5);

/// A turn whose input is its own, on its way to its agent.
pub(super) struct Turning {
    pub ready: Arc<Ready>,
    pub claimed: Claimed,
    pub started_at: i64,
    /// How long it took to make ready, in milliseconds.
    pub readied: i64,
    /// What was spent before it: it is this turn's.
    pub spent: Spent,
    /// Where each change of a task of several stood as it began.
    pub heads: Vec<Head>,
    pub items: Recorder,
    /// How much of its agent's context was used as it began, in tokens.
    pub context: Option<u64>,
}

/// Where one change of a task's stands.
#[derive(Clone, Debug)]
pub(super) struct Head {
    pub name: String,
    pub path: PathBuf,
    pub commit: String,
}

/// How a turn's agent ended it.
pub(super) struct Ended {
    pub stop_reason: String,
    pub usage: Option<althar_agents::connection::TokenUsage>,
    pub failure: Option<Classified>,
    /// It ended it itself, though nobody asked it to stop: with the refusal it stopped on.
    pub stopped_itself: Option<Option<String>>,
}

/// Opens for whoever waits on a turn's prompt, however its way to the agent goes: one that never reaches it has none to
/// stop, so an interrupt waiting for it doesn't wait for ever.
struct Sent(Arc<Latch>);

impl Drop for Sent {
    fn drop(&mut self) {
        self.0.open();
    }
}

impl Turning {
    pub fn id(&self) -> &str {
        &self.claimed.turn_id
    }
}

impl Core {
    /// Gives a claimed turn to its agent, and records it to its end: whether what waits is to be looked at again.
    pub(super) async fn give(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
        ready: Arc<Ready>,
        claimed: Claimed,
        readying: i64,
    ) -> Result<bool, ActError> {
        let _sent = Sent(claimed.sent.clone());
        let turn_id = claimed.turn_id.clone();
        // Where Althar itself breaks down in it, the turn ends as one that failed: its session goes on.
        let going = self.goes(looping, running, ready.clone(), claimed, readying);
        let gone = AssertUnwindSafe(going).catch_unwind().await;
        let gone = gone.map_err(|panicked| panic_said(&*panicked));
        let broken = Broken::of(running, ready, turn_id, gone.is_ok());
        if matches!(&gone, Ok((_, went)) if matches!(went.failed, Some(AgentError::Exited(_)))) {
            looping.outside(self.ends_with_it(running)).await;
        }
        // Its end is recorded and said whole, though its session ends meanwhile: that waits for it.
        let finishing = running.finishing.clone().lock_owned().await;
        let (core, of, broke) = (self.clone(), running.clone(), broken.clone());
        let finish = async move {
            let _finishing = finishing;
            match gone {
                Ok((turning, went)) => core.finish_turn(&of, turning, went).await,
                Err(panicked) => core.breaks(&of, broke, &panicked).await,
            }
        };
        let finish = (self.background).fork("Sessions.finishTurn", &self.closing, finish);
        match finish.join().await {
            Exit::Done(again) => again,
            Exit::Interrupted => Ok(false),
            Exit::Panicked(panicked) => {
                let _finishing = running.finishing.lock().await;
                self.breaks(running, broken, &panicked).await
            }
        }
    }

    /// Waits for the session of an agent that has gone to end, which records its turn's end with its own and cuts this
    /// short: one end, in one order, whichever heard first that it had. Not for ever, so the turn never reads as running
    /// where nothing ends its session.
    async fn ends_with_it(&self, running: &Running) {
        let clock = self.background.clock().clone();
        tokio::select! {
            () = running.ended.wait() => {}
            () = clock.sleep(ENDS_WITHIN) => {}
        }
    }

    /// Takes a claimed turn to its agent and hears it to its end.
    async fn goes(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
        ready: Arc<Ready>,
        claimed: Claimed,
        readying: i64,
    ) -> (Turning, Went) {
        if let Some(copies) = &ready.copies {
            self.copies.tell(running.project_id(), copies.note.clone());
        }
        self.keep_where_it_began(running, &ready, &claimed.turn_id)
            .await;
        let turning = self.begin_turn(running, ready, claimed, readying).await;
        if let Err(error) = self.say_begun(running, &turning).await {
            tracing::warn!(%error, "Could not say that a turn began");
        }
        tracing::info!(
            turn = turning.id(),
            thread = running.thread_id(),
            session = running.session_id,
            agent = running.agent.id,
            model = turning.claimed.model,
            "Turn started"
        );
        // What it was saying between turns ends here: what follows belongs after this turn's input.
        running.between.close().await;
        if let Some(turn) = &mut running.now().turn {
            turn.recording = Some(turning.items.clone());
        }
        let went = self.dispatch(looping, running, &turning).await;
        (turning, went)
    }

    /// Keeps where a task's worktrees stand as a turn of its lead's begins, before the lead reads anything.
    async fn keep_where_it_began(&self, running: &Running, ready: &Ready, turn_id: &str) {
        let ThreadContext::Task(task) = &running.thread else {
            return;
        };
        // System-only plan turns before the person speaks have no chat message to undo. Once chat undo is available, later
        // system turns are kept in the same restorable suffix.
        let theirs = (ready.chosen.inputs.iter()).any(|input| input.is_by_person() && input.shown);
        if theirs || self.has_checkpoints(running.thread_id()).await {
            let checkpoints = self.undo.checkpoints();
            if let Err(error) = checkpoints.before_turn(running.thread_id(), turn_id).await {
                tracing::warn!(%error, "Could not checkpoint a chat turn");
            }
        }
        // What the person committed by hand since the lead's last turn is held before the lead reads anything, so it can't
        // commit on top of it first.
        if !ready.chosen.compacting {
            self.around.lead_turn(&task.task_id, &task.thread_id).await;
        }
        // What the person says to a task's lead after its plan is a turn: where its worktrees stand is kept before the turn
        // is delivered, so what it commits can wait for Ship, and its card says it works as soon as it is.
        if ready.is_shown() {
            let turn = PersonsTurn {
                task_id: task.task_id.clone(),
                thread_id: task.thread_id.clone(),
                session_id: running.session_id.clone(),
                turn_id: turn_id.to_owned(),
            };
            self.around.persons_turn(turn).await;
        }
    }

    async fn has_checkpoints(&self, thread_id: &str) -> bool {
        let thread = thread_id.to_owned();
        let kept = self.reads.run(Lane::Interactive, move |connection| {
            let kept = "SELECT 1 FROM turn_deliveries WHERE thread_id = ?1 AND checkpoints IS NOT NULL AND undone_at IS NULL LIMIT 1";
            first(connection, kept, [thread], |row| row.get::<_, i64>(0))
        });
        // Not known, it is kept: one too many loses nothing.
        kept.await.map_or(true, |kept| kept.is_some())
    }

    /// The turn begins: what its agent is told is no longer to be told, and its session reads as in a turn.
    async fn begin_turn(
        &self,
        running: &Arc<Running>,
        ready: Arc<Ready>,
        claimed: Claimed,
        readying: i64,
    ) -> Turning {
        let chosen = &ready.chosen;
        let heads = match chosen.compacting {
            true => Vec::new(),
            false => self.heads_of(running).await,
        };
        let started_at = self.now();
        let (spent, place, context) = {
            let mut now = running.now();
            if !chosen.compacting {
                now.brief = None;
                now.waits_for_words = false;
                now.adopted_lead = false;
                if ready.before.time_now.is_some() {
                    now.context.time_told.clone_from(&ready.before.time_now);
                }
                if ready.before.instructions_now.is_some() {
                    let told = ready.before.instructions_now.clone();
                    now.context.instructions_told = told;
                }
                // What it did outside a turn before is over with: this turn is what it is at.
                now.calls_open.clear();
                now.last.worked_at = None;
                now.wake_at = None;
            } else if !chosen.idle && now.context.full(&running.thread) {
                now.context.compact_attempted = true;
            }
            if let Some(turn) = &mut now.turn {
                turn.started_at = started_at;
            }
            let context = now.context.used.map(|context| context.used);
            (std::mem::take(&mut now.before), now.place.take(), context)
        };
        // Its session counts by itself from here, so the place kept for it is let go of.
        drop(place);
        let items = Recorder::new(
            Place {
                at: running.at(Some(&claimed.turn_id)),
                ..running.place()
            },
            self.writes(&running.scope),
            running.trail.clone(),
        );
        Turning {
            ready,
            claimed,
            started_at,
            readied: (started_at - readying).max(0),
            spent,
            heads,
            items,
            context,
        }
    }

    /// Where each of a task's changes stands, where it has several: one, though in several repositories, has nothing to tell
    /// apart.
    async fn heads_of(&self, running: &Running) -> Vec<Head> {
        let ThreadContext::Task(task) = &running.thread else {
            return Vec::new();
        };
        let task = task.task_id.clone();
        let changes = self.reads.run(Lane::Interactive, move |connection| {
            rows(
                connection,
                "SELECT coalesce(w.name, w.branch), w.name, w.path FROM folders w
                WHERE w.task_id = ?1 AND w.access = 'write' AND w.reviewing IS NULL AND w.state = 'ready'
                  AND w.branched_at IS NOT NULL
                ORDER BY w.created_at, w.rowid",
                [task],
                |row| {
                    let name: Option<String> = row.get(0)?;
                    let own: Option<String> = row.get(1)?;
                    Ok((name.unwrap_or_default(), own, row.get::<_, String>(2)?))
                },
            )
        });
        let changes = changes.await.unwrap_or_default();
        let names: std::collections::HashSet<&str> = (changes.iter())
            .map(|(_, own, _)| own.as_deref().unwrap_or_default())
            .collect();
        if names.len() < 2 {
            return Vec::new();
        }
        let mut heads = Vec::new();
        for (name, _, path) in changes {
            let path = PathBuf::from(path);
            if let Ok(commit) = self.git.git(&path, ["rev-parse", "HEAD"]).await {
                heads.push(Head { name, path, commit });
            }
        }
        heads
    }

    /// Says what the person should know as the turn begins: images its agent doesn't get, in the thread as well as to the
    /// agent, so none goes missing unsaid; and that a task's lead or reviewer is at work, on its card.
    async fn say_begun(&self, running: &Arc<Running>, turning: &Turning) -> Result<(), ActError> {
        let withheld = turning.ready.withheld;
        let title = (withheld > 0)
            .then(|| withheld_said(&running.agent.name, running.info.images, withheld));
        let task = running.thread.task_id().map(str::to_owned);
        if title.is_none() && task.is_none() {
            return Ok(());
        }
        let at = running.at(Some(turning.id()));
        let said = self.reserve.kept(|| {
            let (at, title, task) = (at.clone(), title.clone(), task.clone());
            self.ledger.write(None, move |writing| {
                if let Some(title) = title {
                    let said = content! { Notice;
                        "source" => "runtime", "severity" => "warning", "title" => title,
                    };
                    add_item(writing, &at, &said)?;
                }
                task.map_or(Ok(()), |task| touch_task(writing, &task))
            })
        });
        said.await
    }

    /// Whether the session can still be given a turn: a stop, a takeover or a move that began meanwhile never sends a prompt
    /// to the outgoing agent, nor to the folder it is closing.
    pub(in crate::sessions) fn can_be_given(&self, running: &Arc<Running>) -> bool {
        let is_on = (self.on(running.thread_id())).is_some_and(|on| Arc::ptr_eq(&on, running));
        let now = running.now();
        // Moved while it was readied, its prompt goes where the task is now, never to the connection it moved off.
        is_on && !(now.stopping || now.handing_over || now.moves.moving || now.moves.moved)
    }

    async fn dispatch(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
        turning: &Turning,
    ) -> Went {
        let mut went = Went::default();
        if !turning.ready.chosen.compacting {
            self.note_listening(running).await;
        }
        // Making it ready can take a while: whose it is is looked at again here, and once more after it is recorded. What it
        // would have read goes back to wait.
        let stopped = (running.now().turn.as_ref()).is_none_or(|turn| turn.stop_asked);
        if stopped || !self.can_be_given(running) {
            return went.prevented();
        }
        let admitted = self.admit(running, turning).await;
        if admitted.is_ok() {
            running.now().unrecorded = 0;
        }
        match admitted {
            Ok(true) => {}
            Ok(false) => return went.prevented(),
            Err(error) => {
                tracing::warn!(%error, "Could not record a turn as delivered");
                self.tries_to_record_again(running);
                return went.prevented();
            }
        }
        // Recording delivery and dispatch are one boundary: any crash from here may have reached the agent.
        let chosen = &turning.ready.chosen;
        let still_idle = || !self.batches.pending(running.thread_id()) && self.idle_due(running);
        if !self.can_be_given(running)
            || (chosen.idle && !still_idle())
            || !running.goes_out(chosen.compacting)
        {
            return went.prevented();
        }
        if chosen.idle {
            running.now().context.compact_attempted = true;
        }
        let parts = &turning.ready.parts;
        match running.session.prompt(&turning.claimed.prompt, parts) {
            Err(error) => went.failed = Some(error),
            Ok(turn) => {
                went.received = true;
                self.received(running, turning).await;
                self.hear_turn(looping, running, turning, turn, &mut went)
                    .await;
            }
        }
        went
    }

    /// Recorded as delivered before the prompt goes out: after a crash, a delivered turn may have acted. False where it is
    /// no longer to be given.
    async fn admit(
        self: &Arc<Self>,
        running: &Arc<Running>,
        turning: &Turning,
    ) -> Result<bool, ActError> {
        let admitted = self.reserve.kept(|| {
            let (core, running) = (self.clone(), running.clone());
            let (ready, turn_id) = (turning.ready.clone(), turning.id().to_owned());
            self.ledger.write(None, move |writing| {
                core.admits(writing, &running, &ready, &turn_id)
            })
        });
        admitted.await
    }

    fn admits(
        &self,
        writing: &Writing<'_>,
        running: &Running,
        ready: &Ready,
        turn_id: &str,
    ) -> Result<bool, ActError> {
        let (chosen, thread_id) = (&ready.chosen, running.thread_id());
        let can = writing.read(|connection: &Connection| {
            if chosen.idle && !self.idle_can_start(connection, running)? {
                return Ok(false);
            }
            let said = chosen.goal_round
                && (self.batches.pending(thread_id) || input_waiting(connection, thread_id)?);
            Ok::<_, ActError>(!said)
        })?;
        if !can {
            return Ok(false);
        }
        if let Some(goal) = &chosen.goal
            && !start_goal_round(writing, thread_id, goal, chosen.goal_round)?
        {
            return Ok(false);
        }
        let system_id = self.instance.system_id.as_str();
        let delivered = set!("turn_deliveries";
            "state" => "delivered".to_owned(),
            "delivered_at" => writing.timestamp()?,
        );
        let revision = writing.change(turn_id, &delivered)?;
        writing.record(&Fact {
            project_id: Some(running.project_id()),
            aggregate_type: AggregateType::TurnDelivery,
            aggregate_id: turn_id,
            revision,
            kind: "turn_delivery.delivered",
            payload: fields! {},
            actor_id: system_id,
            command_id: None,
        })?;
        for input in &chosen.inputs {
            let delivered = set!("user_inputs"; "state" => "delivered".to_owned());
            let revision = writing.change(&input.id, &delivered)?;
            let kind = "user_input.delivered";
            let project_id = running.project_id();
            input_fact(
                writing,
                project_id,
                &input.id,
                revision,
                kind,
                (system_id, None),
            )?;
        }
        // How the thread shows it never stops the turn.
        let shown: Vec<Shown<'_>> = (chosen.inputs.iter())
            .map(|input| Shown {
                id: &input.id,
                body: &input.body,
                given: input.given,
            })
            .collect();
        if let Err(error) = show_where_read(writing, running, turn_id, &shown) {
            tracing::warn!(%error, "Could not show what a turn gives the agent where it reads it");
        }
        Ok(true)
    }

    /// The agent has the prompt, and its turn can be stopped: said only now, as what hears it may stop it at once. A receipt
    /// is positive evidence even if it is recorded late: it never changes the delivery's lifecycle state.
    async fn received(self: &Arc<Self>, running: &Arc<Running>, turning: &Turning) {
        let ready = &turning.ready;
        let start = TurnStart {
            thread_id: running.thread_id().to_owned(),
            turn_id: turning.id().to_owned(),
            // The stall watch's shown-message signal, apart from what was asked for by the person.
            by_person: Some(ready.is_shown() || ready.has_persons_word()),
            persons_word: Some(ready.has_persons_word()),
        };
        let kept = {
            let (core, running, start) = (self.clone(), running.clone(), start.clone());
            self.ledger
                .write(None, move |writing| core.receives(writing, &running, start))
        };
        let owed = kept.await.unwrap_or_else(|error: ActError| {
            tracing::warn!(%error, "Could not record prompt receipt");
            None
        });
        // Said only while its turn runs: one being stopped by then starts nothing.
        let said = !running.now().stopping;
        let persons = start.persons_word == Some(true);
        match owed {
            Some(owed) if said => self.follow_ups.release(owed),
            Some(owed) => self.follow_ups.forgo(owed),
            // Owed nothing, as where its record failed, it is given all the same.
            None if said && persons => self.follow_ups.unowed(&End::TurnStarted(start.clone())),
            None => {}
        }
        if said {
            self.live.tell(LiveEvent::TurnStarted(start));
        }
        turning.claimed.sent.open();
    }

    fn receives(
        &self,
        writing: &Writing<'_>,
        running: &Running,
        start: TurnStart,
    ) -> Result<Option<Owed>, ActError> {
        let turn_id = start.turn_id.clone();
        let revision: Option<i64> = writing.read(|connection| {
            let revision = "SELECT revision FROM turn_deliveries WHERE id = ?1";
            first(connection, revision, [&turn_id], |row| row.get(0)).map_err(ActError::from)
        })?;
        let Some(revision) = revision else {
            return Ok(None);
        };
        let revision = writing.bump(Table::TurnDeliveries, &turn_id, revision)?;
        writing.record(&Fact {
            project_id: Some(running.project_id()),
            aggregate_type: AggregateType::TurnDelivery,
            aggregate_id: &turn_id,
            revision,
            kind: "turn_delivery.prompt_sent",
            payload: fields! {},
            actor_id: &self.instance.system_id,
            command_id: None,
        })?;
        // What follows from a turn that carries the person's words is owed with its start.
        if start.persons_word != Some(true) || running.now().stopping {
            return Ok(None);
        }
        let end = End::TurnStarted(start);
        Ok(Some(self.follow_ups.owe(
            writing,
            running.project_id(),
            end,
        )?))
    }

    /// Hears a turn to its end. What an agent does takes as long as it takes, so nothing of the runtime's is under way while
    /// it is waited for.
    async fn hear_turn(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
        turning: &Turning,
        mut turn: Turn,
        went: &mut Went,
    ) {
        let mut stream = Stream::new(self.live.clone(), running, turning.items.clone());
        loop {
            let clock = self.background.clock().clone();
            let trailing = stream.trailing(self.now());
            let next = looping.outside(async {
                tokio::select! {
                    biased;
                    event = turn.next() => Some(event),
                    () = async {
                        match trailing {
                            Some(left) => clock.sleep(left).await,
                            None => std::future::pending().await,
                        }
                    } => None,
                }
            });
            match next.await {
                None => stream.send(self.now()),
                Some(None) => return,
                Some(Some(Err(error))) => went.failed = Some(error),
                Some(Some(Ok(event))) => {
                    self.heard_in_turn(running, turning, event, &mut stream, went)
                        .await;
                }
            }
        }
    }

    async fn heard_in_turn(
        self: &Arc<Self>,
        running: &Arc<Running>,
        turning: &Turning,
        event: SessionEvent,
        stream: &mut Stream,
        went: &mut Went,
    ) {
        let at = self.now();
        let speaks = matches!(
            event,
            SessionEvent::AgentMessage { .. }
                | SessionEvent::AgentThought { .. }
                | SessionEvent::ToolCall(_)
        );
        if speaks && went.first.is_none() {
            went.first = Some((at - turning.started_at).max(0));
        }
        went.tools.heard(&event, at);
        // What it says after something said in it as it went starts after that, where the thread shows it read.
        let split = {
            let mut now = running.now();
            let split = now.turn.as_mut().map(|turn| &mut turn.split);
            split.is_some_and(std::mem::take)
        };
        if split {
            let flushed = turning.items.flush().await;
            self.keep_or_say(flushed, "Could not record an agent message", went);
        }
        if turning.ready.chosen.compacting && says_compaction_failed(&event) {
            went.compact_failed = true;
        }
        running.now().context.heard(&running.thread, &event);
        self.heard_plan(running, &event);
        // A failure to record one event doesn't stop the runtime reading the rest of the turn.
        let recorded = turning.items.record(&event).await;
        self.keep_or_say(recorded, "Could not record an agent event", went);
        self.heard_background(running, &event).await;
        let streams = matches!(
            event,
            SessionEvent::AgentMessage { .. }
                | SessionEvent::AgentThought { .. }
                | SessionEvent::ToolCallUpdate(_)
        );
        if let SessionEvent::TurnEnded {
            stop_reason,
            usage,
            failure,
            stopped_itself,
        } = &event
        {
            went.ended = Some(Ended {
                stop_reason: stop_reason.clone(),
                usage: usage.clone(),
                failure: failure.clone(),
                stopped_itself: (stopped_itself.as_ref()).map(|itself| itself.refused.clone()),
            });
        }
        self.live.tell(LiveEvent::Agent {
            thread_id: running.thread_id().to_owned(),
            event: Arc::new(event),
        });
        if streams {
            stream.heard(self.now());
        }
    }

    /// Something of a turn that the store had no room for: its answer isn't whole, so it ends as one that failed.
    pub(super) fn keep_or_say(&self, kept: Result<(), ActError>, what: &str, went: &mut Went) {
        let Err(error) = kept else {
            return;
        };
        tracing::warn!(%error, "{what}");
        if error.out_of_room() {
            went.unsaved = true;
            self.reserve.let_go();
        }
    }
}

/// An agent may say its compaction failed in a call of its own, and end its turn as usual (Claude Code). One that reports
/// its compaction as such says so there.
fn says_compaction_failed(event: &SessionEvent) -> bool {
    match event {
        SessionEvent::ToolCallUpdate(update) => update.status == Some(ToolCallStatus::Failed),
        SessionEvent::Compaction { status, .. } => *status == CompactionStatus::Failed,
        _ => false,
    }
}

/// What a thread says of images its agent doesn't get.
fn withheld_said(name: &str, takes: bool, count: usize) -> String {
    match (takes, count) {
        (true, 1) => format!("An image you sent isn't kept any more. {name} didn't get it."),
        (true, n) => format!("{n} images you sent aren't kept any more. {name} didn't get them."),
        (false, 1) => {
            format!("{name} doesn't take images. The image you sent wasn't passed on.")
        }
        (false, n) => {
            format!("{name} doesn't take images. The {n} images you sent weren't passed on.")
        }
    }
}
