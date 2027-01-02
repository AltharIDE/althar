//! What waits on a thread given to its agent, one turn at a time (packages/runtime/src/sessions/turns/turns.ts): chosen of
//! what was said, made ready, claimed, given, and recorded to its end, by one loop of the session's that whatever may have
//! brought work for it wakes.

mod breaking;
mod briefing;
mod choosing;
mod claiming;
mod ending;
mod giving;
mod outcome;
mod saying;
mod streaming;
mod telling;

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use althar_kit::background::{Loop, panic_said};
use althar_kit::js::date_parse;
use althar_record::rusqlite::Connection;
use althar_rt_store::cards::touch_task;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane, ReadError};
use futures_util::FutureExt as _;

pub(super) use self::choosing::is_persons_word;
pub(super) use self::ending::Unended;
use super::Core;
use super::handing_over::Afresh;
use super::leading::Changing;
use super::ports::PlaceAsked;
use super::running::{Held, Running};
use super::starting::undo_is_prepared;
use crate::briefs::compact::COMPACT;
use crate::goals::runnable_goal;
use crate::state::thread::ThreadContext;

/// How often a turn that waits for its account's usage looks for it again.
const USAGE_AGAIN: Duration = Duration::from_secs(1);

/// How often one that couldn't be recorded as delivered is tried again before it waits for something else to wake it.
const RECORDED_TRIES: u32 = 8;

/// How long what waits rests once `failed` rounds before this one failed too: a second, then twice as long each time, up to
/// a minute.
fn rest_after(failed: u32) -> Duration {
    Duration::from_secs(1 << failed.min(6)).min(Duration::from_secs(60))
}

/// What a session's deliveries do next.
enum Next {
    /// Wait until they are woken.
    Woken,
    /// Look again at once: more may wait.
    Again,
    /// Look again after a while: its account has nothing left until then.
    After(Duration),
}

/// Reads as readying a turn for as long as it is held, so a lead chosen meanwhile is taken up by the turn after it: set as
/// this is let go of, where no turn will end to do it.
struct Readying {
    core: Arc<Core>,
    running: Arc<Running>,
}

impl Readying {
    fn of(core: &Arc<Core>, running: &Arc<Running>) -> Self {
        running.now().lead_held = true;
        Self {
            core: core.clone(),
            running: running.clone(),
        }
    }
}

impl Drop for Readying {
    fn drop(&mut self) {
        let turning = {
            let mut now = self.running.now();
            now.lead_held = false;
            now.turn.is_some()
        };
        if !turning {
            self.core.applies_lead(&self.running);
        }
    }
}

/// What becomes of a thread's work before its turn is chosen.
enum Goes {
    /// To this session.
    Here,
    /// To another, or nowhere yet: whether to look again at once.
    Not(bool),
}

impl Core {
    /// Delivers what waits on a session's thread, for as long as it runs.
    pub(super) fn deliveries(self: &Arc<Self>, running: &Arc<Running>) {
        let (core, of) = (self.clone(), running.clone());
        let work = move |looping: Loop| async move {
            // How many rounds in a row have failed.
            let mut failed = 0;
            while looping.take(&of.wake).await.is_ok() {
                match looping.round(core.contained(&looping, &of)).await {
                    Ok(Next::After(wait)) => {
                        failed = 0;
                        looping.rest(wait).await;
                        of.wake.offer(());
                        continue;
                    }
                    Ok(Next::Again | Next::Woken) => {
                        failed = 0;
                        continue;
                    }
                    Err(why) => {
                        let (session, agent) = (of.session_id.as_str(), of.agent.id.as_str());
                        tracing::warn!(
                            place = "Sessions.deliver",
                            agent,
                            session,
                            error = why,
                            "Could not deliver a turn"
                        );
                    }
                }
                // What waits still does, and its wake is used up: it is looked at again after a rest, or as soon as something
                // else wakes it.
                core.wake_after(&of, rest_after(failed));
                failed += 1;
            }
        };
        self.background
            .run("Sessions.deliveries", &running.scope, work);
    }

    /// One round of its deliveries, or why it failed: a panic in it is one that failed, and leaves nothing of a turn behind.
    async fn contained(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
    ) -> Result<Next, String> {
        let next = AssertUnwindSafe(self.next(looping, running)).catch_unwind();
        match next.await {
            Ok(next) => next.map_err(|error| error.to_string()),
            Err(panicked) => {
                let place = {
                    let mut now = running.now();
                    now.turn = None;
                    now.place.take()
                };
                drop(place);
                Err(format!("It panicked: {}", panic_said(&*panicked)))
            }
        }
    }

    async fn next(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
    ) -> Result<Next, ActError> {
        let next = self.delivers(looping, running).await?;
        if matches!(next, Next::Again) {
            running.wake.offer(());
        }
        Ok(next)
    }

    async fn delivers(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
    ) -> Result<Next, ActError> {
        self.ends_what_is_over(running).await?;
        // Since when it asks for a place, where it still does: what ends without one, as with what waited taken back, no longer
        // asks, and what comes later waits from its own time.
        let asked = running.now().asked_for_place.take();
        if let Some(next) = self.before_a_turn(looping, running).await? {
            self.around.asks_no_more(running.thread_id());
            return Ok(next);
        }
        // A compaction is one call of the agent's own, and loads nothing here: it never waits for a place.
        if self.compacts_next(running).await? {
            let _delivering = running.delivering.lock().await;
            return self.one(looping, running).await;
        }
        if let Some(wait) = self.is_out_of_usage(running).await? {
            self.around.asks_no_more(running.thread_id());
            return Ok(Next::After(wait));
        }
        if !self.has_place(running, asked).await {
            return Ok(Next::Woken);
        }
        let _delivering = running.delivering.lock().await;
        let next = self.one(looping, running).await;
        // One that didn't begin lets go of its place.
        let place = running.now().place.take();
        drop(place);
        next
    }

    /// What it does without giving a turn; none where it has one to give.
    async fn before_a_turn(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
    ) -> Result<Option<Next>, ActError> {
        // A lead's turn waits for its worktrees to be set up, and so has what was said meanwhile: its first, and one after an
        // aside became work, whose copy was never set up as an aside. It waits before it holds the turn, so the lead can be
        // stopped meanwhile. Its first turn counts the wait as its start.
        if let ThreadContext::Task(task) = &running.thread {
            let from = self.now();
            looping.outside(self.folders.set_up(&task.task_id)).await;
            let waited = (self.now() - from).max(0);
            let mut now = running.now();
            if now.brief.is_some() {
                now.before.session += waited;
            }
        }
        if !self.has_words_since(running).await? || !self.lets_go(running).await? {
            return Ok(Some(Next::Woken));
        }
        if let Some(wait) = self.waits_for_usage(running).await? {
            return Ok(Some(Next::After(wait)));
        }
        if let ThreadContext::Coordinator(_) = &running.thread {
            return self.coordinator_turns(looping, running).await.map(Some);
        }
        let stopping = running.now().stopping;
        if stopping || !self.has_turn(running).await? {
            let _delivering = running.delivering.lock().await;
            return self.compact_while_idle(looping, running).await.map(Some);
        }
        Ok(None)
    }

    async fn one(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
    ) -> Result<Next, ActError> {
        Ok(match self.deliver(looping, running, false).await? {
            true => Next::Again,
            false => Next::Woken,
        })
    }

    /// The coordinator's turns, one after another: each may leave more input queued, such as what arrived while it ran.
    async fn coordinator_turns(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
    ) -> Result<Next, ActError> {
        let _delivering = running.delivering.lock().await;
        let turns = async {
            while !running.now().stopping && self.deliver(looping, running, false).await? {}
            self.compact_while_idle(looping, running).await
        };
        let turns = turns.await;
        // However its turns ended, none reads the copies now: a move of the host makes them fresh at once.
        self.copies.left(running.project_id());
        turns
    }

    /// Delivers one turn, or an idle compaction, and records it to its end: whether more may wait for one at once.
    async fn deliver(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
        idle: bool,
    ) -> Result<bool, ActError> {
        let thread_id = running.thread_id();
        if super::locked(&self.undoing).contains_key(thread_id)
            || self.is_undo_prepared(thread_id).await?
        {
            return Ok(false);
        }
        // A session being replaced takes no more turns: what waits is kept for its replacement. Nor while its task moves:
        // what waits goes where the task is once the move is over.
        let taken = |running: &Arc<Running>| {
            let is_on = (self.on(thread_id)).is_some_and(|on| Arc::ptr_eq(&on, running));
            let now = running.now();
            !is_on || now.stopping || now.handing_over || now.moves.moving
        };
        if taken(running) || (idle && !self.could_compact(running).await?) {
            return Ok(false);
        }
        // A model or effort chosen from here is kept for the turn after this one: it is the lead as it stands now that goes
        // out.
        let readying = Readying::of(self, running);
        // A move held for while it got here takes it: nothing is delivered under it.
        if running.now().moves.moving {
            return Ok(false);
        }
        if !idle {
            // A stop ends the wait: a message may be long in coming, as while its attachments are made ready.
            let over = async {
                tokio::select! {
                    () = self.batches.ready(thread_id) => {}
                    () = running.stop_recorded.wait() => {}
                }
            };
            looping.outside(over).await;
            if running.now().stopping {
                return Ok(false);
            }
        }
        // From here to its prompt going out is the turn getting ready, which its timings keep.
        let from = self.now();
        let goal = self.goal_of(running).await?;
        if let Goes::Not(again) = self.goes_to(running, goal.is_some()).await? {
            return Ok(again);
        }
        let Some(chosen) = self.choose(running, idle, goal).await? else {
            running.now().stop_next = None;
            return Ok(false);
        };
        let Some(brief) = self.brief_as_it_stands(running, chosen.compacting).await else {
            return Ok(false);
        };
        let ready = Arc::new(self.ready(running, chosen, brief).await?);
        let Some(claimed) = self.claim(running, &ready).await? else {
            // Taken back, or more was said, while it was made ready: chosen again.
            if ready.copies.is_some() {
                self.copies.left(running.project_id());
            }
            return Ok(true);
        };
        let given = self.give(looping, running, ready, claimed, from).await;
        if given.is_err() {
            // Its end couldn't be recorded: the session goes on without it.
            running.now().turn = None;
        }
        drop(readying);
        given
    }

    /// Who takes what waits, just before a turn is chosen: a lead changed meanwhile takes it up between turns, another agent
    /// with the thread, its own agent set first; one turned off hands it on; and one whose folder moved, to a fresh session
    /// there.
    async fn goes_to(
        self: &Arc<Self>,
        running: &Arc<Running>,
        has_goal: bool,
    ) -> Result<Goes, ActError> {
        let waiting = self.queued_on(running.thread_id()).await?;
        let (has_work, briefing, next) = {
            let now = running.now();
            let goes = |id: &String| !now.is_blocked(id);
            // A session's first turn, its brief, takes up the lead picked while it started, though nothing else waits.
            let briefing = now.adopted_lead && now.brief.is_some() && !now.waits_to_be_asked();
            (
                has_goal || waiting.iter().any(goes),
                briefing,
                now.moves.next_lead.clone(),
            )
        };
        if let Some(next) = next.filter(|_| briefing || has_work) {
            if next.agent_id != running.agent.id {
                let taken = Changing {
                    after: Some(next.clone()),
                    ..Changing::default()
                };
                if !self.change_lead(running, None, taken).await? {
                    return Ok(Goes::Not(true));
                }
                running.now().handing_over = true;
                self.takes_over(running, next);
                return Ok(Goes::Not(false));
            }
            self.set_own_lead(running).await?;
        }
        if !has_work {
            return Ok(Goes::Here);
        }
        // Its agent turned off: no turn goes to it. What waits is handed on, as a lead the person changed is; where nothing can
        // take it, or its handover failed, it stays queued, for the agent turned on again or another the person hands it to.
        if self.agents.is_off(&running.agent.id).await? {
            if std::mem::replace(&mut running.now().off_tried, true) {
                return Ok(Goes::Not(false));
            }
            return Ok(Goes::Not(self.leaves(running, true).await));
        }
        let moved = {
            let mut now = running.now();
            now.off_tried = false;
            let moved = !now.handing_over && std::mem::take(&mut now.moves.moved);
            now.handing_over |= moved;
            moved
        };
        // What is said now goes to a fresh session where its folder is, handed the work so far.
        if moved {
            self.hand_over(running, Afresh::Moved);
            return Ok(Goes::Not(false));
        }
        Ok(Goes::Here)
    }

    async fn is_undo_prepared(&self, thread_id: &str) -> Result<bool, ReadError> {
        let thread = thread_id.to_owned();
        let read = move |connection: &Connection| undo_is_prepared(connection, &thread);
        self.reads.run(Lane::Interactive, read).await
    }

    /// Asks its agent to compact a full context as it rests.
    async fn compact_while_idle(
        self: &Arc<Self>,
        looping: &Loop,
        running: &Arc<Running>,
    ) -> Result<Next, ActError> {
        if !self.idle_due(running) || self.agents.out_until(&running.account).await?.is_some() {
            return Ok(Next::Woken);
        }
        Ok(match self.deliver(looping, running, true).await? {
            true => Next::Again,
            false => Next::Woken,
        })
    }

    /// Whether anything was said since a turn broke down before its prompt went out, where one did: what that turn was to give
    /// goes only with it.
    async fn has_words_since(&self, running: &Running) -> Result<bool, ReadError> {
        let Some(broke) = running.now().broke_on.clone() else {
            return Ok(true);
        };
        let waiting = self.queued_on(running.thread_id()).await?;
        let mut now = running.now();
        let said = |id: &String| !broke.contains(id) && !now.is_blocked(id);
        let goes = waiting.iter().any(said);
        if goes {
            now.broke_on = None;
        }
        Ok(goes)
    }

    /// Whether a held session goes on: what waits for the person's own word still does, and a service out of reach is tried
    /// again on new words.
    async fn lets_go(&self, running: &Running) -> Result<bool, ReadError> {
        let (held, turn) = {
            let now = running.now();
            (now.held, now.held_turn.clone())
        };
        let waiting = match held {
            None | Some(Held::UsageLimit) => return Ok(true),
            Some(Held::Recovery) => self.queued_on(running.thread_id()).await?,
            // What the person said in the turn held waits aside all the same: a socket's message goes on its own, and only
            // the person's own word, which lets theirs go as it comes, sends it.
            Some(Held::Transient) => {
                let thread = running.thread_id().to_owned();
                let fresh = self.reads.run(Lane::Interactive, move |connection| {
                    rows(
                        connection,
                        "SELECT i.id FROM user_inputs i JOIN actors a ON a.id = i.author_actor_id
                        WHERE i.thread_id = ?1 AND i.state = 'queued' AND a.kind = 'person' AND i.held_for_person = 0
                          AND NOT EXISTS (SELECT 1 FROM turn_delivery_inputs di WHERE di.user_input_id = i.id
                            AND di.delivery_id = ?2)",
                        (thread, turn.unwrap_or_default()),
                        |row| row.get(0),
                    )
                });
                fresh.await?
            }
        };
        let mut now = running.now();
        let goes = waiting.iter().any(|id| !now.is_blocked(id));
        if goes {
            now.held = None;
        }
        Ok(goes)
    }

    /// How long until its account's usage is looked at again, for a session a usage limit holds; none once it goes on.
    async fn waits_for_usage(&self, running: &Running) -> Result<Option<Duration>, ActError> {
        if running.now().held != Some(Held::UsageLimit) || self.is_changing_agent(running) {
            return Ok(None);
        }
        // Its agent turned off since, it waits for no reset of its: delivery goes on, to the handover to where its work
        // goes.
        if let Some(until) = self.out_until(running).await? {
            return Ok(Some(self.holds_for_usage(running, until).await));
        }
        let said = {
            let mut now = running.now();
            now.held = None;
            now.usage_out.take()
        };
        // Back in usage: its card no longer says it waits for the reset.
        if said.is_some() {
            self.touch(running).await;
        }
        Ok(None)
    }

    /// News can start a stopped session outside a workflow step: what waits is kept queued until its account has usage
    /// again, before a place is asked for. That wait is the account's, not a place's: it stays off the thread's
    /// `waits_for_place`, which says an agent is waited for. After a restart its queued input starts its agent again, and
    /// the wait is found again here.
    async fn is_out_of_usage(&self, running: &Running) -> Result<Option<Duration>, ActError> {
        if self.is_changing_agent(running) {
            return Ok(None);
        }
        if self.is_in_run(running).await? {
            return Ok(None);
        }
        let Some(until) = self.out_until(running).await? else {
            return Ok(None);
        };
        running.now().held = Some(Held::UsageLimit);
        Ok(Some(self.holds_for_usage(running, until).await))
    }

    /// Whether a run of its task's is under way or held, whose steps then say what they wait for.
    async fn is_in_run(&self, running: &Running) -> Result<bool, ReadError> {
        let Some(task) = running.thread.task_id().map(str::to_owned) else {
            return Ok(false);
        };
        let runs = self.reads.run(Lane::Interactive, move |connection| {
            let runs = "SELECT 1 FROM runs WHERE task_id = ?1 AND state IN ('running', 'suspended') LIMIT 1";
            first(connection, runs, [task], |row| row.get::<_, i64>(0))
        });
        Ok(runs.await?.is_some())
    }

    /// Whether another agent leads it next: what waits is that one's, and never waits for this one's usage.
    fn is_changing_agent(&self, running: &Running) -> bool {
        let now = running.now();
        (now.moves.next_lead.as_ref()).is_some_and(|next| next.agent_id != running.agent.id)
    }

    async fn out_until(&self, running: &Running) -> Result<Option<String>, ActError> {
        if self.agents.is_off(&running.agent.id).await? {
            return Ok(None);
        }
        self.agents.out_until(&running.account).await
    }

    /// Its turn waits for its account's reset: its card says so once it begins to, and then each time the reset moves.
    async fn holds_for_usage(&self, running: &Running, until: String) -> Duration {
        let known = running.now().usage_out.replace(until.clone());
        if known.as_ref() != Some(&until) {
            self.touch(running).await;
        }
        let left = date_parse(&until).map_or(0, |until| until - self.now());
        Duration::from_millis(left.max(1).unsigned_abs()).min(USAGE_AGAIN)
    }

    /// Reads its task's card again.
    async fn touch(&self, running: &Running) {
        let Some(task) = running.thread.task_id().map(str::to_owned) else {
            return;
        };
        let touched = self
            .ledger
            .write(None, move |writing| touch_task(writing, &task));
        let touched: Result<(), ActError> = touched.await;
        if let Err(error) = touched {
            tracing::debug!(%error, "A card couldn't be read again");
        }
    }

    /// Whether a lead or a reviewer has a turn to be given: its brief, what was said, or a goal to go on with. A brief that
    /// waits for the person's words is none.
    async fn has_turn(&self, running: &Running) -> Result<bool, ReadError> {
        let briefs = {
            let now = running.now();
            now.brief.is_some() && !now.waits_to_be_asked()
        };
        if briefs || !self.queued_on(running.thread_id()).await?.is_empty() {
            return Ok(true);
        }
        let ThreadContext::Task(task) = &running.thread else {
            return Ok(false);
        };
        if task.helper.is_some() {
            return Ok(false);
        }
        let thread = task.thread_id.clone();
        let goal = move |connection: &Connection| runnable_goal(connection, &thread);
        Ok(self.reads.run(Lane::Interactive, goal).await?.is_some())
    }

    /// Whether what the thread's agent is given next is a compaction, in the order turns take their input.
    async fn compacts_next(&self, running: &Running) -> Result<bool, ReadError> {
        let thread = running.thread_id().to_owned();
        let waiting = self.reads.run(Lane::Interactive, move |connection| {
            let waiting = "SELECT id, body = ?2 FROM user_inputs WHERE thread_id = ?1 AND state = 'queued' ORDER BY sequence";
            rows(connection, waiting, (thread, COMPACT), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?))
            })
        });
        let waiting = waiting.await?;
        let now = running.now();
        let next = waiting.iter().find(|(id, _)| !now.is_blocked(id));
        Ok(next.is_some_and(|(_, compacts)| *compacts))
    }

    /// Whether its turn has a place among the agents at work here, kept for it until it begins. Without one it waits, and is
    /// woken when there may be one; the wait is the turn's from the first time it asked.
    async fn has_place(&self, running: &Arc<Running>, asked_from: Option<i64>) -> bool {
        let Some(task_id) = running.thread.task_id().map(str::to_owned) else {
            return true;
        };
        let helper = match &running.thread {
            ThreadContext::Task(task) => task.helper.is_some(),
            _ => false,
        };
        let asked = PlaceAsked {
            task_id,
            thread_id: running.thread_id().to_owned(),
            session_id: running.session_id.clone(),
            review: matches!(running.thread, ThreadContext::Reviewer(_)),
            helper,
            by_person: (running.now().brief.as_ref()).is_some_and(|brief| brief.by_person),
        };
        let from = asked_from.unwrap_or_else(|| self.now());
        let Some(place) = self.around.place(asked).await else {
            running.now().asked_for_place = Some(from);
            return false;
        };
        let waited = (self.now() - from).max(0);
        let mut now = running.now();
        now.before.place += waited;
        now.place = Some(place);
        true
    }

    /// What waits in a thread's line for a turn of its own, by id, in its order.
    pub(super) async fn queued_on(&self, thread_id: &str) -> Result<Vec<String>, ReadError> {
        let thread = thread_id.to_owned();
        let queued = move |connection: &Connection| {
            let queued = "SELECT id FROM user_inputs WHERE thread_id = ?1 AND state = 'queued' ORDER BY sequence";
            rows(connection, queued, [thread], |row| row.get(0))
        };
        self.reads.run(Lane::Interactive, queued).await
    }

    /// Has a turn that couldn't be recorded as delivered, though there was room, tried again in a while, so often.
    fn tries_to_record_again(&self, running: &Arc<Running>) {
        let tries = {
            let mut now = running.now();
            now.unrecorded += 1;
            now.unrecorded
        };
        if tries > RECORDED_TRIES {
            let session = running.session_id.as_str();
            tracing::error!(session, "What waits can't be recorded as delivered");
            return;
        }
        self.wake_after(running, rest_after(tries.saturating_sub(1)));
    }

    /// Wakes its deliveries in a while.
    pub(super) fn wake_after(&self, running: &Arc<Running>, after: Duration) {
        let of = running.clone();
        self.background
            .run("Sessions.wakeAfter", &running.scope, |looping| async move {
                looping.sleep(after).await;
                of.wake.offer(());
            });
    }
}
